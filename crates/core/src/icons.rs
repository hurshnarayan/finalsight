//! Lucide-style 24x24 vector stroke icons drawn natively with tiny-skia.

use tiny_skia::{LineCap, LineJoin, Paint, PathBuilder, Stroke, Transform};

use crate::theme::Canvas;

/// Named 24x24 stroke icons for the overlay UI (no emojis or dashes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Layers,
    Sparkles,
    Clock,
    MousePointer,
    ScrollText,
    Copy,
    Check,
    Droplet,
    Camera,
    AlertCircle,
    Code,
    Minimize,
    X,
    Sliders,
    Keyboard,
    Shield,
    ArrowLeft,
    RotateCcw,
    Zap,
    Plus,
    Minus,
    ChevronLeft,
    ChevronRight,
    Trash,
    Maximize,
    Settings,
    KeyCtrl,
    KeyShift,
    KeyOption,
    KeyCommand,
    KeyReturn,
    KeySpace,
}

/// Draw `icon` into `frame` at top-left `(x, y)` scaled to `size` pt with `rgba` stroke color.
pub fn draw_icon(frame: &mut Canvas, icon: Icon, x: f32, y: f32, size: f32, rgba: [u8; 4]) {
    let scale = size / 24.0;
    let transform = Transform::from_scale(scale, scale).post_translate(x, y);
    let mut paint = Paint::default();
    paint.set_color_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]);
    paint.anti_alias = true;
    let stroke = Stroke {
        width: 1.85,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };

    let mut path = PathBuilder::new();
    match icon {
        Icon::Layers => {
            path.move_to(12.0, 2.5);
            path.line_to(2.5, 7.5);
            path.line_to(12.0, 12.5);
            path.line_to(21.5, 7.5);
            path.close();
            path.move_to(2.5, 12.0);
            path.line_to(12.0, 17.0);
            path.line_to(21.5, 12.0);
            path.move_to(2.5, 16.5);
            path.line_to(12.0, 21.5);
            path.line_to(21.5, 16.5);
        }
        Icon::Sparkles => {
            path.move_to(12.0, 3.0);
            path.quad_to(12.5, 11.0, 20.5, 11.5);
            path.quad_to(12.5, 12.0, 12.0, 20.0);
            path.quad_to(11.5, 12.0, 3.5, 11.5);
            path.quad_to(11.5, 11.0, 12.0, 3.0);
            path.close();
            path.move_to(18.5, 3.5);
            path.line_to(18.5, 7.0);
            path.move_to(16.75, 5.25);
            path.line_to(20.25, 5.25);
        }
        Icon::Clock => {
            add_circle(&mut path, 12.0, 12.0, 9.0);
            path.move_to(12.0, 7.0);
            path.line_to(12.0, 12.0);
            path.line_to(15.5, 14.0);
        }
        Icon::MousePointer => {
            path.move_to(5.0, 4.0);
            path.line_to(10.5, 19.5);
            path.line_to(13.0, 13.5);
            path.line_to(19.0, 11.0);
            path.close();
        }
        Icon::ScrollText => {
            path.move_to(12.0, 4.0);
            path.line_to(12.0, 20.0);
            path.move_to(7.5, 8.5);
            path.line_to(12.0, 4.0);
            path.line_to(16.5, 8.5);
            path.move_to(7.5, 15.5);
            path.line_to(12.0, 20.0);
            path.line_to(16.5, 15.5);
        }
        Icon::Copy => {
            add_rounded_box(&mut path, 9.0, 9.0, 11.0, 11.0, 2.0);
            path.move_to(5.0, 15.0);
            path.line_to(4.5, 15.0);
            path.quad_to(3.5, 15.0, 3.5, 14.0);
            path.line_to(3.5, 5.0);
            path.quad_to(3.5, 3.5, 5.0, 3.5);
            path.line_to(14.0, 3.5);
            path.quad_to(15.0, 3.5, 15.0, 4.5);
            path.line_to(15.0, 5.0);
        }
        Icon::Check => {
            path.move_to(4.5, 12.5);
            path.line_to(9.5, 17.5);
            path.line_to(19.5, 6.5);
        }
        Icon::Droplet => {
            path.move_to(12.0, 2.8);
            path.cubic_to(16.5, 8.2, 18.5, 11.5, 18.5, 14.8);
            path.cubic_to(18.5, 18.5, 15.6, 21.2, 12.0, 21.2);
            path.cubic_to(8.4, 21.2, 5.5, 18.5, 5.5, 14.8);
            path.cubic_to(5.5, 11.5, 7.5, 8.2, 12.0, 2.8);
            path.close();
        }
        Icon::Camera => {
            path.move_to(14.5, 4.5);
            path.line_to(9.5, 4.5);
            path.line_to(7.5, 7.0);
            path.line_to(4.5, 7.0);
            path.quad_to(2.5, 7.0, 2.5, 9.0);
            path.line_to(2.5, 18.0);
            path.quad_to(2.5, 20.0, 4.5, 20.0);
            path.line_to(19.5, 20.0);
            path.quad_to(21.5, 20.0, 21.5, 18.0);
            path.line_to(21.5, 9.0);
            path.quad_to(21.5, 7.0, 19.5, 7.0);
            path.line_to(16.5, 7.0);
            path.close();
            add_circle(&mut path, 12.0, 13.0, 3.2);
        }
        Icon::AlertCircle => {
            add_circle(&mut path, 12.0, 12.0, 9.0);
            path.move_to(12.0, 8.0);
            path.line_to(12.0, 12.5);
            path.move_to(12.0, 16.0);
            path.line_to(12.0, 16.3);
        }
        Icon::Code => {
            path.move_to(8.0, 8.0);
            path.line_to(3.5, 12.0);
            path.line_to(8.0, 16.0);
            path.move_to(16.0, 8.0);
            path.line_to(20.5, 12.0);
            path.line_to(16.0, 16.0);
            path.move_to(13.8, 5.5);
            path.line_to(10.2, 18.5);
        }
        Icon::Minimize => {
            path.move_to(6.0, 15.0);
            path.line_to(12.0, 9.0);
            path.line_to(18.0, 15.0);
        }
        Icon::X => {
            path.move_to(6.5, 6.5);
            path.line_to(17.5, 17.5);
            path.move_to(17.5, 6.5);
            path.line_to(6.5, 17.5);
        }
        Icon::Sliders => {
            path.move_to(4.0, 7.0);
            path.line_to(20.0, 7.0);
            add_circle(&mut path, 9.0, 7.0, 2.2);
            path.move_to(4.0, 12.0);
            path.line_to(20.0, 12.0);
            add_circle(&mut path, 15.0, 12.0, 2.2);
            path.move_to(4.0, 17.0);
            path.line_to(20.0, 17.0);
            add_circle(&mut path, 10.0, 17.0, 2.2);
        }
        Icon::Keyboard => {
            add_rounded_box(&mut path, 2.5, 5.0, 19.0, 14.0, 2.2);
            path.move_to(6.0, 9.5);
            path.line_to(6.5, 9.5);
            path.move_to(10.0, 9.5);
            path.line_to(10.5, 9.5);
            path.move_to(14.0, 9.5);
            path.line_to(14.5, 9.5);
            path.move_to(18.0, 9.5);
            path.line_to(18.5, 9.5);
            path.move_to(7.5, 15.0);
            path.line_to(16.5, 15.0);
        }
        Icon::Shield => {
            path.move_to(12.0, 2.8);
            path.line_to(19.5, 5.8);
            path.line_to(19.5, 11.5);
            path.cubic_to(19.5, 16.5, 16.2, 19.8, 12.0, 21.5);
            path.cubic_to(7.8, 19.8, 4.5, 16.5, 4.5, 11.5);
            path.line_to(4.5, 5.8);
            path.close();
        }
        Icon::ArrowLeft => {
            path.move_to(19.0, 12.0);
            path.line_to(5.0, 12.0);
            path.move_to(11.0, 6.0);
            path.line_to(5.0, 12.0);
            path.line_to(11.0, 18.0);
        }
        Icon::RotateCcw => {
            path.move_to(4.0, 12.0);
            path.cubic_to(4.0, 7.6, 7.6, 4.0, 12.0, 4.0);
            path.cubic_to(16.4, 4.0, 20.0, 7.6, 20.0, 12.0);
            path.cubic_to(20.0, 16.4, 16.4, 20.0, 12.0, 20.0);
            path.cubic_to(9.2, 20.0, 6.7, 18.5, 5.3, 16.3);
            path.move_to(4.0, 7.0);
            path.line_to(4.0, 12.0);
            path.line_to(9.0, 12.0);
        }
        Icon::Zap => {
            path.move_to(13.0, 2.5);
            path.line_to(4.5, 13.5);
            path.line_to(11.5, 13.5);
            path.line_to(10.5, 21.5);
            path.line_to(19.5, 10.5);
            path.line_to(12.5, 10.5);
            path.close();
        }
        Icon::Plus => {
            path.move_to(12.0, 5.0);
            path.line_to(12.0, 19.0);
            path.move_to(5.0, 12.0);
            path.line_to(19.0, 12.0);
        }
        Icon::Minus => {
            path.move_to(5.0, 12.0);
            path.line_to(19.0, 12.0);
        }
        Icon::ChevronLeft => {
            path.move_to(15.0, 6.0);
            path.line_to(9.0, 12.0);
            path.line_to(15.0, 18.0);
        }
        Icon::ChevronRight => {
            path.move_to(9.0, 6.0);
            path.line_to(15.0, 12.0);
            path.line_to(9.0, 18.0);
        }
        Icon::Trash => {
            path.move_to(4.0, 6.5);
            path.line_to(20.0, 6.5);
            path.move_to(9.5, 6.5);
            path.line_to(9.5, 4.0);
            path.line_to(14.5, 4.0);
            path.line_to(14.5, 6.5);
            path.move_to(6.0, 6.5);
            path.line_to(7.0, 20.0);
            path.line_to(17.0, 20.0);
            path.line_to(18.0, 6.5);
            path.move_to(10.0, 10.5);
            path.line_to(10.0, 16.5);
            path.move_to(14.0, 10.5);
            path.line_to(14.0, 16.5);
        }
        Icon::Maximize => {
            path.move_to(15.0, 4.0);
            path.line_to(20.0, 4.0);
            path.line_to(20.0, 9.0);
            path.move_to(20.0, 4.0);
            path.line_to(13.5, 10.5);
            path.move_to(9.0, 20.0);
            path.line_to(4.0, 20.0);
            path.line_to(4.0, 15.0);
            path.move_to(4.0, 20.0);
            path.line_to(10.5, 13.5);
        }
        Icon::Settings => {
            add_circle(&mut path, 12.0, 12.0, 3.0);
            add_circle(&mut path, 12.0, 12.0, 6.4);
            for step in 0..8 {
                let angle = (step as f32) * std::f32::consts::FRAC_PI_4;
                let (sin, cos) = angle.sin_cos();
                path.move_to(12.0 + cos * 6.4, 12.0 + sin * 6.4);
                path.line_to(12.0 + cos * 9.0, 12.0 + sin * 9.0);
            }
        }
        Icon::KeyCtrl => {
            path.move_to(5.5, 14.5);
            path.line_to(12.0, 7.5);
            path.line_to(18.5, 14.5);
        }
        Icon::KeyShift => {
            path.move_to(12.0, 4.5);
            path.line_to(4.5, 12.5);
            path.line_to(9.0, 12.5);
            path.line_to(9.0, 19.5);
            path.line_to(15.0, 19.5);
            path.line_to(15.0, 12.5);
            path.line_to(19.5, 12.5);
            path.close();
        }
        Icon::KeyOption => {
            path.move_to(4.0, 7.5);
            path.line_to(9.0, 7.5);
            path.line_to(15.5, 17.0);
            path.line_to(20.0, 17.0);
            path.move_to(14.0, 7.5);
            path.line_to(20.0, 7.5);
        }
        Icon::KeyCommand => {
            path.move_to(9.0, 9.0);
            path.line_to(15.0, 9.0);
            path.line_to(15.0, 15.0);
            path.line_to(9.0, 15.0);
            path.close();
            add_circle(&mut path, 6.75, 6.75, 2.25);
            add_circle(&mut path, 17.25, 6.75, 2.25);
            add_circle(&mut path, 17.25, 17.25, 2.25);
            add_circle(&mut path, 6.75, 17.25, 2.25);
        }
        Icon::KeyReturn => {
            path.move_to(18.5, 6.0);
            path.line_to(18.5, 14.0);
            path.line_to(6.0, 14.0);
            path.move_to(10.0, 10.0);
            path.line_to(6.0, 14.0);
            path.line_to(10.0, 18.0);
        }
        Icon::KeySpace => {
            path.move_to(4.5, 13.0);
            path.line_to(4.5, 17.5);
            path.line_to(19.5, 17.5);
            path.line_to(19.5, 13.0);
        }
    }

    if let Some(built) = path.finish() {
        frame.stroke_path_transformed(&built, &paint, &stroke, transform);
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

fn add_rounded_box(path: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32, r: f32) {
    path.move_to(x + r, y);
    path.line_to(x + w - r, y);
    path.quad_to(x + w, y, x + w, y + r);
    path.line_to(x + w, y + h - r);
    path.quad_to(x + w, y + h, x + w - r, y + h);
    path.line_to(x + r, y + h);
    path.quad_to(x, y + h, x, y + h - r);
    path.line_to(x, y + r);
    path.quad_to(x, y, x + r, y);
    path.close();
}
