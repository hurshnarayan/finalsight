use std::{cell::RefCell, ptr};

use lens_core::{Error, Overlay, Result, RgbaImage};
use objc2::{
    define_class, msg_send, rc::Retained, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSBitmapFormat,
    NSBitmapImageRep, NSColor, NSDeviceRGBColorSpace, NSEvent, NSImage, NSImageView, NSPanel,
    NSPasteboard, NSPasteboardTypeString, NSScreen, NSStatusWindowLevel,
    NSWindowCollectionBehavior, NSWindowSharingType, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

pub struct MacOverlay {
    panel: Retained<FocuslessPanel>,
    view: Retained<PanelView>,
    main: MainThreadMarker,
}

type ScrollHandler = Box<dyn Fn(f32)>;

define_class!(
    // SAFETY: The AppKit subclass stays on the main thread and overrides only focus eligibility.
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    struct FocuslessPanel;

    impl FocuslessPanel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool { false }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main(&self) -> bool { false }
    }
);

define_class!(
    // SAFETY: This main-thread AppKit view borrows each wheel event only during dispatch.
    #[unsafe(super(NSImageView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = RefCell<Option<ScrollHandler>>]
    struct PanelView;

    impl PanelView {
        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            let multiplier = if event.hasPreciseScrollingDeltas() { 1.0 } else { 16.0 };
            if let Some(handler) = &*self.ivars().borrow() {
                handler((-event.scrollingDeltaY() * multiplier) as f32);
            }
        }
    }
);

impl MacOverlay {
    pub fn new() -> Result<Self> {
        let main =
            MainThreadMarker::new().ok_or_else(|| Error::new("AppKit needs the main thread"))?;
        let app = NSApplication::sharedApplication(main);
        if !app.setActivationPolicy(NSApplicationActivationPolicy::Accessory) {
            return Err(Error::new(
                "Could not set the macOS accessory activation policy",
            ));
        }
        let frame = panel_rect(main, 420.0, 104.0)?;
        let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
        let panel = main.alloc::<FocuslessPanel>().set_ivars(());
        // SAFETY: The fresh AppKit subclass is initialized on the main thread with a valid rectangle and style.
        let panel: Retained<FocuslessPanel> = unsafe {
            msg_send![super(panel), initWithContentRect: frame, styleMask: style, backing: NSBackingStoreType::Buffered, defer: false]
        };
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
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        let rect = NSRect::new(NSPoint::ZERO, frame.size);
        let view = main.alloc::<PanelView>().set_ivars(RefCell::new(None));
        // SAFETY: The main-thread image view is freshly allocated with initialized Rust callback state.
        let view: Retained<PanelView> = unsafe { msg_send![super(view), initWithFrame: rect] };
        panel.setContentView(Some(&view));
        Ok(Self { panel, view, main })
    }

    pub fn on_scroll(&self, handler: impl Fn(f32) + 'static) {
        self.view.ivars().replace(Some(Box::new(handler)));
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
        self.view.setImage(Some(&image));
        self.panel
            .setFrame_display(panel_rect(self.main, size.width, size.height)?, true);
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
