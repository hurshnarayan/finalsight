use std::sync::{Arc, Weak};
use std::time::Duration;

use cosmic_text::{
    Attrs, Buffer, Color, Family, FontSystem, Metrics, Scroll, Shaping, SwashCache, Weight,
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
    draw_morph_menu, draw_settings_view, hover_in, solver_bottom_buttons, solver_header_buttons,
    solver_top_pill_tint, water_chip_tint, PanelHit, SettingsPane, TextPainter, UiSettingsSnapshot,
    ViewMode,
};
use crate::swirl::draw_static_dot_grid;
use crate::theme::{
    draw_buffer_glyphs, draw_hairline, draw_vertical_hairline, fill_rounded_rect, normalize_scale,
    resolve_sans_family, set_scaled_metrics, set_scaled_size, stroke_rounded_rect, Canvas,
    CARD_BORDER, CARD_HEADER, CARD_SURFACE, FOOTER_BAND_TINT, GLASS_TINT, HEADER_BAND_TINT,
    INK_CODE, INK_FAINT, INK_PRIMARY, INK_SECONDARY, KEYCAP_SURFACE, THUMB_BG, WATER_CYAN,
    WATER_MINT,
};
use crate::{Error, Rect, Result, RgbaImage, ShotBuffer};

const BX: i32 = EAR_SIZE as i32;
const BODY_W: u32 = EXPANDED_WIDTH as u32;
const BODY_H: u32 = EXPANDED_HEIGHT as u32;
const CANVAS_W: u32 = BODY_W + (EAR_SIZE as u32) * 2;
const CANVAS_H: u32 = BODY_H + 2;
const INSET: i32 = 18;
const CONTENT_X: i32 = BX + INSET;
const CONTENT_WIDTH: u32 = BODY_W - INSET as u32 * 2;
const TOP_ROW_Y: i32 = 8;
const BODY_TOP: i32 = 46;
const BODY_HEIGHT: u32 = 342;
const DOCK_Y: i32 = 396;
const THUMB_Y: i32 = 403;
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
    font_size: f32,
    opacity: u8,
    scale: f32,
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
            font_size,
            opacity: (opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
            scale,
        })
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
        set_scaled_size(
            &mut self.body,
            &mut self.font,
            CONTENT_WIDTH as f32,
            BODY_HEIGHT as f32,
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
        let old = self.body.scroll();
        let mut scroll = old;
        scroll.vertical += delta.clamp(-(BODY_H as f32), BODY_H as f32) * self.scale;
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
        self.render_morph_canvas(spec, morph_size)?
            .into_image("Invalid overlay frame")
    }

    /// Render a native premultiplied-alpha frame for zero-division Quartz uploads on macOS.
    pub fn render_morph_frame_premultiplied(
        &mut self,
        spec: &PanelRenderFrame<'_>,
        morph_size: Option<(f32, f32)>,
    ) -> Result<RgbaImage> {
        self.render_morph_canvas(spec, morph_size)?
            .into_premultiplied_image("Invalid overlay frame")
    }

    fn render_morph_canvas(
        &mut self,
        spec: &PanelRenderFrame<'_>,
        morph_size: Option<(f32, f32)>,
    ) -> Result<Canvas> {
        if self.glyphs.image_cache.len() > 4096 {
            self.glyphs.image_cache.clear();
        }

        let mut frame = Canvas::new(CANVAS_W, CANVAS_H, self.scale)
            .ok_or_else(|| Error::new("Could not allocate overlay frame"))?;
        let accent = spec.activity.accent();
        let reveal = spec.reveal.clamp(0.0, 1.0);
        let tide_shift = ((1.0 - reveal) * -10.0).round() as i32;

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

        // 1. Notch-attached smoked charcoal-slate glass shell with 12x12 concave ears & bottom r=22.
        let body_rgba = [GLASS_TINT[0], GLASS_TINT[1], GLASS_TINT[2], self.opacity];
        if let Some(shell) = draw_notch_shell(
            &mut frame,
            BX as f32,
            0.0,
            BODY_W as f32,
            BODY_H as f32,
            22.0,
            true,
            body_rgba,
        ) {
            if spec.view_mode == ViewMode::Solver {
                let mist_color = if spec.activity.is_processing() {
                    [accent[0], accent[1], accent[2], 32]
                } else {
                    [58, 86, 92, 34]
                };
                if let Some(glow) = RadialGradient::new(
                    Point::from_xy(BX as f32 + BODY_W as f32 * 0.5, BODY_H as f32 - 84.0),
                    Point::from_xy(BX as f32 + BODY_W as f32 * 0.5, BODY_H as f32 - 84.0),
                    250.0,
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
                draw_settings_view(
                    &mut frame,
                    &mut tp,
                    spec.settings_pane,
                    spec.settings,
                    self.opacity.max(225),
                    spec.hover,
                    spec.saved_flash,
                );
            }
            ViewMode::Solver => {
                // Lighter frosted slate header band + subtle bottom divider.
                fill_rounded_rect(
                    &mut frame,
                    Rect {
                        x: BX + 1,
                        y: 1,
                        width: BODY_W - 2,
                        height: 41,
                    },
                    2.0,
                    [
                        HEADER_BAND_TINT[0],
                        HEADER_BAND_TINT[1],
                        HEADER_BAND_TINT[2],
                        self.opacity.min(188),
                    ],
                );
                draw_hairline(
                    &mut frame,
                    (BX + 1) as f32,
                    42.0,
                    (BODY_W - 2) as f32,
                    [255, 255, 255, 22],
                );

                // Darker smoked footer band aligned to bottom rounded shell.
                draw_bottom_band(
                    &mut frame,
                    BX + 1,
                    433,
                    BODY_W - 2,
                    BODY_H - 434,
                    21.0,
                    [
                        FOOTER_BAND_TINT[0],
                        FOOTER_BAND_TINT[1],
                        FOOTER_BAND_TINT[2],
                        self.opacity.saturating_add(14).min(242),
                    ],
                );
                draw_hairline(
                    &mut frame,
                    (BX + 1) as f32,
                    432.0,
                    (BODY_W - 2) as f32,
                    [255, 255, 255, 18],
                );

                if spec.text != self.text {
                    self.relayout_text(spec.text);
                }

                if spec.activity.is_processing() {
                    draw_water_wave_bar(&mut frame, accent, spec.phase);
                } else if text_is_waiting_stub(spec.text) {
                    draw_static_dot_grid(&mut frame, 18.0, 0.85, 8);
                }

                self.draw_top_chrome(
                    &mut frame,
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
                        spec.shots.shots().len(),
                        spec.activity,
                        spec.phase,
                        tide_shift,
                    );
                } else {
                    self.draw_body_decorations(&mut frame, accent, tide_shift);
                    draw_buffer_glyphs(
                        &mut frame,
                        &self.body,
                        &mut self.font,
                        &mut self.glyphs,
                        Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
                        Rect {
                            x: CONTENT_X,
                            y: BODY_TOP + tide_shift,
                            width: CONTENT_WIDTH,
                            height: BODY_HEIGHT,
                        },
                    );
                }

                draw_hairline(
                    &mut frame,
                    CONTENT_X as f32,
                    DOCK_Y as f32,
                    CONTENT_WIDTH as f32,
                    [255, 255, 255, 20],
                );

                self.update_thumbnails(spec.shots);
                let thumb_count = self.thumbnails.len();
                for index in 0..thumb_count {
                    let x = CONTENT_X + index as i32 * (THUMB_WIDTH as i32 + 6);
                    let tile = Rect {
                        x,
                        y: THUMB_Y,
                        width: THUMB_WIDTH,
                        height: THUMB_HEIGHT,
                    };
                    let tile_hovered = hover_in(tile, spec.hover);
                    fill_rounded_rect(&mut frame, tile, 7.0, THUMB_BG);
                    if let Some(pixmap) = &self.thumbnails[index].1 {
                        let px = x as f32
                            + (THUMB_WIDTH as f32 - pixmap.width() as f32 / self.scale) * 0.5;
                        let py = THUMB_Y as f32
                            + (THUMB_HEIGHT as f32 - pixmap.height() as f32 / self.scale) * 0.5;
                        frame.draw_pixmap_at(px, py, pixmap.as_ref());
                    }
                    let border_color = if tile_hovered {
                        [WATER_CYAN[0], WATER_CYAN[1], WATER_CYAN[2], 235]
                    } else if index + 1 == thumb_count {
                        [WATER_CYAN[0], WATER_CYAN[1], WATER_CYAN[2], 150]
                    } else {
                        CARD_BORDER
                    };
                    stroke_rounded_rect(&mut frame, tile, 7.0, 1.0, border_color);

                    let badge = Rect {
                        x: x + 3,
                        y: THUMB_Y + 3,
                        width: 14,
                        height: 12,
                    };
                    fill_rounded_rect(&mut frame, badge, 4.0, [10, 12, 18, 212]);
                    self.draw_compact_label(
                        &mut frame,
                        &(index + 1).to_string(),
                        Rect {
                            x: badge.x + 3,
                            y: badge.y - 1,
                            width: 12,
                            height: 13,
                        },
                        Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
                        Weight::SEMIBOLD,
                    );

                    // Per-shot top-right delete button (`X`) inside thumbnail corner.
                    let del_rect = Rect {
                        x: x + THUMB_WIDTH as i32 - 14,
                        y: THUMB_Y + 1,
                        width: 13,
                        height: 13,
                    };
                    let del_hover = hover_in(del_rect, spec.hover);
                    fill_rounded_rect(
                        &mut frame,
                        del_rect,
                        6.5,
                        if del_hover {
                            [232, 114, 118, 235]
                        } else {
                            [14, 17, 20, 210]
                        },
                    );
                    draw_icon(
                        &mut frame,
                        Icon::X,
                        (del_rect.x + 3) as f32,
                        (del_rect.y + 3) as f32,
                        7.0,
                        [INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2], 245],
                    );
                }

                self.draw_footer(&mut frame, spec.footer, spec.activity, spec.hover);

                if spec.menu_open || spec.menu_reveal > 0.02 {
                    let mut tp = TextPainter {
                        font: &mut self.font,
                        glyphs: &mut self.glyphs,
                        label: &mut self.label,
                        sans: self.sans,
                        scale: self.scale,
                    };
                    draw_morph_menu(
                        &mut frame,
                        &mut tp,
                        spec.settings,
                        spec.menu_reveal,
                        spec.hover,
                    );
                }
            }
        }

        if let Some((mw, mh)) = morph_size {
            let w = mw.clamp(76.0, BODY_W as f32);
            let h = mh.clamp(20.0, BODY_H as f32);
            if (w - BODY_W as f32).abs() > 1.5 || (h - BODY_H as f32).abs() > 1.5 {
                let bx = (CANVAS_W as f32 - w) * 0.5;
                let radius = (15.0 + (h / BODY_H as f32) * 7.0).min(22.0);
                let (body, ear_l, ear_r) = notch_silhouette_paths(bx, 0.0, w, h, radius, w > 110.0);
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

        Ok(frame)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_top_chrome(
        &mut self,
        frame: &mut Canvas,
        footer: &FooterStatus,
        activity: HudActivity,
        phase: f32,
        tide_shift: i32,
        _menu_open: bool,
        hover: Option<(f32, f32)>,
    ) {
        let y = TOP_ROW_Y + tide_shift;
        let accent = activity.accent();

        let shots_pill = Rect {
            x: CONTENT_X,
            y,
            width: 56,
            height: 26,
        };
        fill_rounded_rect(frame, shots_pill, 13.0, [255, 255, 255, 18]);
        stroke_rounded_rect(frame, shots_pill, 13.0, 1.0, [255, 255, 255, 28]);
        draw_icon(
            frame,
            Icon::Camera,
            (shots_pill.x + 8) as f32,
            (shots_pill.y + 7) as f32,
            12.0,
            [WATER_CYAN[0], WATER_CYAN[1], WATER_CYAN[2], 235],
        );
        self.draw_compact_label(
            frame,
            &format!("{}/{}", footer.shot_count, footer.max_shots),
            Rect {
                x: shots_pill.x + 23,
                y: shots_pill.y + 5,
                width: 30,
                height: 16,
            },
            Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
            Weight::MEDIUM,
        );

        let status_pill = Rect {
            x: shots_pill.x + 62,
            y,
            width: 98,
            height: 26,
        };
        fill_rounded_rect(frame, status_pill, 13.0, [255, 255, 255, 16]);
        stroke_rounded_rect(
            frame,
            status_pill,
            13.0,
            1.0,
            if activity.is_processing() {
                [accent[0], accent[1], accent[2], 96]
            } else {
                [255, 255, 255, 24]
            },
        );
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
                (status_pill.x + 11) as f32,
                (status_pill.y + 13) as f32,
                phase,
                false,
                1.0,
            );
            self.draw_compact_label(
                frame,
                status_word,
                Rect {
                    x: status_pill.x + 36,
                    y: status_pill.y + 5,
                    width: 60,
                    height: 16,
                },
                Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
                Weight::MEDIUM,
            );
        } else {
            draw_icon(
                frame,
                activity.icon(),
                (status_pill.x + 9) as f32,
                (status_pill.y + 7) as f32,
                12.0,
                [accent[0], accent[1], accent[2], 235],
            );
            self.draw_compact_label(
                frame,
                status_word,
                Rect {
                    x: status_pill.x + 25,
                    y: status_pill.y + 5,
                    width: 68,
                    height: 16,
                },
                Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
                Weight::MEDIUM,
            );
        }

        // Model + timing metadata cleanly spaced between status pill and action pills.
        let meta_text = match footer.finished {
            Some((elapsed, _)) => format!("{}  {:.1}s", footer.model, elapsed.as_secs_f64()),
            None => footer.model.clone(),
        };
        self.draw_compact_label(
            frame,
            &meta_text,
            Rect {
                x: status_pill.x + 104,
                y: y + 5,
                width: 96,
                height: 16,
            },
            Color::rgb(INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2]),
            Weight::MEDIUM,
        );

        // Right wing: Collapse (`Minimize`), prominent labelled `Copy` pill, and `Send` pill.
        for (hit, mut rect) in solver_header_buttons() {
            rect.y += tide_shift;
            let hovered = hover_in(rect, hover);
            if hit == PanelHit::Copy {
                let copied = activity == HudActivity::Copied;
                let (bg, border, icon, label, ink) = if copied {
                    (
                        [32, 62, 49, 240],
                        [WATER_MINT[0], WATER_MINT[1], WATER_MINT[2], 220],
                        Icon::Check,
                        "Copied",
                        WATER_MINT,
                    )
                } else if footer.has_code {
                    (
                        if hovered {
                            [46, 70, 78, 245]
                        } else {
                            [34, 54, 61, 238]
                        },
                        [WATER_CYAN[0], WATER_CYAN[1], WATER_CYAN[2], 195],
                        Icon::Copy,
                        "Copy",
                        INK_PRIMARY,
                    )
                } else {
                    let (b, br) = solver_top_pill_tint(hovered, false);
                    (b, br, Icon::Copy, "Copy", INK_SECONDARY)
                };
                fill_rounded_rect(frame, rect, 8.0, bg);
                stroke_rounded_rect(frame, rect, 8.0, 1.0, border);
                draw_icon(
                    frame,
                    icon,
                    (rect.x + 9) as f32,
                    (rect.y + 6) as f32,
                    13.0,
                    [ink[0], ink[1], ink[2], 245],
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
                    Weight::SEMIBOLD,
                );
                continue;
            }
            if hit == PanelHit::SendNow {
                let ready = footer.shot_count > 0 && !activity.is_processing();
                let active = activity.is_processing();
                let (bg, border, label, ink) = if active {
                    (
                        [44, 66, 76, 245],
                        [WATER_CYAN[0], WATER_CYAN[1], WATER_CYAN[2], 225],
                        "Sending",
                        WATER_CYAN,
                    )
                } else if ready {
                    (
                        if hovered {
                            [46, 76, 86, 245]
                        } else {
                            [34, 60, 68, 240]
                        },
                        [WATER_CYAN[0], WATER_CYAN[1], WATER_CYAN[2], 210],
                        "Send",
                        INK_PRIMARY,
                    )
                } else {
                    let (b, br) = solver_top_pill_tint(hovered, false);
                    (b, br, "Send", INK_SECONDARY)
                };
                fill_rounded_rect(frame, rect, 8.0, bg);
                stroke_rounded_rect(frame, rect, 8.0, 1.0, border);
                draw_icon(
                    frame,
                    Icon::Zap,
                    (rect.x + 9) as f32,
                    (rect.y + 6) as f32,
                    13.0,
                    [ink[0], ink[1], ink[2], 245],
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
                    Weight::SEMIBOLD,
                );
                continue;
            }
            if hit == PanelHit::Collapse {
                let (bg, border) = solver_top_pill_tint(hovered, false);
                fill_rounded_rect(frame, rect, 8.0, bg);
                stroke_rounded_rect(frame, rect, 8.0, 1.0, border);
                draw_icon(
                    frame,
                    Icon::Minimize,
                    (rect.x + 6) as f32,
                    (rect.y + 6) as f32,
                    14.0,
                    [INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2], 210],
                );
            }
        }
    }

    fn draw_processing_stage(
        &mut self,
        frame: &mut Canvas,
        shot_count: usize,
        activity: HudActivity,
        phase: f32,
        tide_shift: i32,
    ) {
        let stage = Rect {
            x: CONTENT_X,
            y: BODY_TOP + tide_shift,
            width: CONTENT_WIDTH,
            height: BODY_HEIGHT - 8,
        };
        fill_rounded_rect(frame, stage, 14.0, [255, 255, 255, 9]);
        stroke_rounded_rect(frame, stage, 14.0, 1.0, [228, 236, 255, 56]);

        let top_text = match activity {
            HudActivity::Capturing => "Capturing display frame".to_string(),
            HudActivity::Waiting => format!("Settling {shot_count} captured shots"),
            _ => format!("Analyzing {shot_count} shots for C++17 solution"),
        };
        self.draw_compact_label(
            frame,
            &top_text,
            Rect {
                x: stage.x + 14,
                y: stage.y + 12,
                width: stage.width - 28,
                height: 18,
            },
            Color::rgba(228, 236, 255, 195),
            Weight::NORMAL,
        );

        let badge = Rect {
            x: stage.x + stage.width as i32 - 116,
            y: stage.y + stage.height as i32 - 34,
            width: 104,
            height: 24,
        };
        fill_rounded_rect(frame, badge, 12.0, [11, 12, 16, 218]);
        stroke_rounded_rect(frame, badge, 12.0, 1.0, [158, 193, 255, 72]);
        draw_thinking_dots(
            frame,
            (badge.x + 12) as f32,
            (badge.y + 12) as f32,
            phase,
            false,
            1.0,
        );
        self.draw_compact_label(
            frame,
            if activity == HudActivity::Waiting {
                "700ms"
            } else {
                "Inferring"
            },
            Rect {
                x: badge.x + 38,
                y: badge.y + 4,
                width: 60,
                height: 16,
            },
            Color::rgb(220, 233, 255),
            Weight::MEDIUM,
        );
    }

    fn relayout_text(&mut self, text: &str) {
        let scroll = self.body.scroll();
        self.text.clear();
        self.text.push_str(text);
        self.line_kinds.clear();

        let body_attr = Attrs::new()
            .family(self.sans)
            .weight(Weight::NORMAL)
            .color(Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]));
        let heading_attr = Attrs::new()
            .family(self.sans)
            .weight(Weight::SEMIBOLD)
            .color(Color::rgb(255, 255, 255));
        let bold_attr = Attrs::new()
            .family(self.sans)
            .weight(Weight::SEMIBOLD)
            .color(Color::rgb(255, 255, 255));
        let muted_attr = Attrs::new()
            .family(self.sans)
            .weight(Weight::MEDIUM)
            .color(Color::rgb(
                INK_SECONDARY[0],
                INK_SECONDARY[1],
                INK_SECONDARY[2],
            ));
        let code_attr = Attrs::new().family(Family::Monospace).color(Color::rgb(
            INK_CODE[0],
            INK_CODE[1],
            INK_CODE[2],
        ));
        let inline_code_attr = Attrs::new().family(Family::Monospace).color(Color::rgb(
            WATER_CYAN[0],
            WATER_CYAN[1],
            WATER_CYAN[2],
        ));

        let mut spans: Vec<(String, Attrs<'_>)> = Vec::new();
        let mut fence: Option<usize> = None;

        for raw in text.split_inclusive('\n') {
            let has_newline = raw.ends_with('\n');
            let line = raw.strip_suffix('\n').unwrap_or(raw);
            let trimmed = line.trim();
            let ticks = trimmed.bytes().take_while(|&b| b == b'`').count();

            if let Some(open) = fence {
                if ticks >= open && ticks == trimmed.len() {
                    fence = None;
                    continue;
                }
                self.line_kinds.push(LineKind::Code);
                let mut text_line = format!("  {line}");
                if has_newline {
                    text_line.push('\n');
                }
                spans.push((text_line, code_attr.clone()));
                continue;
            }

            if ticks >= 3 {
                fence = Some(ticks);
                let lang = trimmed[ticks..].trim();
                let header = if lang.is_empty() {
                    "  code".to_string()
                } else {
                    format!("  {}", lang.to_ascii_uppercase())
                };
                self.line_kinds.push(LineKind::CodeHeader);
                let mut text_line = header;
                if has_newline {
                    text_line.push('\n');
                }
                spans.push((text_line, muted_attr.clone()));
                continue;
            }

            if let Some(heading) = strip_heading_prefix(line) {
                self.line_kinds.push(LineKind::Heading);
                let mut text_line = heading.to_string();
                if has_newline {
                    text_line.push('\n');
                }
                spans.push((text_line, heading_attr.clone()));
                continue;
            }

            if let Some(bullet_body) = strip_bullet_prefix(line) {
                self.line_kinds.push(LineKind::Bullet);
                spans.push(("   ".to_string(), body_attr.clone()));
                push_inline_spans(
                    bullet_body,
                    has_newline,
                    &body_attr,
                    &bold_attr,
                    &inline_code_attr,
                    &mut spans,
                );
                continue;
            }

            self.line_kinds.push(LineKind::Prose);
            push_inline_spans(
                line,
                has_newline,
                &body_attr,
                &bold_attr,
                &inline_code_attr,
                &mut spans,
            );
        }

        let borrowed: Vec<(&str, Attrs<'_>)> = spans
            .iter()
            .map(|(text, attrs)| (text.as_str(), attrs.clone()))
            .collect();
        self.body.set_rich_text(
            &mut self.font,
            borrowed,
            &body_attr,
            Shaping::Advanced,
            None,
        );
        self.body.set_scroll(scroll);
        self.body.shape_until_scroll(&mut self.font, false);
    }

    fn draw_body_decorations(&self, frame: &mut Canvas, accent: [u8; 3], tide_shift: i32) {
        let mut code_band: Option<(i32, i32)> = None;
        let mut code_header_y: Option<i32> = None;
        let top_limit = BODY_TOP + tide_shift;
        let bottom_limit = top_limit + BODY_HEIGHT as i32;

        let flush_code_band =
            |frame: &mut Canvas, band: Option<(i32, i32)>, header: Option<i32>| {
                let Some((top, bottom)) = band else {
                    return;
                };
                let clamped_top = top.max(top_limit - 2);
                let clamped_bottom = bottom.min(bottom_limit);
                if clamped_bottom <= clamped_top {
                    return;
                }
                let rect = Rect {
                    x: CONTENT_X,
                    y: clamped_top,
                    width: CONTENT_WIDTH,
                    height: (clamped_bottom - clamped_top) as u32,
                };
                fill_rounded_rect(frame, rect, 12.0, CARD_SURFACE);
                if let Some(hy) = header {
                    if hy >= clamped_top && hy + 20 <= clamped_bottom {
                        let header_rect = Rect {
                            x: CONTENT_X,
                            y: clamped_top,
                            width: CONTENT_WIDTH,
                            height: 22,
                        };
                        fill_rounded_rect(frame, header_rect, 12.0, CARD_HEADER);
                        draw_icon(
                            frame,
                            Icon::Code,
                            (CONTENT_X + CONTENT_WIDTH as i32 - 38) as f32,
                            (clamped_top + 5) as f32,
                            12.0,
                            [INK_FAINT[0], INK_FAINT[1], INK_FAINT[2], 210],
                        );
                        draw_icon(
                            frame,
                            Icon::Copy,
                            (CONTENT_X + CONTENT_WIDTH as i32 - 20) as f32,
                            (clamped_top + 5) as f32,
                            12.0,
                            [WATER_MINT[0], WATER_MINT[1], WATER_MINT[2], 190],
                        );
                    }
                }
                stroke_rounded_rect(frame, rect, 12.0, 1.0, CARD_BORDER);
            };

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
            match kind {
                LineKind::CodeHeader => {
                    flush_code_band(frame, code_band.take(), code_header_y.take());
                    code_header_y = Some(run_top - 3);
                    code_band = Some((run_top - 3, run_bottom + 3));
                }
                LineKind::Code => {
                    if let Some((_, bottom)) = &mut code_band {
                        *bottom = (*bottom).max(run_bottom + 4);
                    } else {
                        code_band = Some((run_top - 4, run_bottom + 4));
                    }
                }
                LineKind::Bullet => {
                    flush_code_band(frame, code_band.take(), code_header_y.take());
                    if run_top >= top_limit && run_bottom <= bottom_limit {
                        let dot_y = (run_top as f32 + run_h_pt * 0.48).round();
                        draw_bullet_droplet(frame, CONTENT_X as f32 + 5.0, dot_y, accent);
                    }
                }
                LineKind::Prose | LineKind::Heading => {
                    flush_code_band(frame, code_band.take(), code_header_y.take());
                }
            }
        }
        flush_code_band(frame, code_band, code_header_y);
    }

    fn draw_footer(
        &mut self,
        frame: &mut Canvas,
        footer: &FooterStatus,
        _activity: HudActivity,
        hover: Option<(f32, f32)>,
    ) {
        let mid_x = BX + BODY_W as i32 / 2;
        draw_vertical_hairline(frame, (mid_x + 29) as f32, 442.0, 16.0, [255, 255, 255, 26]);

        for (hit, rect) in solver_bottom_buttons() {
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
        set_scaled_size(
            &mut self.label,
            &mut self.font,
            area.width as f32,
            area.height as f32,
            self.scale,
        );
        let attrs = Attrs::new()
            .family(Family::Monospace)
            .weight(Weight::MEDIUM);
        self.label
            .set_text(&mut self.font, text, &attrs, Shaping::Advanced);
        draw_buffer_glyphs(
            frame,
            &self.label,
            &mut self.font,
            &mut self.glyphs,
            Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
            Rect {
                x: area.x + 5,
                y: area.y + 1,
                width: area.width - 6,
                height: area.height - 2,
            },
        );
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

    /// Release previews for discarded shots, even while the panel is hidden.
    pub fn retain_thumbnails(&mut self, shots: &ShotBuffer) {
        self.thumbnails.retain(|(jpeg, _)| {
            shots
                .frames()
                .any(|frame| std::ptr::addr_eq(jpeg.as_ptr(), Arc::as_ptr(frame)))
        });
    }

    fn update_thumbnails(&mut self, shots: &ShotBuffer) {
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
                    let tw = ((THUMB_WIDTH as f32 * self.scale).round() as u32).max(THUMB_WIDTH);
                    let th = ((THUMB_HEIGHT as f32 * self.scale).round() as u32).max(THUMB_HEIGHT);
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

fn draw_bottom_band(
    frame: &mut Canvas,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    radius: f32,
    rgba: [u8; 4],
) {
    let x0 = x as f32;
    let y0 = y as f32;
    let x1 = x0 + w as f32;
    let y1 = y0 + h as f32;
    let r = radius.min(w as f32 * 0.5).min(h as f32);
    let mut pb = PathBuilder::new();
    pb.move_to(x0, y0);
    pb.line_to(x1, y0);
    pb.line_to(x1, y1 - r);
    pb.quad_to(x1, y1, x1 - r, y1);
    pb.line_to(x0 + r, y1);
    pb.quad_to(x0, y1, x0, y1 - r);
    pb.close();
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]);
        paint.anti_alias = true;
        frame.fill_path(&path, &paint);
    }
}

fn draw_water_wave_bar(frame: &mut Canvas, accent: [u8; 3], phase: f32) {
    let travel = (phase * 0.45).sin() * 0.5 + 0.5;
    let center = (0.15 + travel * 0.70).clamp(0.15, 0.85);
    let shader = LinearGradient::new(
        Point::from_xy(CONTENT_X as f32, 0.0),
        Point::from_xy((CONTENT_X + CONTENT_WIDTH as i32) as f32, 0.0),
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
    if let (Some(shader), Some(rect)) = (
        shader,
        SkiaRect::from_xywh(CONTENT_X as f32, 2.0, CONTENT_WIDTH as f32, 2.0),
    ) {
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
    use crate::config::Hotkeys;
    use crate::settings_ui::hit_test;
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
            capture_window_bounds: true,
            max_shots: 10,
            mock: true,
            font_size: 14.0,
            opacity: 0.82,
            log_to_disk: false,
            cursor_cue_enabled: true,
            hover_notch_enabled: false,
            capture_capability: "SCScreenshotManager available".into(),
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
                },
                Some((304.0, 220.0)),
            )
            .expect("retina morph frame");
        assert_eq!(morphed.width(), CANVAS_W * 2);
        assert_eq!(morphed.height(), CANVAS_H * 2);
        // Outside the 220pt tall morphed shell stays transparent while inside center renders opaque glass.
        assert_eq!(morphed.get_pixel(CANVAS_W, 600).0[3], 0);
        assert!(morphed.get_pixel(CANVAS_W, 200).0[3] > 180);
    }
}
