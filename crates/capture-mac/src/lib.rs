//! macOS capture backend for finalsight.

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "macos")]
pub use macos::{CaptureTarget, MacCapture};
