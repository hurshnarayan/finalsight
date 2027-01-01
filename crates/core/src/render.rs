use std::sync::{Arc, Weak};
use std::time::Duration;

use cosmic_text::{
    Attrs, Buffer, Color, Family, FontSystem, Metrics, Scroll, Shaping, SwashCache, Weight, Wrap,
};
use image::ImageFormat;
use tiny_skia::{
    Color as SkiaColor, FillRule, GradientStop, IntSize, LinearGradient, Paint, PathBuilder,
    Pixmap, Point, RadialGradient, Rect as SkiaRect, SpreadMode, Stroke, Transform,
};

use crate::hud::{
    draw_notch_shell, draw_thinking_dots, notch_silhouette_paths, HudActivity, EAR_SIZE,
    EXPANDED_HEIGHT, EXPANDED_WIDTH,
};
use crate::icons::{draw_icon, Icon};
use crate::settings_ui::{
    draw_morph_menu_in, draw_settings_view_in, floating_bar_buttons_for_action, floating_bar_rect,
    floating_bar_rect_for, floating_bar_shows_solve, floating_tray_buttons, hover_in,
    solver_bottom_buttons_in, solver_header_buttons_in, solver_top_pill_tint, water_chip_tint,
    FloatingBarAction, PanelBox, PanelHit, SettingsPane, TextPainter, UiSettingsSnapshot, ViewMode,
    FLOAT_BAR_GAP, FLOAT_BAR_H, FLOAT_MENU_MIN_TRAY_H, FLOAT_SHOTS_ROW_H, FLOAT_SHOT_GAP,
    FLOAT_SHOT_H, FLOAT_SHOT_W, FLOAT_TRAY_W, SETTINGS_WIN_H, SETTINGS_WIN_W,
};
use crate::swirl::draw_static_dot_grid;
use crate::theme::{
    draw_buffer_glyphs, draw_hairline, draw_hex_glass_shell, draw_vertical_hairline,
    fill_rounded_rect, normalize_scale, resolve_sans_family, set_scaled_metrics, set_scaled_size,
    stroke_rounded_rect, ui_attrs, Canvas, CARD_BORDER, GLASS_TINT, HEX_GLASS_CHIP,
    HEX_GLASS_DIVIDER, INK_CODE, INK_PRIMARY, INK_SECONDARY, KEYCAP_SURFACE, THUMB_BG, WATER_CORAL,
    WATER_CYAN, WATER_MINT,
};
use crate::{Error, Rect, Result, RgbaImage, ShotBuffer};

const BX: i32 = EAR_SIZE as i32;
const BODY_W: u32 = EXPANDED_WIDTH as u32;
const BODY_H: u32 = EXPANDED_HEIGHT as u32;
const CANVAS_W: u32 = BODY_W + (EAR_SIZE as u32) * 2;
const CANVAS_H: u32 = BODY_H + 2;
const FLOAT_TRAY_INSET: i32 = 24;
const FLOAT_TRAY_HEADER_H: i32 = 34;
const INSET: i32 = 18;
const CONTENT_WIDTH: u32 = BODY_W - INSET as u32 * 2;
const TOP_ROW_Y: i32 = 8;
const BODY_TOP: i32 = 46;
const BODY_HEIGHT: u32 = 342;
const THUMB_WIDTH: u32 = 42;
const THUMB_HEIGHT: u32 = 28;

/// Structured metadata shown in the expanded notch card header & footer.
#[derive(Clone, Debug, PartialEq)]
pub struct FooterStatus {
    pub shot_count: usize,
    pub max_shots: usize,
    pub model: String,
    pub finished: Option<(Duration, Option<u64>)>,
    pub click_through: bool,
    pub has_code: bool,
}

/// Desired canvas and dynamic layout dimensions for top-stacked shots, floating bar, and answer tray.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FloatingLayout {
    pub canvas_w: u32,
    pub canvas_h: u32,
    pub bar_y: i32,
    pub tray: Option<PanelBox>,
}

/// Frame parameters passed to [`PanelRenderer::render_frame`].
pub struct PanelRenderFrame<'a> {
    pub text: &'a str,
    pub shots: &'a ShotBuffer,
    pub footer: &'a FooterStatus,
    pub activity: HudActivity,
    pub phase: f32,
    pub reveal: f32,
    pub view_mode: ViewMode,
    pub settings_pane: SettingsPane,
    pub settings: &'a UiSettingsSnapshot,
    pub menu_open: bool,
    pub menu_reveal: f32,
    pub hover: Option<(f32, f32)>,
    pub saved_flash: bool,
    pub copied_flash: bool,
    pub toast_activity: Option<HudActivity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LineKind {
    Prose,
    Heading,
    Bullet,
    CodeHeader,
    Code,
}

pub struct PanelRenderer {
    font: FontSystem,
    glyphs: SwashCache,
    body: Buffer,
    label: Buffer,
    sans: Family<'static>,
    text: String,
    line_kinds: Vec<LineKind>,
    thumbnails: Vec<(Weak<[u8]>, Option<Pixmap>)>,
    thumb_key_w: u32,
    font_size: f32,
    opacity: u8,
    scale: f32,
    canvas_w: u32,
    canvas_h: u32,
    left_half: bool,
}

impl PanelRenderer {
    pub fn new(font_size: f32, opacity: f32) -> Result<Self> {
        Self::with_scale(font_size, opacity, 1.0)
    }

    pub fn with_scale(font_size: f32, opacity: f32, scale: f32) -> Result<Self> {
        let mut font = FontSystem::new();
        let sans = resolve_sans_family(&font);
        let scale = normalize_scale(scale);
        let font_size = font_size.clamp(8.0, 48.0);
        let mut body = Buffer::new(
            &mut font,
            Metrics::new(font_size * scale, font_size * 1.46 * scale),
        );
        body.set_wrap(&mut font, Wrap::WordOrGlyph);
        set_scaled_size(
            &mut body,
            &mut font,
            CONTENT_WIDTH as f32,
            BODY_HEIGHT as f32,
            scale,
        );
        let label = Buffer::new(&mut font, Metrics::new(11.5 * scale, 15.5 * scale));
        Ok(Self {
            font,
            glyphs: SwashCache::new(),
            body,
            label,
            sans,
            text: String::new(),
            line_kinds: Vec::new(),
            thumbnails: Vec::new(),
            thumb_key_w: THUMB_WIDTH,
            font_size,
            opacity: (opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
            scale,
            canvas_w: CANVAS_W,
            canvas_h: CANVAS_H,
            left_half: false,
        })
    }

    fn panel_box(&self) -> PanelBox {
        if self.left_half {
            PanelBox::floating(self.canvas_w, self.canvas_h)
        } else {
            PanelBox::notch_default()
        }
    }

    fn content_bounds(&self, pbox: PanelBox) -> (i32, u32, u32) {
        let content_x = pbox.bx + INSET;
        let content_w = (pbox.w - INSET * 2).max(200) as u32;
        let body_h = if self.left_half {
            (pbox.dock_y - BODY_TOP - 8).max(160) as u32
        } else {
            BODY_HEIGHT
        };
        (content_x, content_w, body_h)
    }

    pub fn set_viewport(&mut self, width: u32, height: u32, left_half: bool) {
        let w = width.max(360);
        let h = height.max(300);
        if self.canvas_w == w && self.canvas_h == h && self.left_half == left_half {
            return;
        }
        self.canvas_w = w;
        self.canvas_h = h;
        self.left_half = left_half;
        let pbox = self.panel_box();
        let (_, content_w, body_h) = self.content_bounds(pbox);
        let scroll = self.body.scroll();
        set_scaled_size(
            &mut self.body,
            &mut self.font,
            content_w as f32,
            body_h as f32,
            self.scale,
        );
        if !self.text.is_empty() {
            let text = self.text.clone();
            self.relayout_text(&text);
        }
        self.body.set_scroll(scroll);
        self.body.shape_until_scroll(&mut self.font, false);
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn set_scale(&mut self, scale: f32) {
        let next = normalize_scale(scale);
        if (next - self.scale).abs() < 0.01 {
            return;
        }
        self.scale = next;
        self.thumbnails.clear();
        let scroll = self.body.scroll();
        set_scaled_metrics(
            &mut self.body,
            &mut self.font,
            self.font_size,
            self.font_size * 1.46,
            self.scale,
        );
        let (_, content_w, body_h) = self.content_bounds(self.panel_box());
        set_scaled_size(
            &mut self.body,
            &mut self.font,
            content_w as f32,
            body_h as f32,
            self.scale,
        );
        set_scaled_metrics(&mut self.label, &mut self.font, 11.5, 15.5, self.scale);
        let text = self.text.clone();
        if !text.is_empty() {
            self.relayout_text(&text);
        }
        self.body.set_scroll(scroll);
        self.body.shape_until_scroll(&mut self.font, false);
    }

    pub fn set_font_size(&mut self, font_size: f32) {
        let font_size = font_size.clamp(8.0, 48.0);
        self.font_size = font_size;
        let scroll = self.body.scroll();
        set_scaled_metrics(
            &mut self.body,
            &mut self.font,
            font_size,
            font_size * 1.46,
            self.scale,
        );
        self.body.set_scroll(scroll);
        self.body.shape_until_scroll(&mut self.font, false);
    }

    pub fn set_opacity(&mut self, opacity: f32) {
        self.opacity = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    }

    pub fn reset_scroll(&mut self) {
        self.body.set_scroll(Scroll::default());
        self.body.shape_until_scroll(&mut self.font, false);
    }

    pub fn scroll(&mut self, delta: f32) -> bool {
        if !delta.is_finite() {
            return false;
        }
        let max_step = (self.canvas_h as f32).max(BODY_H as f32);
        let old = self.body.scroll();
        let mut scroll = old;
        scroll.vertical += delta.clamp(-max_step, max_step) * self.scale;
        self.body.set_scroll(scroll);
        self.body.shape_until_scroll(&mut self.font, false);
        self.body.scroll() != old
    }

    pub fn render_frame(&mut self, spec: &PanelRenderFrame<'_>) -> Result<RgbaImage> {
        self.render_morph_frame(spec, None)
    }

    /// Render the expanded notch card, optionally clipped smoothly inside a morphing `(w, h)` shell.
    pub fn render_morph_frame(
        &mut self,
        spec: &PanelRenderFrame<'_>,
        morph_size: Option<(f32, f32)>,
    ) -> Result<RgbaImage> {
        self.render_morph_canvas(spec, morph_size, true)?
            .into_image("Invalid overlay frame")
    }

    /// Render the solver card without the settings and menu buttons.
    pub fn render_solver_frame(&mut self, spec: &PanelRenderFrame<'_>) -> Result<RgbaImage> {
        self.render_morph_canvas(spec, None, false)?
            .into_image("Invalid overlay frame")
    }

    /// Render a native premultiplied-alpha frame for zero-division Quartz uploads on macOS.
    pub fn render_morph_frame_premultiplied(
        &mut self,
        spec: &PanelRenderFrame<'_>,
        morph_size: Option<(f32, f32)>,
    ) -> Result<RgbaImage> {
        self.render_morph_canvas(spec, morph_size, true)?
            .into_premultiplied_image("Invalid overlay frame")
    }

    fn measured_buffer_height_pt(buffer: &Buffer, scale: f32) -> f32 {
        buffer
            .layout_runs()
            .map(|r| (r.line_top + r.line_height) / scale)
            .fold(0.0_f32, f32::max)
    }

    /// Compute top-stacked screenshot strip height, pinned floating bar `bar_y`, and growing answer tray.
    #[allow(clippy::too_many_arguments)]
    pub fn measure_floating_layout(
        &mut self,
        text: &str,
        shot_count: usize,
        processing: bool,
        has_answer: bool,
        failed: bool,
        has_toast: bool,
        view_mode: ViewMode,
        menu_open: bool,
        max_canvas_h: u32,
    ) -> FloatingLayout {
        let bar_y = if shot_count > 0 { FLOAT_SHOTS_ROW_H } else { 0 };
        let show_solve = floating_bar_shows_solve(shot_count, processing, has_answer, failed);
        let has_tray = processing || has_answer || view_mode == ViewMode::Settings || menu_open;
        if !has_tray {
            let toast_h = if has_toast { FLOAT_BAR_GAP + 30 } else { 0 };
            let canvas_w = floating_bar_rect_for(FLOAT_TRAY_W as u32, bar_y, show_solve).width;
            return FloatingLayout {
                canvas_w,
                canvas_h: (bar_y + FLOAT_BAR_H + toast_h) as u32,
                bar_y,
                tray: None,
            };
        }
        let canvas_w = FLOAT_TRAY_W as u32;
        let tray_top = (bar_y + FLOAT_BAR_H + FLOAT_BAR_GAP) as u32;
        let min_tray_h = if menu_open {
            FLOAT_MENU_MIN_TRAY_H
        } else {
            136
        };
        let max_tray_h = max_canvas_h
            .saturating_sub(tray_top)
            .max(min_tray_h.max(180));
        if view_mode == ViewMode::Settings {
            let tray_h = 432.min(max_tray_h).max(320);
            return FloatingLayout {
                canvas_w,
                canvas_h: tray_top + tray_h,
                bar_y,
                tray: Some(PanelBox::floating_tray(bar_y, canvas_w, tray_h)),
            };
        }
        let tray_h = if processing && !has_answer && text_is_waiting_stub(text) {
            374.min(max_tray_h)
        } else {
            let content_w = (canvas_w - FLOAT_TRAY_INSET as u32 * 2).max(280);
            let body_max_h = max_tray_h
                .saturating_sub(FLOAT_TRAY_HEADER_H as u32 + 58)
                .max(160);
            set_scaled_size(
                &mut self.body,
                &mut self.font,
                content_w as f32,
                body_max_h as f32,
                self.scale,
            );
            if text != self.text {
                self.relayout_text(text);
            }
            let measured =
                (Self::measured_buffer_height_pt(&self.body, self.scale).ceil() as u32).max(48);
            (18 + FLOAT_TRAY_HEADER_H as u32 + measured + 58).clamp(min_tray_h, max_tray_h)
        };
        FloatingLayout {
            canvas_w,
            canvas_h: tray_top + tray_h,
            bar_y,
            tray: Some(PanelBox::floating_tray(bar_y, canvas_w, tray_h)),
        }
    }

    /// Render stacked screenshots above the bar, borderless Hex glass bar, optional toast, and tray.
    pub fn render_floating_premultiplied(
        &mut self,
        spec: &PanelRenderFrame<'_>,
        layout: FloatingLayout,
        has_answer: bool,
        status_badge: Option<&str>,
    ) -> Result<RgbaImage> {
        if self.glyphs.image_cache.len() > 4096 {
            self.glyphs.image_cache.clear();
        }

        let mut frame = Canvas::new(layout.canvas_w, layout.canvas_h, self.scale)
            .ok_or_else(|| Error::new("Could not allocate floating overlay frame"))?;

        let shot_count = spec.shots.shots().len();
        if shot_count > 0 && layout.bar_y > 0 {
            self.draw_above_thumbnails(&mut frame, layout.canvas_w, spec.shots, spec.hover);
        } else {
            self.retain_thumbnails(spec.shots);
        }

        self.draw_floating_top_bar(&mut frame, spec, layout.canvas_w, layout.bar_y, has_answer);

        if let Some(pbox) = layout.tray {
            self.draw_floating_tray(&mut frame, spec, pbox, has_answer, status_badge);
        } else if let Some(toast) = status_badge {
            let show_solve = floating_bar_shows_solve(
                shot_count,
                spec.activity.is_inferring(),
                has_answer,
                spec.activity == HudActivity::Error,
            );
            self.draw_floating_toast(
                &mut frame,
                layout.canvas_w,
                layout.bar_y,
                show_solve,
                toast,
                spec.toast_activity.unwrap_or(spec.activity),
            );
        }

        frame.into_premultiplied_image("Invalid floating overlay frame")
    }

    /// Render dedicated borderless nonactivating Hex-glass Settings window (`SETTINGS_WIN_W x SETTINGS_WIN_H`).
    pub fn render_settings_window_premultiplied(
        &mut self,
        pane: SettingsPane,
        settings: &UiSettingsSnapshot,
        hover: Option<(f32, f32)>,
        saved_flash: bool,
        feedback: Option<&str>,
    ) -> Result<RgbaImage> {
        let mut frame = Canvas::new(SETTINGS_WIN_W, SETTINGS_WIN_H, self.scale)
            .ok_or_else(|| Error::new("Could not allocate settings window frame"))?;
        let mut tp = TextPainter {
            font: &mut self.font,
            glyphs: &mut self.glyphs,
            label: &mut self.label,
            sans: self.sans,
            scale: self.scale,
        };
        draw_settings_view_in(
            &mut frame,
            &mut tp,
            PanelBox::settings_window(),
            pane,
            settings,
            self.opacity,
            hover,
            saved_flash,
            feedback,
        );
        frame.into_premultiplied_image("Invalid settings window frame")
    }

    fn draw_above_thumbnails(
        &mut self,
        frame: &mut Canvas,
        canvas_w: u32,
        shots: &ShotBuffer,
        hover: Option<(f32, f32)>,
    ) {
        self.update_thumbnails_sized(shots, FLOAT_SHOT_W, FLOAT_SHOT_H);
        let bar_x = floating_bar_rect(canvas_w, 0).x;
        let total = self.thumbnails.len();
        let visible = total.min(5);
        let start = total.saturating_sub(visible);
        for (slot, index) in (start..total).enumerate() {
            let x = bar_x + slot as i32 * (FLOAT_SHOT_W as i32 + FLOAT_SHOT_GAP);
            let tile = Rect {
                x,
                y: 0,
                width: FLOAT_SHOT_W,
                height: FLOAT_SHOT_H,
            };
            let del_rect = Rect {
                x: x + FLOAT_SHOT_W as i32 - 20,
                y: 4,
                width: 16,
                height: 16,
            };
            let del_hover = hover_in(del_rect, hover);
            let tile_hovered = hover_in(tile, hover) || del_hover;
            draw_hex_glass_shell(
                frame,
                tile,
                8.0,
                self.opacity,
                tile_hovered.then_some(WATER_CYAN),
            );
            if let Some(pixmap) = &self.thumbnails[index].1 {
                let px =
                    x as f32 + (FLOAT_SHOT_W as f32 - pixmap.width() as f32 / self.scale) * 0.5;
                let py = (FLOAT_SHOT_H as f32 - pixmap.height() as f32 / self.scale) * 0.5;
                frame.draw_pixmap_at(px, py, pixmap.as_ref());
            }

            if total > 1 || tile_hovered {
                let badge = Rect {
                    x: x + 6,
                    y: 5,
                    width: 15,
                    height: 13,
                };
                fill_rounded_rect(frame, badge, 4.0, [25, 25, 28, 210]);
                self.draw_compact_label(
                    frame,
                    &(index + 1).to_string(),
                    Rect {
                        x: badge.x + 4,
                        y: badge.y,
                        width: 11,
                        height: 13,
                    },
                    Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
                    Weight::SEMIBOLD,
                );
            }

            if tile_hovered {
                fill_rounded_rect(
                    frame,
                    del_rect,
                    8.0,
                    if del_hover {
                        [232, 114, 118, 240]
                    } else {
                        [25, 25, 28, 225]
                    },
                );
                draw_icon(
                    frame,
                    Icon::X,
                    (del_rect.x + 4) as f32,
                    (del_rect.y + 4) as f32,
                    8.0,
                    [INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2], 245],
                );
            }
        }
    }

    fn draw_floating_top_bar(
        &mut self,
        frame: &mut Canvas,
        spec: &PanelRenderFrame<'_>,
        canvas_w: u32,
        bar_y: i32,
        has_answer: bool,
    ) {
        let shot_count = spec.shots.shots().len();
        let has_content = shot_count > 0 || !spec.text.is_empty();
        let processing = spec.activity.is_inferring();
        let failed = spec.activity == HudActivity::Error;
        let action = FloatingBarAction::for_activity(shot_count, spec.activity, has_answer);
        let bar = floating_bar_rect_for(canvas_w, bar_y, action.visible());
        let accent = spec.activity.accent();
        let bar_alpha = self.opacity;
        // Clean Hex glass shell with zero hard pill borders.
        draw_hex_glass_shell(frame, bar, 12.0, bar_alpha, processing.then_some(accent));

        for (hit, rect) in floating_bar_buttons_for_action(canvas_w, bar_y, action) {
            let hovered = hover_in(rect, spec.hover);
            match hit {
                PanelHit::CaptureShot => {
                    if hovered && !processing {
                        fill_rounded_rect(frame, rect, 7.0, HEX_GLASS_CHIP);
                    }
                    let shot_label = if shot_count == 0 {
                        "Take Screenshot"
                    } else {
                        "Take Another Screenshot"
                    };
                    let shot_ink = if processing {
                        Color::rgba(INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2], 125)
                    } else {
                        Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2])
                    };
                    self.draw_sized_label(
                        frame,
                        shot_label,
                        Rect {
                            x: rect.x + 10,
                            y: rect.y + 8,
                            width: 162,
                            height: 18,
                        },
                        12.0,
                        shot_ink,
                        Weight::MEDIUM,
                    );
                    self.draw_vector_keycaps(
                        frame,
                        rect.x + 176,
                        rect.y + 6,
                        &[
                            KeyCap::Vec(Icon::KeyCtrl),
                            KeyCap::Vec(Icon::KeyShift),
                            KeyCap::Vec(Icon::KeySpace),
                        ],
                    );
                }
                PanelHit::NewSession => {
                    if hovered {
                        fill_rounded_rect(frame, rect, 7.0, HEX_GLASS_CHIP);
                    }
                    let ink = if has_content || hovered {
                        Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2])
                    } else {
                        Color::rgba(INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2], 215)
                    };
                    self.draw_sized_label(
                        frame,
                        "Start over",
                        Rect {
                            x: rect.x + 10,
                            y: rect.y + 8,
                            width: 68,
                            height: 18,
                        },
                        12.0,
                        ink,
                        Weight::MEDIUM,
                    );
                    self.draw_vector_keycaps(
                        frame,
                        rect.x + 82,
                        rect.y + 6,
                        &[
                            KeyCap::Vec(Icon::KeyCtrl),
                            KeyCap::Vec(Icon::KeyShift),
                            KeyCap::Char("N"),
                        ],
                    );
                }
                PanelHit::CancelInference => {
                    let chip = if hovered {
                        [78, 30, 34, 195]
                    } else {
                        [54, 24, 28, 165]
                    };
                    fill_rounded_rect(frame, rect, 7.0, chip);
                    draw_icon(
                        frame,
                        Icon::X,
                        (rect.x + 12) as f32,
                        (rect.y + 9) as f32,
                        13.0,
                        [WATER_CORAL[0], WATER_CORAL[1], WATER_CORAL[2], 240],
                    );
                    self.draw_sized_label(
                        frame,
                        "Cancel",
                        Rect {
                            x: rect.x + 31,
                            y: rect.y + 8,
                            width: 54,
                            height: 18,
                        },
                        12.0,
                        Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
                        Weight::MEDIUM,
                    );
                    draw_thinking_dots(
                        frame,
                        (rect.x + 92) as f32,
                        (rect.y + 16) as f32,
                        spec.phase,
                        false,
                        0.9,
                    );
                }
                PanelHit::SendNow => {
                    if hovered {
                        fill_rounded_rect(frame, rect, 7.0, HEX_GLASS_CHIP);
                    }
                    let label = if processing {
                        "Solving"
                    } else if failed {
                        "Try again"
                    } else {
                        "Solve"
                    };
                    let ink = if processing {
                        Color::rgb(WATER_CYAN[0], WATER_CYAN[1], WATER_CYAN[2])
                    } else if shot_count > 0 || hovered {
                        Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2])
                    } else {
                        Color::rgba(INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2], 215)
                    };
                    self.draw_sized_label(
                        frame,
                        label,
                        Rect {
                            x: rect.x + 10,
                            y: rect.y + 8,
                            width: 64,
                            height: 18,
                        },
                        12.0,
                        ink,
                        Weight::MEDIUM,
                    );
                    if processing {
                        draw_thinking_dots(
                            frame,
                            (rect.x + 70) as f32,
                            (rect.y + 16) as f32,
                            spec.phase,
                            false,
                            0.9,
                        );
                    } else {
                        let key_x = if failed { rect.x + 76 } else { rect.x + 62 };
                        self.draw_vector_keycaps(
                            frame,
                            key_x,
                            rect.y + 6,
                            &[
                                KeyCap::Vec(Icon::KeyCtrl),
                                KeyCap::Vec(Icon::KeyShift),
                                KeyCap::Vec(Icon::KeyReturn),
                            ],
                        );
                    }
                }
                PanelHit::OpenSettings => {
                    let active = spec.view_mode == ViewMode::Settings;
                    if hovered || active {
                        fill_rounded_rect(frame, rect, 7.0, HEX_GLASS_CHIP);
                    }
                    let tint = if active {
                        [WATER_CYAN[0], WATER_CYAN[1], WATER_CYAN[2], 240]
                    } else if hovered {
                        [INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2], 240]
                    } else {
                        [INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2], 225]
                    };
                    draw_icon(
                        frame,
                        Icon::Settings,
                        (rect.x + 8) as f32,
                        (rect.y + 7) as f32,
                        16.0,
                        tint,
                    );
                }
                _ => {}
            }
        }
    }

    fn draw_sized_label(
        &mut self,
        frame: &mut Canvas,
        text: &str,
        area: Rect,
        size: f32,
        color: Color,
        weight: Weight,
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
        let attrs = ui_attrs(&self.font, self.sans, weight);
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
        set_scaled_metrics(&mut self.label, &mut self.font, 11.5, 15.5, self.scale);
    }

    fn draw_vector_keycaps(
        &mut self,
        frame: &mut Canvas,
        start_x: i32,
        y: i32,
        keys: &[KeyCap<'_>],
    ) {
        for (idx, cap) in keys.iter().enumerate() {
            let key_rect = Rect {
                x: start_x + idx as i32 * 23,
                y,
                width: 20,
                height: 20,
            };
            fill_rounded_rect(frame, key_rect, 5.0, HEX_GLASS_CHIP);
            match cap {
                KeyCap::Vec(icon) => {
                    draw_icon(
                        frame,
                        *icon,
                        (key_rect.x + 4) as f32,
                        (key_rect.y + 4) as f32,
                        12.0,
                        [INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2], 235],
                    );
                }
                KeyCap::Char(glyph) => {
                    self.draw_keycap_glyph(frame, glyph, key_rect);
                }
            }
        }
    }

    fn draw_floating_toast(
        &mut self,
        frame: &mut Canvas,
        canvas_w: u32,
        bar_y: i32,
        show_solve: bool,
        message: &str,
        activity: HudActivity,
    ) {
        let bar = floating_bar_rect_for(canvas_w, bar_y, show_solve);
        let w = 228_u32.min(bar.width);
        let h = 30_u32;
        let x = bar.x + ((bar.width as i32 - w as i32) / 2).max(0);
        let y = bar_y + FLOAT_BAR_H + FLOAT_BAR_GAP;
        let toast_rect = Rect {
            x,
            y,
            width: w,
            height: h,
        };
        let accent = activity.accent();
        draw_hex_glass_shell(frame, toast_rect, 15.0, self.opacity, Some(accent));
        draw_icon(
            frame,
            activity.icon(),
            (x + 12) as f32,
            (y + 8) as f32,
            13.0,
            [accent[0], accent[1], accent[2], 240],
        );
        self.draw_sized_label(
            frame,
            message,
            Rect {
                x: x + 32,
                y: y + 7,
                width: w - 42,
                height: 16,
            },
            11.5,
            Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
            Weight::MEDIUM,
        );
    }

    fn draw_floating_tray(
        &mut self,
        frame: &mut Canvas,
        spec: &PanelRenderFrame<'_>,
        pbox: PanelBox,
        has_answer: bool,
        status_badge: Option<&str>,
    ) {
        let tray_rect = Rect {
            x: pbox.bx,
            y: pbox.by,
            width: pbox.w as u32,
            height: pbox.h as u32,
        };
        let accent = spec.activity.accent();
        let tray_alpha = self.opacity;
        draw_hex_glass_shell(
            frame,
            tray_rect,
            14.0,
            tray_alpha,
            spec.activity.is_inferring().then_some(accent),
        );

        if spec.view_mode == ViewMode::Settings {
            if let Some(mut sub) = Canvas::new(pbox.w as u32, pbox.h as u32, self.scale) {
                let mut tp = TextPainter {
                    font: &mut self.font,
                    glyphs: &mut self.glyphs,
                    label: &mut self.label,
                    sans: self.sans,
                    scale: self.scale,
                };
                let local_box = PanelBox {
                    bx: 0,
                    by: 0,
                    ..pbox
                };
                let local_hover = spec
                    .hover
                    .map(|(hx, hy)| (hx - pbox.bx as f32, hy - pbox.by as f32));
                draw_settings_view_in(
                    &mut sub,
                    &mut tp,
                    local_box,
                    spec.settings_pane,
                    spec.settings,
                    self.opacity,
                    local_hover,
                    spec.saved_flash,
                    None,
                );
                frame.draw_pixmap_at(pbox.bx as f32, pbox.by as f32, sub.pixmap_ref());
            }
            return;
        }

        if spec.activity.is_inferring() {
            draw_water_wave_bar(
                frame,
                (pbox.bx + FLOAT_TRAY_INSET) as f32,
                (pbox.by + 3) as f32,
                (pbox.w - FLOAT_TRAY_INSET * 2) as f32,
                accent,
                spec.phase,
            );
        }

        let content_x = pbox.bx + FLOAT_TRAY_INSET;
        let content_w = (pbox.w - FLOAT_TRAY_INSET * 2).max(240) as u32;
        let show_wait =
            spec.activity.is_inferring() && !has_answer && text_is_waiting_stub(spec.text);

        let header_title = if show_wait || spec.activity.is_inferring() {
            if spec.settings.gnome_shortcuts.is_some() {
                "Analyzing Problem (Ctrl+Alt+J/K scroll)"
            } else {
                "Analyzing Problem (^⌥JK scroll)"
            }
        } else {
            "Solution"
        };
        self.draw_sized_label(
            frame,
            header_title,
            Rect {
                x: content_x,
                y: pbox.by + 16,
                width: content_w.saturating_sub(180),
                height: 20,
            },
            12.5,
            Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
            Weight::SEMIBOLD,
        );
        if let Some(badge) = status_badge {
            let badge_act = spec.toast_activity.unwrap_or(spec.activity);
            let badge_accent = badge_act.accent();
            let badge_rect = Rect {
                x: content_x + content_w as i32 - 172,
                y: pbox.by + 14,
                width: 172,
                height: 22,
            };
            fill_rounded_rect(frame, badge_rect, 11.0, HEX_GLASS_CHIP);
            draw_icon(
                frame,
                badge_act.icon(),
                (badge_rect.x + 8) as f32,
                (badge_rect.y + 5) as f32,
                12.0,
                [badge_accent[0], badge_accent[1], badge_accent[2], 235],
            );
            self.draw_sized_label(
                frame,
                badge,
                Rect {
                    x: badge_rect.x + 25,
                    y: badge_rect.y + 4,
                    width: 140,
                    height: 15,
                },
                11.0,
                Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
                Weight::MEDIUM,
            );
        }

        let body_top = pbox.by + 18 + FLOAT_TRAY_HEADER_H;
        let body_h = (pbox.dock_y - body_top - 10).max(40) as u32;
        if show_wait {
            self.draw_tray_loading_cues(frame, content_x, body_top, content_w, spec.phase, accent);
        } else {
            set_scaled_size(
                &mut self.body,
                &mut self.font,
                content_w as f32,
                body_h as f32,
                self.scale,
            );
            if spec.text != self.text {
                self.relayout_text(spec.text);
            } else {
                self.body.shape_until_scroll(&mut self.font, false);
            }
            self.draw_body_decorations_at(frame, content_x, body_top, body_h, accent);
            draw_buffer_glyphs(
                frame,
                &self.body,
                &mut self.font,
                &mut self.glyphs,
                Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
                Rect {
                    x: content_x,
                    y: body_top,
                    width: content_w,
                    height: body_h,
                },
            );
        }

        draw_hairline(
            frame,
            content_x as f32,
            pbox.dock_y as f32,
            content_w as f32,
            HEX_GLASS_DIVIDER,
        );
        for (hit, rect) in floating_tray_buttons(pbox) {
            let hovered = hover_in(rect, spec.hover);
            match hit {
                PanelHit::ToggleClickThrough | PanelHit::ToggleMenu | PanelHit::Hide => {
                    let (icon, active) = match hit {
                        PanelHit::ToggleClickThrough => (
                            if spec.footer.click_through {
                                Icon::MousePointer
                            } else {
                                Icon::ScrollText
                            },
                            !spec.footer.click_through,
                        ),
                        PanelHit::ToggleMenu => (Icon::Layers, spec.menu_open),
                        _ => (Icon::X, false),
                    };
                    if hovered || active {
                        fill_rounded_rect(frame, rect, 7.0, HEX_GLASS_CHIP);
                    }
                    let tint = if active {
                        [WATER_CYAN[0], WATER_CYAN[1], WATER_CYAN[2], 245]
                    } else if hovered {
                        [INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2], 240]
                    } else {
                        [INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2], 220]
                    };
                    draw_icon(
                        frame,
                        icon,
                        (rect.x + 6) as f32,
                        (rect.y + 5) as f32,
                        14.0,
                        tint,
                    );
                }
                PanelHit::Copy => {
                    let copied = spec.copied_flash || spec.activity == HudActivity::Copied;
                    if copied {
                        fill_rounded_rect(frame, rect, 7.0, [32, 62, 49, 195]);
                    } else if hovered || spec.footer.has_code {
                        fill_rounded_rect(frame, rect, 7.0, HEX_GLASS_CHIP);
                    }
                    let copy_ink = if copied {
                        Color::rgb(WATER_MINT[0], WATER_MINT[1], WATER_MINT[2])
                    } else if spec.footer.has_code {
                        Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2])
                    } else {
                        Color::rgb(INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2])
                    };
                    self.draw_sized_label(
                        frame,
                        if copied { "Copied" } else { "Copy" },
                        Rect {
                            x: rect.x + 10,
                            y: rect.y + 4,
                            width: 44,
                            height: 16,
                        },
                        11.5,
                        copy_ink,
                        Weight::SEMIBOLD,
                    );
                    if !copied {
                        self.draw_vector_keycaps(
                            frame,
                            rect.x + 56,
                            rect.y + 2,
                            &[
                                KeyCap::Vec(Icon::KeyCtrl),
                                KeyCap::Vec(Icon::KeyShift),
                                KeyCap::Char("A"),
                            ],
                        );
                    }
                }
                _ => {}
            }
        }

        if spec.menu_open || spec.menu_reveal > 0.02 {
            let mut tp = TextPainter {
                font: &mut self.font,
                glyphs: &mut self.glyphs,
                label: &mut self.label,
                sans: self.sans,
                scale: self.scale,
            };
            draw_morph_menu_in(
                frame,
                &mut tp,
                pbox,
                spec.settings,
                spec.menu_reveal,
                spec.hover,
            );
        }
    }

    fn draw_thumbnails_row(
        &mut self,
        frame: &mut Canvas,
        pbox: PanelBox,
        shots: &ShotBuffer,
        hover: Option<(f32, f32)>,
    ) {
        self.update_thumbnails_sized(shots, THUMB_WIDTH, THUMB_HEIGHT);
        let content_x = pbox.bx + INSET;
        let content_w = (pbox.w - INSET * 2).max(200);
        let thumb_count = self.thumbnails.len();
        for index in 0..thumb_count {
            let x = content_x + index as i32 * (THUMB_WIDTH as i32 + 6);
            if x + THUMB_WIDTH as i32 > content_x + content_w {
                break;
            }
            let tile = Rect {
                x,
                y: pbox.thumb_y,
                width: THUMB_WIDTH,
                height: THUMB_HEIGHT,
            };
            let del_rect = Rect {
                x: x + THUMB_WIDTH as i32 - 14,
                y: pbox.thumb_y + 1,
                width: 13,
                height: 13,
            };
            let del_hover = hover_in(del_rect, hover);
            let tile_hovered = hover_in(tile, hover) || del_hover;
            let thumb_alpha = ((u16::from(self.opacity) * u16::from(THUMB_BG[3])) / 255) as u8;
            fill_rounded_rect(
                frame,
                tile,
                6.0,
                [THUMB_BG[0], THUMB_BG[1], THUMB_BG[2], thumb_alpha],
            );
            if let Some(pixmap) = &self.thumbnails[index].1 {
                let px = x as f32 + (THUMB_WIDTH as f32 - pixmap.width() as f32 / self.scale) * 0.5;
                let py = pbox.thumb_y as f32
                    + (THUMB_HEIGHT as f32 - pixmap.height() as f32 / self.scale) * 0.5;
                frame.draw_pixmap_at(px, py, pixmap.as_ref());
            }
            let border_color = if tile_hovered {
                [WATER_CYAN[0], WATER_CYAN[1], WATER_CYAN[2], 225]
            } else if index + 1 == thumb_count {
                [167, 139, 250, 130]
            } else {
                CARD_BORDER
            };
            stroke_rounded_rect(frame, tile, 6.0, 1.0, border_color);

            let badge = Rect {
                x: x + 3,
                y: pbox.thumb_y + 3,
                width: 13,
                height: 11,
            };
            fill_rounded_rect(frame, badge, 3.5, [10, 12, 16, 185]);
            self.draw_compact_label(
                frame,
                &(index + 1).to_string(),
                Rect {
                    x: badge.x + 3,
                    y: badge.y - 1,
                    width: 11,
                    height: 12,
                },
                Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
                Weight::SEMIBOLD,
            );

            if tile_hovered {
                fill_rounded_rect(
                    frame,
                    del_rect,
                    6.5,
                    if del_hover {
                        [232, 114, 118, 240]
                    } else {
                        [16, 19, 23, 220]
                    },
                );
                draw_icon(
                    frame,
                    Icon::X,
                    (del_rect.x + 3) as f32,
                    (del_rect.y + 3) as f32,
                    7.0,
                    [INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2], 245],
                );
            }
        }
    }

    fn render_morph_canvas(
        &mut self,
        spec: &PanelRenderFrame<'_>,
        morph_size: Option<(f32, f32)>,
        settings_controls: bool,
    ) -> Result<Canvas> {
        if self.glyphs.image_cache.len() > 4096 {
            self.glyphs.image_cache.clear();
        }

        let pbox = self.panel_box();
        let (content_x, content_w, body_h) = self.content_bounds(pbox);
        let mut frame = Canvas::new(self.canvas_w, self.canvas_h, self.scale)
            .ok_or_else(|| Error::new("Could not allocate overlay frame"))?;
        let accent = spec.activity.accent();
        let reveal = spec.reveal.clamp(0.0, 1.0);
        let tide_shift = if self.left_half {
            0
        } else {
            ((1.0 - reveal) * -10.0).round() as i32
        };

        if !self.left_half {
            if let Some((mw, mh)) = morph_size {
                if mh < 56.0 {
                    let w = mw.clamp(76.0, BODY_W as f32);
                    let h = mh.clamp(12.0, BODY_H as f32);
                    let bx = (CANVAS_W as f32 - w) * 0.5;
                    let radius = (15.0 + (h / BODY_H as f32) * 7.0).min(22.0);
                    let body_rgba = [GLASS_TINT[0], GLASS_TINT[1], GLASS_TINT[2], self.opacity];
                    draw_notch_shell(&mut frame, bx, 0.0, w, h, radius, w > 110.0, body_rgba);
                    return Ok(frame);
                }
            }
        }

        let body_rgba = [GLASS_TINT[0], GLASS_TINT[1], GLASS_TINT[2], self.opacity];
        let shell_opt = if self.left_half {
            let shell_rect = Rect {
                x: pbox.bx,
                y: 0,
                width: pbox.w as u32,
                height: pbox.h as u32,
            };
            fill_rounded_rect(&mut frame, shell_rect, 14.0, body_rgba);
            stroke_rounded_rect(&mut frame, shell_rect, 14.0, 1.0, [255, 255, 255, 32]);
            crate::theme::rect_path(shell_rect, 14.0)
        } else {
            draw_notch_shell(
                &mut frame,
                BX as f32,
                0.0,
                BODY_W as f32,
                BODY_H as f32,
                22.0,
                true,
                body_rgba,
            )
        };
        if let Some(shell) = shell_opt {
            if spec.view_mode == ViewMode::Solver {
                let mist_color = if spec.activity.is_processing() {
                    [accent[0], accent[1], accent[2], 28]
                } else {
                    [44, 60, 74, 24]
                };
                if let Some(glow) = RadialGradient::new(
                    Point::from_xy(pbox.bx as f32 + pbox.w as f32 * 0.5, pbox.h as f32 - 96.0),
                    Point::from_xy(pbox.bx as f32 + pbox.w as f32 * 0.5, pbox.h as f32 - 96.0),
                    280.0,
                    vec![
                        GradientStop::new(
                            0.0,
                            SkiaColor::from_rgba8(
                                mist_color[0],
                                mist_color[1],
                                mist_color[2],
                                mist_color[3],
                            ),
                        ),
                        GradientStop::new(1.0, SkiaColor::TRANSPARENT),
                    ],
                    SpreadMode::Pad,
                    Transform::identity(),
                ) {
                    let gpaint = Paint {
                        shader: glow,
                        anti_alias: true,
                        ..Paint::default()
                    };
                    frame.fill_path(&shell, &gpaint);
                }
            }
        }

        match spec.view_mode {
            ViewMode::Settings => {
                let mut tp = TextPainter {
                    font: &mut self.font,
                    glyphs: &mut self.glyphs,
                    label: &mut self.label,
                    sans: self.sans,
                    scale: self.scale,
                };
                draw_settings_view_in(
                    &mut frame,
                    &mut tp,
                    pbox,
                    spec.settings_pane,
                    spec.settings,
                    self.opacity,
                    spec.hover,
                    spec.saved_flash,
                    None,
                );
            }
            ViewMode::Solver => {
                draw_hairline(
                    &mut frame,
                    content_x as f32,
                    41.0,
                    content_w as f32,
                    [255, 255, 255, 14],
                );

                if spec.text != self.text {
                    self.relayout_text(spec.text);
                }

                if spec.activity.is_processing() {
                    draw_water_wave_bar(
                        &mut frame,
                        content_x as f32,
                        2.0,
                        content_w as f32,
                        accent,
                        spec.phase,
                    );
                } else if text_is_waiting_stub(spec.text) && !self.left_half {
                    draw_static_dot_grid(&mut frame, 18.0, 0.85, 7);
                }

                self.draw_top_chrome(
                    &mut frame,
                    pbox,
                    spec.footer,
                    spec.activity,
                    spec.phase,
                    tide_shift,
                    spec.menu_open,
                    spec.hover,
                );

                let show_processing_veil =
                    spec.activity.is_processing() && text_is_waiting_stub(spec.text);
                if show_processing_veil {
                    self.draw_processing_stage(
                        &mut frame,
                        pbox,
                        spec.shots.shots().len(),
                        spec.activity,
                        spec.phase,
                        tide_shift,
                    );
                } else {
                    self.draw_body_decorations(&mut frame, pbox, body_h, accent, tide_shift);
                    draw_buffer_glyphs(
                        &mut frame,
                        &self.body,
                        &mut self.font,
                        &mut self.glyphs,
                        Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
                        Rect {
                            x: content_x,
                            y: BODY_TOP + tide_shift,
                            width: content_w,
                            height: body_h,
                        },
                    );
                }

                if spec.shots.shots().len() > 0 {
                    draw_hairline(
                        &mut frame,
                        content_x as f32,
                        pbox.dock_y as f32,
                        content_w as f32,
                        [255, 255, 255, 14],
                    );
                }
                self.draw_thumbnails_row(&mut frame, pbox, spec.shots, spec.hover);

                self.draw_footer(&mut frame, pbox, spec.footer, spec.hover, settings_controls);

                if spec.menu_open || spec.menu_reveal > 0.02 {
                    let mut tp = TextPainter {
                        font: &mut self.font,
                        glyphs: &mut self.glyphs,
                        label: &mut self.label,
                        sans: self.sans,
                        scale: self.scale,
                    };
                    draw_morph_menu_in(
                        &mut frame,
                        &mut tp,
                        pbox,
                        spec.settings,
                        spec.menu_reveal,
                        spec.hover,
                    );
                }
            }
        }

        if !self.left_half {
            if let Some((mw, mh)) = morph_size {
                let w = mw.clamp(76.0, BODY_W as f32);
                let h = mh.clamp(20.0, BODY_H as f32);
                if (w - BODY_W as f32).abs() > 1.5 || (h - BODY_H as f32).abs() > 1.5 {
                    let bx = (CANVAS_W as f32 - w) * 0.5;
                    let radius = (15.0 + (h / BODY_H as f32) * 7.0).min(22.0);
                    let (body, ear_l, ear_r) =
                        notch_silhouette_paths(bx, 0.0, w, h, radius, w > 110.0);
                    if let Some(mut mask) = frame.new_mask() {
                        let tx = frame.transform();
                        if let Some(p) = &body {
                            mask.fill_path(p, FillRule::Winding, true, tx);
                        }
                        if let Some(p) = &ear_l {
                            mask.fill_path(p, FillRule::Winding, true, tx);
                        }
                        if let Some(p) = &ear_r {
                            mask.fill_path(p, FillRule::Winding, true, tx);
                        }
                        frame.apply_mask(&mask);
                    }
                    if let Some(body_path) = body {
                        if let Some(rim_shader) = LinearGradient::new(
                            Point::from_xy(0.0, 0.0),
                            Point::from_xy(0.0, h),
                            vec![
                                GradientStop::new(0.0, SkiaColor::from_rgba8(240, 245, 255, 68)),
                                GradientStop::new(0.45, SkiaColor::from_rgba8(240, 245, 255, 24)),
                                GradientStop::new(1.0, SkiaColor::from_rgba8(240, 245, 255, 16)),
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
                                &body_path,
                                &border,
                                &Stroke {
                                    width: 1.0,
                                    ..Stroke::default()
                                },
                            );
                        }
                    }
                }
            }
        }

        Ok(frame)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_top_chrome(
        &mut self,
        frame: &mut Canvas,
        pbox: PanelBox,
        footer: &FooterStatus,
        activity: HudActivity,
        phase: f32,
        tide_shift: i32,
        _menu_open: bool,
        hover: Option<(f32, f32)>,
    ) {
        let y = TOP_ROW_Y + tide_shift;
        let accent = activity.accent();
        let content_x = pbox.bx + INSET;
        let right_content = pbox.bx + pbox.w - INSET;

        // Borderless inline shots indicator + status + model floating cleanly on dark glass.
        draw_icon(
            frame,
            Icon::Camera,
            content_x as f32,
            (y + 7) as f32,
            12.0,
            [WATER_CYAN[0], WATER_CYAN[1], WATER_CYAN[2], 220],
        );
        self.draw_compact_label(
            frame,
            &format!("{}/{}", footer.shot_count, footer.max_shots),
            Rect {
                x: content_x + 16,
                y: y + 5,
                width: 34,
                height: 16,
            },
            Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
            Weight::MEDIUM,
        );

        let status_x = content_x + 54;
        let status_word = match activity {
            HudActivity::Capturing => "Capturing",
            HudActivity::Waiting => "Settling",
            HudActivity::Inferring => "Inferring",
            HudActivity::Done => "Ready",
            HudActivity::Copied => "Copied",
            HudActivity::Error => "Error",
            HudActivity::Idle => "Idle",
        };
        if activity.is_processing() {
            draw_thinking_dots(
                frame,
                (status_x + 4) as f32,
                (y + 13) as f32,
                phase,
                false,
                1.0,
            );
            self.draw_compact_label(
                frame,
                status_word,
                Rect {
                    x: status_x + 28,
                    y: y + 5,
                    width: 66,
                    height: 16,
                },
                Color::rgb(WATER_CYAN[0], WATER_CYAN[1], WATER_CYAN[2]),
                Weight::MEDIUM,
            );
        } else {
            draw_icon(
                frame,
                activity.icon(),
                status_x as f32,
                (y + 7) as f32,
                12.0,
                [accent[0], accent[1], accent[2], 225],
            );
            self.draw_compact_label(
                frame,
                status_word,
                Rect {
                    x: status_x + 16,
                    y: y + 5,
                    width: 58,
                    height: 16,
                },
                Color::rgb(INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2]),
                Weight::MEDIUM,
            );
        }

        let buttons = solver_header_buttons_in(pbox);
        let buttons_left = buttons
            .iter()
            .map(|(_, r)| r.x)
            .min()
            .unwrap_or(right_content);
        let meta_x = content_x + 148;
        let meta_w = (buttons_left - meta_x - 8).max(40) as u32;
        let meta_text = match footer.finished {
            Some((elapsed, _)) => format!("{}  {:.1}s", footer.model, elapsed.as_secs_f64()),
            None => footer.model.clone(),
        };
        self.draw_compact_label(
            frame,
            &meta_text,
            Rect {
                x: meta_x,
                y: y + 5,
                width: meta_w,
                height: 16,
            },
            Color::rgb(INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2]),
            Weight::NORMAL,
        );

        // Right wing: sleek borderless ghost actions (`Collapse`, `Copy`, `Send`).
        for (hit, mut rect) in buttons {
            rect.y += tide_shift;
            let hovered = hover_in(rect, hover);
            if hit == PanelHit::Copy {
                let copied = activity == HudActivity::Copied;
                let (bg, icon, label, ink) = if copied {
                    ([32, 62, 49, 195], Icon::Check, "Copied", WATER_MINT)
                } else if footer.has_code {
                    (
                        [255, 255, 255, if hovered { 26 } else { 14 }],
                        Icon::Copy,
                        "Copy",
                        WATER_CYAN,
                    )
                } else {
                    (
                        [255, 255, 255, if hovered { 18 } else { 0 }],
                        Icon::Copy,
                        "Copy",
                        INK_SECONDARY,
                    )
                };
                if bg[3] > 0 {
                    fill_rounded_rect(frame, rect, 8.0, bg);
                }
                draw_icon(
                    frame,
                    icon,
                    (rect.x + 9) as f32,
                    (rect.y + 6) as f32,
                    13.0,
                    [ink[0], ink[1], ink[2], 235],
                );
                self.draw_compact_label(
                    frame,
                    label,
                    Rect {
                        x: rect.x + 26,
                        y: rect.y + 5,
                        width: rect.width - 30,
                        height: 16,
                    },
                    Color::rgb(ink[0], ink[1], ink[2]),
                    Weight::MEDIUM,
                );
                continue;
            }
            if hit == PanelHit::SendNow {
                let ready = footer.shot_count > 0 && !activity.is_processing();
                let active = activity.is_processing();
                let (bg, label, ink) = if active {
                    ([132, 198, 214, 34], "Sending", WATER_CYAN)
                } else if ready {
                    (
                        [167, 139, 250, if hovered { 54 } else { 32 }],
                        "Send",
                        INK_PRIMARY,
                    )
                } else {
                    (
                        [255, 255, 255, if hovered { 18 } else { 0 }],
                        "Send",
                        INK_SECONDARY,
                    )
                };
                if bg[3] > 0 {
                    fill_rounded_rect(frame, rect, 8.0, bg);
                }
                draw_icon(
                    frame,
                    Icon::Zap,
                    (rect.x + 9) as f32,
                    (rect.y + 6) as f32,
                    13.0,
                    [ink[0], ink[1], ink[2], 235],
                );
                self.draw_compact_label(
                    frame,
                    label,
                    Rect {
                        x: rect.x + 25,
                        y: rect.y + 5,
                        width: rect.width - 28,
                        height: 16,
                    },
                    Color::rgb(ink[0], ink[1], ink[2]),
                    Weight::MEDIUM,
                );
                continue;
            }
            if hit == PanelHit::Collapse {
                if hovered {
                    fill_rounded_rect(frame, rect, 8.0, solver_top_pill_tint(true, false).0);
                }
                draw_icon(
                    frame,
                    Icon::Minimize,
                    (rect.x + 6) as f32,
                    (rect.y + 6) as f32,
                    14.0,
                    [INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2], 220],
                );
            }
        }
    }

    fn draw_processing_stage(
        &mut self,
        frame: &mut Canvas,
        pbox: PanelBox,
        shot_count: usize,
        activity: HudActivity,
        phase: f32,
        tide_shift: i32,
    ) {
        let stage_x = pbox.bx + INSET;
        let stage_w = (pbox.w - INSET * 2).max(200) as u32;
        let top_text = match activity {
            HudActivity::Capturing => "Capturing display frame".to_string(),
            HudActivity::Waiting => format!("Settling {shot_count} captured shots"),
            _ => format!("Analyzing {shot_count} shots for C++17 solution"),
        };
        let stage_y = BODY_TOP + tide_shift + 12;
        self.draw_compact_label(
            frame,
            &top_text,
            Rect {
                x: stage_x,
                y: stage_y,
                width: stage_w,
                height: 18,
            },
            Color::rgba(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2], 210),
            Weight::NORMAL,
        );
        draw_thinking_dots(
            frame,
            stage_x as f32 + 4.0,
            stage_y as f32 + 34.0,
            phase,
            false,
            0.9,
        );
    }

    fn draw_tray_loading_cues(
        &mut self,
        frame: &mut Canvas,
        x: i32,
        y: i32,
        w: u32,
        phase: f32,
        accent: [u8; 3],
    ) {
        draw_skeleton_shimmer(frame, x, y + 4, w, phase, &[0.90, 0.62], 10, 16);

        self.draw_sized_label(
            frame,
            "My Thoughts",
            Rect {
                x,
                y: y + 42,
                width: w,
                height: 18,
            },
            11.5,
            Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
            Weight::SEMIBOLD,
        );
        for row in 0..2 {
            draw_bullet_droplet(frame, x as f32 + 5.0, (y + 68 + row * 16) as f32, accent);
        }
        draw_skeleton_shimmer(
            frame,
            x + 14,
            y + 63,
            w.saturating_sub(14),
            phase + 0.5,
            &[0.86, 0.70],
            10,
            16,
        );

        self.draw_sized_label(
            frame,
            "Complexity",
            Rect {
                x,
                y: y + 104,
                width: w,
                height: 18,
            },
            11.5,
            Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
            Weight::SEMIBOLD,
        );
        for row in 0..2 {
            draw_bullet_droplet(frame, x as f32 + 5.0, (y + 130 + row * 16) as f32, accent);
        }
        draw_skeleton_shimmer(
            frame,
            x + 14,
            y + 125,
            w.saturating_sub(14),
            phase + 1.0,
            &[0.54, 0.42],
            10,
            16,
        );

        self.draw_sized_label(
            frame,
            "Solution",
            Rect {
                x,
                y: y + 166,
                width: w,
                height: 18,
            },
            11.5,
            Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
            Weight::SEMIBOLD,
        );
        let code_box = Rect {
            x,
            y: y + 188,
            width: w,
            height: 112,
        };
        let code_box_alpha = ((u16::from(self.opacity) * 142) / 255) as u8;
        fill_rounded_rect(frame, code_box, 10.0, [10, 11, 14, code_box_alpha]);
        stroke_rounded_rect(frame, code_box, 10.0, 0.5, [255, 255, 255, 24]);
        draw_skeleton_shimmer(
            frame,
            x + 14,
            y + 202,
            w.saturating_sub(28),
            phase + 1.5,
            &[0.94, 0.80, 0.68, 0.56],
            12,
            22,
        );
    }

    fn relayout_text(&mut self, text: &str) {
        self.text.clear();
        self.text.push_str(text);
        let width_pt = self
            .body
            .size()
            .0
            .unwrap_or(CONTENT_WIDTH as f32 * self.scale)
            / self.scale;
        let char_w = (self.font_size * 0.62).max(6.0);
        let code_cols = ((width_pt / char_w).floor() as usize)
            .saturating_sub(5)
            .clamp(40, 96);
        shape_markdown_into(
            &mut self.body,
            &mut self.font,
            self.sans,
            &mut self.line_kinds,
            text,
            code_cols,
        );
    }

    fn draw_body_decorations(
        &self,
        frame: &mut Canvas,
        pbox: PanelBox,
        body_h: u32,
        accent: [u8; 3],
        tide_shift: i32,
    ) {
        self.draw_body_decorations_at(
            frame,
            pbox.bx + INSET,
            BODY_TOP + tide_shift,
            body_h,
            accent,
        );
    }

    fn draw_body_decorations_at(
        &self,
        frame: &mut Canvas,
        content_x: i32,
        top_limit: i32,
        body_h: u32,
        accent: [u8; 3],
    ) {
        let bottom_limit = top_limit + body_h as i32;
        for run in self.body.layout_runs() {
            let kind = self
                .line_kinds
                .get(run.line_i)
                .copied()
                .unwrap_or(LineKind::Prose);
            let run_top_pt = run.line_top / self.scale;
            let run_h_pt = run.line_height / self.scale;
            let run_top = top_limit + run_top_pt.round() as i32;
            let run_bottom = top_limit + (run_top_pt + run_h_pt).round() as i32;
            if run_bottom < top_limit || run_top > bottom_limit {
                continue;
            }
            if kind == LineKind::Bullet && run_top >= top_limit && run_bottom <= bottom_limit {
                let dot_y = (run_top as f32 + run_h_pt * 0.48).round();
                draw_bullet_droplet(frame, content_x as f32 + 5.0, dot_y, accent);
            }
        }
    }

    fn draw_footer(
        &mut self,
        frame: &mut Canvas,
        pbox: PanelBox,
        footer: &FooterStatus,
        hover: Option<(f32, f32)>,
        settings_controls: bool,
    ) {
        if settings_controls {
            let mid_x = pbox.bx + pbox.w / 2;
            draw_vertical_hairline(
                frame,
                (mid_x + 29) as f32,
                (pbox.footer_y + 4) as f32,
                16.0,
                [255, 255, 255, 26],
            );
        }

        for (hit, rect) in solver_bottom_buttons_in(pbox) {
            if !settings_controls && matches!(hit, PanelHit::ToggleMenu | PanelHit::OpenSettings) {
                continue;
            }
            let hovered = hover_in(rect, hover);
            match hit {
                PanelHit::Hide => {
                    let (bg, border) = if hovered {
                        ([255, 99, 105, 48], [255, 99, 105, 92])
                    } else {
                        ([255, 255, 255, 14], [255, 255, 255, 28])
                    };
                    fill_rounded_rect(frame, rect, 12.0, bg);
                    stroke_rounded_rect(frame, rect, 12.0, 1.0, border);
                    draw_icon(
                        frame,
                        Icon::X,
                        (rect.x + 6) as f32,
                        (rect.y + 6) as f32,
                        12.0,
                        [INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2], 235],
                    );
                }
                PanelHit::NewSession
                | PanelHit::ToggleClickThrough
                | PanelHit::ToggleMenu
                | PanelHit::OpenSettings => {
                    let (icon, active) = match hit {
                        PanelHit::NewSession => (Icon::RotateCcw, false),
                        PanelHit::ToggleClickThrough => (
                            if footer.click_through {
                                Icon::MousePointer
                            } else {
                                Icon::ScrollText
                            },
                            !footer.click_through,
                        ),
                        PanelHit::ToggleMenu => (Icon::Layers, false),
                        PanelHit::OpenSettings => (Icon::Sliders, false),
                        _ => continue,
                    };
                    if hovered || active {
                        fill_rounded_rect(frame, rect, 7.0, water_chip_tint(hovered));
                    }
                    let tint = if active {
                        [WATER_CYAN[0], WATER_CYAN[1], WATER_CYAN[2], 245]
                    } else if hovered {
                        [INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2], 240]
                    } else {
                        [INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2], 225]
                    };
                    draw_icon(
                        frame,
                        icon,
                        (rect.x + 6) as f32,
                        (rect.y + 5) as f32,
                        14.0,
                        tint,
                    );
                }
                PanelHit::Copy => {
                    if footer.has_code || hovered {
                        fill_rounded_rect(
                            frame,
                            rect,
                            7.0,
                            [255, 255, 255, if hovered { 26 } else { 14 }],
                        );
                    }
                    let copy_ink = if footer.has_code {
                        Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2])
                    } else {
                        Color::rgb(INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2])
                    };
                    self.draw_compact_label(
                        frame,
                        "Copy",
                        Rect {
                            x: rect.x + 4,
                            y: rect.y + 4,
                            width: 34,
                            height: 16,
                        },
                        copy_ink,
                        Weight::SEMIBOLD,
                    );
                    let keys = ["^", "S", "A"];
                    for (idx, glyph) in keys.iter().enumerate() {
                        let kx = rect.x + 42 + idx as i32 * 22;
                        let key_rect = Rect {
                            x: kx,
                            y: rect.y + 3,
                            width: 18,
                            height: 18,
                        };
                        fill_rounded_rect(frame, key_rect, 5.0, KEYCAP_SURFACE);
                        stroke_rounded_rect(frame, key_rect, 5.0, 1.0, [255, 255, 255, 28]);
                        self.draw_keycap_glyph(frame, glyph, key_rect);
                    }
                }
                _ => {}
            }
        }
    }

    fn draw_keycap_glyph(&mut self, frame: &mut Canvas, text: &str, area: Rect) {
        set_scaled_metrics(&mut self.label, &mut self.font, 11.0, 14.0, self.scale);
        set_scaled_size(
            &mut self.label,
            &mut self.font,
            area.width as f32,
            area.height as f32,
            self.scale,
        );
        let attrs = ui_attrs(&self.font, self.sans, Weight::SEMIBOLD);
        self.label
            .set_text(&mut self.font, text, &attrs, Shaping::Advanced);
        self.label.shape_until_scroll(&mut self.font, false);
        let text_w_pt = self
            .label
            .layout_runs()
            .map(|r| r.line_w / self.scale)
            .fold(0.0_f32, f32::max);
        let dx = ((area.width as f32 - text_w_pt) * 0.5).round().max(0.0) as i32;
        let dy = ((area.height as f32 - 14.0) * 0.5).round().max(0.0) as i32;
        draw_buffer_glyphs(
            frame,
            &self.label,
            &mut self.font,
            &mut self.glyphs,
            Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
            Rect {
                x: area.x + dx,
                y: area.y + dy,
                width: (area.width as i32 - dx).max(1) as u32,
                height: (area.height as i32 - dy).max(1) as u32,
            },
        );
        set_scaled_metrics(&mut self.label, &mut self.font, 11.5, 15.5, self.scale);
    }

    fn draw_compact_label(
        &mut self,
        frame: &mut Canvas,
        text: &str,
        area: Rect,
        color: Color,
        weight: Weight,
    ) {
        set_scaled_size(
            &mut self.label,
            &mut self.font,
            area.width as f32,
            area.height as f32,
            self.scale,
        );
        let attrs = ui_attrs(&self.font, self.sans, weight);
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

    /// Release previews for discarded shots, even while the panel is hidden.
    pub fn retain_thumbnails(&mut self, shots: &ShotBuffer) {
        self.thumbnails.retain(|(jpeg, _)| {
            shots
                .frames()
                .any(|frame| std::ptr::addr_eq(jpeg.as_ptr(), Arc::as_ptr(frame)))
        });
    }

    fn update_thumbnails_sized(&mut self, shots: &ShotBuffer, thumb_w: u32, thumb_h: u32) {
        if self.thumb_key_w != thumb_w {
            self.thumbnails.clear();
            self.thumb_key_w = thumb_w;
        }
        self.retain_thumbnails(shots);
        for jpeg in shots.frames() {
            if self
                .thumbnails
                .iter()
                .any(|(known, _)| std::ptr::addr_eq(known.as_ptr(), Arc::as_ptr(jpeg)))
            {
                continue;
            }
            let preview = image::load_from_memory_with_format(jpeg, ImageFormat::Jpeg)
                .ok()
                .and_then(|image| {
                    let tw = ((thumb_w as f32 * self.scale).round() as u32).max(thumb_w);
                    let th = ((thumb_h as f32 * self.scale).round() as u32).max(thumb_h);
                    let pixels = image.thumbnail(tw, th).into_rgba8();
                    let size = IntSize::from_wh(pixels.width(), pixels.height())?;
                    Pixmap::from_vec(pixels.into_raw(), size)
                });
            self.thumbnails.push((Arc::downgrade(jpeg), preview));
        }
    }
}

fn text_is_waiting_stub(text: &str) -> bool {
    matches!(
        text,
        "Capturing…" | "Waiting for captures to settle…" | "Waiting for inference…"
    )
}

fn strip_heading_prefix(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    (1..=4)
        .contains(&hashes)
        .then(|| trimmed[hashes..].strip_prefix(' '))
        .flatten()
}

fn strip_bullet_prefix(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
}

fn push_inline_spans<'a>(
    line: &str,
    has_newline: bool,
    body: &Attrs<'a>,
    bold: &Attrs<'a>,
    code: &Attrs<'a>,
    out: &mut Vec<(String, Attrs<'a>)>,
) {
    let mut rest = line;
    while !rest.is_empty() {
        let next_tick = rest.find('`');
        let next_bold = rest.find("**");
        match (next_tick, next_bold) {
            (Some(ti), Some(bi)) if ti < bi => {
                if ti > 0 {
                    out.push((rest[..ti].to_string(), body.clone()));
                }
                let after = &rest[ti + 1..];
                if let Some(end) = after.find('`') {
                    out.push((after[..end].to_string(), code.clone()));
                    rest = &after[end + 1..];
                } else {
                    out.push((rest.to_string(), body.clone()));
                    rest = "";
                }
            }
            (_, Some(bi)) => {
                if bi > 0 {
                    out.push((rest[..bi].to_string(), body.clone()));
                }
                let after = &rest[bi + 2..];
                if let Some(end) = after.find("**") {
                    out.push((after[..end].to_string(), bold.clone()));
                    rest = &after[end + 2..];
                } else {
                    out.push((rest.to_string(), body.clone()));
                    rest = "";
                }
            }
            (Some(ti), None) => {
                if ti > 0 {
                    out.push((rest[..ti].to_string(), body.clone()));
                }
                let after = &rest[ti + 1..];
                if let Some(end) = after.find('`') {
                    out.push((after[..end].to_string(), code.clone()));
                    rest = &after[end + 1..];
                } else {
                    out.push((rest.to_string(), body.clone()));
                    rest = "";
                }
            }
            (None, None) => {
                out.push((rest.to_string(), body.clone()));
                rest = "";
            }
        }
    }
    if has_newline {
        out.push(("\n".to_string(), body.clone()));
    }
}

fn draw_bullet_droplet(frame: &mut Canvas, cx: f32, cy: f32, rgb: [u8; 3]) {
    let mut path = PathBuilder::new();
    let r = 2.4_f32;
    let k = r * 0.552_284_8;
    path.move_to(cx, cy - r);
    path.cubic_to(cx + k, cy - r, cx + r, cy - k, cx + r, cy);
    path.cubic_to(cx + r, cy + k, cx + k, cy + r, cx, cy + r);
    path.cubic_to(cx - k, cy + r, cx - r, cy + k, cx - r, cy);
    path.cubic_to(cx - r, cy - k, cx - k, cy - r, cx, cy - r);
    path.close();
    if let Some(dot) = path.finish() {
        let mut paint = Paint::default();
        paint.set_color_rgba8(rgb[0], rgb[1], rgb[2], 225);
        paint.anti_alias = true;
        frame.fill_path(&dot, &paint);
    }
}

fn is_code_keyword(word: &str) -> bool {
    matches!(
        word,
        "fn" | "def"
            | "class"
            | "struct"
            | "enum"
            | "impl"
            | "return"
            | "if"
            | "else"
            | "elif"
            | "for"
            | "while"
            | "in"
            | "not"
            | "and"
            | "or"
            | "import"
            | "from"
            | "as"
            | "let"
            | "const"
            | "mut"
            | "pub"
            | "match"
            | "use"
            | "raise"
            | "try"
            | "except"
            | "with"
            | "None"
            | "True"
            | "False"
            | "true"
            | "false"
            | "null"
            | "nullptr"
            | "void"
            | "int"
            | "long"
            | "auto"
            | "bool"
            | "char"
            | "double"
            | "float"
            | "self"
            | "super"
            | "break"
            | "continue"
            | "switch"
            | "case"
            | "default"
            | "new"
            | "public"
            | "private"
            | "template"
            | "typename"
            | "using"
            | "namespace"
            | "std"
            | "async"
            | "await"
    )
}

fn push_code_line_spans<'a>(line: &str, has_newline: bool, out: &mut Vec<(String, Attrs<'a>)>) {
    let plain = Attrs::new().family(Family::Monospace).color(Color::rgb(
        INK_CODE[0],
        INK_CODE[1],
        INK_CODE[2],
    ));
    let kw = Attrs::new()
        .family(Family::Monospace)
        .color(Color::rgb(192, 132, 252));
    let string_attr = Attrs::new().family(Family::Monospace).color(Color::rgb(
        WATER_MINT[0],
        WATER_MINT[1],
        WATER_MINT[2],
    ));
    let comment_attr = Attrs::new()
        .family(Family::Monospace)
        .color(Color::rgb(116, 128, 142));
    let type_attr = Attrs::new()
        .family(Family::Monospace)
        .color(Color::rgb(125, 211, 252));

    let bytes = line.as_bytes();
    let mut i = 0;
    while i < line.len() {
        let b = bytes[i];
        if b == b'#' || (b == b'/' && bytes.get(i + 1) == Some(&b'/')) {
            out.push((line[i..].to_string(), comment_attr.clone()));
            break;
        }
        if b == b'"' || b == b'\'' {
            let quote = b;
            let start = i;
            i += 1;
            while i < line.len() {
                if bytes[i] == b'\\' && i + 1 < line.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            out.push((line[start..i].to_string(), string_attr.clone()));
            continue;
        }
        if b.is_ascii_digit() {
            let start = i;
            while i < line.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            out.push((line[start..i].to_string(), type_attr.clone()));
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < line.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let ident = &line[start..i];
            let attr = if is_code_keyword(ident) {
                &kw
            } else if ident.as_bytes()[0].is_ascii_uppercase() {
                &type_attr
            } else {
                &plain
            };
            out.push((ident.to_string(), attr.clone()));
            continue;
        }
        let start = i;
        let ch_len = line[i..].chars().next().map_or(1, char::len_utf8);
        i += ch_len;
        while i < line.len() {
            let nb = bytes[i];
            if nb == b'#'
                || nb == b'"'
                || nb == b'\''
                || nb.is_ascii_alphanumeric()
                || nb == b'_'
                || (nb == b'/' && bytes.get(i + 1) == Some(&b'/'))
            {
                break;
            }
            let next_len = line[i..].chars().next().map_or(1, char::len_utf8);
            i += next_len;
        }
        out.push((line[start..i].to_string(), plain.clone()));
    }
    if has_newline {
        out.push(("\n".to_string(), plain));
    }
}

enum KeyCap<'a> {
    Vec(Icon),
    Char(&'a str),
}

#[allow(clippy::too_many_arguments)]
fn draw_skeleton_shimmer(
    frame: &mut Canvas,
    x: i32,
    y: i32,
    content_w: u32,
    phase: f32,
    widths: &[f32],
    bar_h: u32,
    step_y: i32,
) {
    for (idx, frac) in widths.iter().enumerate() {
        let wave = ((phase * 1.4 - idx as f32 * 0.55).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
        let alpha = (18.0 + wave * 20.0).round() as u8;
        let rect = Rect {
            x,
            y: y + idx as i32 * step_y,
            width: ((content_w as f32 * frac).round() as u32).max(72),
            height: bar_h,
        };
        fill_rounded_rect(
            frame,
            rect,
            (bar_h as f32 * 0.42).min(6.0),
            [242, 247, 255, alpha],
        );
    }
}

fn read_brace_group(text: &str, start: usize) -> Option<(&str, usize)> {
    let slice = text.get(start..)?.strip_prefix('{')?;
    let mut depth = 1usize;
    for (idx, ch) in slice.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((&slice[..idx], start + 1 + idx + 1));
                }
            }
            _ => {}
        }
    }
    None
}

fn sanitize_latex_line(line: &str) -> String {
    if !line.contains('$') && !line.contains('\\') {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len());
    let mut i = 0usize;
    let bytes = line.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'$' {
            i += 1;
            continue;
        }
        if bytes[i] == b'\\' {
            let rest = &line[i..];
            if let Some(after) = rest
                .strip_prefix("\\frac")
                .or_else(|| rest.strip_prefix("\\dfrac"))
            {
                let offset = line.len() - after.len();
                if let Some((num, next1)) = read_brace_group(line, offset) {
                    if let Some((den, next2)) = read_brace_group(line, next1) {
                        let clean_num = sanitize_latex_line(num);
                        let clean_den = sanitize_latex_line(den);
                        out.push('(');
                        out.push_str(clean_num.trim());
                        out.push_str(" / ");
                        out.push_str(clean_den.trim());
                        out.push(')');
                        i = next2;
                        continue;
                    }
                }
            }
            if let Some(after) = ["\\text", "\\mathrm", "\\mathbf", "\\mathit"]
                .iter()
                .find_map(|w| rest.strip_prefix(w))
            {
                let offset = line.len() - after.len();
                if let Some((inner, next)) = read_brace_group(line, offset) {
                    out.push_str(&sanitize_latex_line(inner));
                    i = next;
                    continue;
                }
            }
            if let Some(after) = rest.strip_prefix("\\sqrt") {
                let offset = line.len() - after.len();
                if let Some((inner, next)) = read_brace_group(line, offset) {
                    out.push_str("sqrt(");
                    out.push_str(&sanitize_latex_line(inner));
                    out.push(')');
                    i = next;
                    continue;
                }
            }
            let replacements = [
                ("\\rightarrow", "->"),
                ("\\leftarrow", "<-"),
                ("\\times", " × "),
                ("\\cdot", " · "),
                ("\\approx", " ~ "),
                ("\\infty", "∞"),
                ("\\neq", " != "),
                ("\\geq", " >= "),
                ("\\leq", " <= "),
                ("\\to", "->"),
                ("\\ge", " >= "),
                ("\\le", " <= "),
                ("\\ne", " != "),
                ("\\log", "log"),
                ("\\max", "max"),
                ("\\min", "min"),
                ("\\gcd", "gcd"),
                ("\\lcm", "lcm"),
                ("\\bmod", " mod "),
                ("\\left", ""),
                ("\\right", ""),
                ("\\{", "{"),
                ("\\}", "}"),
            ];
            let mut matched = false;
            for (cmd, rep) in replacements {
                if rest.starts_with(cmd) {
                    out.push_str(rep);
                    i += cmd.len();
                    matched = true;
                    break;
                }
            }
            if matched {
                continue;
            }
        }
        if bytes[i] == b'^' {
            if let Some((exp, next)) = read_brace_group(line, i + 1) {
                out.push('^');
                out.push_str(&sanitize_latex_line(exp));
                i = next;
                continue;
            }
        }
        let ch = line[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    while out.contains("  ") {
        out = out.replace("  ", " ");
    }
    out
}

fn wrap_code_line(raw: &str, max_cols: usize) -> Vec<String> {
    let expanded = raw.trim_end_matches('\r').replace('\t', "  ");
    if expanded.chars().count() <= max_cols || max_cols < 24 {
        return vec![expanded];
    }

    let indent = expanded
        .bytes()
        .take_while(|&b| b == b' ')
        .count()
        .min(max_cols / 3);
    let cont_prefix = " ".repeat((indent + 2).min(max_cols / 2));

    let mut chunks = Vec::new();
    let mut current = expanded;
    let mut first = true;

    loop {
        let char_len = current.chars().count();
        if char_len <= max_cols {
            chunks.push(current);
            break;
        }
        let min_break = if first {
            indent + 8
        } else {
            cont_prefix.len() + 8
        };
        let limit_byte = current
            .char_indices()
            .nth(max_cols)
            .map_or(current.len(), |(idx, _)| idx);
        let min_byte = current
            .char_indices()
            .nth(min_break.min(max_cols.saturating_sub(4)))
            .map_or(0, |(idx, _)| idx);

        let mut split_at = None;
        for (idx, ch) in current[..limit_byte].char_indices().rev() {
            if idx < min_byte {
                break;
            }
            if ch == ' ' {
                split_at = Some(idx);
                break;
            }
            if matches!(ch, ',' | ';' | '(') && idx + 1 < limit_byte {
                split_at = Some(idx + 1);
                break;
            }
        }
        let split_byte = split_at.unwrap_or(limit_byte);
        let (head, tail) = current.split_at(split_byte);
        chunks.push(head.trim_end().to_string());
        let rest = tail.trim_start();
        if rest.is_empty() {
            break;
        }
        current = format!("{cont_prefix}{rest}");
        first = false;
    }

    chunks
}

fn split_inline_section_heading(line: &str) -> Option<(&'static str, &str)> {
    let trimmed = line.trim();
    let unbold = trimmed.trim_start_matches("**");
    for label in [
        "Diagnosis",
        "Need more info",
        "Template",
        "Approach",
        "Complexity Analysis",
        "Complexity",
        "Solution",
        "Missing information",
    ] {
        if let Some(rest) = unbold.strip_prefix(label) {
            let clean_rest = rest
                .trim_start_matches("**")
                .trim_start_matches(':')
                .trim_start_matches("**")
                .trim_start();
            if rest.starts_with(':') || rest.starts_with("**") || clean_rest.is_empty() {
                return Some((label, clean_rest));
            }
        }
    }
    None
}

fn shape_markdown_into(
    buffer: &mut Buffer,
    font: &mut FontSystem,
    sans: Family<'static>,
    line_kinds: &mut Vec<LineKind>,
    text: &str,
    code_cols: usize,
) {
    let scroll = buffer.scroll();
    line_kinds.clear();

    let body_attr = ui_attrs(font, sans, Weight::NORMAL).color(Color::rgb(
        INK_PRIMARY[0],
        INK_PRIMARY[1],
        INK_PRIMARY[2],
    ));
    let heading_attr = ui_attrs(font, sans, Weight::SEMIBOLD).color(Color::rgb(255, 255, 255));
    let bold_attr = ui_attrs(font, sans, Weight::SEMIBOLD).color(Color::rgb(255, 255, 255));
    let muted_attr = ui_attrs(font, sans, Weight::MEDIUM).color(Color::rgb(
        INK_SECONDARY[0],
        INK_SECONDARY[1],
        INK_SECONDARY[2],
    ));
    let line_num_attr = Attrs::new()
        .family(Family::Monospace)
        .color(Color::rgb(96, 106, 118));
    let inline_code_attr = Attrs::new().family(Family::Monospace).color(Color::rgb(
        WATER_CYAN[0],
        WATER_CYAN[1],
        WATER_CYAN[2],
    ));

    let mut spans: Vec<(String, Attrs<'_>)> = Vec::new();
    let mut fence: Option<usize> = None;
    let mut code_line_no: usize = 0;
    let mut need_heading_gap = false;

    for raw in text.split_inclusive('\n') {
        let has_newline = raw.ends_with('\n');
        let line = raw.strip_suffix('\n').unwrap_or(raw);
        let trimmed = line.trim();
        let ticks = trimmed.bytes().take_while(|&b| b == b'`').count();

        if let Some(open) = fence {
            if ticks >= open && ticks == trimmed.len() {
                fence = None;
                code_line_no = 0;
                continue;
            }
            if need_heading_gap {
                spans.push(("\n".to_string(), body_attr.clone()));
                line_kinds.push(LineKind::Prose);
                need_heading_gap = false;
            }
            code_line_no += 1;
            let wrapped = wrap_code_line(line, code_cols);
            let last_idx = wrapped.len().saturating_sub(1);
            for (idx, chunk) in wrapped.into_iter().enumerate() {
                line_kinds.push(LineKind::Code);
                if idx == 0 {
                    spans.push((format!("{code_line_no:>2}  "), line_num_attr.clone()));
                } else {
                    spans.push(("    ".to_string(), line_num_attr.clone()));
                }
                let chunk_newline = has_newline || idx < last_idx;
                push_code_line_spans(&chunk, chunk_newline, &mut spans);
            }
            continue;
        }

        if ticks >= 3 {
            fence = Some(ticks);
            code_line_no = 0;
            need_heading_gap = false;
            let lang = trimmed[ticks..].trim();
            let header = if lang.is_empty() {
                "code".to_string()
            } else {
                lang.to_ascii_lowercase()
            };
            line_kinds.push(LineKind::CodeHeader);
            let mut text_line = header;
            if has_newline {
                text_line.push('\n');
            }
            spans.push((text_line, muted_attr.clone()));
            continue;
        }

        if let Some(heading) = strip_heading_prefix(line) {
            line_kinds.push(LineKind::Heading);
            let mut text_line = sanitize_latex_line(heading);
            if has_newline {
                text_line.push('\n');
            }
            spans.push((text_line, heading_attr.clone()));
            need_heading_gap = has_newline;
            continue;
        }

        if let Some((heading, rest)) = split_inline_section_heading(line) {
            line_kinds.push(LineKind::Heading);
            let rest_trim = rest.trim();
            let inline_ticks = rest_trim.bytes().take_while(|&b| b == b'`').count();
            if rest.is_empty() {
                let mut text_line = format!("{heading}:");
                if has_newline {
                    text_line.push('\n');
                }
                spans.push((text_line, heading_attr.clone()));
                need_heading_gap = has_newline;
            } else if inline_ticks >= 3 {
                spans.push((format!("{heading}:\n\n"), heading_attr.clone()));
                line_kinds.push(LineKind::Prose);
                line_kinds.push(LineKind::Prose);
                fence = Some(inline_ticks);
                code_line_no = 0;
                need_heading_gap = false;
                let lang = rest_trim[inline_ticks..].trim();
                let header = if lang.is_empty() {
                    "code".to_string()
                } else {
                    lang.to_ascii_lowercase()
                };
                line_kinds.push(LineKind::CodeHeader);
                let mut text_line = header;
                if has_newline {
                    text_line.push('\n');
                }
                spans.push((text_line, muted_attr.clone()));
            } else {
                spans.push((format!("{heading}:\n\n"), heading_attr.clone()));
                line_kinds.push(LineKind::Prose);
                line_kinds.push(LineKind::Prose);
                let clean = sanitize_latex_line(rest);
                push_inline_spans(
                    &clean,
                    has_newline,
                    &body_attr,
                    &bold_attr,
                    &inline_code_attr,
                    &mut spans,
                );
                need_heading_gap = false;
            }
            continue;
        }

        if trimmed.is_empty() {
            need_heading_gap = false;
            line_kinds.push(LineKind::Prose);
            if has_newline {
                spans.push(("\n".to_string(), body_attr.clone()));
            }
            continue;
        }

        if need_heading_gap {
            spans.push(("\n".to_string(), body_attr.clone()));
            line_kinds.push(LineKind::Prose);
            need_heading_gap = false;
        }

        if let Some(bullet_body) = strip_bullet_prefix(line) {
            line_kinds.push(LineKind::Bullet);
            spans.push(("   ".to_string(), body_attr.clone()));
            let clean = sanitize_latex_line(bullet_body);
            push_inline_spans(
                &clean,
                has_newline,
                &body_attr,
                &bold_attr,
                &inline_code_attr,
                &mut spans,
            );
            continue;
        }

        line_kinds.push(LineKind::Prose);
        let clean = sanitize_latex_line(line);
        push_inline_spans(
            &clean,
            has_newline,
            &body_attr,
            &bold_attr,
            &inline_code_attr,
            &mut spans,
        );
    }

    // Bottom breathing room so scrolled code at EOF never clips half-way behind the divider.
    if !spans.is_empty() {
        spans.push(("\n ".to_string(), body_attr.clone()));
    }

    let borrowed: Vec<(&str, Attrs<'_>)> = spans
        .iter()
        .map(|(text, attrs)| (text.as_str(), attrs.clone()))
        .collect();
    buffer.set_rich_text(font, borrowed, &body_attr, Shaping::Advanced, None);
    buffer.set_scroll(scroll);
    buffer.shape_until_scroll(font, false);
}

fn draw_water_wave_bar(
    frame: &mut Canvas,
    x: f32,
    y: f32,
    width: f32,
    accent: [u8; 3],
    phase: f32,
) {
    let travel = (phase * 0.45).sin() * 0.5 + 0.5;
    let center = (0.15 + travel * 0.70).clamp(0.15, 0.85);
    let shader = LinearGradient::new(
        Point::from_xy(x, 0.0),
        Point::from_xy(x + width, 0.0),
        vec![
            GradientStop::new(0.0, SkiaColor::TRANSPARENT),
            GradientStop::new(
                (center - 0.14).max(0.02),
                SkiaColor::from_rgba8(accent[0], accent[1], accent[2], 45),
            ),
            GradientStop::new(
                center,
                SkiaColor::from_rgba8(accent[0], accent[1], accent[2], 235),
            ),
            GradientStop::new(
                (center + 0.14).min(0.98),
                SkiaColor::from_rgba8(accent[0], accent[1], accent[2], 45),
            ),
            GradientStop::new(1.0, SkiaColor::TRANSPARENT),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    );
    if let (Some(shader), Some(rect)) = (shader, SkiaRect::from_xywh(x, y, width, 2.0)) {
        frame.fill_rect(
            rect,
            &Paint {
                shader,
                ..Paint::default()
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const CONTENT_X: i32 = BX + INSET;
    const DOCK_Y: i32 = 396;
    const THUMB_Y: i32 = 403;
    use crate::config::Hotkeys;
    use crate::settings_ui::{hit_test, FLOAT_BAR_COMPACT_W, FLOAT_BAR_W};
    use crate::{encode_shot, Inference, InferenceEvent};
    use image::Rgba;
    use std::{
        path::PathBuf,
        sync::mpsc,
        time::{Duration, Instant},
    };

    fn sample_settings() -> UiSettingsSnapshot {
        UiSettingsSnapshot {
            model: "Mock".into(),
            endpoint_host: "localhost".into(),
            api_key_status: "Not set".into(),
            gnome_shortcuts: None,
            has_manual_api_key: false,
            capture_window_bounds: true,
            max_shots: 10,
            mock: true,
            font_size: 14.0,
            opacity: 0.82,
            log_to_disk: false,
            auto_hide_on_capture: true,
            cursor_cue_enabled: true,
            hover_notch_enabled: false,
            capture_capability: "SCScreenshotManager available".into(),
            gnome_stealth: None,
            hotkeys: Hotkeys::default(),
        }
    }

    #[test]
    fn offline_mock_renders_and_scrolls_with_fixed_thumbnails_and_footer() {
        let mut shots = ShotBuffer::new(1).expect("shot buffer");
        let red = encode_shot(RgbaImage::from_pixel(60, 40, Rgba([240, 20, 20, 255])))
            .expect("synthetic JPEG");
        shots.append(red, Instant::now());
        let config = serde_json::from_str(r#"{"mock":true}"#).expect("mock config");
        let inference = Inference::new(&config, PathBuf::new()).expect("offline worker");
        let (send, receive) = mpsc::channel();
        inference
            .start(shots.force_send().expect("capture"), move |event| {
                let _ = send.send(event);
            })
            .expect("start mock");
        let mut text = String::new();
        loop {
            match receive
                .recv_timeout(Duration::from_secs(3))
                .expect("mock update")
            {
                InferenceEvent::Delta(chunk) => text.push_str(&chunk),
                InferenceEvent::Finished { .. } => break,
                InferenceEvent::Failed(error) => panic!("{error}"),
            }
        }

        let footer = FooterStatus {
            shot_count: 1,
            max_shots: 10,
            model: "Mock".into(),
            finished: Some((Duration::from_millis(120), None)),
            click_through: true,
            has_code: true,
        };
        let settings = sample_settings();
        let mut renderer = PanelRenderer::new(28.0, 0.82).expect("renderer");
        let waiting = renderer
            .render_frame(&PanelRenderFrame {
                text: "Waiting for inference…",
                shots: &shots,
                footer: &footer,
                activity: HudActivity::Inferring,
                phase: 1.2,
                reveal: 1.0,
                view_mode: ViewMode::Solver,
                settings_pane: SettingsPane::General,
                settings: &settings,
                menu_open: false,
                menu_reveal: 0.0,
                hover: None,
                saved_flash: false,
                copied_flash: false,
                toast_activity: None,
            })
            .expect("waiting frame");
        let first = renderer
            .render_frame(&PanelRenderFrame {
                text: &text,
                shots: &shots,
                footer: &footer,
                activity: HudActivity::Done,
                phase: 0.0,
                reveal: 1.0,
                view_mode: ViewMode::Solver,
                settings_pane: SettingsPane::General,
                settings: &settings,
                menu_open: false,
                menu_reveal: 0.0,
                hover: None,
                saved_flash: false,
                copied_flash: false,
                toast_activity: None,
            })
            .expect("first mock frame");
        assert_ne!(
            first.get_pixel(CANVAS_W / 2, 2),
            waiting.get_pixel(CANVAS_W / 2, 2)
        );
        assert_eq!(first.get_pixel(2, 24).0[3], 0);
        assert_eq!(first.get_pixel(BX as u32 + 6, CANVAS_H / 2).0[3], 209);
        assert!(renderer.scroll(220.0));
        let scrolled = renderer
            .render_frame(&PanelRenderFrame {
                text: &text,
                shots: &shots,
                footer: &footer,
                activity: HudActivity::Done,
                phase: 0.0,
                reveal: 1.0,
                view_mode: ViewMode::Solver,
                settings_pane: SettingsPane::General,
                settings: &settings,
                menu_open: false,
                menu_reveal: 0.0,
                hover: None,
                saved_flash: false,
                copied_flash: false,
                toast_activity: None,
            })
            .expect("scrolled mock frame");
        let fixed = ((DOCK_Y as u32 + 2) * CANVAS_W * 4) as usize;
        assert_ne!(first.as_raw()[..fixed], scrolled.as_raw()[..fixed]);
        assert_eq!(first.as_raw()[fixed..], scrolled.as_raw()[fixed..]);
        assert!(
            scrolled
                .get_pixel(CONTENT_X as u32 + 21, THUMB_Y as u32 + 14)
                .0[0]
                > 200
        );

        let blue = encode_shot(RgbaImage::from_pixel(60, 40, Rgba([20, 20, 240, 255])))
            .expect("synthetic JPEG");
        shots.append(blue, Instant::now());
        let new = renderer
            .render_frame(&PanelRenderFrame {
                text: &text,
                shots: &shots,
                footer: &footer,
                activity: HudActivity::Done,
                phase: 0.0,
                reveal: 1.0,
                view_mode: ViewMode::Solver,
                settings_pane: SettingsPane::General,
                settings: &settings,
                menu_open: false,
                menu_reveal: 0.0,
                hover: None,
                saved_flash: false,
                copied_flash: false,
                toast_activity: None,
            })
            .expect("after eviction");
        assert_eq!(renderer.thumbnails.len(), 1);
        assert!(new.get_pixel(CONTENT_X as u32 + 21, THUMB_Y as u32 + 14).0[2] > 200);

        // Settings view & Morph Menu render and hit-test cleanly.
        let settings_frame = renderer
            .render_frame(&PanelRenderFrame {
                text: &text,
                shots: &shots,
                footer: &footer,
                activity: HudActivity::Done,
                phase: 0.0,
                reveal: 1.0,
                view_mode: ViewMode::Settings,
                settings_pane: SettingsPane::Shortcuts,
                settings: &settings,
                menu_open: false,
                menu_reveal: 0.0,
                hover: Some((40.0, 60.0)),
                saved_flash: true,
                copied_flash: false,
                toast_activity: None,
            })
            .expect("settings frame");
        assert_eq!(settings_frame.width(), CANVAS_W);
        assert_eq!(
            hit_test(
                ViewMode::Solver,
                SettingsPane::General,
                false,
                (CONTENT_X + CONTENT_WIDTH as i32 - 12) as f32,
                20.0
            ),
            Some(PanelHit::SendNow)
        );
        assert_eq!(
            hit_test(
                ViewMode::Solver,
                SettingsPane::General,
                false,
                (BX + 26) as f32,
                450.0
            ),
            Some(PanelHit::Hide)
        );

        let mut retina = PanelRenderer::with_scale(28.0, 0.82, 2.0).expect("retina renderer");
        let morphed = retina
            .render_morph_frame(
                &PanelRenderFrame {
                    text: &text,
                    shots: &shots,
                    footer: &footer,
                    activity: HudActivity::Done,
                    phase: 0.0,
                    reveal: 0.65,
                    view_mode: ViewMode::Solver,
                    settings_pane: SettingsPane::General,
                    settings: &settings,
                    menu_open: false,
                    menu_reveal: 0.0,
                    hover: None,
                    saved_flash: false,
                    copied_flash: false,
                    toast_activity: None,
                },
                Some((304.0, 220.0)),
            )
            .expect("retina morph frame");
        assert_eq!(morphed.width(), CANVAS_W * 2);
        assert_eq!(morphed.height(), CANVAS_H * 2);
        // Outside the 220pt tall morphed shell stays transparent while inside center renders opaque glass.
        assert_eq!(morphed.get_pixel(CANVAS_W, 600).0[3], 0);
        assert!(morphed.get_pixel(CANVAS_W, 200).0[3] > 180);

        // Floating left-half mode resizes cleanly, places dark canvas inside margins, and syntax-highlights code.
        retina.set_viewport(720, 880, true);
        let float_img = retina
            .render_morph_frame(
                &PanelRenderFrame {
                    text: "## Solution\n\n- Use a min heap.\n\n```python\nclass Solution:\n    # helper comment\n    def solve(self) -> int:\n        return 42\n```\n",
                    shots: &shots,
                    footer: &footer,
                    activity: HudActivity::Done,
                    phase: 0.0,
                    reveal: 1.0,
                    view_mode: ViewMode::Solver,
                    settings_pane: SettingsPane::General,
                    settings: &settings,
                    menu_open: false,
                    menu_reveal: 0.0,
                    hover: None,
                    saved_flash: false,
                    copied_flash: false,
                    toast_activity: None,
                },
                None,
            )
            .expect("floating left-half frame");
        assert_eq!(float_img.width(), 720 * 2);
        assert_eq!(float_img.height(), 880 * 2);
        assert!(float_img.get_pixel(100, 100).0[3] > 180);

        // Top-center floating bar without notch ears: screenshots stack above bar, answer grows below.
        let mut float_renderer =
            PanelRenderer::with_scale(14.0, 0.88, 2.0).expect("float renderer");
        let empty_shots = ShotBuffer::new(5).expect("empty buffer");
        let idle_layout = float_renderer.measure_floating_layout(
            "",
            0,
            false,
            false,
            false,
            false,
            ViewMode::Solver,
            false,
            800,
        );
        assert_eq!(idle_layout.canvas_w, FLOAT_BAR_COMPACT_W as u32);
        assert_eq!(idle_layout.canvas_h, FLOAT_BAR_H as u32);
        assert_eq!(idle_layout.bar_y, 0);
        assert!(idle_layout.tray.is_none());

        let toast_layout = float_renderer.measure_floating_layout(
            "",
            0,
            false,
            false,
            false,
            true,
            ViewMode::Solver,
            false,
            800,
        );
        assert!(toast_layout.tray.is_none());
        assert_eq!(
            toast_layout.canvas_h,
            (FLOAT_BAR_H + FLOAT_BAR_GAP + 30) as u32
        );
        let idle_img = float_renderer
            .render_floating_premultiplied(
                &PanelRenderFrame {
                    text: "",
                    shots: &empty_shots,
                    footer: &footer,
                    activity: HudActivity::Done,
                    phase: 0.0,
                    reveal: 1.0,
                    view_mode: ViewMode::Solver,
                    settings_pane: SettingsPane::General,
                    settings: &settings,
                    menu_open: false,
                    menu_reveal: 0.0,
                    hover: None,
                    saved_flash: false,
                    copied_flash: false,
                    toast_activity: None,
                },
                toast_layout,
                false,
                Some("Started over · Cleared"),
            )
            .expect("floating bar with toast img");
        assert_eq!(idle_img.width(), FLOAT_BAR_COMPACT_W as u32 * 2);
        assert_eq!(idle_img.height(), toast_layout.canvas_h * 2);

        let shot_layout = float_renderer.measure_floating_layout(
            "",
            1,
            false,
            false,
            false,
            false,
            ViewMode::Solver,
            false,
            800,
        );
        assert_eq!(shot_layout.canvas_w, FLOAT_BAR_W as u32);
        assert_eq!(shot_layout.bar_y, FLOAT_SHOTS_ROW_H);
        assert_eq!(
            shot_layout.canvas_h,
            (FLOAT_SHOTS_ROW_H + FLOAT_BAR_H) as u32
        );
        assert!(shot_layout.tray.is_none());

        let clean_math = sanitize_latex_line(
            "$$\\text{count}(x) = \\frac{x}{a} + \\frac{x}{b} - \\frac{x}{\\text{lcm}(a, b)}$$ for $2 \\times 10^{9}$ and $x \\ge n$",
        );
        assert!(!clean_math.contains('$'));
        assert!(!clean_math.contains('\\'));
        assert!(clean_math.contains("(x / a)"));
        assert!(clean_math.contains("× 10^9"));
        assert!(clean_math.contains(">="));

        let wrapped = wrap_code_line(
            "  long long count(long long x, long long a, long long b, long long c, long long d) {",
            46,
        );
        assert!(wrapped.len() >= 2);
        assert!(wrapped.iter().all(|chunk| chunk.chars().count() <= 46));
        assert!(wrapped[1].starts_with("    "));
        assert_eq!(
            split_inline_section_heading("Approach:\n".trim()),
            Some(("Approach", ""))
        );
        assert_eq!(
            split_inline_section_heading("**Approach:** Use binary search"),
            Some(("Approach", "Use binary search"))
        );

        let mut inline_fence_renderer =
            PanelRenderer::new(14.0, 0.85).expect("inline fence renderer");
        inline_fence_renderer
            .relayout_text("Solution: ```cpp\nint solve() {\n  return 1;\n}\n```\n");
        assert!(inline_fence_renderer
            .line_kinds
            .contains(&LineKind::CodeHeader));
        assert!(
            inline_fence_renderer
                .line_kinds
                .iter()
                .filter(|&&k| k == LineKind::Code)
                .count()
                == 3
        );

        let short_layout = float_renderer.measure_floating_layout(
            "```python\ndef f(x):\n    return x\n```\n",
            1,
            true,
            true,
            false,
            false,
            ViewMode::Solver,
            false,
            800,
        );
        let long_layout = float_renderer.measure_floating_layout(
            "```python\ndef f(x):\n    a = x + 1\n    b = a * 2\n    c = b - 3\n    d = c + 4\n    e = d * 5\n    return e\n```\n",
            1,
            false,
            true,
            false,
            false,
            ViewMode::Solver,
            false,
            800,
        );
        assert!(long_layout.canvas_h > short_layout.canvas_h);
        let rendered_float = float_renderer
            .render_floating_premultiplied(
                &PanelRenderFrame {
                    text: "```python\ndef f(x):\n    return x\n```\n",
                    shots: &shots,
                    footer: &footer,
                    activity: HudActivity::Done,
                    phase: 0.0,
                    reveal: 1.0,
                    view_mode: ViewMode::Solver,
                    settings_pane: SettingsPane::General,
                    settings: &settings,
                    menu_open: false,
                    menu_reveal: 0.0,
                    hover: None,
                    saved_flash: false,
                    copied_flash: false,
                    toast_activity: None,
                },
                long_layout,
                true,
                None,
            )
            .expect("floating tray img");
        assert_eq!(rendered_float.width(), long_layout.canvas_w * 2);
        assert_eq!(rendered_float.height(), long_layout.canvas_h * 2);
        assert_eq!(
            rendered_float
                .get_pixel(long_layout.canvas_w, (FLOAT_SHOT_H + 4) * 2)
                .0[3],
            0
        );
        assert_eq!(
            rendered_float
                .get_pixel(
                    long_layout.canvas_w,
                    (long_layout.bar_y as u32 + FLOAT_BAR_H as u32 + 2) * 2,
                )
                .0[3],
            0
        );
        let bar_rect = floating_bar_rect(long_layout.canvas_w, long_layout.bar_y);
        assert_eq!(bar_rect.x, long_layout.tray.expect("tray box").bx);
        assert_eq!(
            crate::floating_hit_test(
                long_layout.canvas_w,
                long_layout.bar_y,
                long_layout.tray,
                ViewMode::Solver,
                SettingsPane::General,
                false,
                (bar_rect.x + 40) as f32,
                20.0,
                1,
                false,
            ),
            Some(PanelHit::PreviewShot(0))
        );
        assert_eq!(
            crate::floating_hit_test(
                long_layout.canvas_w,
                long_layout.bar_y,
                long_layout.tray,
                ViewMode::Solver,
                SettingsPane::General,
                false,
                (bar_rect.x + 40) as f32,
                (long_layout.bar_y + 18) as f32,
                1,
                false,
            ),
            Some(PanelHit::CaptureShot)
        );

        let loading_layout = float_renderer.measure_floating_layout(
            "Waiting for inference…",
            1,
            true,
            false,
            false,
            false,
            ViewMode::Solver,
            false,
            800,
        );
        assert!(loading_layout.tray.is_some());
        let loading_img = float_renderer
            .render_floating_premultiplied(
                &PanelRenderFrame {
                    text: "Waiting for inference…",
                    shots: &shots,
                    footer: &footer,
                    activity: HudActivity::Inferring,
                    phase: 1.2,
                    reveal: 1.0,
                    view_mode: ViewMode::Solver,
                    settings_pane: SettingsPane::General,
                    settings: &settings,
                    menu_open: false,
                    menu_reveal: 0.0,
                    hover: None,
                    saved_flash: false,
                    copied_flash: false,
                    toast_activity: None,
                },
                loading_layout,
                false,
                Some("Analyzing 1/5"),
            )
            .expect("floating loading cue frame");
        assert_eq!(loading_img.width(), FLOAT_TRAY_W as u32 * 2);
        assert_eq!(loading_img.height(), loading_layout.canvas_h * 2);

        assert_eq!(
            crate::floating_hit_test_with_action(
                loading_layout.canvas_w,
                loading_layout.bar_y,
                loading_layout.tray,
                ViewMode::Solver,
                SettingsPane::General,
                false,
                460.0,
                (loading_layout.bar_y + 18) as f32,
                1,
                FloatingBarAction::Cancel,
            ),
            Some(PanelHit::CancelInference)
        );
        let copied_img = float_renderer
            .render_floating_premultiplied(
                &PanelRenderFrame {
                    text: "```python\ndef f(x):\n    return x\n```\n",
                    shots: &shots,
                    footer: &footer,
                    activity: HudActivity::Done,
                    phase: 0.0,
                    reveal: 1.0,
                    view_mode: ViewMode::Solver,
                    settings_pane: SettingsPane::General,
                    settings: &settings,
                    menu_open: false,
                    menu_reveal: 0.0,
                    hover: None,
                    saved_flash: false,
                    copied_flash: true,
                    toast_activity: None,
                },
                long_layout,
                true,
                None,
            )
            .expect("copied flash tray img");
        let pbox = long_layout.tray.expect("tray box");
        let copy_x = ((pbox.bx + pbox.w - 24 - 120) * 2) as u32;
        let copy_y = ((pbox.footer_y + 8) * 2) as u32;
        assert_ne!(
            copied_img.get_pixel(copy_x, copy_y),
            rendered_float.get_pixel(copy_x, copy_y)
        );

        let err_layout = float_renderer.measure_floating_layout(
            "Inference timed out after 30 seconds",
            1,
            false,
            true,
            true,
            false,
            ViewMode::Solver,
            false,
            800,
        );
        assert!(err_layout.tray.is_some());
        assert_eq!(
            crate::floating_hit_test(
                err_layout.canvas_w,
                err_layout.bar_y,
                err_layout.tray,
                ViewMode::Solver,
                SettingsPane::General,
                false,
                460.0,
                (err_layout.bar_y + 18) as f32,
                1,
                true,
            ),
            Some(PanelHit::SendNow)
        );

        let settings_win = float_renderer
            .render_settings_window_premultiplied(
                SettingsPane::General,
                &settings,
                Some((780.0, 32.0)),
                true,
                None,
            )
            .expect("dedicated settings window");
        assert_eq!(settings_win.width(), SETTINGS_WIN_W * 2);
        assert_eq!(settings_win.height(), SETTINGS_WIN_H * 2);
        assert_eq!(
            crate::settings_window_hit_test(SettingsPane::General, 785.0, 34.0),
            Some(PanelHit::CloseSettings)
        );
        assert_eq!(
            crate::settings_window_hit_test(SettingsPane::General, 40.0, 508.0),
            Some(PanelHit::MenuQuit)
        );
        assert_eq!(
            crate::settings_window_hit_test(SettingsPane::General, 40.0, 102.0),
            Some(PanelHit::SettingsTab(SettingsPane::Appearance))
        );
        assert_eq!(
            crate::settings_window_hit_test(SettingsPane::General, 650.0, 315.0),
            Some(PanelHit::SetProviderOpenAi)
        );
        assert_eq!(
            crate::settings_window_hit_test(SettingsPane::General, 740.0, 315.0),
            Some(PanelHit::SetProviderGemini)
        );
        assert_eq!(
            crate::settings_window_hit_test(SettingsPane::General, 740.0, 450.0),
            Some(PanelHit::PasteApiKey)
        );
        assert_eq!(
            crate::settings_window_hit_test(SettingsPane::General, 660.0, 450.0),
            Some(PanelHit::ClearApiKey)
        );

        let mut ghost_renderer =
            PanelRenderer::with_scale(13.5, crate::MIN_OPACITY, 2.0).expect("ghost renderer");
        let ghost_settings_snapshot = UiSettingsSnapshot {
            opacity: crate::MIN_OPACITY,
            ..settings.clone()
        };
        let ghost_win = ghost_renderer
            .render_settings_window_premultiplied(
                SettingsPane::Appearance,
                &ghost_settings_snapshot,
                None,
                false,
                None,
            )
            .expect("ghost settings window");
        let sidebar_bg = ghost_win.get_pixel(40, 460);
        assert!(
            sidebar_bg[3] <= 24,
            "expected transparent settings glass alpha <= 24 at MIN_OPACITY, got {}",
            sidebar_bg[3]
        );

        let ghost_bar = ghost_renderer
            .render_floating_premultiplied(
                &PanelRenderFrame {
                    text: "",
                    shots: &shots,
                    footer: &footer,
                    activity: HudActivity::Idle,
                    phase: 0.0,
                    reveal: 1.0,
                    view_mode: ViewMode::Solver,
                    settings_pane: SettingsPane::General,
                    settings: &ghost_settings_snapshot,
                    menu_open: false,
                    menu_reveal: 0.0,
                    hover: None,
                    saved_flash: false,
                    copied_flash: false,
                    toast_activity: None,
                },
                long_layout,
                true,
                None,
            )
            .expect("ghost floating overlay");
        let bar_bg = ghost_bar.get_pixel(24, (long_layout.bar_y * 2 + 44) as u32);
        assert!(
            bar_bg[3] <= 24,
            "expected transparent floating bar alpha <= 24 at MIN_OPACITY, got {}",
            bar_bg[3]
        );
    }
}
