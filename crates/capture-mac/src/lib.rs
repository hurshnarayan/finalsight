//! macOS capture backend for lens.

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "macos")]
pub use macos::{CaptureTarget, MacCapture};
