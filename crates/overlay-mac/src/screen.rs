//! macOS display, cursor, and hardware-notch geometry helpers.

use finalsight_core::{Error, Result};
use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{NSEvent, NSScreen};
use objc2_foundation::{NSPoint, NSRect, NSString, NSUserDefaults};

#[derive(Clone, Copy, Debug)]
pub struct NotchMetrics {
    pub center_x: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct ScreenMetrics {
    pub frame: NSRect,
    pub visible: NSRect,
    pub notch: Option<NotchMetrics>,
    pub backing_scale: f64,
    pub max_fps: u32,
}

pub fn cursor_location() -> NSPoint {
    NSEvent::mouseLocation()
}

/// Read macOS Accessibility pointer magnification factor (`1.0` default up to `4.0`).
pub fn cursor_scale_factor() -> f64 {
    let suite = NSString::from_str("com.apple.universalaccess");
    let key = NSString::from_str("mouseDriverCursorSize");
    let Some(defaults) = NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(&suite))
    else {
        return 1.0;
    };
    let raw = defaults.doubleForKey(&key);
    if raw.is_finite() && raw > 1.0 {
        raw.clamp(1.0, 4.0)
    } else {
        1.0
    }
}

/// Compute padded bottom-right `(dx, dy)` AppKit screen offset from pointer hotspot.
pub fn cursor_cue_offset(cursor_scale: f64) -> (f64, f64) {
    let scale = if cursor_scale.is_finite() {
        cursor_scale.clamp(1.0, 4.0)
    } else {
        1.0
    };
    (18.0 * scale + 8.0, -(16.0 * scale + 8.0))
}

pub fn cursor_screen(main: MainThreadMarker) -> Result<ScreenMetrics> {
    let cursor = NSEvent::mouseLocation();
    let screens = NSScreen::screens(main);
    let screen: Retained<NSScreen> = (0..screens.count())
        .map(|index| screens.objectAtIndex(index))
        .find(|screen| {
            let frame = screen.frame();
            (frame.origin.x..frame.origin.x + frame.size.width).contains(&cursor.x)
                && (frame.origin.y..frame.origin.y + frame.size.height).contains(&cursor.y)
        })
        .or_else(|| NSScreen::mainScreen(main))
        .ok_or_else(|| Error::new("No macOS display is available"))?;

    let frame = screen.frame();
    let visible = screen.visibleFrame();
    let backing_scale = screen.backingScaleFactor().clamp(1.0, 3.0);
    let max_fps = if objc2::available!(macos = 12.0) {
        (screen.maximumFramesPerSecond().clamp(60, 120)) as u32
    } else {
        60
    };
    let notch = if objc2::available!(macos = 12.0) {
        let safe_top = screen.safeAreaInsets().top;
        let aux_left = screen.auxiliaryTopLeftArea().size.width;
        let aux_right = screen.auxiliaryTopRightArea().size.width;
        let width = frame.size.width - aux_left - aux_right;
        (safe_top > 0.0 && aux_left > 0.0 && aux_right > 0.0 && width > 0.0).then_some(
            NotchMetrics {
                center_x: frame.origin.x + aux_left + width / 2.0,
                width,
                height: safe_top,
            },
        )
    } else {
        None
    };

    Ok(ScreenMetrics {
        frame,
        visible,
        notch,
        backing_scale,
        max_fps,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_offset_scales_for_magnified_accessibility_pointers() {
        let scale = cursor_scale_factor();
        assert!((1.0..=4.0).contains(&scale));
        let (dx_small, dy_small) = cursor_cue_offset(1.0);
        let (dx_large, dy_large) = cursor_cue_offset(3.0);
        assert!(dx_large > dx_small + 20.0);
        assert!(dy_large < dy_small - 20.0);
    }
}
