use std::ptr;

use lens_core::{Error, Overlay, Result, RgbaImage};
use objc2::{rc::Retained, AnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSBitmapFormat,
    NSBitmapImageRep, NSColor, NSDeviceRGBColorSpace, NSEvent, NSImage, NSImageView, NSPanel,
    NSPasteboard, NSPasteboardTypeString, NSScreen, NSStatusWindowLevel, NSTextField,
    NSWindowCollectionBehavior, NSWindowSharingType, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

pub struct MacOverlay {
    panel: Retained<NSPanel>,
    main: MainThreadMarker,
}

impl MacOverlay {
    pub fn new(opacity: f32) -> Result<Self> {
        let main =
            MainThreadMarker::new().ok_or_else(|| Error::new("AppKit needs the main thread"))?;
        let app = NSApplication::sharedApplication(main);
        if !app.setActivationPolicy(NSApplicationActivationPolicy::Accessory) {
            return Err(Error::new(
                "Could not set the macOS accessory activation policy",
            ));
        }
        let frame = panel_rect(main, 420.0, 104.0)?;
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            main.alloc(),
            frame,
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        panel.setLevel(NSStatusWindowLevel);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary,
        );
        panel.setHidesOnDeactivate(false);
        panel.setBecomesKeyOnlyIfNeeded(true);
        panel.setSharingType(NSWindowSharingType::None);
        panel.setIgnoresMouseEvents(true);
        panel.setOpaque(false);
        panel.setAlphaValue(f64::from(opacity));
        Ok(Self { panel, main })
    }

    pub fn show_status(&self, message: &str) -> Result<()> {
        let lines = message
            .lines()
            .map(|line| line.chars().count().div_ceil(55).max(1))
            .sum::<usize>();
        let height = (lines.min(26) as f64 * 20.0 + 24.0).max(104.0);
        let frame = panel_rect(self.main, 420.0, height)?;
        let label = NSTextField::wrappingLabelWithString(&NSString::from_str(message), self.main);
        label.setFrame(NSRect::new(
            NSPoint::new(16.0, 12.0),
            NSSize::new(388.0, height - 24.0),
        ));
        label.setTextColor(Some(&NSColor::whiteColor()));
        let color = NSColor::colorWithWhite_alpha(0.08, 1.0);
        self.panel.setBackgroundColor(Some(&color));
        self.panel.setFrame_display(frame, true);
        self.panel.setContentView(Some(&label));
        self.panel.orderFrontRegardless();
        Ok(())
    }
}

pub fn copy_text(text: &str) -> Result<()> {
    let pasteboard = NSPasteboard::generalPasteboard();
    // SAFETY: AppKit exports a process-lifetime string for the plain-text pasteboard type.
    let kind = unsafe { NSPasteboardTypeString };
    pasteboard.clearContents();
    if pasteboard.setString_forType(&NSString::from_str(text), kind) {
        Ok(())
    } else {
        Err(Error::new("Could not copy code to the clipboard"))
    }
}

impl Overlay for MacOverlay {
    fn show(&mut self, content: &RgbaImage) -> Result<()> {
        let (width, height) = (content.width() as isize, content.height() as isize);
        if width == 0 || height == 0 {
            return Err(Error::new("Cannot show an empty overlay image"));
        }
        let stride = width * 4;
        let bytes = stride
            .checked_mul(height)
            .map(|bytes| bytes as usize)
            .filter(|&bytes| bytes <= content.len())
            .ok_or_else(|| Error::new("Invalid overlay image dimensions"))?;
        // SAFETY: AppKit owns the storage when planes is null, with four RGBA bytes per pixel.
        let bitmap = unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bitmapFormat_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(), ptr::null_mut(), width, height, 8, 4, true, false,
                NSDeviceRGBColorSpace, NSBitmapFormat::AlphaNonpremultiplied, stride, 32,
            )
        }.ok_or_else(|| Error::new("Could not allocate the overlay bitmap"))?;
        let destination = bitmap.bitmapData();
        if destination.is_null() || bitmap.bytesPerRow() != stride || bitmap.pixelsHigh() != height
        {
            return Err(Error::new("Unexpected overlay bitmap layout"));
        }
        // SAFETY: The retained bitmap owns an independent buffer with the same stride and height.
        unsafe { ptr::copy_nonoverlapping(content.as_ptr(), destination, bytes) };
        let size = NSSize::new(f64::from(content.width()), f64::from(content.height()));
        let image = NSImage::initWithSize(NSImage::alloc(), size);
        image.addRepresentation(&bitmap);
        let view = NSImageView::initWithFrame(self.main.alloc(), NSRect::new(NSPoint::ZERO, size));
        view.setImage(Some(&image));
        self.panel.setBackgroundColor(Some(&NSColor::clearColor()));
        self.panel
            .setFrame_display(panel_rect(self.main, size.width, size.height)?, true);
        self.panel.setContentView(Some(&view));
        self.panel.orderFrontRegardless();
        Ok(())
    }

    fn hide(&mut self) -> Result<()> {
        self.panel.orderOut(None);
        Ok(())
    }

    fn set_click_through(&mut self, enabled: bool) -> Result<()> {
        self.panel.setIgnoresMouseEvents(enabled);
        Ok(())
    }
}

fn panel_rect(main: MainThreadMarker, width: f64, height: f64) -> Result<NSRect> {
    let cursor = NSEvent::mouseLocation();
    let screens = NSScreen::screens(main);
    let screen = (0..screens.count())
        .map(|index| screens.objectAtIndex(index))
        .find(|screen| {
            let frame = screen.frame();
            (frame.origin.x..frame.origin.x + frame.size.width).contains(&cursor.x)
                && (frame.origin.y..frame.origin.y + frame.size.height).contains(&cursor.y)
        })
        .or_else(|| NSScreen::mainScreen(main))
        .ok_or_else(|| Error::new("No macOS display is available"))?;
    let visible = screen.visibleFrame();
    let origin = NSPoint::new(
        (visible.origin.x + visible.size.width - width - 16.0).max(visible.origin.x),
        (visible.origin.y + visible.size.height - height - 16.0).max(visible.origin.y),
    );
    Ok(NSRect::new(origin, NSSize::new(width, height)))
}
