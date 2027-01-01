//! macOS overlay backend for finalsight.

#[cfg(target_os = "macos")]
mod hotkeys;
#[cfg(target_os = "macos")]
mod panel;
#[cfg(target_os = "macos")]
mod screen;
#[cfg(target_os = "macos")]
mod timer;

#[cfg(target_os = "macos")]
pub use hotkeys::{request_quit, run_hotkeys, set_preview_keys, Action};
#[cfg(target_os = "macos")]
pub use panel::{copy_text, paste_text, FloatingHudWindow, MacOverlay};
#[cfg(target_os = "macos")]
pub use screen::{
    clamp_cue_top_left, cursor_cue_offset, cursor_location, cursor_scale_factor, cursor_screen,
    NotchMetrics, ScreenMetrics,
};
#[cfg(target_os = "macos")]
pub use timer::{DebounceTimer, FrameTicker};
