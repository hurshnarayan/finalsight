use std::{cell::RefCell, ptr};

use finalsight_core::{Error, Overlay, Result, RgbaImage};
use objc2::{
    define_class, msg_send, rc::Retained, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSBitmapFormat,
    NSBitmapImageRep, NSColor, NSDeviceRGBColorSpace, NSEvent, NSImage, NSImageView, NSPanel,
    NSPasteboard, NSPasteboardTypeString, NSScreen, NSWindowAnimationBehavior,
    NSWindowCollectionBehavior, NSWindowSharingType, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use crate::screen::{cursor_screen, ScreenMetrics};

const POPUP_MENU_WINDOW_LEVEL: isize = 101;

type ScrollHandler = Box<dyn Fn(f32)>;
type ClickHandler = Box<dyn Fn(f32, f32)>;
type HoverHandler = Box<dyn Fn(Option<(f32, f32)>)>;

#[derive(Default)]
struct ViewHandlers {
    on_scroll: Option<ScrollHandler>,
    on_click: Option<ClickHandler>,
    on_hover: Option<HoverHandler>,
}

define_class!(
    // SAFETY: The AppKit subclass stays on the main thread and overrides only focus eligibility
    // and top-bezel frame clamping for the notch-attached overlay.
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    struct FocuslessPanel;

    impl FocuslessPanel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool { false }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main(&self) -> bool { false }

        #[unsafe(method(constrainFrameRect:toScreen:))]
        fn constrain_frame_rect(&self, frame_rect: NSRect, _screen: Option<&NSScreen>) -> NSRect {
            frame_rect
        }
    }
);

define_class!(
    // SAFETY: This main-thread AppKit view borrows each wheel, click, or hover event only during dispatch.
    #[unsafe(super(NSImageView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = RefCell<ViewHandlers>]
    struct PanelView;

    impl PanelView {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            let multiplier = if event.hasPreciseScrollingDeltas() { 1.0 } else { 16.0 };
            if let Some(handler) = &self.ivars().borrow().on_scroll {
                handler((-event.scrollingDeltaY() * multiplier) as f32);
            }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let local = self.convertPoint_fromView(event.locationInWindow(), None);
            let top_down_y = self.bounds().size.height - local.y;
            if let Some(handler) = &self.ivars().borrow().on_click {
                handler(local.x as f32, top_down_y as f32);
            }
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            let local = self.convertPoint_fromView(event.locationInWindow(), None);
            let bounds = self.bounds().size;
            let top_down_y = bounds.height - local.y;
            let inside = local.x >= 0.0
                && local.x <= bounds.width
                && top_down_y >= 0.0
                && top_down_y <= bounds.height;
            if let Some(handler) = &self.ivars().borrow().on_hover {
                handler(inside.then_some((local.x as f32, top_down_y as f32)));
            }
        }
    }
);

/// Primary nonactivating notch-anchored overlay panel with layer-backed Retina rendering.
pub struct MacOverlay {
    panel: Retained<FocuslessPanel>,
    view: Retained<PanelView>,
    main: MainThreadMarker,
    last_frame: Option<NSRect>,
    ordered_front: bool,
}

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
        let screen = cursor_screen(main)?;
        let rect = notch_centered_rect(&screen, 88.0, 20.0);
        let handles = create_focusless_panel(main, rect, POPUP_MENU_WINDOW_LEVEL, false)?;
        Ok(Self {
            panel: handles.panel,
            view: handles.view,
            main,
            last_frame: Some(rect),
            ordered_front: false,
        })
    }

    pub fn on_scroll(&self, handler: impl Fn(f32) + 'static) {
        self.view.ivars().borrow_mut().on_scroll = Some(Box::new(handler));
    }

    pub fn on_click(&self, handler: impl Fn(f32, f32) + 'static) {
        self.view.ivars().borrow_mut().on_click = Some(Box::new(handler));
    }

    pub fn on_hover(&self, handler: impl Fn(Option<(f32, f32)>) + 'static) {
        self.view.ivars().borrow_mut().on_hover = Some(Box::new(handler));
    }

    pub fn show_at_notch(&mut self, content: &RgbaImage, alpha: f64) -> Result<()> {
        self.show_at_notch_scaled(content, 1.0, alpha)
    }

    pub fn show_at_notch_scaled(
        &mut self,
        content: &RgbaImage,
        scale: f64,
        alpha: f64,
    ) -> Result<()> {
        self.show_at_notch_inner(content, scale, alpha, false)
    }

    pub fn show_at_notch_premultiplied(
        &mut self,
        content: &RgbaImage,
        scale: f64,
        alpha: f64,
    ) -> Result<()> {
        self.show_at_notch_inner(content, scale, alpha, true)
    }

    pub fn set_alpha(&self, alpha: f64) {
        self.panel.setAlphaValue(alpha.clamp(0.0, 1.0));
    }

    pub fn show_top_center_premultiplied(
        &mut self,
        content: &RgbaImage,
        scale: f64,
        alpha: f64,
        bar_y_in_canvas: f64,
        anchor_bar_w: f64,
    ) -> Result<()> {
        let size = upload_rgba_to_view_scaled(&self.view, content, scale, true)?;
        let screen = cursor_screen(self.main)?;
        let center_x = screen.visible.origin.x + screen.visible.size.width * 0.5;
        let visible_left = screen.visible.origin.x + 8.0;
        let visible_right = screen.visible.origin.x + screen.visible.size.width - size.width - 8.0;
        let left_x =
            (center_x - anchor_bar_w * 0.5).clamp(visible_left, visible_right.max(visible_left));
        let visible_top = screen.visible.origin.y + screen.visible.size.height;
        let bar_screen_top = visible_top - 96.0;
        let rect = NSRect::new(
            NSPoint::new(left_x, bar_screen_top + bar_y_in_canvas - size.height),
            size,
        );
        self.panel.setAlphaValue(alpha.clamp(0.0, 1.0));
        if !self
            .last_frame
            .is_some_and(|prev| approx_eq_rect(prev, rect))
        {
            self.panel.setFrame_display(rect, false);
            self.last_frame = Some(rect);
        }
        if !self.ordered_front {
            self.panel.orderFrontRegardless();
            self.ordered_front = true;
        }
        Ok(())
    }

    fn show_at_notch_inner(
        &mut self,
        content: &RgbaImage,
        scale: f64,
        alpha: f64,
        premultiplied: bool,
    ) -> Result<()> {
        let size = upload_rgba_to_view_scaled(&self.view, content, scale, premultiplied)?;
        let screen = cursor_screen(self.main)?;
        let rect = notch_centered_rect(&screen, size.width, size.height);
        self.panel.setAlphaValue(alpha.clamp(0.0, 1.0));
        if !self
            .last_frame
            .is_some_and(|prev| approx_eq_rect(prev, rect))
        {
            self.panel.setFrame_display(rect, false);
            self.last_frame = Some(rect);
        }
        if !self.ordered_front {
            self.panel.orderFrontRegardless();
            self.ordered_front = true;
        }
        Ok(())
    }

    /// Check whether the mouse pointer currently sits inside the screen's top notch region.
    pub fn pointer_in_notch(&self) -> bool {
        let Ok(screen) = cursor_screen(self.main) else {
            return false;
        };
        let pt = NSEvent::mouseLocation();
        let center_x = screen
            .notch
            .map_or(screen.frame.origin.x + screen.frame.size.width * 0.5, |n| {
                n.center_x
            });
        let half_w = screen.notch.map_or(56.0, |n| n.width * 0.5 + 16.0);
        let top = screen.frame.origin.y + screen.frame.size.height;
        let notch_h = screen.notch.map_or(30.0, |n| n.height + 6.0);
        (pt.x - center_x).abs() <= half_w && pt.y <= top + 2.0 && pt.y >= top - notch_h
    }

    /// Check whether the mouse pointer currently sits inside the panel bounds.
    pub fn pointer_in_panel(&self) -> bool {
        let pt = NSEvent::mouseLocation();
        let frame = self.panel.frame();
        pt.x >= frame.origin.x
            && pt.x <= frame.origin.x + frame.size.width
            && pt.y >= frame.origin.y
            && pt.y <= frame.origin.y + frame.size.height
    }
}

impl Overlay for MacOverlay {
    fn show(&mut self, content: &RgbaImage) -> Result<()> {
        self.show_at_notch(content, 1.0)
    }

    fn hide(&mut self) -> Result<()> {
        self.last_frame = None;
        self.ordered_front = false;
        self.panel.setAlphaValue(0.0);
        self.panel.orderOut(None);
        Ok(())
    }

    fn set_click_through(&mut self, enabled: bool) -> Result<()> {
        self.panel.setIgnoresMouseEvents(enabled);
        self.panel.setAcceptsMouseMovedEvents(!enabled);
        Ok(())
    }
}

/// Auxiliary nonactivating floating HUD window (used for cursor cue and QuickLook preview).
pub struct FloatingHudWindow {
    panel: Retained<FocuslessPanel>,
    view: Retained<PanelView>,
    last_frame: Option<NSRect>,
}

impl FloatingHudWindow {
    pub fn new_cursor(main: MainThreadMarker) -> Result<Self> {
        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(120.0, 34.0));
        let handles = create_focusless_panel(main, rect, POPUP_MENU_WINDOW_LEVEL + 3, true)?;
        Ok(Self {
            panel: handles.panel,
            view: handles.view,
            last_frame: None,
        })
    }

    pub fn new_preview(main: MainThreadMarker) -> Result<Self> {
        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(800.0, 600.0));
        let handles = create_focusless_panel(main, rect, POPUP_MENU_WINDOW_LEVEL + 2, false)?;
        Ok(Self {
            panel: handles.panel,
            view: handles.view,
            last_frame: None,
        })
    }

    pub fn new_settings(main: MainThreadMarker) -> Result<Self> {
        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(820.0, 560.0));
        let handles = create_focusless_panel(main, rect, POPUP_MENU_WINDOW_LEVEL + 2, false)?;
        Ok(Self {
            panel: handles.panel,
            view: handles.view,
            last_frame: None,
        })
    }

    pub fn on_click(&self, handler: impl Fn(f32, f32) + 'static) {
        self.view.ivars().borrow_mut().on_click = Some(Box::new(handler));
    }

    pub fn on_hover(&self, handler: impl Fn(Option<(f32, f32)>) + 'static) {
        self.view.ivars().borrow_mut().on_hover = Some(Box::new(handler));
    }

    /// Show centered on active cursor screen without stealing key window focus.
    pub fn show_centered_premultiplied(
        &mut self,
        main: MainThreadMarker,
        content: &RgbaImage,
        scale: f64,
    ) -> Result<()> {
        let size = upload_rgba_to_view_scaled(&self.view, content, scale, true)?;
        let screen = cursor_screen(main)?;
        let origin_x = screen.visible.origin.x + (screen.visible.size.width - size.width) * 0.5;
        let origin_y = screen.visible.origin.y + (screen.visible.size.height - size.height) * 0.5;
        let rect = NSRect::new(NSPoint::new(origin_x, origin_y), size);
        self.panel.setAlphaValue(1.0);
        if !self
            .last_frame
            .is_some_and(|prev| approx_eq_rect(prev, rect))
        {
            self.panel.setFrame_display(rect, false);
            self.last_frame = Some(rect);
        }
        self.panel.orderFrontRegardless();
        Ok(())
    }

    /// Show full-screen anchored to `rect` without stealing key window focus.
    pub fn show_frame_premultiplied(
        &mut self,
        rect: NSRect,
        content: &RgbaImage,
        scale: f64,
    ) -> Result<()> {
        upload_rgba_to_view_scaled(&self.view, content, scale, true)?;
        self.panel.setAlphaValue(1.0);
        if !self
            .last_frame
            .is_some_and(|prev| approx_eq_rect(prev, rect))
        {
            self.panel.setFrame_display(rect, false);
            self.last_frame = Some(rect);
        }
        self.panel.orderFrontRegardless();
        Ok(())
    }

    /// Show anchored near AppKit screen coordinates `(top_left_x, top_left_y)` at HiDPI `scale`.
    pub fn show_at_top_left_premultiplied(
        &mut self,
        top_left_x: f64,
        top_left_y: f64,
        content: &RgbaImage,
        scale: f64,
    ) -> Result<f64> {
        let size = upload_rgba_to_view_scaled(&self.view, content, scale, true)?;
        let rect = NSRect::new(NSPoint::new(top_left_x, top_left_y - size.height), size);
        self.panel.setAlphaValue(1.0);
        if !self
            .last_frame
            .is_some_and(|prev| approx_eq_rect(prev, rect))
        {
            self.panel.setFrame_display(rect, false);
            self.last_frame = Some(rect);
        }
        self.panel.orderFrontRegardless();
        Ok(size.height)
    }

    /// Reposition previously uploaded cursor cue without re-uploading pixels when image is unchanged.
    /// Returns `false` if the panel is hidden or unframed and needs a full upload and show.
    pub fn move_at_top_left(
        &mut self,
        top_left_x: f64,
        top_left_y: f64,
        logical_height: f64,
    ) -> bool {
        let Some(prev) = self.last_frame else {
            return false;
        };
        if !self.panel.isVisible() || self.panel.alphaValue() < 0.99 {
            return false;
        }
        let origin = NSPoint::new(top_left_x, top_left_y - logical_height);
        if (prev.origin.x - origin.x).abs() >= 0.05 || (prev.origin.y - origin.y).abs() >= 0.05 {
            self.panel.setFrameOrigin(origin);
            self.last_frame = Some(NSRect::new(origin, prev.size));
        }
        true
    }

    pub fn hide(&mut self) {
        self.last_frame = None;
        self.panel.setAlphaValue(0.0);
        self.panel.orderOut(None);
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

pub fn paste_text() -> Result<String> {
    let pasteboard = NSPasteboard::generalPasteboard();
    // SAFETY: AppKit exports a process-lifetime string for the plain-text pasteboard type.
    let kind = unsafe { NSPasteboardTypeString };
    pasteboard
        .stringForType(kind)
        .map(|text| text.to_string())
        .ok_or_else(|| Error::new("Clipboard has no text API key"))
}

struct PanelHandles {
    panel: Retained<FocuslessPanel>,
    view: Retained<PanelView>,
}

fn create_focusless_panel(
    main: MainThreadMarker,
    frame: NSRect,
    level: isize,
    ignores_mouse: bool,
) -> Result<PanelHandles> {
    let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
    let panel = main.alloc::<FocuslessPanel>().set_ivars(());
    // SAFETY: The fresh AppKit subclass is initialized on the main thread with a valid rectangle and style.
    let panel: Retained<FocuslessPanel> = unsafe {
        msg_send![super(panel), initWithContentRect: frame, styleMask: style, backing: NSBackingStoreType::Buffered, defer: false]
    };
    panel.setLevel(level);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary,
    );
    panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
    panel.setHidesOnDeactivate(false);
    panel.setBecomesKeyOnlyIfNeeded(true);
    panel.setSharingType(NSWindowSharingType::None);
    panel.setIgnoresMouseEvents(ignores_mouse);
    panel.setAcceptsMouseMovedEvents(!ignores_mouse);
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    let rect = NSRect::new(NSPoint::ZERO, frame.size);
    let view = main
        .alloc::<PanelView>()
        .set_ivars(RefCell::new(ViewHandlers::default()));
    // SAFETY: The main-thread image view is freshly allocated with initialized Rust callback state.
    let view: Retained<PanelView> = unsafe { msg_send![super(view), initWithFrame: rect] };
    view.setWantsLayer(true);
    panel.setContentView(Some(&view));

    Ok(PanelHandles { panel, view })
}

fn upload_rgba_to_view_scaled(
    view: &NSImageView,
    content: &RgbaImage,
    scale: f64,
    premultiplied: bool,
) -> Result<NSSize> {
    let (width, height) = (content.width() as isize, content.height() as isize);
    if width == 0 || height == 0 {
        return Err(Error::new("Cannot show an empty overlay image"));
    }
    let scale = if scale.is_finite() {
        scale.clamp(1.0, 3.0)
    } else {
        1.0
    };
    let stride = width * 4;
    let bytes = stride
        .checked_mul(height)
        .map(|bytes| bytes as usize)
        .filter(|&bytes| bytes <= content.len())
        .ok_or_else(|| Error::new("Invalid overlay image dimensions"))?;
    let format = if premultiplied {
        NSBitmapFormat::empty()
    } else {
        NSBitmapFormat::AlphaNonpremultiplied
    };
    // SAFETY: AppKit owns the storage when planes is null, with four RGBA bytes per pixel.
    let bitmap = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bitmapFormat_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), ptr::null_mut(), width, height, 8, 4, true, false,
            NSDeviceRGBColorSpace, format, stride, 32,
        )
    }.ok_or_else(|| Error::new("Could not allocate the overlay bitmap"))?;
    let destination = bitmap.bitmapData();
    if destination.is_null() || bitmap.bytesPerRow() != stride || bitmap.pixelsHigh() != height {
        return Err(Error::new("Unexpected overlay bitmap layout"));
    }
    // SAFETY: The retained bitmap owns an independent buffer with the same stride and height.
    unsafe { ptr::copy_nonoverlapping(content.as_ptr(), destination, bytes) };
    let size = NSSize::new(
        f64::from(content.width()) / scale,
        f64::from(content.height()) / scale,
    );
    let image = NSImage::initWithSize(NSImage::alloc(), size);
    image.addRepresentation(&bitmap);
    view.setImage(Some(&image));
    Ok(size)
}

fn approx_eq_rect(a: NSRect, b: NSRect) -> bool {
    (a.origin.x - b.origin.x).abs() < 0.25
        && (a.origin.y - b.origin.y).abs() < 0.25
        && (a.size.width - b.size.width).abs() < 0.25
        && (a.size.height - b.size.height).abs() < 0.25
}

fn notch_centered_rect(screen: &ScreenMetrics, width: f64, height: f64) -> NSRect {
    let center_x = screen
        .notch
        .map_or(screen.frame.origin.x + screen.frame.size.width * 0.5, |n| {
            n.center_x
        });
    let top = screen.frame.origin.y + screen.frame.size.height;
    NSRect::new(
        NSPoint::new(center_x - width * 0.5, top - height),
        NSSize::new(width, height),
    )
}
