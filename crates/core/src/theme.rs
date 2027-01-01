//! Neutral smoked charcoal-slate glass palette and shared tiny-skia drawing helpers.

use cosmic_text::{Attrs, Buffer, Color, Family, FontSystem, Metrics, SwashCache, Weight};
use tiny_skia::{
    Color as SkiaColor, FillRule, GradientStop, LinearGradient, Mask, Paint, Path, PathBuilder,
    Pixmap, PixmapPaint, PixmapRef, Point, Rect as SkiaRect, SpreadMode, Stroke, Transform,
};

use crate::Rect;
use crate::{Error, Result, RgbaImage};

/// Logical-coordinate drawing target backed by a HiDPI `tiny_skia::Pixmap`.
pub struct Canvas {
    pixmap: Pixmap,
    scale: f32,
    logical_w: u32,
    logical_h: u32,
}

impl Canvas {
    pub fn new(logical_w: u32, logical_h: u32, scale: f32) -> Option<Self> {
        let scale = normalize_scale(scale);
        let px_w = ((logical_w as f32 * scale).round() as u32).max(1);
        let px_h = ((logical_h as f32 * scale).round() as u32).max(1);
        let pixmap = Pixmap::new(px_w, px_h)?;
        Some(Self {
            pixmap,
            scale,
            logical_w,
            logical_h,
        })
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn width(&self) -> u32 {
        self.logical_w
    }

    pub fn height(&self) -> u32 {
        self.logical_h
    }

    pub fn pixel_size(&self) -> (u32, u32) {
        (self.pixmap.width(), self.pixmap.height())
    }

    pub fn transform(&self) -> Transform {
        Transform::from_scale(self.scale, self.scale)
    }

    pub fn fill_path(&mut self, path: &Path, paint: &Paint<'_>) {
        self.pixmap
            .fill_path(path, paint, FillRule::Winding, self.transform(), None);
    }

    pub fn stroke_path(&mut self, path: &Path, paint: &Paint<'_>, stroke: &Stroke) {
        self.pixmap
            .stroke_path(path, paint, stroke, self.transform(), None);
    }

    pub fn stroke_path_transformed(
        &mut self,
        path: &Path,
        paint: &Paint<'_>,
        stroke: &Stroke,
        tx: Transform,
    ) {
        self.pixmap.stroke_path(
            path,
            paint,
            stroke,
            tx.post_scale(self.scale, self.scale),
            None,
        );
    }

    pub fn fill_rect(&mut self, rect: SkiaRect, paint: &Paint<'_>) {
        self.pixmap.fill_rect(rect, paint, self.transform(), None);
    }

    pub(crate) fn pixmap_ref(&self) -> PixmapRef<'_> {
        self.pixmap.as_ref()
    }

    pub fn draw_pixmap_at(&mut self, x: f32, y: f32, pixmap: PixmapRef<'_>) {
        self.pixmap.draw_pixmap(
            (x * self.scale).round() as i32,
            (y * self.scale).round() as i32,
            pixmap,
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }

    pub fn new_mask(&self) -> Option<Mask> {
        Mask::new(self.pixmap.width(), self.pixmap.height())
    }

    pub fn apply_mask(&mut self, mask: &Mask) {
        self.pixmap.apply_mask(mask);
    }

    pub fn into_image(self, err: &str) -> Result<RgbaImage> {
        let (pw, ph) = self.pixel_size();
        let rgba = pixmap_to_straight_rgba(self.pixmap);
        RgbaImage::from_raw(pw, ph, rgba).ok_or_else(|| Error::new(err))
    }

    pub fn into_premultiplied_image(self, err: &str) -> Result<RgbaImage> {
        let (pw, ph) = self.pixel_size();
        RgbaImage::from_raw(pw, ph, self.pixmap.take()).ok_or_else(|| Error::new(err))
    }
}

pub fn normalize_scale(scale: f32) -> f32 {
    if scale.is_finite() {
        scale.clamp(1.0, 3.0)
    } else {
        1.0
    }
}

pub fn set_scaled_metrics(
    buf: &mut Buffer,
    font: &mut FontSystem,
    size: f32,
    line: f32,
    scale: f32,
) {
    let s = normalize_scale(scale);
    buf.set_metrics(font, Metrics::new(size * s, line * s));
}

pub fn set_scaled_size(
    buf: &mut Buffer,
    font: &mut FontSystem,
    width: f32,
    height: f32,
    scale: f32,
) {
    let s = normalize_scale(scale);
    buf.set_size(
        font,
        Some((width * s).max(1.0)),
        Some((height * s).max(1.0)),
    );
}

/// Hex `glass.rs` smoked obsidian glass palette (`tint: [0.098, 0.098, 0.110]`).
pub const GLASS_TINT: [u8; 3] = [25, 25, 28];
pub const HEX_GLASS_CHIP: [u8; 4] = [242, 247, 255, 23];
pub const HEX_GLASS_DIVIDER: [u8; 4] = [242, 247, 255, 20];
pub const CARD_BORDER: [u8; 4] = [242, 247, 255, 32];
pub const KEYCAP_SURFACE: [u8; 4] = [242, 247, 255, 23];
pub const THUMB_BG: [u8; 4] = [25, 25, 28, 224];

/// Primary, muted, and code inks.
pub const INK_PRIMARY: [u8; 3] = [244, 246, 248];
pub const INK_SECONDARY: [u8; 3] = [174, 182, 188];
pub const INK_CODE: [u8; 3] = [234, 244, 252];

/// Calm stealth slate & water accents.
pub const WATER_CYAN: [u8; 3] = [132, 198, 214];
pub const WATER_VIOLET: [u8; 3] = [164, 182, 196];
pub const WATER_MINT: [u8; 3] = [126, 212, 172];
pub const WATER_CORAL: [u8; 3] = [232, 114, 118];

/// Prefer Hex's `Inter` family when installed on the host, falling back cleanly to system sans.
pub fn resolve_sans_family(font: &FontSystem) -> Family<'static> {
    let has_family = |candidates: &[&str]| {
        font.db().faces().any(|face| {
            face.families.iter().any(|(name, _)| {
                let lower = name.to_ascii_lowercase();
                candidates.iter().any(|candidate| lower == *candidate)
            })
        })
    };
    if has_family(&["inter", "inter variable", "inter display"]) {
        Family::Name("Inter")
    } else if cfg!(target_os = "linux") && has_family(&["noto sans"]) {
        Family::Name("Noto Sans")
    } else if cfg!(target_os = "linux") && has_family(&["dejavu sans"]) {
        Family::Name("DejaVu Sans")
    } else {
        Family::SansSerif
    }
}

/// Resolve a font weight without falling back across unrelated symbol fonts on Linux.
pub fn resolve_ui_weight(font: &FontSystem, family: Family<'_>, desired: Weight) -> Weight {
    #[cfg(target_os = "linux")]
    {
        if desired == Weight::NORMAL {
            return desired;
        }
        let has_weight = |target: Weight| {
            let candidates: &[&str] = match family {
                Family::Name(name) => &[name],
                Family::SansSerif => &["Noto Sans", "DejaVu Sans"],
                Family::Monospace => &["Noto Sans Mono", "DejaVu Sans Mono"],
                _ => &[],
            };
            font.db().faces().any(|face| {
                face.weight == target
                    && face.families.iter().any(|(fam, _)| {
                        candidates
                            .iter()
                            .any(|candidate| fam.eq_ignore_ascii_case(candidate))
                    })
            })
        };
        if has_weight(desired) {
            return desired;
        }
        if desired == Weight::SEMIBOLD && has_weight(Weight::BOLD) {
            return Weight::BOLD;
        }
        Weight::NORMAL
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (font, family);
        desired
    }
}

/// Build text attributes with a host-safe UI weight for `family`.
pub fn ui_attrs(font: &FontSystem, family: Family<'static>, weight: Weight) -> Attrs<'static> {
    Attrs::new()
        .family(family)
        .weight(resolve_ui_weight(font, family, weight))
}

/// Build a rounded rectangle path positioned at `rect`.
pub fn rect_path(rect: Rect, radius: f32) -> Option<Path> {
    let l = rect.x as f32;
    let t = rect.y as f32;
    let r = l + rect.width as f32;
    let b = t + rect.height as f32;
    let radius = radius
        .min(rect.width as f32 * 0.5)
        .min(rect.height as f32 * 0.5)
        .max(0.0);
    let mut path = PathBuilder::new();
    path.move_to(l + radius, t);
    path.line_to(r - radius, t);
    if radius > 0.0 {
        path.quad_to(r, t, r, t + radius);
    }
    path.line_to(r, b - radius);
    if radius > 0.0 {
        path.quad_to(r, b, r - radius, b);
    }
    path.line_to(l + radius, b);
    if radius > 0.0 {
        path.quad_to(l, b, l, b - radius);
    }
    path.line_to(l, t + radius);
    if radius > 0.0 {
        path.quad_to(l, t, l + radius, t);
    }
    path.close();
    path.finish()
}

pub fn fill_rounded_rect(frame: &mut Canvas, rect: Rect, radius: f32, rgba: [u8; 4]) {
    let Some(path) = rect_path(rect, radius) else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]);
    paint.anti_alias = true;
    frame.fill_path(&path, &paint);
}

/// Render Hex's `glass.rs` smoked obsidian shell: calm translucent body + 0.5pt cool-white top rim + 0.5pt dark seal.
pub fn draw_hex_glass_shell(
    frame: &mut Canvas,
    rect: Rect,
    radius: f32,
    body_alpha: u8,
    accent: Option<[u8; 3]>,
) -> Option<Path> {
    let shell = rect_path(rect, radius)?;
    let mut fill = Paint::default();
    fill.set_color_rgba8(GLASS_TINT[0], GLASS_TINT[1], GLASS_TINT[2], body_alpha);
    fill.anti_alias = true;
    frame.fill_path(&shell, &fill);

    // Scale border seal and top rim gently with body_alpha so low-opacity glass stays wispy.
    let edge_scale = 0.35 + 0.65 * (f32::from(body_alpha) / 255.0);

    // 0.5pt dark hairline seal just around the edge so glass reads cleanly against white web pages.
    if let Some(seal_path) = inset_rect_path(rect, radius, -0.25) {
        let mut seal_paint = Paint::default();
        seal_paint.set_color_rgba8(0, 0, 0, (108.0 * edge_scale).round() as u8);
        seal_paint.anti_alias = true;
        frame.stroke_path(
            &seal_path,
            &seal_paint,
            &Stroke {
                width: 0.5,
                ..Stroke::default()
            },
        );
    }

    // 0.5pt interior cool-white rim fading smoothly from top to bottom (0.38 -> 0.045 alpha).
    if let Some(rim_path) = inset_rect_path(rect, radius, 0.25) {
        let top_c = accent.unwrap_or([242, 247, 255]);
        let top_a = ((if accent.is_some() { 112.0 } else { 96.0 }) * edge_scale).round() as u8;
        let y0 = rect.y as f32;
        let y1 = y0 + rect.height as f32;
        if let Some(rim_shader) = LinearGradient::new(
            Point::from_xy(0.0, y0),
            Point::from_xy(0.0, y1),
            vec![
                GradientStop::new(
                    0.0,
                    SkiaColor::from_rgba8(top_c[0], top_c[1], top_c[2], top_a),
                ),
                GradientStop::new(
                    0.35,
                    SkiaColor::from_rgba8(242, 247, 255, (24.0 * edge_scale).round() as u8),
                ),
                GradientStop::new(
                    1.0,
                    SkiaColor::from_rgba8(242, 247, 255, (11.0 * edge_scale).round() as u8),
                ),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            let rim_paint = Paint {
                shader: rim_shader,
                anti_alias: true,
                ..Paint::default()
            };
            frame.stroke_path(
                &rim_path,
                &rim_paint,
                &Stroke {
                    width: 0.55,
                    ..Stroke::default()
                },
            );
        }
    }

    Some(shell)
}

fn inset_rect_path(rect: Rect, radius: f32, inset: f32) -> Option<Path> {
    let l = rect.x as f32 + inset;
    let t = rect.y as f32 + inset;
    let w = (rect.width as f32 - inset * 2.0).max(1.0);
    let h = (rect.height as f32 - inset * 2.0).max(1.0);
    let r = (radius - inset).clamp(0.0, w.min(h) * 0.5);
    let mut path = PathBuilder::new();
    path.move_to(l + r, t);
    path.line_to(l + w - r, t);
    if r > 0.0 {
        path.quad_to(l + w, t, l + w, t + r);
    }
    path.line_to(l + w, t + h - r);
    if r > 0.0 {
        path.quad_to(l + w, t + h, l + w - r, t + h);
    }
    path.line_to(l + r, t + h);
    if r > 0.0 {
        path.quad_to(l, t + h, l, t + h - r);
    }
    path.line_to(l, t + r);
    if r > 0.0 {
        path.quad_to(l, t, l + r, t);
    }
    path.close();
    path.finish()
}

pub fn stroke_rounded_rect(frame: &mut Canvas, rect: Rect, radius: f32, width: f32, rgba: [u8; 4]) {
    let l = rect.x as f32 + width * 0.5;
    let t = rect.y as f32 + width * 0.5;
    let w = (rect.width as f32 - width).max(1.0);
    let h = (rect.height as f32 - width).max(1.0);
    let radius = (radius - width * 0.5).clamp(0.0, w.min(h) * 0.5);
    let mut path = PathBuilder::new();
    path.move_to(l + radius, t);
    path.line_to(l + w - radius, t);
    path.quad_to(l + w, t, l + w, t + radius);
    path.line_to(l + w, t + h - radius);
    path.quad_to(l + w, t + h, l + w - radius, t + h);
    path.line_to(l + radius, t + h);
    path.quad_to(l, t + h, l, t + h - radius);
    path.line_to(l, t + radius);
    path.quad_to(l, t, l + radius, t);
    path.close();
    let Some(path) = path.finish() else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]);
    paint.anti_alias = true;
    let stroke = Stroke {
        width,
        ..Stroke::default()
    };
    frame.stroke_path(&path, &paint, &stroke);
}

/// Draw a horizontal divider hairline inside a panel.
pub fn draw_hairline(frame: &mut Canvas, x: f32, y: f32, width: f32, rgba: [u8; 4]) {
    if let Some(rect) = SkiaRect::from_xywh(x, y, width.max(0.0), 1.0) {
        let mut paint = Paint::default();
        paint.set_color_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]);
        frame.fill_rect(rect, &paint);
    }
}

/// Draw a vertical divider hairline inside a toolbar.
pub fn draw_vertical_hairline(frame: &mut Canvas, x: f32, y: f32, height: f32, rgba: [u8; 4]) {
    if let Some(rect) = SkiaRect::from_xywh(x, y, 1.0, height.max(0.0)) {
        let mut paint = Paint::default();
        paint.set_color_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]);
        frame.fill_rect(rect, &paint);
    }
}

/// Rasterize a cosmic-text `Buffer` (pre-scaled by `frame.scale()`) clipped inside logical `area`.
pub fn draw_buffer_glyphs(
    frame: &mut Canvas,
    buffer: &Buffer,
    font: &mut FontSystem,
    glyphs: &mut SwashCache,
    ink: Color,
    area: Rect,
) {
    let scale = frame.scale();
    let area_x = (area.x as f32 * scale).round() as i32;
    let area_y = (area.y as f32 * scale).round() as i32;
    let area_w = (area.width as f32 * scale).round() as i32;
    let area_h = (area.height as f32 * scale).round() as i32;
    let frame_w = frame.pixmap.width() as i32;
    let frame_h = frame.pixmap.height() as i32;
    let stride = frame.pixmap.width() as usize * 4;
    let pixels = frame.pixmap.data_mut();
    buffer.draw(font, glyphs, ink, |x, y, width, height, color| {
        let [red, green, blue, alpha] = color.as_rgba().map(u16::from);
        if alpha == 0 {
            return;
        }
        let inv_alpha = 255 - alpha;
        let pre_r = (red * alpha + 127) / 255;
        let pre_g = (green * alpha + 127) / 255;
        let pre_b = (blue * alpha + 127) / 255;
        let row_start = y.max(0);
        let row_end = (y + height as i32).min(area_h);
        let col_start = x.max(0);
        let col_end = (x + width as i32).min(area_w);
        for row in row_start..row_end {
            let target_y = area_y + row;
            if target_y < 0 || target_y >= frame_h {
                continue;
            }
            let row_off = target_y as usize * stride;
            for col in col_start..col_end {
                let target_x = area_x + col;
                if target_x < 0 || target_x >= frame_w {
                    continue;
                }
                let offset = row_off + target_x as usize * 4;
                if alpha == 255 {
                    pixels[offset] = red as u8;
                    pixels[offset + 1] = green as u8;
                    pixels[offset + 2] = blue as u8;
                    pixels[offset + 3] = 255;
                } else {
                    let dst = &mut pixels[offset..offset + 4];
                    dst[0] = (pre_r + ((u16::from(dst[0]) * inv_alpha + 127) / 255)) as u8;
                    dst[1] = (pre_g + ((u16::from(dst[1]) * inv_alpha + 127) / 255)) as u8;
                    dst[2] = (pre_b + ((u16::from(dst[2]) * inv_alpha + 127) / 255)) as u8;
                    dst[3] = (alpha + ((u16::from(dst[3]) * inv_alpha + 127) / 255)) as u8;
                }
            }
        }
    });
}

/// Convert `tiny_skia::Pixmap` premultiplied RGBA bytes into straight RGBA for `RgbaImage`.
pub fn pixmap_to_straight_rgba(frame: Pixmap) -> Vec<u8> {
    let mut rgba = frame.take();
    for pixel in rgba.chunks_exact_mut(4) {
        let alpha = u16::from(pixel[3]);
        if alpha != 0 && alpha != 255 {
            for channel in &mut pixel[..3] {
                *channel = ((u16::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    rgba
}
