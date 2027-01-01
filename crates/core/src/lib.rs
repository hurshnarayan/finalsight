//! Shared contracts and application logic for finalsight.

mod build_info;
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
mod stealth;
mod swirl;
mod theme;
mod traits;

pub use build_info::{CHANNEL, IS_DEV_BUILD, IS_EXPERIMENTAL, VERSION};
pub use config::{
    apply_dotenv_files, is_ghost_opacity, step_opacity, toggle_opacity, Config, Hotkeys,
    DEFAULT_FONT_SIZE, DEFAULT_OPACITY, GHOST_OPACITY, MAX_OPACITY, MIN_OPACITY, OPACITY_STEP,
    PEEK_DURATION_SECS,
};
pub use frame::encode_shot;
pub use hud::{
    CursorCueRenderer, CursorCueStyle, HudActivity, NotchGeometry, NotchNotification, NotchQueue,
    NotchRenderer, PillLayout, PillMode, EXPANDED_HEIGHT,
};
pub use image::RgbaImage;
pub use inference::{last_code_block, Inference, InferenceEvent};
pub use physics::{
    water_bars, Spring, SpringSpec, WATER_FADE, WATER_MORPH, WATER_SWELL, WATER_TRAIL,
};
pub use preview::{preview_hit_test, PreviewHit, PreviewRenderer};
pub use render::{FloatingLayout, FooterStatus, PanelRenderFrame, PanelRenderer};
pub use settings_ui::{
    floating_above_thumb_hit, floating_bar_buttons, floating_bar_buttons_for,
    floating_bar_buttons_for_action, floating_bar_rect, floating_bar_rect_for,
    floating_bar_shows_solve, floating_hit_test, floating_hit_test_with_action,
    floating_tray_buttons, hit_test, hit_test_in, settings_window_hit_test,
    settings_window_hit_test_for, thumbnail_hit, thumbnail_hit_in, FloatingBarAction,
    GnomeShortcuts, PanelBox, PanelHit, SettingsPane, UiSettingsSnapshot, ViewMode,
    FLOAT_BAR_COMPACT_W, FLOAT_BAR_GAP, FLOAT_BAR_H, FLOAT_BAR_W, FLOAT_MENU_MIN_TRAY_H,
    FLOAT_SHOTS_ROW_H, FLOAT_SHOT_GAP, FLOAT_SHOT_H, FLOAT_SHOT_W, FLOAT_TRAY_W, SETTINGS_WIN_H,
    SETTINGS_WIN_W,
};
pub use shots::{AppendShot, ShotBuffer};
pub use stealth::{CaptureKind, GnomeSessionKind, GnomeStealthState, StealthLayer};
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
