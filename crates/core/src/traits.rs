use crate::{Result, RgbaImage};

/// A monitor identifier from the selected backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MonitorId(pub u64);

/// A rectangle in the selected backend's desktop coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

pub trait Capture {
    /// Capture one frame and release the capture session before returning.
    /// Fall back to the selected monitor when window capture is unavailable.
    fn grab(&self, monitor: MonitorId, window: Option<Rect>) -> Result<RgbaImage>;
}

pub trait Overlay {
    /// Show the rendered frame without taking keyboard focus.
    fn show(&mut self, content: &RgbaImage) -> Result<()>;

    fn hide(&mut self) -> Result<()>;

    fn set_click_through(&mut self, enabled: bool) -> Result<()>;
}
