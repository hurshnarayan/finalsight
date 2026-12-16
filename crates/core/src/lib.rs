//! Shared contracts and application logic for lens.

mod config;
mod frame;
mod inference;
mod render;
mod shots;
mod traits;

pub use config::{Config, Hotkeys};
pub use frame::encode_shot;
pub use image::RgbaImage;
pub use inference::{last_code_block, Inference, InferenceEvent};
pub use render::PanelRenderer;
pub use shots::{AppendShot, ShotBuffer};
pub use traits::{Capture, MonitorId, Overlay, Rect};

/// A user-facing failure from the application or one of its backends.
#[derive(Debug)]
pub struct Error(String);

impl Error {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
