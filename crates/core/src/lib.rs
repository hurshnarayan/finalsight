//! Shared contracts and application logic for lens.

mod config;
mod frame;
mod hud;
mod icons;
mod inference;
mod physics;
mod preview;
mod render;
mod settings_ui;
mod shots;
mod swirl;
mod theme;
mod traits;

pub use config::{Config, Hotkeys};
pub use frame::encode_shot;
pub use hud::{
    CursorCueRenderer, HudActivity, NotchGeometry, NotchNotification, NotchQueue, NotchRenderer,
    PillLayout, PillMode, EXPANDED_HEIGHT,
};
pub use image::RgbaImage;
pub use inference::{last_code_block, Inference, InferenceEvent};
pub use physics::{
    water_bars, Spring, SpringSpec, WATER_FADE, WATER_MORPH, WATER_SWELL, WATER_TRAIL,
};
pub use preview::{preview_hit_test, PreviewHit, PreviewRenderer};
pub use render::{FooterStatus, PanelRenderFrame, PanelRenderer};
pub use settings_ui::{
    hit_test, thumbnail_hit, PanelHit, SettingsPane, UiSettingsSnapshot, ViewMode,
};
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
