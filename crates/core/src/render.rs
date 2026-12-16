use std::sync::{Arc, Weak};

use cosmic_text::{Attrs, Buffer, Color, Family, FontSystem, Metrics, Scroll, Shaping, SwashCache};
use image::ImageFormat;
use tiny_skia::{
    FillRule, GradientStop, IntSize, LinearGradient, Paint, Path, PathBuilder, Pixmap, PixmapPaint,
    Point, Rect as SkiaRect, SpreadMode, Stroke, Transform,
};

use crate::{Error, Rect, Result, RgbaImage, ShotBuffer};

const WIDTH: u32 = 448;
const HEIGHT: u32 = 480;
const INSET: i32 = 18;
const BODY_TOP: i32 = 22;
const BODY_HEIGHT: u32 = 352;
const CONTENT_WIDTH: u32 = WIDTH - INSET as u32 * 2;
const THUMB_Y: i32 = 390;
const THUMB_WIDTH: u32 = 36;
const THUMB_HEIGHT: u32 = 30;
const FOOTER_Y: i32 = 443;
const TEXT: Color = Color::rgb(239, 241, 248);
const MUTED: Color = Color::rgb(175, 181, 201);

pub struct PanelRenderer {
    font: FontSystem,
    glyphs: SwashCache,
    body: Buffer,
    label: Buffer,
    text: String,
    thumbnails: Vec<(Weak<[u8]>, Option<Pixmap>)>,
    outline: Path,
    opacity: u8,
}

impl PanelRenderer {
    pub fn new(font_size: f32, opacity: f32) -> Result<Self> {
        let mut font = FontSystem::new();
        let font_size = font_size.clamp(8.0, 48.0);
        let mut body = Buffer::new(&mut font, Metrics::new(font_size, font_size * 1.45));
        body.set_size(
            &mut font,
            Some(CONTENT_WIDTH as f32),
            Some(BODY_HEIGHT as f32),
        );
        let label = Buffer::new(&mut font, Metrics::new(12.0, 16.0));
        Ok(Self {
            font,
            glyphs: SwashCache::new(),
            body,
            label,
            text: String::new(),
            thumbnails: Vec::new(),
            outline: panel_outline()
                .ok_or_else(|| Error::new("Could not create overlay outline"))?,
            opacity: (opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
        })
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
        scroll.vertical += delta.clamp(-(HEIGHT as f32), HEIGHT as f32);
        self.body.set_scroll(scroll);
        self.body.shape_until_scroll(&mut self.font, false);
        self.body.scroll() != old
    }

    pub fn render(
        &mut self,
        text: &str,
        shots: &ShotBuffer,
        footer: &str,
        waiting: bool,
    ) -> Result<RgbaImage> {
        if self.glyphs.image_cache.len() > 4096 {
            self.glyphs.image_cache.clear();
        }
        if text != self.text {
            let scroll = self.body.scroll();
            self.text.clear();
            self.text.push_str(text);
            let mut fence = None;
            let plain = Attrs::new().family(Family::SansSerif);
            let monospace = Attrs::new()
                .family(Family::Monospace)
                .color(Color::rgb(181, 210, 255));
            let spans = text.split_inclusive('\n').filter_map(|line| {
                let trimmed = line.trim();
                let ticks = trimmed.bytes().take_while(|&byte| byte == b'`').count();
                match fence {
                    Some(open) if ticks >= open && ticks == trimmed.len() => {
                        fence = None;
                        None
                    }
                    None if ticks >= 3 => {
                        fence = Some(ticks);
                        None
                    }
                    Some(_) => Some((line, monospace.clone())),
                    None => Some((line, plain.clone())),
                }
            });
            self.body
                .set_rich_text(&mut self.font, spans, &plain, Shaping::Advanced, None);
            self.body.set_scroll(scroll);
            self.body.shape_until_scroll(&mut self.font, false);
        }

        let mut frame = Pixmap::new(WIDTH, HEIGHT)
            .ok_or_else(|| Error::new("Could not allocate overlay frame"))?;
        let mut paint = Paint::default();
        paint.set_color_rgba8(19, 22, 32, self.opacity);
        frame.fill_path(
            &self.outline,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        paint.set_color_rgba8(131, 161, 239, 235);
        frame.stroke_path(
            &self.outline,
            &paint,
            &Stroke::default(),
            Transform::identity(),
            None,
        );
        if waiting {
            waiting_highlight(&mut frame);
        }
        draw_text(
            &mut frame,
            &self.body,
            &mut self.font,
            &mut self.glyphs,
            TEXT,
            Rect {
                x: INSET,
                y: BODY_TOP,
                width: CONTENT_WIDTH,
                height: BODY_HEIGHT,
            },
        );

        self.update_thumbnails(shots);
        for index in 0..self.thumbnails.len() {
            let x = INSET + index as i32 * (THUMB_WIDTH as i32 + 5);
            paint.set_color_rgba8(48, 54, 72, 245);
            if let Some(rect) = SkiaRect::from_xywh(
                x as f32,
                THUMB_Y as f32,
                THUMB_WIDTH as f32,
                THUMB_HEIGHT as f32,
            ) {
                frame.fill_rect(rect, &paint, Transform::identity(), None);
            }
            if let Some(pixmap) = &self.thumbnails[index].1 {
                frame.draw_pixmap(
                    x + (THUMB_WIDTH - pixmap.width()) as i32 / 2,
                    THUMB_Y + (THUMB_HEIGHT - pixmap.height()) as i32 / 2,
                    pixmap.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
            }
            self.label(
                &mut frame,
                &(index + 1).to_string(),
                Rect {
                    x: x + 4,
                    y: THUMB_Y + THUMB_HEIGHT as i32 + 1,
                    width: THUMB_WIDTH - 4,
                    height: 16,
                },
            );
        }
        self.label(
            &mut frame,
            footer,
            Rect {
                x: INSET,
                y: FOOTER_Y,
                width: CONTENT_WIDTH,
                height: 30,
            },
        );
        let mut rgba = frame.take();
        for pixel in rgba.chunks_exact_mut(4) {
            let alpha = u16::from(pixel[3]);
            if alpha != 0 && alpha != 255 {
                for channel in &mut pixel[..3] {
                    *channel = ((u16::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
                }
            }
        }
        RgbaImage::from_raw(WIDTH, HEIGHT, rgba).ok_or_else(|| Error::new("Invalid overlay frame"))
    }

    fn label(&mut self, frame: &mut Pixmap, text: &str, area: Rect) {
        self.label.set_size(
            &mut self.font,
            Some(area.width as f32),
            Some(area.height as f32),
        );
        self.label.set_text(
            &mut self.font,
            text,
            &Attrs::new().family(Family::SansSerif),
            Shaping::Advanced,
        );
        draw_text(
            frame,
            &self.label,
            &mut self.font,
            &mut self.glyphs,
            MUTED,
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
                    let pixels = image.thumbnail(THUMB_WIDTH, THUMB_HEIGHT).into_rgba8();
                    let size = IntSize::from_wh(pixels.width(), pixels.height())?;
                    Pixmap::from_vec(pixels.into_raw(), size)
                });
            self.thumbnails.push((Arc::downgrade(jpeg), preview));
        }
    }
}

fn panel_outline() -> Option<Path> {
    let (l, t, r, b, radius) = (0.5, 0.5, WIDTH as f32 - 0.5, HEIGHT as f32 - 0.5, 14.0);
    let mut path = PathBuilder::new();
    path.move_to(l + radius, t);
    path.line_to(r - radius, t);
    path.quad_to(r, t, r, t + radius);
    path.line_to(r, b - radius);
    path.quad_to(r, b, r - radius, b);
    path.line_to(l + radius, b);
    path.quad_to(l, b, l, b - radius);
    path.line_to(l, t + radius);
    path.quad_to(l, t, l + radius, t);
    path.close();
    path.finish()
}

fn waiting_highlight(frame: &mut Pixmap) {
    let shader = LinearGradient::new(
        Point::from_xy(INSET as f32, 0.0),
        Point::from_xy((WIDTH as i32 - INSET) as f32, 0.0),
        vec![
            GradientStop::new(0.0, tiny_skia::Color::TRANSPARENT),
            GradientStop::new(0.55, tiny_skia::Color::from_rgba8(160, 184, 255, 220)),
            GradientStop::new(1.0, tiny_skia::Color::TRANSPARENT),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    );
    if let (Some(shader), Some(rect)) = (
        shader,
        SkiaRect::from_xywh(INSET as f32, 9.0, CONTENT_WIDTH as f32, 2.0),
    ) {
        frame.fill_rect(
            rect,
            &Paint {
                shader,
                ..Paint::default()
            },
            Transform::identity(),
            None,
        );
    }
}

fn draw_text(
    frame: &mut Pixmap,
    buffer: &Buffer,
    font: &mut FontSystem,
    glyphs: &mut SwashCache,
    ink: Color,
    area: Rect,
) {
    let stride = frame.width() as usize * 4;
    let pixels = frame.data_mut();
    buffer.draw(font, glyphs, ink, |x, y, width, height, color| {
        let [red, green, blue, alpha] = color.as_rgba().map(u16::from);
        for y in y.max(0)..(y + height as i32).min(area.height as i32) {
            for x in x.max(0)..(x + width as i32).min(area.width as i32) {
                let offset = (area.y + y) as usize * stride + (area.x + x) as usize * 4;
                let pixel = &mut pixels[offset..offset + 4];
                for (channel, ink) in pixel.iter_mut().zip([red, green, blue, 255]) {
                    *channel =
                        ((ink * alpha + u16::from(*channel) * (255 - alpha) + 127) / 255) as u8;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{encode_shot, Inference, InferenceEvent};
    use image::Rgba;
    use std::{
        path::PathBuf,
        sync::mpsc,
        time::{Duration, Instant},
    };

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

        let footer = "1 shot · Mock · 0.0s · tokens unavailable";
        let mut renderer = PanelRenderer::new(28.0, 0.82).expect("renderer");
        let first = renderer
            .render(&text, &shots, footer, false)
            .expect("first mock frame");
        let waiting = renderer
            .render(&text, &shots, footer, true)
            .expect("waiting frame");
        assert_ne!(
            first.get_pixel(WIDTH / 2, 9),
            waiting.get_pixel(WIDTH / 2, 9)
        );
        assert_eq!(first.get_pixel(0, 0).0[3], 0);
        assert_eq!(first.get_pixel(2, HEIGHT / 2).0[3], 209);
        assert!(renderer.scroll(220.0));
        let scrolled = renderer
            .render(&text, &shots, footer, false)
            .expect("scrolled mock frame");
        let fixed = (THUMB_Y as u32 * WIDTH * 4) as usize;
        assert_ne!(first.as_raw()[..fixed], scrolled.as_raw()[..fixed]);
        assert_eq!(first.as_raw()[fixed..], scrolled.as_raw()[fixed..]);
        assert!(scrolled.get_pixel(INSET as u32 + 18, THUMB_Y as u32 + 15).0[0] > 200);

        let blue = encode_shot(RgbaImage::from_pixel(60, 40, Rgba([20, 20, 240, 255])))
            .expect("synthetic JPEG");
        shots.append(blue, Instant::now());
        let new = renderer
            .render(&text, &shots, footer, false)
            .expect("after eviction");
        assert_eq!(renderer.thumbnails.len(), 1);
        assert!(new.get_pixel(INSET as u32 + 18, THUMB_Y as u32 + 15).0[2] > 200);
    }
}
