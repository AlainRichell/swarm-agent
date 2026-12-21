//! Drawing primitives used by the desktop views: panels, chips, vector icons
//! and button surfaces. Interactions live in `app.rs`.

use crate::gfx::Canvas;
use crate::model::{RectF, View};
use crate::text::{Font, TextAlign, TextSystem};
use crate::theme::*;

pub fn panel(canvas: &mut Canvas, rect: RectF, radius: f32) {
    canvas.fill_round_rect(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        radius,
        BG_PANEL,
        0.965,
    );
    canvas.stroke_round_rect(
        rect.x + 0.5,
        rect.y + 0.5,
        rect.w - 1.0,
        rect.h - 1.0,
        radius,
        LINE,
        0.95,
        1.0,
    );
    if rect.w > radius * 2.0 + 12.0 {
        canvas.fill_rect(
            rect.x + radius + 4.0,
            rect.y + 1.0,
            rect.w - radius * 2.0 - 8.0,
            1.0,
            AQUA,
            0.085,
        );
    }
}

pub fn panel_tight(canvas: &mut Canvas, rect: RectF, radius: f32) {
    canvas.fill_round_rect(rect.x, rect.y, rect.w, rect.h, radius, BG_ELEV, 0.72);
    canvas.stroke_round_rect(
        rect.x + 0.5,
        rect.y + 0.5,
        rect.w - 1.0,
        rect.h - 1.0,
        radius,
        LINE,
        0.9,
        1.0,
    );
}

pub fn bracket_corners(
    canvas: &mut Canvas,
    rect: RectF,
    length: f32,
    color: Rgb,
    alpha: f32,
    width: f32,
) {
    let (x0, y0, x1, y1) = (rect.x, rect.y, rect.right(), rect.bottom());
    let corners = [
        (x0, y0, 1.0, 1.0),
        (x1, y0, -1.0, 1.0),
        (x0, y1, 1.0, -1.0),
        (x1, y1, -1.0, -1.0),
    ];
    for (cx, cy, sx, sy) in corners {
        canvas.line(cx, cy, cx + sx * length, cy, color, alpha, width);
        canvas.line(cx, cy, cx, cy + sy * length, color, alpha, width);
    }
}

pub fn chip(
    canvas: &mut Canvas,
    text: &mut TextSystem,
    x: f32,
    y: f32,
    label: &str,
    fg: Rgb,
    bg_alpha: f32,
    border_alpha: f32,
) -> f32 {
    let font = Font::MonoMedium;
    let size = 10.0;
    let tracking = 0.8;
    let (tw, th) = text.measure(label, font, size, tracking);
    let w = (tw + 16.0).max(34.0);
    let h = 22.0;
    canvas.fill_round_rect(x, y, w, h, 4.0, fg, bg_alpha);
    canvas.stroke_round_rect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, 4.0, fg, border_alpha, 1.0);
    canvas.text(
        x + w * 0.5,
        y + (h - th) * 0.5 - 1.0,
        label,
        font,
        size,
        fg,
        tracking,
        TextAlign::Center,
    );
    w
}

pub fn chip_width(text: &mut TextSystem, label: &str) -> f32 {
    let (tw, _) = text.measure(label, Font::MonoMedium, 10.0, 0.8);
    (tw + 16.0).max(34.0)
}

pub fn status_dot(canvas: &mut Canvas, cx: f32, cy: f32, radius: f32, color: Rgb, alpha: f32) {
    canvas.circle(cx, cy, radius + 3.0, color, alpha * 0.10);
    canvas.circle(cx, cy, radius, color, alpha);
}

pub fn icon_cube(
    canvas: &mut Canvas,
    cx: f32,
    cy: f32,
    size: f32,
    top: Rgb,
    left: Rgb,
    right: Rgb,
    alpha: f32,
) {
    let w = size * 0.86;
    let h = size * 0.48;
    let body = size * 0.72;
    let top_pts = [
        (cx, cy - h),
        (cx + w, cy),
        (cx, cy + h),
        (cx - w, cy),
    ];
    let left_pts = [
        (cx - w, cy),
        (cx, cy + h),
        (cx, cy + h + body),
        (cx - w, cy + body),
    ];
    let right_pts = [
        (cx + w, cy),
        (cx, cy + h),
        (cx, cy + h + body),
        (cx + w, cy + body),
    ];
    canvas.polygon(&top_pts, top, alpha);
    canvas.polygon(&left_pts, left, alpha);
    canvas.polygon(&right_pts, right, alpha);
    if let Some(path) = canvas.polygon_path(
        &[
            (cx, cy - h),
            (cx + w, cy),
            (cx + w, cy + body),
            (cx, cy + h + body),
            (cx - w, cy + body),
            (cx - w, cy),
        ],
    ) {
        canvas.stroke_path(&path, AQUA_BRIGHT, alpha * 0.42, 1.0);
    }
    canvas.line(cx, cy + h, cx, cy + h + body, AQUA_BRIGHT, alpha * 0.30, 1.0);
}

pub fn logo_mark(canvas: &mut Canvas, cx: f32, cy: f32, size: f32) {
    canvas.radial_glow(cx, cy + size * 0.1, size * 2.1, AQUA_GLOW, 0.10);
    // Three isometric cubes forming a small stack.
    icon_cube(
        canvas,
        cx - size * 0.60,
        cy + size * 0.34,
        size * 0.60,
        AQUA_BRIGHT,
        AQUA_MID,
        Rgb(18, 108, 99),
        0.95,
    );
    icon_cube(
        canvas,
        cx + size * 0.40,
        cy + size * 0.54,
        size * 0.60,
        Rgb(160, 250, 236),
        Rgb(24, 132, 121),
        AQUA_DIM,
        0.92,
    );
    icon_cube(
        canvas,
        cx - size * 0.10,
        cy - size * 0.10,
        size * 0.68,
        AQUA_BRIGHT,
        AQUA_MID,
        AQUA_DEEP,
        0.98,
    );
}

pub fn icon_chevron(
    canvas: &mut Canvas,
    cx: f32,
    cy: f32,
    size: f32,
    color: Rgb,
    alpha: f32,
    points_down: bool,
    width: f32,
) {
    let s = size * 0.5;
    let (y0, y1) = if points_down {
        (cy - s * 0.5, cy + s * 0.5)
    } else {
        (cy + s * 0.5, cy - s * 0.5)
    };
    canvas.line(cx - s, y0, cx, y1, color, alpha, width);
    canvas.line(cx, y1, cx + s, y0, color, alpha, width);
}

pub fn icon_arrow_right(canvas: &mut Canvas, cx: f32, cy: f32, size: f32, color: Rgb, alpha: f32) {
    let s = size * 0.5;
    canvas.line(cx - s, cy, cx + s, cy, color, alpha, 1.4);
    canvas.line(cx + s - 4.0, cy - 4.0, cx + s, cy, color, alpha, 1.4);
    canvas.line(cx + s - 4.0, cy + 4.0, cx + s, cy, color, alpha, 1.4);
}

pub fn icon_play(canvas: &mut Canvas, cx: f32, cy: f32, size: f32, color: Rgb, alpha: f32) {
    let s = size * 0.5;
    canvas.polygon(
        &[(cx - s * 0.65, cy - s), (cx + s * 0.9, cy), (cx - s * 0.65, cy + s)],
        color,
        alpha,
    );
}

pub fn nav_icon(canvas: &mut Canvas, view: View, cx: f32, cy: f32, color: Rgb, alpha: f32) {
    match view {
        View::Console => {
            let s = 6.0;
            let pts = [
                (cx, cy - s),
                (cx + s, cy - s * 0.45),
                (cx + s, cy + s * 0.45),
                (cx, cy + s),
                (cx - s, cy + s * 0.45),
                (cx - s, cy - s * 0.45),
            ];
            if let Some(path) = canvas.polygon_path(&pts) {
                canvas.stroke_path(&path, color, alpha, 1.2);
            }
            canvas.circle(cx, cy, 2.0, color, alpha);
        }
        View::Runs => {
            for row in 0..3 {
                let y = cy - 5.0 + row as f32 * 5.0;
                canvas.circle(cx - 6.0, y, 1.3, color, alpha);
                canvas.fill_rect(cx - 2.0, y - 0.75, 9.0, 1.5, color, alpha * 0.9);
            }
        }
        View::Sessions => {
            let s = 6.0;
            canvas.stroke_round_rect(cx - s, cy - s + 1.0, s * 2.0, s * 1.55, 2.5, color, alpha, 1.2);
            canvas.polygon(
                &[
                    (cx - s + 2.0, cy + s * 0.5),
                    (cx - s + 6.0, cy + s * 0.5),
                    (cx - s + 2.0, cy + s + 0.5),
                ],
                color,
                alpha,
            );
        }
        View::Catalog => {
            for dx in [-5.0f32, 1.0] {
                for dy in [-5.0f32, 1.0] {
                    canvas.stroke_rect(cx + dx, cy + dy, 4.5, 4.5, color, alpha, 1.2);
                }
            }
        }
        View::Providers => {
            let s = 6.0;
            let pts = [
                (cx, cy - s),
                (cx + s * 0.92, cy - s * 0.5),
                (cx + s * 0.92, cy + s * 0.5),
                (cx, cy + s),
                (cx - s * 0.92, cy + s * 0.5),
                (cx - s * 0.92, cy - s * 0.5),
            ];
            if let Some(path) = canvas.polygon_path(&pts) {
                canvas.stroke_path(&path, color, alpha, 1.2);
            }
            canvas.circle(cx, cy, 2.1, color, alpha);
        }
    }
}

pub fn window_button_icon(canvas: &mut Canvas, kind: WindowIcon, cx: f32, cy: f32, color: Rgb, alpha: f32) {
    match kind {
        WindowIcon::Minimize => {
            canvas.fill_rect(cx - 5.0, cy + 2.0, 10.0, 1.4, color, alpha);
        }
        WindowIcon::Maximize => {
            canvas.stroke_rect(cx - 4.5, cy - 4.5, 9.0, 9.0, color, alpha, 1.3);
        }
        WindowIcon::Restore => {
            canvas.stroke_rect(cx - 5.0, cy - 2.5, 7.5, 7.0, color, alpha, 1.2);
            canvas.stroke_rect(cx - 2.2, cy - 5.0, 7.5, 7.0, color, alpha, 1.2);
        }
        WindowIcon::Close => {
            canvas.line(cx - 4.5, cy - 4.5, cx + 4.5, cy + 4.5, color, alpha, 1.35);
            canvas.line(cx - 4.5, cy + 4.5, cx + 4.5, cy - 4.5, color, alpha, 1.35);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowIcon {
    Minimize,
    Maximize,
    Restore,
    Close,
}

pub fn check_mark(canvas: &mut Canvas, cx: f32, cy: f32, size: f32, color: Rgb, alpha: f32) {
    let s = size * 0.5;
    canvas.line(cx - s, cy, cx - s * 0.15, cy + s * 0.7, color, alpha, 1.6);
    canvas.line(cx - s * 0.15, cy + s * 0.7, cx + s, cy - s * 0.65, color, alpha, 1.6);
}

pub fn cross_mark(canvas: &mut Canvas, cx: f32, cy: f32, size: f32, color: Rgb, alpha: f32) {
    let s = size * 0.5;
    canvas.line(cx - s, cy - s, cx + s, cy + s, color, alpha, 1.5);
    canvas.line(cx - s, cy + s, cx + s, cy - s, color, alpha, 1.5);
}

pub fn label(
    canvas: &mut Canvas,
    x: f32,
    y: f32,
    text: &str,
    font: Font,
    size: f32,
    color: Rgb,
    tracking: f32,
) {
    canvas.text(x, y, text, font, size, color, tracking, TextAlign::Left);
}

pub fn kicker(canvas: &mut Canvas, x: f32, y: f32, text: &str, color: Rgb) {
    canvas.text(
        x,
        y,
        text,
        Font::MonoMedium,
        10.0,
        color,
        1.15,
        TextAlign::Left,
    );
}

pub fn draw_text_block(
    canvas: &mut Canvas,
    text: &mut TextSystem,
    x: f32,
    y: f32,
    width: f32,
    value: &str,
    font: Font,
    size: f32,
    color: Rgb,
    line_height: f32,
    max_lines: usize,
) -> f32 {
    let lines = text.wrap(value, font, size, 0.0, width);
    let mut cursor_y = y;
    for (index, line) in lines.iter().enumerate() {
        if index >= max_lines {
            break;
        }
        canvas.text(x, cursor_y, line, font, size, color, 0.0, TextAlign::Left);
        cursor_y += line_height;
    }
    cursor_y - y
}
