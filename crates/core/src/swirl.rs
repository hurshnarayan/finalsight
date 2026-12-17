//! Translucent edge-to-edge animated dot-matrix swirl ported from Sizzie's `dot_matrix_swirl.js`.

use tiny_skia::{Paint, PathBuilder};

use crate::theme::Canvas;

/// Draw a subtle static dot-matrix grid matching `.notch-card.expanded`.
pub fn draw_static_dot_grid(frame: &mut Canvas, step: f32, radius: f32, alpha: u8) {
    let w = frame.width() as f32;
    let h = frame.height() as f32;
    let mut paint = Paint::default();
    paint.set_color_rgba8(255, 255, 255, alpha);
    paint.anti_alias = true;

    let mut path = PathBuilder::new();
    let mut y = step * 0.5;
    while y < h - 4.0 {
        let mut x = step * 0.5;
        while x < w - 4.0 {
            add_dot(&mut path, x, y, radius);
            x += step;
        }
        y += step;
    }
    if let Some(built) = path.finish() {
        frame.fill_path(&built, &paint);
    }
}

fn add_dot(path: &mut PathBuilder, cx: f32, cy: f32, r: f32) {
    let k = r * 0.552_284_8;
    path.move_to(cx, cy - r);
    path.cubic_to(cx + k, cy - r, cx + r, cy - k, cx + r, cy);
    path.cubic_to(cx + r, cy + k, cx + k, cy + r, cx, cy + r);
    path.cubic_to(cx - k, cy + r, cx - r, cy + k, cx - r, cy);
    path.cubic_to(cx - r, cy - k, cx - k, cy - r, cx, cy - r);
    path.close();
}
