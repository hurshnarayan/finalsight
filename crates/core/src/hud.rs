//! Sizzie-inspired floating notch pill, notification queue, and cursor-follower cue renderer.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use cosmic_text::{
    Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, Weight, Wrap,
};
use tiny_skia::{
    Color as SkiaColor, GradientStop, LinearGradient, Paint, Path, PathBuilder, Point,
    RadialGradient, SpreadMode, Stroke, Transform,
};

use crate::icons::{draw_icon, Icon};
use crate::theme::{
    draw_buffer_glyphs, fill_rounded_rect, normalize_scale, resolve_sans_family,
    set_scaled_metrics, set_scaled_size, stroke_rounded_rect, Canvas, GLASS_TINT, INK_PRIMARY,
    WATER_CORAL, WATER_CYAN, WATER_MINT, WATER_VIOLET,
};
use crate::{Error, Rect, Result, RgbaImage};

pub const EAR_SIZE: f32 = 12.0;
pub const EXPANDED_WIDTH: f32 = 528.0;
pub const EXPANDED_HEIGHT: f32 = 468.0;

/// Visual activity state shared by the floating pill, expanded screen, and cursor cue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HudActivity {
    Idle,
    Capturing,
    Waiting,
    Inferring,
    Done,
    Copied,
    Error,
}

impl HudActivity {
    pub fn accent(self) -> [u8; 3] {
        match self {
            Self::Idle => [164, 178, 188],
            Self::Capturing => WATER_CYAN,
            Self::Waiting => [156, 198, 212],
            Self::Inferring => WATER_VIOLET,
            Self::Done | Self::Copied => WATER_MINT,
            Self::Error => WATER_CORAL,
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::Idle => Icon::Droplet,
            Self::Capturing => Icon::Camera,
            Self::Waiting => Icon::Droplet,
            Self::Inferring => Icon::Sparkles,
            Self::Done | Self::Copied => Icon::Check,
            Self::Error => Icon::AlertCircle,
        }
    }

    pub fn is_processing(self) -> bool {
        matches!(self, Self::Capturing | Self::Waiting | Self::Inferring)
    }

    /// True only while model inference is actively running (`Waiting` or `Inferring`).
    pub const fn is_inferring(self) -> bool {
        matches!(self, Self::Waiting | Self::Inferring)
    }
}

/// Sizzie's pill and expanded-card silhouette modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PillMode {
    Idle,
    Processing,
    Attention,
    DoneBulge,
    Expanded,
}

impl PillMode {
    /// Target `(width, height, top_margin)` in logical px (matching Sizzie `styles.css`).
    pub fn target_dimensions(self, notch_width: f32) -> (f32, f32, f32) {
        let min_notched = if notch_width > 1.0 {
            (notch_width + 132.0).max(304.0)
        } else {
            304.0
        };
        match self {
            Self::Idle => (88.0, 14.0, 5.0),
            Self::Processing => (min_notched, 32.0, 0.0),
            Self::Attention => (min_notched.max(326.0), 34.0, 0.0),
            Self::DoneBulge => (min_notched, 56.0, 0.0),
            Self::Expanded => (EXPANDED_WIDTH.max(min_notched + 80.0), EXPANDED_HEIGHT, 0.0),
        }
    }
}

/// Hardware notch dimensions (zero on flat displays).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NotchGeometry {
    pub width: f32,
    pub height: f32,
}

/// Spring-interpolated dimensions and phase for rendering the floating pill frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PillLayout {
    pub body_width: f32,
    pub body_height: f32,
    pub top_margin: f32,
    pub mode: PillMode,
    pub phase: f32,
    pub opacity: f32,
}

/// A transient notification popped into the notch queue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotchNotification {
    pub title: String,
    pub sub: Option<String>,
    pub activity: HudActivity,
    pub mode: PillMode,
    pub duration: Duration,
}

/// Queued transient notifications layered over the persistent session state.
pub struct NotchQueue {
    base_title: String,
    base_sub: Option<String>,
    base_activity: HudActivity,
    base_mode: PillMode,
    queue: VecDeque<(NotchNotification, Option<Instant>)>,
}

impl Default for NotchQueue {
    fn default() -> Self {
        Self {
            base_title: "Ready".into(),
            base_sub: None,
            base_activity: HudActivity::Idle,
            base_mode: PillMode::Idle,
            queue: VecDeque::new(),
        }
    }
}

impl NotchQueue {
    pub fn set_base(
        &mut self,
        title: impl Into<String>,
        sub: Option<String>,
        activity: HudActivity,
        mode: PillMode,
    ) {
        self.base_title = title.into();
        self.base_sub = sub;
        self.base_activity = activity;
        self.base_mode = mode;
    }

    pub fn push(
        &mut self,
        title: impl Into<String>,
        sub: Option<String>,
        activity: HudActivity,
        mode: PillMode,
        duration: Duration,
    ) {
        let now = Instant::now();
        if self.queue.len() >= 4 {
            self.queue.pop_front();
            // Guarantee the new head still starts an expiry timer if its slot was None.
            if let Some((next, slot)) = self.queue.front_mut() {
                if slot.is_none() {
                    *slot = Some(now + next.duration);
                }
            }
        }
        let expiry = self.queue.is_empty().then(|| now + duration);
        self.queue.push_back((
            NotchNotification {
                title: title.into(),
                sub,
                activity,
                mode,
                duration,
            },
            expiry,
        ));
    }

    /// Replace any pending transient notifications with one fresh status notification.
    pub fn replace(
        &mut self,
        title: impl Into<String>,
        sub: Option<String>,
        activity: HudActivity,
        mode: PillMode,
        duration: Duration,
    ) {
        self.queue.clear();
        self.push(title, sub, activity, mode, duration);
    }

    pub fn base_title(&self) -> &str {
        &self.base_title
    }

    pub fn clear_transient(&mut self) {
        self.queue.clear();
    }

    /// Drop expired head items and return whether another tick is still needed for queue expiry.
    pub fn prune(&mut self, now: Instant) -> bool {
        while let Some((_, Some(expires))) = self.queue.front() {
            if now < *expires {
                break;
            }
            self.queue.pop_front();
            if let Some((next, slot)) = self.queue.front_mut() {
                *slot = Some(now + next.duration);
            }
        }
        !self.queue.is_empty()
    }

    pub fn current(&self) -> (&str, Option<&str>, HudActivity, PillMode, usize) {
        if let Some((item, _)) = self.queue.front() {
            (
                &item.title,
                item.sub.as_deref(),
                item.activity,
                item.mode,
                self.queue.len().saturating_sub(1),
            )
        } else {
            (
                &self.base_title,
                self.base_sub.as_deref(),
                self.base_activity,
                self.base_mode,
                0,
            )
        }
    }
}

/// Renders Sizzie's Dynamic-Island floating pill states and mid-morph shell transitions.
pub struct NotchRenderer {
    font: FontSystem,
    glyphs: SwashCache,
    label: Buffer,
    sans: Family<'static>,
    scale: f32,
}

impl NotchRenderer {
    pub fn new() -> Result<Self> {
        Self::with_scale(1.0)
    }

    pub fn with_scale(scale: f32) -> Result<Self> {
        let mut font = FontSystem::new();
        let sans = resolve_sans_family(&font);
        let scale = normalize_scale(scale);
        let label = Buffer::new(&mut font, Metrics::new(12.0 * scale, 16.0 * scale));
        Ok(Self {
            font,
            glyphs: SwashCache::new(),
            label,
            sans,
            scale,
        })
    }

    pub fn set_scale(&mut self, scale: f32) {
        self.scale = normalize_scale(scale);
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Render the floating pill or intermediate morphing shell with concave notch ears.
    pub fn render(
        &mut self,
        title: &str,
        sub: Option<&str>,
        activity: HudActivity,
        queued: usize,
        layout: PillLayout,
    ) -> Result<RgbaImage> {
        self.render_canvas(title, sub, activity, queued, layout)?
            .into_image("Invalid floating pill frame")
    }

    /// Render the floating pill in Quartz-native premultiplied RGBA.
    pub fn render_premultiplied(
        &mut self,
        title: &str,
        sub: Option<&str>,
        activity: HudActivity,
        queued: usize,
        layout: PillLayout,
    ) -> Result<RgbaImage> {
        self.render_canvas(title, sub, activity, queued, layout)?
            .into_premultiplied_image("Invalid floating pill frame")
    }

    fn render_canvas(
        &mut self,
        title: &str,
        sub: Option<&str>,
        activity: HudActivity,
        queued: usize,
        layout: PillLayout,
    ) -> Result<Canvas> {
        let body_w = layout.body_width.max(76.0);
        let body_h = layout.body_height.max(12.0);
        let top_margin = layout.top_margin.max(0.0);
        let show_ears = top_margin < 1.5 && body_w > 110.0;
        let ear_pad = if show_ears { EAR_SIZE } else { 0.0 };

        let canvas_w = (body_w + ear_pad * 2.0).ceil() as u32;
        let canvas_h = (top_margin + body_h + 2.0).ceil() as u32;

        let mut frame = Canvas::new(canvas_w, canvas_h, self.scale)
            .ok_or_else(|| Error::new("Could not allocate floating pill"))?;

        let bx = ear_pad;
        let by = top_margin;

        match layout.mode {
            PillMode::Idle if body_w < 130.0 => {
                self.draw_idle_pill(&mut frame, bx, by, body_w, body_h, layout.phase);
            }
            PillMode::Expanded => {
                self.draw_morph_shell(&mut frame, bx, show_ears, layout);
            }
            PillMode::DoneBulge => {
                self.draw_bulge_pill(
                    &mut frame, bx, by, body_w, body_h, show_ears, title, sub, activity, queued,
                );
            }
            PillMode::Attention => {
                self.draw_sideways_pill(
                    &mut frame,
                    bx,
                    by,
                    body_w,
                    body_h,
                    show_ears,
                    title,
                    queued,
                    layout.phase,
                    true,
                );
            }
            PillMode::Processing | PillMode::Idle => {
                self.draw_sideways_pill(
                    &mut frame,
                    bx,
                    by,
                    body_w,
                    body_h,
                    show_ears,
                    title,
                    queued,
                    layout.phase,
                    false,
                );
            }
        }

        Ok(frame)
    }

    fn draw_morph_shell(&self, frame: &mut Canvas, bx: f32, show_ears: bool, layout: PillLayout) {
        let w = layout.body_width.max(76.0);
        let h = layout.body_height.max(12.0);
        let by = layout.top_margin.max(0.0);
        let alpha =
            (layout.opacity.clamp(crate::MIN_OPACITY, crate::MAX_OPACITY) * 255.0).round() as u8;
        let body_rgba = [GLASS_TINT[0], GLASS_TINT[1], GLASS_TINT[2], alpha];
        let radius = (15.0 + (h / EXPANDED_HEIGHT).clamp(0.0, 1.0) * 7.0).min(22.0);
        draw_notch_shell(frame, bx, by, w, h, radius, show_ears, body_rgba);
    }

    fn draw_idle_pill(&self, frame: &mut Canvas, bx: f32, by: f32, w: f32, h: f32, phase: f32) {
        let radius = h * 0.5;
        let rect = Rect {
            x: bx.round() as i32,
            y: by.round() as i32,
            width: w.round() as u32,
            height: h.round() as u32,
        };
        fill_rounded_rect(frame, rect, radius, [24, 28, 31, 200]);
        stroke_rounded_rect(frame, rect, radius, 1.0, [255, 255, 255, 58]);

        let breathe = 0.55 + 0.40 * ((phase * 0.9).sin() * 0.5 + 0.5);
        let bar_w = 34_u32;
        let bar_h = 3_u32;
        fill_rounded_rect(
            frame,
            Rect {
                x: (bx + (w - bar_w as f32) * 0.5).round() as i32,
                y: (by + (h - bar_h as f32) * 0.5).round() as i32,
                width: bar_w,
                height: bar_h,
            },
            1.5,
            [255, 255, 255, (140.0 * breathe).round() as u8],
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_sideways_pill(
        &mut self,
        frame: &mut Canvas,
        bx: f32,
        by: f32,
        w: f32,
        h: f32,
        show_ears: bool,
        title: &str,
        queued: usize,
        phase: f32,
        attention: bool,
    ) {
        let bottom_r = if attention { 16.0 } else { 15.0 };
        let body_rgba = if attention {
            [24, 26, 29, 228]
        } else {
            [20, 24, 27, 224]
        };

        if let Some(body) = draw_notch_shell(frame, bx, by, w, h, bottom_r, show_ears, body_rgba) {
            let glow_cx = bx + w * 0.88;
            let glow_cy = by + h * 0.52;
            let glow_color = if attention {
                SkiaColor::from_rgba8(232, 142, 114, 52)
            } else {
                SkiaColor::from_rgba8(132, 198, 214, 48)
            };
            if let Some(shader) = RadialGradient::new(
                Point::from_xy(glow_cx, glow_cy),
                Point::from_xy(glow_cx, glow_cy),
                w * 0.44,
                vec![
                    GradientStop::new(0.0, glow_color),
                    GradientStop::new(1.0, SkiaColor::TRANSPARENT),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                let gpaint = Paint {
                    shader,
                    anti_alias: true,
                    ..Paint::default()
                };
                frame.fill_path(&body, &gpaint);
            }
        }

        let mut text_x = (bx + 16.0).round() as i32;
        let cy = by + h * 0.5;
        if attention {
            draw_glow_dot(frame, bx + 18.0, cy, 3.0, [253, 186, 116], 1.0);
            text_x += 12;
        }
        let max_w = (w - 64.0).max(40.0) as u32;
        self.draw_text_line(
            frame,
            title,
            12.0,
            Weight::MEDIUM,
            Rect {
                x: text_x,
                y: (cy - 8.0).round() as i32,
                width: max_w,
                height: 17,
            },
            Color::rgba(255, 255, 255, 240),
        );

        if queued > 0 {
            let badge_x = (bx + w - 58.0).round() as i32;
            fill_rounded_rect(
                frame,
                Rect {
                    x: badge_x,
                    y: (cy - 7.0).round() as i32,
                    width: 18,
                    height: 14,
                },
                7.0,
                [158, 193, 255, 42],
            );
            self.draw_text_line(
                frame,
                &format!("+{queued}"),
                10.5,
                Weight::SEMIBOLD,
                Rect {
                    x: badge_x + 2,
                    y: (cy - 6.0).round() as i32,
                    width: 16,
                    height: 13,
                },
                Color::rgb(158, 193, 255),
            );
        }

        draw_thinking_dots(frame, bx + w - 34.0, cy, phase, attention, 1.0);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_bulge_pill(
        &mut self,
        frame: &mut Canvas,
        bx: f32,
        by: f32,
        w: f32,
        h: f32,
        show_ears: bool,
        title: &str,
        sub: Option<&str>,
        activity: HudActivity,
        queued: usize,
    ) {
        let body_rgba = [22, 26, 29, 228];
        if let Some(body) = draw_notch_shell(frame, bx, by, w, h, 20.0, show_ears, body_rgba) {
            if let Some(shader) = RadialGradient::new(
                Point::from_xy(bx + w * 0.5, by + h * 1.15),
                Point::from_xy(bx + w * 0.5, by + h * 1.15),
                w * 0.55,
                vec![
                    GradientStop::new(0.0, SkiaColor::from_rgba8(132, 198, 214, 38)),
                    GradientStop::new(1.0, SkiaColor::TRANSPARENT),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                let gpaint = Paint {
                    shader,
                    anti_alias: true,
                    ..Paint::default()
                };
                frame.fill_path(&body, &gpaint);
            }

            if let Some(shader) = RadialGradient::new(
                Point::from_xy(bx + w * 0.86, by + h * 0.30),
                Point::from_xy(bx + w * 0.86, by + h * 0.30),
                w * 0.38,
                vec![
                    GradientStop::new(0.0, SkiaColor::from_rgba8(164, 182, 196, 24)),
                    GradientStop::new(1.0, SkiaColor::TRANSPARENT),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                let gpaint = Paint {
                    shader,
                    anti_alias: true,
                    ..Paint::default()
                };
                frame.fill_path(&body, &gpaint);
            }
        }

        let top_y = by + 10.0;
        let title_est_w = (title.chars().count() as f32 * 6.8).min(w - 56.0);
        let group_w = 24.0 + title_est_w;
        let start_x = bx + ((w - group_w) * 0.5).max(16.0);
        let badge = Rect {
            x: start_x.round() as i32,
            y: top_y.round() as i32,
            width: 17,
            height: 17,
        };
        fill_rounded_rect(frame, badge, 8.5, [255, 255, 255, 32]);
        stroke_rounded_rect(frame, badge, 8.5, 1.0, [255, 255, 255, 44]);
        let mark_color = if activity == HudActivity::Copied {
            [228, 236, 255, 245]
        } else {
            [158, 193, 255, 245]
        };
        draw_icon(
            frame,
            activity.icon(),
            badge.x as f32 + 3.0,
            badge.y as f32 + 3.0,
            11.0,
            mark_color,
        );

        let title_label = if queued > 0 {
            format!("{title} (+{queued})")
        } else {
            title.to_string()
        };
        self.draw_text_line(
            frame,
            &title_label,
            12.5,
            Weight::MEDIUM,
            Rect {
                x: badge.x + 23,
                y: badge.y,
                width: (w - 48.0).max(60.0) as u32,
                height: 18,
            },
            Color::rgba(255, 255, 255, 240),
        );

        if let Some(sub) = sub {
            let sub_est_w = (sub.chars().count() as f32 * 5.8).min(w - 32.0);
            let sub_x = (bx + (w - sub_est_w) * 0.5).max(bx + 16.0);
            self.draw_text_line(
                frame,
                sub,
                11.0,
                Weight::NORMAL,
                Rect {
                    x: sub_x.round() as i32,
                    y: (top_y + 21.0).round() as i32,
                    width: (w - 28.0).max(60.0) as u32,
                    height: 16,
                },
                Color::rgba(255, 255, 255, 148),
            );
        }
    }

    fn draw_text_line(
        &mut self,
        frame: &mut Canvas,
        text: &str,
        size: f32,
        weight: Weight,
        area: Rect,
        color: Color,
    ) {
        set_scaled_metrics(
            &mut self.label,
            &mut self.font,
            size,
            size * 1.35,
            self.scale,
        );
        set_scaled_size(
            &mut self.label,
            &mut self.font,
            area.width as f32,
            area.height as f32,
            self.scale,
        );
        let attrs = Attrs::new().family(self.sans).weight(weight);
        self.label
            .set_text(&mut self.font, text, &attrs, Shaping::Advanced);
        draw_buffer_glyphs(
            frame,
            &self.label,
            &mut self.font,
            &mut self.glyphs,
            color,
            area,
        );
    }
}

const CURSOR_BLUE: [u8; 3] = [10, 132, 255];
const CURSOR_GREEN: [u8; 3] = [48, 209, 88];
const CURSOR_RED: [u8; 3] = [255, 69, 58];

/// Visual parameters controlling cursor cue color blending, emerge scale, cursor size, and error chip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CursorCueStyle {
    pub activity: HudActivity,
    pub phase: f32,
    pub emerge: f32,
    pub error_expand: f32,
    pub error_tint: f32,
    pub opacity: f32,
    pub cursor_scale: f32,
}

impl Default for CursorCueStyle {
    fn default() -> Self {
        Self {
            activity: HudActivity::Idle,
            phase: 0.0,
            emerge: 1.0,
            error_expand: 0.0,
            error_tint: 0.0,
            opacity: 1.0,
            cursor_scale: 1.0,
        }
    }
}

fn cursor_cue_size_scale(cursor_scale: f32) -> f32 {
    let s = if cursor_scale.is_finite() {
        cursor_scale.clamp(1.0, 4.0)
    } else {
        1.0
    };
    1.0 + (s - 1.0) * 0.22
}

impl CursorCueStyle {
    fn from_activity(
        cue_text: Option<&str>,
        activity: HudActivity,
        phase: f32,
        opacity: f32,
    ) -> Self {
        let is_err = activity == HudActivity::Error;
        Self {
            activity,
            phase,
            emerge: 1.0,
            error_expand: if is_err && cue_text.is_some() {
                1.0
            } else {
                0.0
            },
            error_tint: if is_err { 1.0 } else { 0.0 },
            opacity,
            ..Self::default()
        }
    }
}

/// Renders the compact triangle cursor follower with subtle state wave and inline error chip.
pub struct CursorCueRenderer {
    font: FontSystem,
    glyphs: SwashCache,
    label: Buffer,
    sans: Family<'static>,
    scale: f32,
}

impl CursorCueRenderer {
    pub fn new() -> Result<Self> {
        Self::with_scale(1.0)
    }

    pub fn with_scale(scale: f32) -> Result<Self> {
        let mut font = FontSystem::new();
        let sans = resolve_sans_family(&font);
        let scale = normalize_scale(scale);
        let mut label = Buffer::new(&mut font, Metrics::new(10.5 * scale, 13.5 * scale));
        label.set_wrap(&mut font, Wrap::None);
        Ok(Self {
            font,
            glyphs: SwashCache::new(),
            label,
            sans,
            scale,
        })
    }

    pub fn set_scale(&mut self, scale: f32) {
        self.scale = normalize_scale(scale);
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn render(
        &mut self,
        cue_text: Option<&str>,
        activity: HudActivity,
        phase: f32,
        opacity: f32,
    ) -> Result<RgbaImage> {
        let style = CursorCueStyle::from_activity(cue_text, activity, phase, opacity);
        self.render_styled(cue_text, style)
    }

    pub fn render_premultiplied(
        &mut self,
        cue_text: Option<&str>,
        activity: HudActivity,
        phase: f32,
        opacity: f32,
    ) -> Result<RgbaImage> {
        let style = CursorCueStyle::from_activity(cue_text, activity, phase, opacity);
        self.render_premultiplied_styled(cue_text, style)
    }

    pub fn render_styled(
        &mut self,
        cue_text: Option<&str>,
        style: CursorCueStyle,
    ) -> Result<RgbaImage> {
        self.render_canvas(cue_text, style)?
            .into_image("Invalid cursor cue")
    }

    pub fn render_premultiplied_styled(
        &mut self,
        cue_text: Option<&str>,
        style: CursorCueStyle,
    ) -> Result<RgbaImage> {
        self.render_canvas(cue_text, style)?
            .into_premultiplied_image("Invalid cursor cue")
    }

    fn render_canvas(&mut self, cue_text: Option<&str>, style: CursorCueStyle) -> Result<Canvas> {
        let emerge = style.emerge.clamp(0.0, 1.0);
        let expand = style.error_expand.clamp(0.0, 1.0);
        let error_tint = style.error_tint.clamp(0.0, 1.0);
        let alpha = (style.opacity.clamp(0.0, 1.0) * emerge).clamp(0.0, 1.0);
        let size_scale = cursor_cue_size_scale(style.cursor_scale);
        let box_size = (24.0 * size_scale).round() as u32;

        let error_label = (expand > 0.02)
            .then(|| cue_text.unwrap_or("error").trim())
            .filter(|s| !s.is_empty());
        let target_pill_w = error_label.map_or(0, |text| {
            set_scaled_metrics(&mut self.label, &mut self.font, 10.5, 13.5, self.scale);
            set_scaled_size(&mut self.label, &mut self.font, 160.0, 14.0, self.scale);
            let attrs = Attrs::new().family(self.sans).weight(Weight::MEDIUM);
            self.label
                .set_text(&mut self.font, text, &attrs, Shaping::Advanced);
            let measured = measure_buffer_width(&self.label, self.scale).ceil() as u32;
            (measured + 16).clamp(44, 128)
        });
        let anim_pill_w = if target_pill_w > 0 {
            (18.0 + (target_pill_w as f32 - 18.0) * expand).round() as u32
        } else {
            0
        };

        // Anchor the triangle on the left so error chips expand rightward away from the cursor.
        let pill_gap = 2_u32;
        let width = if anim_pill_w > 0 {
            box_size + pill_gap + anim_pill_w + 2
        } else {
            box_size
        };
        let height = box_size;

        let mut frame = Canvas::new(width, height, self.scale)
            .ok_or_else(|| Error::new("Could not allocate cursor cue"))?;

        let tri_rgb = if error_tint > 0.01 {
            lerp_rgb(CURSOR_BLUE, CURSOR_RED, error_tint)
        } else if style.activity.is_inferring() {
            let wave = 0.5 - 0.5 * (style.phase * 1.15).cos();
            lerp_rgb(CURSOR_BLUE, CURSOR_GREEN, wave)
        } else {
            CURSOR_BLUE
        };

        let tri_cx = box_size as f32 * 0.5;
        let tri_cy = box_size as f32 * 0.5;
        let tri_scale = 0.22 + 0.78 * emerge;
        let radius = 5.4 * size_scale * tri_scale;
        if let Some(triangle) = cursor_rounded_triangle_path(tri_cx, tri_cy, radius) {
            let mut halo = Paint::default();
            halo.set_color_rgba8(
                tri_rgb[0],
                tri_rgb[1],
                tri_rgb[2],
                (38.0 * alpha).round() as u8,
            );
            halo.anti_alias = true;
            frame.stroke_path(
                &triangle,
                &halo,
                &Stroke {
                    width: 2.8 * size_scale,
                    line_join: tiny_skia::LineJoin::Round,
                    ..Stroke::default()
                },
            );

            let mut rim = Paint::default();
            rim.set_color_rgba8(8, 12, 18, (185.0 * alpha).round() as u8);
            rim.anti_alias = true;
            frame.stroke_path(
                &triangle,
                &rim,
                &Stroke {
                    width: 1.35 * size_scale,
                    line_join: tiny_skia::LineJoin::Round,
                    ..Stroke::default()
                },
            );

            let mut fill = Paint::default();
            fill.set_color_rgba8(
                tri_rgb[0],
                tri_rgb[1],
                tri_rgb[2],
                (248.0 * alpha).round() as u8,
            );
            fill.anti_alias = true;
            frame.fill_path(&triangle, &fill);
        }

        if let (Some(text), true) = (error_label, anim_pill_w >= 24) {
            let pill_alpha = alpha * expand;
            let pill_h = 18_u32;
            let pill_y = ((height as i32 - pill_h as i32) / 2).max(1);
            let pill = Rect {
                x: (box_size + pill_gap) as i32,
                y: pill_y,
                width: anim_pill_w,
                height: pill_h,
            };
            fill_rounded_rect(
                &mut frame,
                pill,
                9.0,
                [
                    GLASS_TINT[0],
                    GLASS_TINT[1],
                    GLASS_TINT[2],
                    (226.0 * pill_alpha).round() as u8,
                ],
            );
            stroke_rounded_rect(
                &mut frame,
                pill,
                9.0,
                0.9,
                [
                    CURSOR_RED[0],
                    CURSOR_RED[1],
                    CURSOR_RED[2],
                    (165.0 * pill_alpha).round() as u8,
                ],
            );

            if anim_pill_w >= 34 {
                let text_w = (pill.width as i32 - 12).max(12) as u32;
                set_scaled_metrics(&mut self.label, &mut self.font, 10.5, 13.5, self.scale);
                set_scaled_size(
                    &mut self.label,
                    &mut self.font,
                    text_w as f32,
                    14.0,
                    self.scale,
                );
                let attrs = Attrs::new().family(self.sans).weight(Weight::MEDIUM);
                self.label
                    .set_text(&mut self.font, text, &attrs, Shaping::Advanced);
                draw_buffer_glyphs(
                    &mut frame,
                    &self.label,
                    &mut self.font,
                    &mut self.glyphs,
                    Color::rgba(
                        INK_PRIMARY[0],
                        INK_PRIMARY[1],
                        INK_PRIMARY[2],
                        (245.0 * pill_alpha).round() as u8,
                    ),
                    Rect {
                        x: pill.x + 7,
                        y: pill.y + 2,
                        width: text_w,
                        height: 14,
                    },
                );
            }
        }

        Ok(frame)
    }
}

fn lerp_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (f32::from(a[0]) + (f32::from(b[0]) - f32::from(a[0])) * t).round() as u8,
        (f32::from(a[1]) + (f32::from(b[1]) - f32::from(a[1])) * t).round() as u8,
        (f32::from(a[2]) + (f32::from(b[2]) - f32::from(a[2])) * t).round() as u8,
    ]
}

fn measure_buffer_width(buffer: &Buffer, scale: f32) -> f32 {
    buffer
        .layout_runs()
        .map(|run| run.line_w / scale.max(1.0))
        .fold(0.0_f32, f32::max)
}

/// Shared notch-card shell with optional `12x12` concave top-edge ears, body fill, and edge seal.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_notch_shell(
    frame: &mut Canvas,
    bx: f32,
    by: f32,
    w: f32,
    h: f32,
    bottom_r: f32,
    show_ears: bool,
    body_rgba: [u8; 4],
) -> Option<Path> {
    if show_ears {
        draw_concave_ears(frame, bx, by, w, body_rgba);
    }
    let body = top_attached_pill_path(bx, by, w, h, bottom_r)?;
    let mut paint = Paint::default();
    paint.set_color_rgba8(body_rgba[0], body_rgba[1], body_rgba[2], body_rgba[3]);
    paint.anti_alias = true;
    frame.fill_path(&body, &paint);

    if let Some(rim_shader) = LinearGradient::new(
        Point::from_xy(0.0, by),
        Point::from_xy(0.0, by + h),
        vec![
            GradientStop::new(0.0, SkiaColor::from_rgba8(167, 139, 250, 96)),
            GradientStop::new(0.45, SkiaColor::from_rgba8(132, 198, 214, 42)),
            GradientStop::new(1.0, SkiaColor::from_rgba8(167, 139, 250, 28)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let border = Paint {
            shader: rim_shader,
            anti_alias: true,
            ..Paint::default()
        };
        frame.stroke_path(
            &body,
            &border,
            &Stroke {
                width: 1.0,
                ..Stroke::default()
            },
        );
    }
    Some(body)
}

pub(crate) fn notch_silhouette_paths(
    bx: f32,
    by: f32,
    w: f32,
    h: f32,
    bottom_r: f32,
    show_ears: bool,
) -> (Option<Path>, Option<Path>, Option<Path>) {
    let body = top_attached_pill_path(bx, by, w, h, bottom_r);
    if !show_ears {
        return (body, None, None);
    }
    let s = EAR_SIZE;
    let mut left = PathBuilder::new();
    left.move_to(bx - s, by);
    left.line_to(bx + 1.0, by);
    left.line_to(bx + 1.0, by + s);
    left.line_to(bx, by + s);
    left.quad_to(bx, by, bx - s, by);
    left.close();

    let rx = bx + w;
    let mut right = PathBuilder::new();
    right.move_to(rx - 1.0, by);
    right.line_to(rx + s, by);
    right.quad_to(rx, by, rx, by + s);
    right.line_to(rx - 1.0, by + s);
    right.close();

    (body, left.finish(), right.finish())
}

/// Draw Sizzie's 3 staggered bouncing gradient dots (`.thinking-dots`).
pub(crate) fn draw_thinking_dots(
    frame: &mut Canvas,
    start_x: f32,
    cy: f32,
    phase: f32,
    attention: bool,
    opacity: f32,
) {
    let colors: [[u8; 3]; 3] = if attention {
        [[245, 184, 128], [238, 146, 138], [232, 114, 118]]
    } else {
        [[208, 224, 232], [132, 198, 214], [182, 208, 218]]
    };

    for (i, rgb) in colors.iter().enumerate() {
        let wave = ((phase * 2.1 - i as f32 * 0.95).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
        let radius = 2.1 + wave * 0.85;
        let dy = -wave * 2.4;
        let alpha = (0.38 + wave * 0.62) * opacity;
        draw_glow_dot(
            frame,
            start_x + i as f32 * 8.5,
            cy + dy,
            radius,
            *rgb,
            alpha,
        );
    }
}

fn draw_concave_ears(frame: &mut Canvas, bx: f32, by: f32, w: f32, rgba: [u8; 4]) {
    let mut paint = Paint::default();
    paint.set_color_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]);
    paint.anti_alias = true;
    let s = EAR_SIZE;

    let mut left = PathBuilder::new();
    left.move_to(bx - s, by);
    left.line_to(bx + 1.0, by);
    left.line_to(bx + 1.0, by + s);
    left.line_to(bx, by + s);
    left.quad_to(bx, by, bx - s, by);
    left.close();
    if let Some(p) = left.finish() {
        frame.fill_path(&p, &paint);
    }

    let rx = bx + w;
    let mut right = PathBuilder::new();
    right.move_to(rx - 1.0, by);
    right.line_to(rx + s, by);
    right.quad_to(rx, by, rx, by + s);
    right.line_to(rx - 1.0, by + s);
    right.close();
    if let Some(p) = right.finish() {
        frame.fill_path(&p, &paint);
    }
}

fn top_attached_pill_path(x: f32, y: f32, width: f32, height: f32, bottom_r: f32) -> Option<Path> {
    let r = bottom_r.min(width * 0.45).min(height * 0.85).max(1.0);
    let mut path = PathBuilder::new();
    path.move_to(x, y);
    path.line_to(x + width, y);
    path.line_to(x + width, y + height - r);
    path.quad_to(x + width, y + height, x + width - r, y + height);
    path.line_to(x + r, y + height);
    path.quad_to(x, y + height, x, y + height - r);
    path.close();
    path.finish()
}

fn draw_glow_dot(frame: &mut Canvas, cx: f32, cy: f32, r: f32, rgb: [u8; 3], alpha: f32) {
    let alpha = alpha.clamp(0.0, 1.0);
    let mut halo = PathBuilder::new();
    add_circle(&mut halo, cx, cy, r * 1.85);
    if let Some(p) = halo.finish() {
        let mut paint = Paint::default();
        paint.set_color_rgba8(rgb[0], rgb[1], rgb[2], (70.0 * alpha).round() as u8);
        paint.anti_alias = true;
        frame.fill_path(&p, &paint);
    }

    let mut dot = PathBuilder::new();
    add_circle(&mut dot, cx, cy, r);
    if let Some(p) = dot.finish() {
        let mut paint = Paint::default();
        paint.set_color_rgba8(rgb[0], rgb[1], rgb[2], (250.0 * alpha).round() as u8);
        paint.anti_alias = true;
        frame.fill_path(&p, &paint);
    }
}

fn add_circle(path: &mut PathBuilder, cx: f32, cy: f32, r: f32) {
    let k = r * 0.552_284_8;
    path.move_to(cx, cy - r);
    path.cubic_to(cx + k, cy - r, cx + r, cy - k, cx + r, cy);
    path.cubic_to(cx + r, cy + k, cx + k, cy + r, cx, cy + r);
    path.cubic_to(cx - k, cy + r, cx - r, cy + k, cx - r, cy);
    path.cubic_to(cx - r, cy - k, cx - k, cy - r, cx, cy - r);
    path.close();
}

fn cursor_rounded_triangle_path(cx: f32, cy: f32, radius: f32) -> Option<Path> {
    let r = radius.max(0.8);
    let pts = [
        (cx + r * 0.95, cy),
        (cx - r * 0.72, cy + r * 0.88),
        (cx - r * 0.72, cy - r * 0.88),
    ];
    let t = 0.28_f32;
    let lerp_pt = |a: (f32, f32), b: (f32, f32), frac: f32| {
        (a.0 + (b.0 - a.0) * frac, a.1 + (b.1 - a.1) * frac)
    };

    let mut path = PathBuilder::new();
    let start = lerp_pt(pts[0], pts[1], t);
    path.move_to(start.0, start.1);
    for i in 0..3 {
        let cur = pts[(i + 1) % 3];
        let prev = pts[i];
        let next = pts[(i + 2) % 3];
        let enter = lerp_pt(cur, prev, t);
        let leave = lerp_pt(cur, next, t);
        path.line_to(enter.0, enter.1);
        path.quad_to(cur.0, cur.1, leave.0, leave.1);
    }
    path.close();
    path.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notch_queue_cycles_transient_notifications_back_to_base() {
        let mut queue = NotchQueue::default();
        queue.set_base(
            "Inferring",
            None,
            HudActivity::Inferring,
            PillMode::Processing,
        );
        queue.push(
            "Shot 1/10",
            Some("700ms settle".into()),
            HudActivity::Capturing,
            PillMode::DoneBulge,
            Duration::from_millis(200),
        );
        queue.push(
            "Code copied",
            Some("C++17".into()),
            HudActivity::Copied,
            PillMode::DoneBulge,
            Duration::from_millis(200),
        );
        assert_eq!(
            queue.current(),
            (
                "Shot 1/10",
                Some("700ms settle"),
                HudActivity::Capturing,
                PillMode::DoneBulge,
                1
            )
        );
        assert!(queue.prune(Instant::now() + Duration::from_millis(250)));
        assert_eq!(queue.current().0, "Code copied");
        assert!(!queue.prune(Instant::now() + Duration::from_millis(600)));
        assert_eq!(
            queue.current(),
            (
                "Inferring",
                None,
                HudActivity::Inferring,
                PillMode::Processing,
                0
            )
        );
    }

    #[test]
    fn notch_queue_overflow_still_expires_promoted_head_and_replace_clears_backlog() {
        let mut queue = NotchQueue::default();
        let ttl = Duration::from_millis(120);
        for n in 1..=5 {
            queue.push(
                format!("Toast {n}"),
                None,
                HudActivity::Capturing,
                PillMode::DoneBulge,
                ttl,
            );
        }
        assert_eq!(queue.current().0, "Toast 2");
        let mut t = Instant::now() + Duration::from_millis(140);
        assert!(queue.prune(t));
        assert_eq!(queue.current().0, "Toast 3");
        t += Duration::from_millis(140);
        assert!(queue.prune(t));
        assert_eq!(queue.current().0, "Toast 4");
        t += Duration::from_millis(140);
        assert!(queue.prune(t));
        assert_eq!(queue.current().0, "Toast 5");
        t += Duration::from_millis(140);
        assert!(!queue.prune(t));
        assert_eq!(queue.current().0, "Ready");

        queue.push("Stale", None, HudActivity::Idle, PillMode::Idle, ttl);
        queue.replace(
            "Shot 3 captured",
            None,
            HudActivity::Capturing,
            PillMode::DoneBulge,
            ttl,
        );
        assert_eq!(queue.current().0, "Shot 3 captured");
        assert_eq!(queue.current().4, 0);
    }

    #[test]
    fn pill_and_cursor_renderers_produce_expected_sizes() {
        let mut notch = NotchRenderer::new().expect("notch renderer");
        let idle = notch
            .render(
                "Ready",
                None,
                HudActivity::Idle,
                0,
                PillLayout {
                    body_width: 88.0,
                    body_height: 14.0,
                    top_margin: 5.0,
                    mode: PillMode::Idle,
                    phase: 0.4,
                    opacity: 0.85,
                },
            )
            .expect("idle pill");
        assert_eq!(idle.width(), 88);

        let bulge = notch
            .render(
                "Solution ready",
                Some("2 shots · Mock · 1.2s"),
                HudActivity::Done,
                0,
                PillLayout {
                    body_width: 304.0,
                    body_height: 56.0,
                    top_margin: 0.0,
                    mode: PillMode::DoneBulge,
                    phase: 0.8,
                    opacity: 0.85,
                },
            )
            .expect("bulge pill");
        assert_eq!(bulge.width(), 328);
        assert_eq!(bulge.height(), 58);

        let mut cue = CursorCueRenderer::with_scale(1.0).expect("cursor renderer");
        let idle_cue = cue
            .render_styled(None, CursorCueStyle::default())
            .expect("idle cursor triangle");
        assert_eq!(idle_cue.width(), 24);
        assert_eq!(idle_cue.height(), 24);
        let center = idle_cue.get_pixel(12, 12).0;
        assert!(center[3] > 200 && center[2] > center[1] && center[1] > center[0]);

        let large_cue = cue
            .render_styled(
                None,
                CursorCueStyle {
                    cursor_scale: 4.0,
                    ..CursorCueStyle::default()
                },
            )
            .expect("magnified cursor triangle");
        assert!(large_cue.width() >= 38 && large_cue.height() >= 38);

        let proc_a = cue
            .render_styled(
                None,
                CursorCueStyle {
                    activity: HudActivity::Inferring,
                    phase: 0.0,
                    ..CursorCueStyle::default()
                },
            )
            .expect("processing blue trough");
        let proc_b = cue
            .render_styled(
                None,
                CursorCueStyle {
                    activity: HudActivity::Inferring,
                    phase: std::f32::consts::PI / 1.15,
                    ..CursorCueStyle::default()
                },
            )
            .expect("processing green crest");
        assert!(proc_b.get_pixel(12, 12).0[1] > proc_a.get_pixel(12, 12).0[1]);

        let err_cue = cue
            .render(Some("timed out"), HudActivity::Error, 0.4, 1.0)
            .expect("error cursor badge");
        assert!(err_cue.width() > 60 && err_cue.height() == 24);
        let err_px = err_cue.get_pixel(12, 12).0;
        assert!(err_px[0] > err_px[2] && err_px[3] > 200);
    }
}
