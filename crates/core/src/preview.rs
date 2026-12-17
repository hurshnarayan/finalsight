//! Nonactivating full-screen QuickLook-style screenshot preview & deletion lightbox.

use std::sync::{Arc, Weak};

use cosmic_text::{Attrs, Buffer, Color, Family, FontSystem, Shaping, SwashCache, Weight};
use image::{imageops::FilterType, ImageFormat};
use tiny_skia::{IntSize, Pixmap};

use crate::icons::{draw_icon, Icon};
use crate::theme::{
    draw_buffer_glyphs, draw_vertical_hairline, fill_rounded_rect, resolve_sans_family,
    set_scaled_metrics, set_scaled_size, stroke_rounded_rect, Canvas, CARD_BORDER, INK_PRIMARY,
    INK_SECONDARY, WATER_CORAL, WATER_CYAN,
};
use crate::{Error, Rect, Result, RgbaImage, ShotBuffer};

/// Interactive controls inside the QuickLook-style screenshot preview overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewHit {
    Prev,
    Next,
    Select(usize),
    Delete,
    SendAll,
    Close,
    /// Click landed inside the centered image card itself (keep preview open).
    ImageArea,
}

/// Cached full-resolution decoded screenshot preview renderer.
pub struct PreviewRenderer {
    font: FontSystem,
    glyphs: SwashCache,
    label: Buffer,
    sans: Family<'static>,
    cached: Option<(Weak<[u8]>, u32, u32, Pixmap)>,
}

impl PreviewRenderer {
    pub fn new() -> Result<Self> {
        let mut font = FontSystem::new();
        let sans = resolve_sans_family(&font);
        let label = Buffer::new(&mut font, cosmic_text::Metrics::new(12.5, 17.0));
        Ok(Self {
            font,
            glyphs: SwashCache::new(),
            label,
            sans,
            cached: None,
        })
    }

    pub fn render(
        &mut self,
        width: u32,
        height: u32,
        shots: &ShotBuffer,
        index: usize,
        hover: Option<(f32, f32)>,
    ) -> Result<RgbaImage> {
        self.render_canvas(width, height, shots, index, hover)?
            .into_image("Invalid preview frame")
    }

    pub fn render_premultiplied(
        &mut self,
        width: u32,
        height: u32,
        shots: &ShotBuffer,
        index: usize,
        hover: Option<(f32, f32)>,
    ) -> Result<RgbaImage> {
        self.render_canvas(width, height, shots, index, hover)?
            .into_premultiplied_image("Invalid preview frame")
    }

    fn render_canvas(
        &mut self,
        width: u32,
        height: u32,
        shots: &ShotBuffer,
        index: usize,
        hover: Option<(f32, f32)>,
    ) -> Result<Canvas> {
        let width = width.max(640);
        let height = height.max(480);
        let mut frame = Canvas::new(width, height, 1.0)
            .ok_or_else(|| Error::new("Could not allocate preview frame"))?;

        // Smoked dark obsidian full-screen scrim matching the notch glass theme.
        fill_rounded_rect(
            &mut frame,
            Rect {
                x: 0,
                y: 0,
                width,
                height,
            },
            0.0,
            [9, 11, 14, 232],
        );

        let frames: Vec<&Arc<[u8]>> = shots.frames().collect();
        let count = frames.len();
        if count == 0 {
            return Ok(frame);
        }
        let idx = index.min(count - 1);
        let jpeg = frames[idx];

        let max_w = (width.saturating_sub(140)).max(320);
        let max_h = (height.saturating_sub(184)).max(240);
        let pixmap = self.decode_scaled(jpeg, max_w, max_h);

        let (img_w, img_h) = pixmap
            .as_ref()
            .map_or((max_w / 2, max_h / 2), |p| (p.width(), p.height()));
        let card = image_card_rect(width, height, img_w, img_h);

        // Soft drop halo + bordered QuickLook viewport card.
        fill_rounded_rect(
            &mut frame,
            Rect {
                x: card.x - 4,
                y: card.y + 6,
                width: card.width + 8,
                height: card.height + 10,
            },
            16.0,
            [0, 0, 0, 120],
        );
        fill_rounded_rect(&mut frame, card, 12.0, [16, 19, 23, 252]);
        if let Some(px) = &pixmap {
            frame.draw_pixmap_at((card.x + 8) as f32, (card.y + 8) as f32, px.as_ref());
        }
        stroke_rounded_rect(&mut frame, card, 12.0, 1.0, CARD_BORDER);

        // Top floating header pill: Shot counter & hint.
        let header_w = 340_u32;
        let header_rect = Rect {
            x: (width as i32 - header_w as i32) / 2,
            y: 20,
            width: header_w,
            height: 30,
        };
        fill_rounded_rect(&mut frame, header_rect, 15.0, [24, 28, 32, 235]);
        stroke_rounded_rect(&mut frame, header_rect, 15.0, 1.0, [255, 255, 255, 32]);
        let title = format!("Shot {} of {count}  ·  Click backdrop to close", idx + 1);
        self.draw_text(
            &mut frame,
            &title,
            12.0,
            Weight::MEDIUM,
            Rect {
                x: header_rect.x + 22,
                y: header_rect.y + 6,
                width: header_w - 44,
                height: 18,
            },
            Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
        );

        // Bottom floating QuickLook action dock (`<`, dots `1..N`, `>`, `Delete`, `Send`, `Close`).
        self.draw_dock(&mut frame, width, height, count, idx, hover);

        Ok(frame)
    }

    fn draw_dock(
        &mut self,
        frame: &mut Canvas,
        width: u32,
        height: u32,
        count: usize,
        active: usize,
        hover: Option<(f32, f32)>,
    ) {
        let dock = dock_rect(width, height, count);
        fill_rounded_rect(frame, dock, 22.0, [22, 26, 30, 244]);
        stroke_rounded_rect(frame, dock, 22.0, 1.0, [255, 255, 255, 38]);

        for (hit, rect) in dock_buttons(width, height, count) {
            let hovered = hover.is_some_and(|(x, y)| in_rect(rect, x, y));
            match hit {
                PreviewHit::Prev | PreviewHit::Next => {
                    let bg = if hovered {
                        [255, 255, 255, 28]
                    } else {
                        [255, 255, 255, 12]
                    };
                    fill_rounded_rect(frame, rect, 14.0, bg);
                    let icon = if hit == PreviewHit::Prev {
                        Icon::ChevronLeft
                    } else {
                        Icon::ChevronRight
                    };
                    draw_icon(
                        frame,
                        icon,
                        (rect.x + 7) as f32,
                        (rect.y + 7) as f32,
                        14.0,
                        [INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2], 235],
                    );
                }
                PreviewHit::Select(i) => {
                    let selected = i == active;
                    let bg = if selected {
                        [WATER_CYAN[0], WATER_CYAN[1], WATER_CYAN[2], 215]
                    } else if hovered {
                        [255, 255, 255, 34]
                    } else {
                        [255, 255, 255, 14]
                    };
                    fill_rounded_rect(frame, rect, 11.0, bg);
                    let ink = if selected {
                        Color::rgb(12, 16, 20)
                    } else {
                        Color::rgb(INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2])
                    };
                    self.draw_text(
                        frame,
                        &(i + 1).to_string(),
                        11.5,
                        if selected {
                            Weight::BOLD
                        } else {
                            Weight::MEDIUM
                        },
                        Rect {
                            x: rect.x + if i >= 9 { 3 } else { 7 },
                            y: rect.y + 3,
                            width: rect.width - 4,
                            height: 16,
                        },
                        ink,
                    );
                }
                PreviewHit::Delete => {
                    let bg = if hovered {
                        [WATER_CORAL[0], WATER_CORAL[1], WATER_CORAL[2], 68]
                    } else {
                        [WATER_CORAL[0], WATER_CORAL[1], WATER_CORAL[2], 32]
                    };
                    fill_rounded_rect(frame, rect, 14.0, bg);
                    stroke_rounded_rect(
                        frame,
                        rect,
                        14.0,
                        1.0,
                        [WATER_CORAL[0], WATER_CORAL[1], WATER_CORAL[2], 145],
                    );
                    draw_icon(
                        frame,
                        Icon::Trash,
                        (rect.x + 10) as f32,
                        (rect.y + 7) as f32,
                        13.0,
                        [WATER_CORAL[0], WATER_CORAL[1], WATER_CORAL[2], 245],
                    );
                    self.draw_text(
                        frame,
                        "Delete",
                        12.0,
                        Weight::SEMIBOLD,
                        Rect {
                            x: rect.x + 28,
                            y: rect.y + 6,
                            width: 48,
                            height: 16,
                        },
                        Color::rgb(WATER_CORAL[0], WATER_CORAL[1], WATER_CORAL[2]),
                    );
                }
                PreviewHit::SendAll => {
                    let bg = if hovered {
                        [46, 76, 86, 245]
                    } else {
                        [34, 60, 68, 240]
                    };
                    fill_rounded_rect(frame, rect, 14.0, bg);
                    stroke_rounded_rect(
                        frame,
                        rect,
                        14.0,
                        1.0,
                        [WATER_CYAN[0], WATER_CYAN[1], WATER_CYAN[2], 210],
                    );
                    draw_icon(
                        frame,
                        Icon::Zap,
                        (rect.x + 10) as f32,
                        (rect.y + 7) as f32,
                        13.0,
                        [WATER_CYAN[0], WATER_CYAN[1], WATER_CYAN[2], 245],
                    );
                    self.draw_text(
                        frame,
                        "Send All",
                        12.0,
                        Weight::SEMIBOLD,
                        Rect {
                            x: rect.x + 27,
                            y: rect.y + 6,
                            width: 56,
                            height: 16,
                        },
                        Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
                    );
                }
                PreviewHit::Close => {
                    let bg = if hovered {
                        [255, 255, 255, 32]
                    } else {
                        [255, 255, 255, 14]
                    };
                    fill_rounded_rect(frame, rect, 14.0, bg);
                    draw_icon(
                        frame,
                        Icon::X,
                        (rect.x + 7) as f32,
                        (rect.y + 7) as f32,
                        14.0,
                        [INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2], 230],
                    );
                }
                PreviewHit::ImageArea => {}
            }
        }

        let div_x = dock.x + dock.width as i32 - 208;
        draw_vertical_hairline(
            frame,
            div_x as f32,
            (dock.y + 12) as f32,
            20.0,
            [255, 255, 255, 36],
        );
    }

    fn decode_scaled(&mut self, jpeg: &Arc<[u8]>, max_w: u32, max_h: u32) -> Option<Pixmap> {
        if let Some((weak, w, h, pixmap)) = &self.cached {
            if std::ptr::addr_eq(weak.as_ptr(), Arc::as_ptr(jpeg)) && *w == max_w && *h == max_h {
                return Some(pixmap.clone());
            }
        }
        let img = image::load_from_memory_with_format(jpeg, ImageFormat::Jpeg).ok()?;
        let (sw, sh) = (img.width().max(1), img.height().max(1));
        let scale = (max_w as f32 / sw as f32)
            .min(max_h as f32 / sh as f32)
            .min(1.0);
        let tw = ((sw as f32 * scale).round() as u32).max(1);
        let th = ((sh as f32 * scale).round() as u32).max(1);
        let rgba = img.resize_exact(tw, th, FilterType::Triangle).into_rgba8();
        let size = IntSize::from_wh(rgba.width(), rgba.height())?;
        let pixmap = Pixmap::from_vec(rgba.into_raw(), size)?;
        self.cached = Some((Arc::downgrade(jpeg), max_w, max_h, pixmap.clone()));
        Some(pixmap)
    }

    fn draw_text(
        &mut self,
        frame: &mut Canvas,
        text: &str,
        size: f32,
        weight: Weight,
        area: Rect,
        color: Color,
    ) {
        set_scaled_metrics(&mut self.label, &mut self.font, size, size * 1.35, 1.0);
        set_scaled_size(
            &mut self.label,
            &mut self.font,
            area.width as f32,
            area.height as f32,
            1.0,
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

/// Hit-test controls inside the QuickLook screenshot preview overlay.
/// Returns `None` when the pointer is over the dark backdrop (so a click dismisses the preview).
pub fn preview_hit_test(
    width: u32,
    height: u32,
    shot_count: usize,
    x: f32,
    y: f32,
) -> Option<PreviewHit> {
    let width = width.max(640);
    let height = height.max(480);
    for (hit, rect) in dock_buttons(width, height, shot_count) {
        if in_rect(rect, x, y) {
            return Some(hit);
        }
    }
    let dock = dock_rect(width, height, shot_count);
    if in_rect(dock, x, y) {
        return Some(PreviewHit::ImageArea);
    }
    let max_w = (width.saturating_sub(140)).max(320);
    let max_h = (height.saturating_sub(184)).max(240);
    let frame_area = image_card_rect(width, height, max_w, max_h);
    if in_rect(frame_area, x, y) {
        return Some(PreviewHit::ImageArea);
    }
    None
}

fn image_card_rect(width: u32, height: u32, img_w: u32, img_h: u32) -> Rect {
    let cw = img_w + 16;
    let ch = img_h + 16;
    let cx = (width as i32 - cw as i32) / 2;
    let cy = 62 + ((height.saturating_sub(160)) as i32 - ch as i32).max(0) / 2;
    Rect {
        x: cx,
        y: cy,
        width: cw,
        height: ch,
    }
}

fn dock_rect(width: u32, height: u32, count: usize) -> Rect {
    let dots_w = (count.min(10) as i32) * 26;
    let w = (296 + dots_w) as u32;
    let x = (width as i32 - w as i32) / 2;
    let y = height as i32 - 68;
    Rect {
        x,
        y,
        width: w,
        height: 44,
    }
}

fn dock_buttons(width: u32, height: u32, count: usize) -> Vec<(PreviewHit, Rect)> {
    let dock = dock_rect(width, height, count);
    let y = dock.y + 8;
    let mut out = Vec::with_capacity(count + 5);
    let mut x = dock.x + 10;

    out.push((
        PreviewHit::Prev,
        Rect {
            x,
            y,
            width: 28,
            height: 28,
        },
    ));
    x += 34;

    for i in 0..count.min(10) {
        out.push((
            PreviewHit::Select(i),
            Rect {
                x,
                y: y + 3,
                width: 22,
                height: 22,
            },
        ));
        x += 26;
    }

    out.push((
        PreviewHit::Next,
        Rect {
            x,
            y,
            width: 28,
            height: 28,
        },
    ));

    let right = dock.x + dock.width as i32 - 10;
    out.push((
        PreviewHit::Close,
        Rect {
            x: right - 28,
            y,
            width: 28,
            height: 28,
        },
    ));
    out.push((
        PreviewHit::SendAll,
        Rect {
            x: right - 118,
            y,
            width: 84,
            height: 28,
        },
    ));
    out.push((
        PreviewHit::Delete,
        Rect {
            x: right - 200,
            y,
            width: 76,
            height: 28,
        },
    ));

    out
}

fn in_rect(rect: Rect, x: f32, y: f32) -> bool {
    x >= rect.x as f32
        && x <= (rect.x + rect.width as i32) as f32
        && y >= rect.y as f32
        && y <= (rect.y + rect.height as i32) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{encode_shot, RgbaImage};
    use image::Rgba;
    use std::time::Instant;

    #[test]
    fn preview_renders_and_hit_tests_delete_nav_and_backdrop() {
        let mut shots = ShotBuffer::new(10).expect("buffer");
        for blue in [40_u8, 200_u8] {
            let img = encode_shot(RgbaImage::from_pixel(160, 90, Rgba([20, 80, blue, 255])))
                .expect("jpeg");
            shots.append(img, Instant::now());
        }
        let mut renderer = PreviewRenderer::new().expect("preview renderer");
        let rendered = renderer
            .render(1200, 800, &shots, 0, None)
            .expect("render preview");
        assert_eq!(rendered.width(), 1200);
        assert_eq!(rendered.height(), 800);

        let dock = dock_rect(1200, 800, 2);
        let buttons = dock_buttons(1200, 800, 2);
        let del = buttons
            .iter()
            .find(|(h, _)| *h == PreviewHit::Delete)
            .expect("delete btn")
            .1;
        assert_eq!(
            preview_hit_test(1200, 800, 2, (del.x + 10) as f32, (del.y + 10) as f32),
            Some(PreviewHit::Delete)
        );
        assert_eq!(
            preview_hit_test(1200, 800, 2, (dock.x - 40) as f32, 40.0),
            None
        );
    }
}
