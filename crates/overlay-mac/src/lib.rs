//! macOS overlay backend for lens.

#[cfg(target_os = "macos")]
mod hotkeys;
#[cfg(target_os = "macos")]
mod panel;

#[cfg(target_os = "macos")]
pub use hotkeys::{run_hotkeys, Action};
#[cfg(target_os = "macos")]
pub use panel::MacOverlay;
