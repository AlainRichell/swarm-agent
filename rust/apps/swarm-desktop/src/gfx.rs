//! Software vector canvas on tiny-skia. Shapes are rendered into a premultiplied
//! RGBA pixmap; text commands are queued and drawn onto the DIB by the GDI text
//! system in one batched pass.

use std::collections::HashMap;
use std::rc::Rc;

use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path, PathBuilder,
    Pixmap, Point, RadialGradient, Rect, SpreadMode, Stroke, Transform,
};

use crate::text::{Font, TextAlign, TextCmd};
use crate::theme::Rgb;

struct GlowSprite {
    size: u32,
    coverage: Vec<u8>,
}

pub struct Canvas {
    pub pixmap: Pixmap,
    pub width: u32,
    pub height: u32,
    pub texts: Vec<TextCmd>,
    glow_sprites: HashMap<(u32, u32), Rc<GlowSprite>>,
}

impl Canvas {
    pub fn new(width: u32, height: u32) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        let mut pixmap = Pixmap::new(width, height).expect("canvas pixmap allocation failed");
        pixmap.fill(Color::from_rgba8(4, 15, 14, 255));
        Self {
            pixmap,
            width,
            height,
            texts: Vec::new(),
            glow_sprites: HashMap::new(),
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let width = width.max(1);
        let height = height.max(1);
        if width != self.width || height != self.height {
            self.width = width;
            self.height = height;
            self.pixmap = Pixmap::new(width, height).expect("canvas pixmap allocation failed");
        }
    }

    pub fn clear(&mut self) {
        self.texts.clear();
        self.pixmap.fill(Color::from_rgba8(4, 15, 14, 255));
    }

    pub fn blit_background(&mut self, background: &[u8]) {
        let data = self.pixmap.data_mut();
        if data.len() == background.len() {
            data.copy_from_slice(background);
        }
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgb, alpha: f32) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let Some(rect) = Rect::from_xywh(x, y, w, h) else {
            return;
        };
        let paint = solid(color.a(alpha));
        self.pixmap
            .fill_rect(rect, &paint, Transform::identity(), None);
    }

    pub fn fill_rect_vertical(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        top: (Rgb, f32),
        bottom: (Rgb, f32),
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let Some(rect) = Rect::from_xywh(x, y, w, h) else {
            return;
        };
        let Some(shader) = LinearGradient::new(
            Point::from_xy(x, y),
            Point::from_xy(x, y + h),
            vec![
                GradientStop::new(0.0, top.0.a(top.1)),
                GradientStop::new(1.0, bottom.0.a(bottom.1)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) else {
            return;
        };
        let mut paint = Paint::default();
        paint.anti_alias = true;
        paint.shader = shader;
        self.pixmap
            .fill_rect(rect, &paint, Transform::identity(), None);
    }

    pub fn fill_rect_horizontal(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        left: (Rgb, f32),
        right: (Rgb, f32),
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let Some(rect) = Rect::from_xywh(x, y, w, h) else {
            return;
        };
        let Some(shader) = LinearGradient::new(
            Point::from_xy(x, y),
            Point::from_xy(x + w, y),
            vec![
                GradientStop::new(0.0, left.0.a(left.1)),
                GradientStop::new(1.0, right.0.a(right.1)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) else {
            return;
        };
        let mut paint = Paint::default();
        paint.anti_alias = true;
        paint.shader = shader;
        self.pixmap
            .fill_rect(rect, &paint, Transform::identity(), None);
    }

    pub fn fill_round_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        color: Rgb,
        alpha: f32,
    ) {
        if let Some(path) = rounded_rect_path(x, y, w, h, radius) {
            self.fill_path(&path, color, alpha);
        }
    }

    pub fn fill_round_rect_gradient(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        top: (Rgb, f32),
        bottom: (Rgb, f32),
    ) {
        let Some(path) = rounded_rect_path(x, y, w, h, radius) else {
            return;
        };
        let Some(shader) = LinearGradient::new(
            Point::from_xy(x, y),
            Point::from_xy(x, y + h),
            vec![
                GradientStop::new(0.0, top.0.a(top.1)),
                GradientStop::new(1.0, bottom.0.a(bottom.1)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) else {
            return;
        };
        let mut paint = Paint::default();
        paint.anti_alias = true;
        paint.shader = shader;
        self.pixmap
            .fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }

    pub fn stroke_round_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        color: Rgb,
        alpha: f32,
        width: f32,
    ) {
        if let Some(path) = rounded_rect_path(x, y, w, h, radius) {
            self.stroke_path(&path, color, alpha, width);
        }
    }

    pub fn stroke_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: Rgb,
        alpha: f32,
        width: f32,
    ) {
        if let Some(path) = polygon_path(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)], true)
        {
            self.stroke_path(&path, color, alpha, width);
        }
    }

    pub fn fill_path(&mut self, path: &Path, color: Rgb, alpha: f32) {
        let paint = solid(color.a(alpha));
        self.pixmap
            .fill_path(path, &paint, FillRule::Winding, Transform::identity(), None);
    }

    pub fn fill_path_paint(&mut self, path: &Path, paint: &Paint) {
        self.pixmap
            .fill_path(path, paint, FillRule::Winding, Transform::identity(), None);
    }

    pub fn stroke_path(&mut self, path: &Path, color: Rgb, alpha: f32, width: f32) {
        let paint = solid(color.a(alpha));
        let mut stroke = Stroke::default();
        stroke.width = width.max(0.25);
        stroke.line_cap = LineCap::Butt;
        stroke.line_join = LineJoin::Miter;
        self.pixmap
            .stroke_path(path, &paint, &stroke, Transform::identity(), None);
    }

    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, color: Rgb, alpha: f32, width: f32) {
        let mut pb = PathBuilder::new();
        pb.move_to(x0, y0);
        pb.line_to(x1, y1);
        if let Some(path) = pb.finish() {
            let paint = solid(color.a(alpha));
            let mut stroke = Stroke::default();
            stroke.width = width.max(0.25);
            stroke.line_cap = LineCap::Butt;
            self.pixmap
                .stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
    }

    pub fn dashed_line(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        color: Rgb,
        alpha: f32,
        width: f32,
        dash: f32,
        gap: f32,
    ) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let length = (dx * dx + dy * dy).sqrt();
        if length <= 0.01 {
            return;
        }
        let ux = dx / length;
        let uy = dy / length;
        let mut cursor = 0.0;
        while cursor < length {
            let end = (cursor + dash).min(length);
            self.line(
                x0 + ux * cursor,
                y0 + uy * cursor,
                x0 + ux * end,
                y0 + uy * end,
                color,
                alpha,
                width,
            );
            cursor += dash + gap;
        }
    }

    pub fn polygon(&mut self, points: &[(f32, f32)], color: Rgb, alpha: f32) {
        if let Some(path) = polygon_path(points, true) {
            self.fill_path(&path, color, alpha);
        }
    }

    pub fn polygon_path(&self, points: &[(f32, f32)]) -> Option<Path> {
        polygon_path(points, true)
    }

    pub fn diamond(&mut self, cx: f32, cy: f32, half_w: f32, half_h: f32, color: Rgb, alpha: f32) {
        self.polygon(
            &[
                (cx, cy - half_h),
                (cx + half_w, cy),
                (cx, cy + half_h),
                (cx - half_w, cy),
            ],
            color,
            alpha,
        );
    }

    pub fn diamond_stroke(
        &mut self,
        cx: f32,
        cy: f32,
        half_w: f32,
        half_h: f32,
        color: Rgb,
        alpha: f32,
        width: f32,
    ) {
        if let Some(path) = polygon_path(
            &[
                (cx, cy - half_h),
                (cx + half_w, cy),
                (cx, cy + half_h),
                (cx - half_w, cy),
            ],
            true,
        ) {
            self.stroke_path(&path, color, alpha, width);
        }
    }

    pub fn circle(&mut self, cx: f32, cy: f32, radius: f32, color: Rgb, alpha: f32) {
        let mut pb = PathBuilder::new();
        pb.push_circle(cx, cy, radius.max(0.1));
        if let Some(path) = pb.finish() {
            self.fill_path(&path, color, alpha);
        }
    }

    pub fn ring(&mut self, cx: f32, cy: f32, radius: f32, color: Rgb, alpha: f32, width: f32) {
        let mut pb = PathBuilder::new();
        pb.push_circle(cx, cy, radius.max(0.1));
        if let Some(path) = pb.finish() {
            self.stroke_path(&path, color, alpha, width);
        }
    }

    pub fn radial_glow(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        color: Rgb,
        core_alpha: f32,
    ) {
        if radius <= 0.5 || core_alpha <= 0.002 {
            return;
        }
        let diameter = ((radius * 2.0).ceil() as u32).max(3);
        let color_key = ((color.0 as u32) << 16) | ((color.1 as u32) << 8) | color.2 as u32;
        let key = (diameter, color_key);
        let sprite = if let Some(sprite) = self.glow_sprites.get(&key) {
            sprite.clone()
        } else {
            let sprite = Rc::new(build_glow_sprite(diameter));
            self.glow_sprites.insert(key, sprite.clone());
            sprite
        };
        let left = (cx - radius).round() as i32;
        let top = (cy - radius).round() as i32;
        let opacity = (core_alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
        blit_glow(
            &mut self.pixmap,
            &sprite,
            left,
            top,
            (color.0, color.1, color.2),
            opacity,
        );
    }

    pub fn ellipse_glow(
        &mut self,
        cx: f32,
        cy: f32,
        half_w: f32,
        half_h: f32,
        color: Rgb,
        core_alpha: f32,
    ) {
        self.radial_glow(cx, cy, half_w.max(half_h), color, core_alpha);
    }

    pub fn text(
        &mut self,
        x: f32,
        y: f32,
        text: impl Into<String>,
        font: Font,
        size: f32,
        color: Rgb,
        tracking: f32,
        align: TextAlign,
    ) {
        self.texts.push(TextCmd {
            x,
            y,
            text: text.into(),
            font,
            size,
            color,
            tracking,
            align,
        });
    }
}

fn build_glow_sprite(diameter: u32) -> GlowSprite {
    let size = diameter.max(3);
    let mut coverage = vec![0u8; (size * size) as usize];
    let radius = size as f32 * 0.5;
    let center = radius - 0.5;
    for y in 0..size {
        for x in 0..size {
            let dx = (x as f32 - center) / radius;
            let dy = (y as f32 - center) / radius;
            let t = (dx * dx + dy * dy).sqrt();
            if t >= 1.0 {
                continue;
            }
            let profile = if t <= 0.45 {
                1.0 - (1.0 - 0.42) * (t / 0.45)
            } else {
                0.42 * (1.0 - (t - 0.45) / 0.55)
            };
            let value = (profile * 255.0).round().clamp(0.0, 255.0) as u8;
            coverage[(y * size + x) as usize] = value;
        }
    }
    GlowSprite { size, coverage }
}

fn blit_glow(
    pixmap: &mut Pixmap,
    sprite: &GlowSprite,
    left: i32,
    top: i32,
    color: (u8, u8, u8),
    opacity: u32,
) {
    let width = pixmap.width() as i32;
    let height = pixmap.height() as i32;
    let size = sprite.size as i32;
    let x0 = left.max(0);
    let y0 = top.max(0);
    let x1 = (left + size).min(width);
    let y1 = (top + size).min(height);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let data = pixmap.data_mut();
    let mut alpha_lut = [0u32; 256];
    for (index, slot) in alpha_lut.iter_mut().enumerate() {
        *slot = (index as u32 * opacity + 127) / 255;
    }
    let (r, g, b) = (color.0 as u32, color.1 as u32, color.2 as u32);
    for dy in y0..y1 {
        let sy = (dy - top) as usize;
        let sprite_row = sy * sprite.size as usize;
        let mut index = ((dy * width + x0) * 4) as usize;
        for dx in x0..x1 {
            let cov = sprite.coverage[sprite_row + (dx - left) as usize] as usize;
            if cov != 0 {
                let a = alpha_lut[cov];
                if a != 0 {
                    let inv = 256 - a;
                    data[index] = ((r * a + data[index] as u32 * inv) >> 8) as u8;
                    data[index + 1] =
                        ((g * a + data[index + 1] as u32 * inv) >> 8) as u8;
                    data[index + 2] =
                        ((b * a + data[index + 2] as u32 * inv) >> 8) as u8;
                }
            }
            index += 4;
        }
    }
}

pub fn solid(color: Color) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.anti_alias = true;
    paint.set_color(color);
    paint
}

pub fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = radius.max(0.0).min(w * 0.5).min(h * 0.5);
    let mut pb = PathBuilder::new();
    if r <= 0.01 {
        pb.move_to(x, y);
        pb.line_to(x + w, y);
        pb.line_to(x + w, y + h);
        pb.line_to(x, y + h);
        pb.close();
        return pb.finish();
    }
    let k = 0.552_284_8 * r;
    let (x0, y0, x1, y1) = (x, y, x + w, y + h);
    pb.move_to(x0 + r, y0);
    pb.line_to(x1 - r, y0);
    pb.cubic_to(x1 - r + k, y0, x1, y0 + r - k, x1, y0 + r);
    pb.line_to(x1, y1 - r);
    pb.cubic_to(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1);
    pb.line_to(x0 + r, y1);
    pb.cubic_to(x0 + r - k, y1, x0, y1 - r + k, x0, y1 - r);
    pb.line_to(x0, y0 + r);
    pb.cubic_to(x0, y0 + r - k, x0 + r - k, y0, x0 + r, y0);
    pb.close();
    pb.finish()
}

pub fn polygon_path(points: &[(f32, f32)], close: bool) -> Option<Path> {
    if points.len() < 2 {
        return None;
    }
    let mut pb = PathBuilder::new();
    pb.move_to(points[0].0, points[0].1);
    for &(x, y) in &points[1..] {
        pb.line_to(x, y);
    }
    if close {
        pb.close();
    }
    pb.finish()
}

pub fn hex_color(r: u8, g: u8, b: u8, a: f32) -> Color {
    Color::from_rgba8(r, g, b, (a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// Draw a four-point sparkle; used as a small divider ornament.
pub fn sparkle(canvas: &mut Canvas, cx: f32, cy: f32, size: f32, color: Rgb, alpha: f32) {
    canvas.polygon(
        &[
            (cx, cy - size),
            (cx + size * 0.28, cy - size * 0.28),
            (cx + size, cy),
            (cx + size * 0.28, cy + size * 0.28),
            (cx, cy + size),
            (cx - size * 0.28, cy + size * 0.28),
            (cx - size, cy),
            (cx - size * 0.28, cy - size * 0.28),
        ],
        color,
        alpha,
    );
}
