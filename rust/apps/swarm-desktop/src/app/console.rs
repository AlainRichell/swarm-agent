//! Harness console view: composer, stage pipeline, rendered reply and the cube
//! reactor hero.

use std::time::Instant;

use tiny_skia::{GradientStop, LinearGradient, Paint, Point, SpreadMode, Transform};

use super::*;
use crate::gfx::{self, Canvas};
use crate::model::{console_layout, ConsoleLayout, RectF, StagePhase, TurnDisplay};
use crate::text::{Font, TextAlign, TextSystem};
use crate::theme::*;
use crate::ui;

const REACTOR_W: f32 = 46.0;
const REACTOR_H: f32 = 26.5;
const REACTOR_BODY: f32 = 36.0;
const FLOOR_OFFSET: f32 = 22.0;

#[derive(Clone, Copy)]
struct CubeSlot {
    i: f32,
    j: f32,
    k: f32,
    stage: usize,
    order: usize,
}

const CUBES: [CubeSlot; 7] = [
    CubeSlot { i: 0.0, j: 0.0, k: 0.0, stage: 0, order: 0 },
    CubeSlot { i: 1.0, j: 0.0, k: 0.0, stage: 1, order: 0 },
    CubeSlot { i: 0.0, j: 1.0, k: 0.0, stage: 1, order: 1 },
    CubeSlot { i: 1.0, j: 1.0, k: 0.0, stage: 2, order: 0 },
    CubeSlot { i: 0.0, j: 0.0, k: 1.0, stage: 3, order: 0 },
    CubeSlot { i: 1.0, j: 1.0, k: 1.0, stage: 3, order: 1 },
    CubeSlot { i: 0.0, j: 0.0, k: 2.0, stage: 4, order: 0 },
];
const CUBE_DRAW_ORDER: [usize; 7] = [0, 4, 6, 1, 2, 3, 5];

impl App {
    pub(super) fn draw_console(&mut self, canvas: &mut Canvas, text: &mut TextSystem) {
        let layout = console_layout(self.width as f32, self.height as f32);

        if self.provider_menu_open {
            if let Some((cx, cy)) = self.click.take() {
                let menu = layout.provider_menu;
                let mut picked = None;
                for index in 0..self.providers.len().min(5) {
                    let row = RectF::new(
                        menu.x + 5.0,
                        menu.y + 5.0 + index as f32 * 38.0,
                        menu.w - 10.0,
                        36.0,
                    );
                    if row.contains(cx, cy) {
                        picked = Some(index);
                        break;
                    }
                }
                if let Some(index) = picked {
                    if let Some(provider) = self.providers.get(index) {
                        self.provider_id = provider.id.clone();
                    }
                }
                self.provider_menu_open = false;
                self.click_handled = true;
            }
        }

        if !self.provider_menu_open {
            if let Some((cx, cy)) = self.click {
                if !layout.composer.contains(cx, cy) {
                    self.composer_focus = false;
                }
            }
        }

        let c0 = Instant::now();
        self.draw_console_header(canvas, text, &layout);
        let c1 = Instant::now();
        self.draw_stage_strip(canvas, text, &layout);
        let c2 = Instant::now();
        self.draw_composer(canvas, text, &layout);
        let c3 = Instant::now();
        self.draw_output(canvas, text, &layout);
        let c4 = Instant::now();
        self.draw_hero(canvas, text, &layout);
        let c5 = Instant::now();

        if self.provider_menu_open {
            self.draw_provider_menu(canvas, text, &layout);
        }
        if std::env::var_os("SWARM_PROFILE_FILE").is_some() && self.profile_tick() {
            profile_append(&format!(
                "console header={:.2} stages={:.2} composer={:.2} output={:.2} hero={:.2}",
                (c1 - c0).as_secs_f64() * 1000.0,
                (c2 - c1).as_secs_f64() * 1000.0,
                (c3 - c2).as_secs_f64() * 1000.0,
                (c4 - c3).as_secs_f64() * 1000.0,
                (c5 - c4).as_secs_f64() * 1000.0,
            ));
        }
    }

    fn draw_console_header(
        &mut self,
        canvas: &mut Canvas,
        text: &mut TextSystem,
        layout: &ConsoleLayout,
    ) {
        let content = layout.content;
        ui::kicker(canvas, content.x, content.y + 1.0, self.view.kicker(), AQUA_MID);
        canvas.text(
            content.x,
            content.y + 16.0,
            self.view.title(),
            Font::DisplaySemi,
            25.0,
            TEXT,
            0.2,
            TextAlign::Left,
        );

        let badges = [
            ("CATALOG", format!("{:02}", self.catalog_tasks.len())),
            ("RUNS", format!("{:02}", self.runs.len())),
            ("SESSIONS", format!("{:02}", self.sessions.len())),
        ];
        let bw = 102.0;
        let bh = 38.0;
        let gap = 7.0;
        let total = bw * badges.len() as f32 + gap * (badges.len() as f32 - 1.0);
        let start_x = content.right() - total;
        let y = content.y + 5.0;
        for (index, (label, value)) in badges.iter().enumerate() {
            let x = start_x + index as f32 * (bw + gap);
            canvas.fill_round_rect(x, y, bw, bh, 7.0, BG_PANEL_2, 0.72);
            canvas.stroke_round_rect(x + 0.5, y + 0.5, bw - 1.0, bh - 1.0, 7.0, LINE, 0.85, 1.0);
            canvas.fill_rect(x + 10.0, y + 1.0, 26.0, 1.0, AQUA, 0.55);
            canvas.text(x + 11.0, y + 8.0, *label, Font::MonoMedium, 8.6, TEXT_FAINT, 1.0, TextAlign::Left);
            canvas.text(
                x + bw - 11.0,
                y + 15.0,
                value,
                Font::MonoBold,
                15.0,
                AQUA_BRIGHT,
                0.4,
                TextAlign::Right,
            );
        }
    }

    fn draw_stage_strip(
        &mut self,
        canvas: &mut Canvas,
        text: &mut TextSystem,
        layout: &ConsoleLayout,
    ) {
        let r = layout.stage_strip;
        let gap = 8.0;
        let w = (r.w - gap * 4.0) / 5.0;
        let idle = !self.running && self.run_started.is_none() && self.last_turn.is_none();
        let now = Instant::now();

        // connectors
        for index in 0..4 {
            let x0 = r.x + (index as f32 + 1.0) * w + index as f32 * gap;
            let x1 = x0 + gap;
            let y = r.y + r.h * 0.5;
            canvas.line(x0, y, x1, y, LINE_BRIGHT, 0.75, 1.0);
        }

        for index in 0..5 {
            let rect = RectF::new(r.x + index as f32 * (w + gap), r.y, w, r.h);
            let phase = self.stage_phase[index];
            let (bg_color, bg_alpha, border_color, border_alpha, text_color) = match phase {
                StagePhase::Active => (AQUA, 0.10, AQUA, 0.72, AQUA_BRIGHT),
                StagePhase::Done => (AQUA_MID, 0.065, AQUA_MID, 0.42, TEXT),
                StagePhase::Failed => (CORAL, 0.12, CORAL, 0.78, Rgb(255, 186, 190)),
                StagePhase::Pending => {
                    if idle {
                        (BG_INK, 0.38, LINE, 0.62, TEXT_FAINT)
                    } else {
                        (BG_INK, 0.34, LINE, 0.72, TEXT_FAINT)
                    }
                }
            };
            canvas.fill_round_rect(rect.x, rect.y, rect.w, rect.h, 7.0, bg_color, bg_alpha);
            canvas.stroke_round_rect(
                rect.x + 0.5,
                rect.y + 0.5,
                rect.w - 1.0,
                rect.h - 1.0,
                7.0,
                border_color,
                border_alpha,
                1.0,
            );
            if phase == StagePhase::Active {
                canvas.radial_glow(rect.center_x(), rect.center_y(), rect.w * 0.8, AQUA_GLOW, 0.10);
            }

            canvas.text(
                rect.x + 10.0,
                rect.y + 8.0,
                format!("0{}", index + 1),
                Font::MonoMedium,
                8.6,
                if phase == StagePhase::Active { AQUA } else { TEXT_FAINT },
                0.6,
                TextAlign::Left,
            );
            canvas.text(
                rect.x + 10.0,
                rect.y + 24.0,
                swarm_harness::Stage::ALL[index].label(),
                Font::DisplaySemi,
                11.2,
                text_color,
                0.55,
                TextAlign::Left,
            );

            // Status mark, top right.
            let mark_x = rect.right() - 14.0;
            let mark_y = rect.y + 14.0;
            match phase {
                StagePhase::Done => ui::check_mark(canvas, mark_x, mark_y, 7.0, AQUA, 0.95),
                StagePhase::Failed => ui::cross_mark(canvas, mark_x, mark_y, 7.0, CORAL, 0.95),
                StagePhase::Active => {
                    let pulse = 0.55 + 0.4 * ((now.elapsed().as_secs_f32()) * 0.0).sin().abs();
                    canvas.ring(mark_x, mark_y, 3.4, AQUA, 0.9, 1.2);
                    canvas.circle(mark_x, mark_y, 1.6, AQUA_BRIGHT, pulse);
                }
                StagePhase::Pending => {
                    canvas.ring(mark_x, mark_y, 2.8, TEXT_FAINT, 0.65, 1.0);
                }
            }

            // Progress bar.
            let track = RectF::new(rect.x + 10.0, rect.bottom() - 11.0, rect.w - 20.0, 3.0);
            canvas.fill_round_rect(track.x, track.y, track.w, track.h, 1.5, BG_INK, 0.7);
            match phase {
                StagePhase::Done => {
                    canvas.fill_round_rect(track.x, track.y, track.w, track.h, 1.5, AQUA, 0.9);
                }
                StagePhase::Failed => {
                    canvas.fill_round_rect(track.x, track.y, track.w, track.h, 1.5, CORAL, 0.9);
                }
                StagePhase::Active => {
                    let elapsed = self.stage_started[index]
                        .map(|started| started.elapsed().as_secs_f32())
                        .unwrap_or(0.0);
                    let seg = track.w * 0.38;
                    let travel = (track.w - seg).max(0.1);
                    let progress = (elapsed * 0.85) % 1.0;
                    let offset = progress * travel;
                    canvas.fill_round_rect(track.x + offset, track.y, seg, track.h, 1.5, AQUA_BRIGHT, 0.95);
                    canvas.fill_round_rect(track.x, track.y, offset, track.h, 1.5, AQUA, 0.55);
                }
                StagePhase::Pending => {}
            }
        }
    }

    fn draw_composer(
        &mut self,
        canvas: &mut Canvas,
        text: &mut TextSystem,
        layout: &ConsoleLayout,
    ) {
        let r = layout.composer;
        ui::panel(canvas, r, 10.0);
        let harness_ready = self.harness.is_some();
        let enabled = !self.running && harness_ready;
        let focused = self.composer_focus && enabled;
        if focused {
            canvas.radial_glow(r.x + 130.0, r.y + 10.0, 170.0, AQUA_GLOW, 0.055);
            canvas.stroke_round_rect(
                r.x + 0.5,
                r.y + 0.5,
                r.w - 1.0,
                r.h - 1.0,
                10.0,
                AQUA,
                0.42,
                1.0,
            );
        }
        ui::bracket_corners(canvas, r.shrink(4.0), 14.0, AQUA, if focused { 0.58 } else { 0.26 }, 1.0);

        ui::kicker(canvas, r.x + 16.0, r.y + 11.0, "REQUEST / NATURAL LANGUAGE", if enabled { AQUA_MID } else { TEXT_FAINT });
        let meta = if self.running {
            "TURN IN FLIGHT · STREAMING".to_string()
        } else if !harness_ready {
            "HARNESS OFFLINE".to_string()
        } else {
            format!("TASK · {}  /  CTRL+ENTER", self.task_id)
        };
        canvas.text(
            r.right() - 16.0,
            r.y + 11.0,
            meta,
            Font::MonoMedium,
            8.6,
            if self.running { AMBER } else { TEXT_FAINT },
            0.7,
            TextAlign::Right,
        );

        let area = layout.input_area;
        let area_hit = RectF::new(area.x - 4.0, area.y - 4.0, area.w + 8.0, area.h + 6.0);
        let input_font = Font::DisplayMedium;
        let input_size = 15.0;
        let input_lh = 21.0;
        let placeholder = if !harness_ready {
            "Harness offline. Check the project path and restart SWARM desktop."
        } else if self.running {
            "Agents are working. The harness validates the envelope and renders only what matters."
        } else {
            "Describe the outcome. SWARM picks one catalog task, validates the envelope and renders only what matters."
        };

        if self.input.text.is_empty() {
            let lines = text.wrap(placeholder, Font::Display, input_size, 0.0, area.w - 4.0);
            for (index, line) in lines.iter().take(3).enumerate() {
                canvas.text(
                    area.x,
                    area.y + index as f32 * input_lh,
                    line,
                    Font::Display,
                    input_size,
                    if enabled { TEXT_FAINT } else { TEXT_FAINT.mix(BG_PANEL, 0.35) },
                    0.0,
                    TextAlign::Left,
                );
            }
            if focused {
                self.draw_caret(canvas, area.x, area.y + 2.0, 18.0);
            }
        } else {
            let lines = text.wrap(&self.input.text, input_font, input_size, 0.0, area.w - 4.0);
            let visible = 3usize;
            self.input.cursor = self.input.cursor.min(self.input.text.len());
            let prefix = &self.input.text[..self.input.cursor];
            let prefix_lines = text.wrap(prefix, input_font, input_size, 0.0, area.w - 4.0);
            let caret_line = prefix_lines.len().saturating_sub(1);
            let caret_x = area.x
                + prefix_lines
                    .last()
                    .map(|line| text.measure(line, input_font, input_size, 0.0).0)
                    .unwrap_or(0.0);
            let start = if caret_line >= visible { caret_line + 1 - visible } else { 0 };
            for (offset, line) in lines.iter().skip(start).take(visible).enumerate() {
                let y = area.y + offset as f32 * input_lh;
                canvas.text(
                    area.x,
                    y,
                    line,
                    input_font,
                    input_size,
                    if enabled { TEXT } else { TEXT_DIM },
                    0.0,
                    TextAlign::Left,
                );
            }
            if focused {
                let caret_y = area.y + (caret_line - start) as f32 * input_lh + 2.0;
                self.draw_caret(canvas, caret_x, caret_y, 18.0);
            }
        }

        // Input hit area.
        if enabled && self.hovered(area_hit) {
            self.cursor = CursorKind::IBeam;
        }
        if enabled {
            let was_focused = self.composer_focus;
            if self.take_click_in(area_hit) {
                self.composer_focus = true;
                self.input.touch();
                if !was_focused {
                    self.input.cursor = self.input.text.len();
                }
            }
        }

        canvas.fill_rect(r.x + 16.0, area.bottom() + 5.0, r.w - 32.0, 1.0, LINE, 0.55);

        // Task pills.
        let tasks: [(&str, &str); 3] = [
            ("bootstrap-slice", "SCOPE"),
            ("guided-feature", "FEATURE"),
            ("change-flow", "FLOW"),
        ];
        for (index, (id, short)) in tasks.iter().enumerate() {
            let rect = layout.task_pills[index];
            let active = self.task_id == *id;
            let hovered = enabled && self.hovered(rect);
            if hovered {
                self.cursor = CursorKind::Hand;
            }
            if self.take_click_in(rect) && enabled {
                self.task_id = id.to_string();
                self.composer_focus = true;
            }
            canvas.fill_round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                6.0,
                if active { AQUA } else { BG_INK },
                if active { 0.13 } else { 0.42 },
            );
            canvas.stroke_round_rect(
                rect.x + 0.5,
                rect.y + 0.5,
                rect.w - 1.0,
                rect.h - 1.0,
                6.0,
                if active {
                    AQUA
                } else if hovered {
                    LINE_BRIGHT
                } else {
                    LINE
                },
                if active { 0.72 } else { 0.85 },
                1.0,
            );
            if active {
                canvas.fill_round_rect(rect.x, rect.bottom() - 2.0, rect.w, 2.0, 1.0, AQUA, 0.95);
                canvas.radial_glow(rect.center_x(), rect.center_y(), rect.w * 0.65, AQUA_GLOW, 0.07);
            }
            let diamond_color = if active { AQUA_BRIGHT } else { TEXT_FAINT };
            canvas.diamond(rect.x + 12.0, rect.center_y(), 3.2, 3.2, diamond_color, if active { 1.0 } else { 0.8 });
            let label_color = if active {
                AQUA_BRIGHT
            } else if hovered && enabled {
                TEXT
            } else {
                TEXT_DIM
            };
            let (_, th) = text.measure(short, Font::DisplaySemi, 11.0, 0.7);
            canvas.text(
                rect.x + 22.0,
                rect.center_y() - th * 0.5 - 1.0,
                *short,
                Font::DisplaySemi,
                11.0,
                label_color,
                0.7,
                TextAlign::Left,
            );
        }

        // Provider selector.
        let provider_rect = layout.provider_button;
        let provider_hovered = enabled && self.hovered(provider_rect);
        if provider_hovered {
            self.cursor = CursorKind::Hand;
        }
        let provider_clicked = enabled && self.take_click_in(provider_rect);
        button_surface(canvas, provider_rect, ButtonKind::Outline, provider_hovered, false, enabled);
        let provider = self.providers.iter().find(|p| p.id == self.provider_id).cloned();
        canvas.text(
            provider_rect.x + 11.0,
            provider_rect.y + 6.0,
            "PROVIDER",
            Font::MonoMedium,
            8.0,
            TEXT_FAINT,
            0.9,
            TextAlign::Left,
        );
        let provider_label = provider.as_ref().map(|p| p.label.as_str()).unwrap_or("None");
        let provider_clipped = clip_text(text, provider_label, Font::DisplaySemi, 12.6, provider_rect.w - 42.0);
        canvas.text(
            provider_rect.x + 11.0,
            provider_rect.y + 17.0,
            provider_clipped,
            Font::DisplaySemi,
            12.6,
            if enabled { TEXT } else { TEXT_FAINT },
            0.35,
            TextAlign::Left,
        );
        let available = provider.as_ref().map(|p| p.available).unwrap_or(false);
        ui::status_dot(
            canvas,
            provider_rect.right() - 14.0,
            provider_rect.center_y(),
            2.4,
            if available { AQUA } else { AMBER },
            0.95,
        );
        ui::icon_chevron(
            canvas,
            provider_rect.right() - 26.0,
            provider_rect.center_y(),
            7.0,
            if provider_hovered { AQUA_BRIGHT } else { TEXT_DIM },
            0.9,
            !self.provider_menu_open,
            1.3,
        );
        if provider_clicked {
            self.provider_menu_open = !self.provider_menu_open;
            self.composer_focus = true;
        }

        // Dispatch button.
        let dispatch_rect = layout.dispatch_button;
        let has_text = !self.input.is_empty();
        let dispatch_enabled = !self.running && harness_ready;
        let dispatch_hovered = dispatch_enabled && self.hovered(dispatch_rect);
        if dispatch_hovered {
            self.cursor = CursorKind::Hand;
        }
        let dispatch_clicked = dispatch_enabled && self.take_click_in(dispatch_rect);
        let primary_look = has_text && dispatch_enabled;
        button_surface(
            canvas,
            dispatch_rect,
            if primary_look || self.running {
                ButtonKind::Primary
            } else {
                ButtonKind::Outline
            },
            dispatch_hovered,
            self.pointer_down && dispatch_hovered,
            primary_look,
        );
        let elapsed = self.run_started.map(|s| s.elapsed().as_secs_f32()).unwrap_or(0.0);
        let dots = ((elapsed * 3.0).floor() as usize % 4).min(3);
        let dispatch_label = if self.running {
            format!("WORKING{}", ".".repeat(dots))
        } else {
            "DISPATCH".to_string()
        };
        let label_color = if self.running {
            TEXT_FAINT
        } else if primary_look {
            TEXT_ON_AQUA
        } else if dispatch_hovered {
            AQUA_BRIGHT
        } else {
            TEXT_DIM
        };
        let (_, th) = text.measure(&dispatch_label, Font::MonoBold, 10.4, 0.9);
        canvas.text(
            dispatch_rect.center_x() + if self.running { 0.0 } else { -2.0 },
            dispatch_rect.center_y() - th * 0.5 - 1.0,
            &dispatch_label,
            Font::MonoBold,
            10.4,
            label_color,
            0.9,
            TextAlign::Center,
        );
        if !self.running {
            let arrow_x = dispatch_rect.right() - 17.0;
            let arrow_y = dispatch_rect.center_y();
            match (primary_look, dispatch_hovered) {
                (true, _) => {
                    canvas.polygon(
                        &[(arrow_x - 4.0, arrow_y - 4.5), (arrow_x + 3.5, arrow_y), (arrow_x - 4.0, arrow_y + 4.5)],
                        TEXT_ON_AQUA,
                        0.9,
                    );
                }
                (false, true) => ui::icon_arrow_right(canvas, arrow_x, arrow_y, 9.0, AQUA_BRIGHT, 0.9),
                _ => ui::icon_arrow_right(canvas, arrow_x, arrow_y, 9.0, TEXT_FAINT, 0.8),
            }
        }
        if dispatch_clicked {
            self.composer_focus = true;
            self.submit_request();
        }

        // Clicking flat composer chrome focuses the input.
        if enabled {
            if let Some((cx, cy)) = self.click {
                if r.contains(cx, cy) {
                    self.composer_focus = true;
                    self.click_handled = true;
                    self.click = None;
                }
            }
        }
    }

    fn draw_caret(&mut self, canvas: &mut Canvas, x: f32, y: f32, height: f32) {
        let elapsed = self.input.blink_epoch.elapsed().as_secs_f32();
        if (elapsed * 1.9) % 1.0 < 0.55 {
            canvas.fill_rect(x, y, 2.0, height, AQUA_BRIGHT, 0.92);
        }
    }

    fn draw_output(
        &mut self,
        canvas: &mut Canvas,
        text: &mut TextSystem,
        layout: &ConsoleLayout,
    ) {
        let r = layout.output;
        ui::panel(canvas, r, 10.0);
        let content = RectF::new(r.x + 16.0, r.y + 46.0, r.w - 32.0, (r.h - 58.0).max(60.0));

        let (header, header_color) = if self.running {
            ("AGENT STREAM / LIVE", AQUA)
        } else if let Some(turn) = &self.last_turn {
            match turn.status {
                TurnStatus::Done => ("RENDER OUTPUT / DONE", AQUA_MID),
                TurnStatus::NeedsInput => ("RENDER OUTPUT / NEEDS INPUT", AMBER),
                TurnStatus::Blocked => ("RENDER OUTPUT / BLOCKED", CORAL),
                TurnStatus::Failed => ("RENDER OUTPUT / FAILED", CORAL),
                TurnStatus::Running => ("RENDER OUTPUT / LIVE", AQUA_MID),
            }
        } else if self.startup_error.is_some() {
            ("HARNESS OFFLINE", CORAL)
        } else {
            ("RENDER OUTPUT / AWAITING DISPATCH", TEXT_FAINT)
        };
        ui::kicker(canvas, r.x + 16.0, r.y + 13.0, header, header_color);
        if self.running {
            let elapsed = self.run_started.map(|s| s.elapsed().as_secs_f32()).unwrap_or(0.0);
            let pulse = 0.5 + 0.5 * (elapsed * 5.0).sin().abs();
            ui::status_dot(canvas, r.right() - 78.0, r.y + 17.0, 2.2, AQUA, 0.6 + 0.35 * pulse);
            canvas.text(
                r.right() - 16.0,
                r.y + 12.0,
                format!("{:05.1}s", elapsed),
                Font::MonoMedium,
                9.5,
                AQUA_MID,
                0.6,
                TextAlign::Right,
            );
        } else if let Some(turn) = &self.last_turn {
            let meta = format!(
                "{} / {}",
                run_stamp(&turn.run_id),
                self.provider_label(&turn.provider).to_ascii_uppercase()
            );
            canvas.text(
                r.right() - 16.0,
                r.y + 12.0,
                clip_text(text, &meta, Font::MonoMedium, 8.8, r.w * 0.42),
                Font::MonoMedium,
                8.8,
                TEXT_FAINT,
                0.7,
                TextAlign::Right,
            );
        }
        canvas.fill_rect(r.x + 16.0, r.y + 32.0, r.w - 32.0, 1.0, LINE, 0.7);
        canvas.fill_rect(r.x + 16.0, r.y + 32.0, 38.0, 1.0, header_color, 0.85);

        if self.running {
            self.draw_live_log(canvas, text, content);
            return;
        }
        if let Some(turn) = self.last_turn.clone() {
            self.draw_turn(canvas, text, content, &turn, true);
            return;
        }
        if let Some(error) = self.startup_error.clone() {
            ui::cross_mark(canvas, content.x + 24.0, content.y + 26.0, 20.0, CORAL, 0.95);
            canvas.text(content.x + 50.0, content.y + 12.0, "Harness could not start", Font::DisplaySemi, 18.0, TEXT, 0.2, TextAlign::Left);
            let body = "SWARM desktop needs a project root with AGENTS.md or a .swarm directory. Restart the app from a SWARM project or pass a valid working directory.";
            let lines = text.wrap(body, Font::Display, 12.2, 0.0, content.w - 54.0);
            for (index, line) in lines.iter().take(3).enumerate() {
                canvas.text(content.x + 50.0, content.y + 38.0 + index as f32 * 17.0, line, Font::Display, 12.2, TEXT_DIM, 0.0, TextAlign::Left);
            }
            canvas.fill_rect(content.x, content.y + 94.0, content.w, 1.0, LINE, 0.55);
            let err_lines = text.wrap(&error, Font::Mono, 10.0, 0.0, content.w - 8.0);
            for (index, line) in err_lines.iter().take(3).enumerate() {
                canvas.text(content.x, content.y + 102.0 + index as f32 * 15.0, line, Font::Mono, 10.0, CORAL, 0.0, TextAlign::Left);
            }
            return;
        }
        self.draw_idle_output(canvas, text, content);
    }

    fn provider_label(&self, id: &str) -> String {
        self.providers
            .iter()
            .find(|provider| provider.id == id)
            .map(|provider| provider.label.clone())
            .unwrap_or_else(|| if id.is_empty() { "—".to_string() } else { id.to_string() })
    }

    fn draw_idle_output(&mut self, canvas: &mut Canvas, text: &mut TextSystem, content: RectF) {
        // Ghost outline cube.
        let cx = content.x + 44.0;
        let cy = content.y + content.h * 0.46;
        canvas.radial_glow(cx, cy, 68.0, AQUA_GLOW, 0.07);
        ui::icon_cube(
            canvas,
            cx,
            cy,
            30.0,
            AQUA_BRIGHT,
            AQUA_MID,
            AQUA_DEEP,
            0.28,
        );
        ui::bracket_corners(
            canvas,
            RectF::new(cx - 48.0, cy - 46.0, 96.0, 92.0),
            10.0,
            AQUA,
            0.35,
            1.0,
        );

        let text_x = content.x + 110.0;
        canvas.text(
            text_x,
            content.y + 8.0,
            "No active dispatch.",
            Font::DisplaySemi,
            17.0,
            TEXT_DIM,
            0.25,
            TextAlign::Left,
        );
        let body = "Write an outcome above. SWARM runs one catalog task through the provider, validates the envelope and renders the minimum reply.";
        let lines = text.wrap(body, Font::Display, 12.2, 0.0, content.w - 120.0);
        for (index, line) in lines.iter().take(3).enumerate() {
            canvas.text(
                text_x,
                content.y + 34.0 + index as f32 * 17.0,
                line,
                Font::Display,
                12.2,
                TEXT_FAINT,
                0.0,
                TextAlign::Left,
            );
        }
        let mut chip_x = text_x;
        let chip_y = content.bottom() - 28.0;
        for label in ["ENVELOPE V1", "TOUR ARTIFACT", "RUN RECORD"] {
            let width = ui::chip(canvas, text, chip_x, chip_y, label, AQUA_MID, 0.07, 0.32);
            chip_x += width + 7.0;
        }
    }

    fn draw_live_log(&mut self, canvas: &mut Canvas, text: &mut TextSystem, content: RectF) {
        let line_h = 16.5f32;
        let visible = ((content.h / line_h).floor() as usize).max(1);
        let mut visual: Vec<(swarm_harness::LogStream, String)> = Vec::new();
        for line in &self.logs {
            let wrapped = text.wrap(&line.text, Font::Mono, 10.1, 0.0, content.w - 40.0);
            for piece in wrapped {
                visual.push((line.stream, piece));
            }
        }
        if visual.is_empty() {
            canvas.text(
                content.x,
                content.y + 4.0,
                "Waiting for provider output…",
                Font::Mono,
                10.4,
                TEXT_FAINT,
                0.0,
                TextAlign::Left,
            );
        }
        let start = visual.len().saturating_sub(visible);
        for (row, (stream, piece)) in visual.iter().skip(start).take(visible).enumerate() {
            let y = content.y + 2.0 + row as f32 * line_h;
            let (tag, tag_color, text_color) = match stream {
                swarm_harness::LogStream::System => ("SYS", AQUA_MID, TEXT_DIM),
                swarm_harness::LogStream::Stdout => ("OUT", AQUA_DIM, TEXT),
                swarm_harness::LogStream::Stderr => ("ERR", CORAL, Rgb(255, 176, 182)),
            };
            canvas.text(content.x, y, tag, Font::MonoBold, 9.0, tag_color, 0.0, TextAlign::Left);
            canvas.text(content.x + 34.0, y, piece, Font::Mono, 10.1, text_color, 0.0, TextAlign::Left);
        }
        // Blinking block cursor after the log stream.
        let elapsed = self.run_started.map(|s| s.elapsed().as_secs_f32()).unwrap_or(0.0);
        let cursor_row = visual.len().saturating_sub(start).min(visible - 1);
        let y = content.y + 2.0 + cursor_row as f32 * line_h + 15.0;
        if (elapsed * 2.2) % 1.0 < 0.5 && y < content.bottom() - 4.0 {
            canvas.fill_rect(content.x + 2.0, y, 7.0, 2.0, AQUA, 0.85);
        }
    }

    pub(super) fn draw_turn(
        &mut self,
        canvas: &mut Canvas,
        text: &mut TextSystem,
        content: RectF,
        turn: &TurnDisplay,
        allow_continue: bool,
    ) {
        if turn.envelope.is_none() || turn.status == TurnStatus::Failed {
            self.draw_failure(canvas, text, content, turn);
            return;
        }
        let Some(envelope) = turn.envelope.clone() else {
            return;
        };
        let status_color = match envelope.status {
            Status::Done => AQUA,
            Status::NeedsInput => AMBER,
            Status::Blocked => CORAL,
        };
        let chip_label = envelope.status.label();
        let chip_w = ui::chip(canvas, text, content.x, content.y, chip_label, status_color, 0.12, 0.5);
        let title_space = (content.w - chip_w - 14.0).max(80.0);
        let title = clip_text(text, &envelope.title, Font::DisplaySemi, 19.5, title_space);
        canvas.text(
            content.x + chip_w + 10.0,
            content.y - 3.0,
            title,
            Font::DisplaySemi,
            19.5,
            TEXT,
            0.2,
            TextAlign::Left,
        );
        let meta = if turn.provider.is_empty() {
            format!(
                "{}  /  RUN {}",
                envelope.task,
                run_stamp(&turn.run_id)
            )
        } else {
            format!(
                "{}  /  RUN {}  /  {}",
                envelope.task,
                run_stamp(&turn.run_id),
                self.provider_label(&turn.provider).to_ascii_uppercase()
            )
        };
        canvas.text(
            content.x,
            content.y + 27.0,
            clip_text(text, &meta, Font::MonoMedium, 8.7, content.w),
            Font::MonoMedium,
            8.7,
            TEXT_FAINT,
            0.7,
            TextAlign::Left,
        );

        let mut y = content.y + 48.0;
        for bullet in envelope.summary.iter().take(3) {
            let lines = text.wrap(bullet, Font::DisplayMedium, 13.2, 0.0, content.w - 22.0);
            canvas.diamond(content.x + 5.0, y + 7.0, 3.4, 3.4, status_color, 0.9);
            for (index, line) in lines.iter().enumerate() {
                canvas.text(
                    content.x + 18.0,
                    y + index as f32 * 18.5,
                    line,
                    Font::DisplayMedium,
                    13.2,
                    TEXT,
                    0.0,
                    TextAlign::Left,
                );
            }
            y += lines.len() as f32 * 18.5 + 2.0;
        }

        if envelope.status == Status::NeedsInput {
            if let Some(question) = &envelope.question {
                y += 3.0;
                let q_lines = text.wrap(&question.text, Font::DisplaySemi, 15.0, 0.0, content.w);
                for (index, line) in q_lines.iter().take(2).enumerate() {
                    canvas.text(
                        content.x,
                        y + index as f32 * 19.0,
                        line,
                        Font::DisplaySemi,
                        15.0,
                        AQUA_BRIGHT,
                        0.2,
                        TextAlign::Left,
                    );
                }
                y += q_lines.len().min(2) as f32 * 19.0 + 6.0;
                let row_h = 29.0;
                let gap = 4.0;
                for (index, choice) in question.choices.iter().enumerate() {
                    if y + row_h > content.bottom() + 2.0 {
                        break;
                    }
                    let rect = RectF::new(content.x, y, content.w, row_h);
                    let interactive = allow_continue && !self.running && !turn.session_id.is_empty();
                    let hovered = interactive && self.hovered(rect);
                    if hovered {
                        self.cursor = CursorKind::Hand;
                    }
                    let clicked = interactive && self.take_click_in(rect);
                    canvas.fill_round_rect(
                        rect.x,
                        rect.y,
                        rect.w,
                        rect.h,
                        6.0,
                        if hovered { AQUA } else { BG_ELEV },
                        if hovered { 0.12 } else { 0.66 },
                    );
                    canvas.stroke_round_rect(
                        rect.x + 0.5,
                        rect.y + 0.5,
                        rect.w - 1.0,
                        rect.h - 1.0,
                        6.0,
                        if hovered && interactive { AQUA } else { LINE_BRIGHT },
                        if hovered && interactive { 0.85 } else { 0.55 },
                        1.0,
                    );
                    canvas.fill_round_rect(
                        rect.x + 8.0,
                        rect.center_y() - 9.0,
                        26.0,
                        18.0,
                        4.0,
                        if hovered { AQUA } else { BG_INK },
                        if hovered { 0.22 } else { 0.6 },
                    );
                    let num = format!("{:02}", index + 1);
                    let (_, nh) = text.measure(&num, Font::MonoBold, 9.2, 0.4);
                    canvas.text(
                        rect.x + 21.0,
                        rect.center_y() - nh * 0.5 - 1.0,
                        num,
                        Font::MonoBold,
                        9.2,
                        if hovered { AQUA_BRIGHT } else { AQUA_MID },
                        0.4,
                        TextAlign::Center,
                    );
                    let choice_text = clip_text(text, choice, Font::DisplayMedium, 13.0, rect.w - 82.0);
                    let (_, ch) = text.measure(&choice_text, Font::DisplayMedium, 13.0, 0.0);
                    canvas.text(
                        rect.x + 42.0,
                        rect.center_y() - ch * 0.5 - 1.0,
                        choice_text,
                        Font::DisplayMedium,
                        13.0,
                        if hovered { AQUA_BRIGHT } else { TEXT },
                        0.0,
                        TextAlign::Left,
                    );
                    if interactive {
                        ui::icon_arrow_right(
                            canvas,
                            rect.right() - 18.0,
                            rect.center_y(),
                            9.0,
                            if hovered { AQUA_BRIGHT } else { TEXT_FAINT },
                            0.9,
                        );
                    } else {
                        canvas.text(
                            rect.right() - 12.0,
                            rect.center_y() - 6.0,
                            "LOGGED",
                            Font::MonoMedium,
                            8.2,
                            TEXT_FAINT,
                            0.8,
                            TextAlign::Right,
                        );
                    }
                    if clicked {
                        self.continue_session(index);
                    }
                    y += row_h + gap;
                }
                if y + 8.0 < content.bottom() - 12.0 {
                    self.draw_record_footer(canvas, text, content, &turn.run_id);
                }
            }
            return;
        }

        // Checks and artifacts.
        y = y.max(content.y + 48.0);
        let mut row_y = (y + 3.0).min(content.bottom() - 32.0);
        if !envelope.checks.is_empty() {
            let passed = envelope.passed_checks();
            let total = envelope.checks.len();
            let all_pass = passed == total;
            let label = format!("{passed}/{total} CHECKS PASS");
            let chip_w = ui::chip(
                canvas,
                text,
                content.x,
                row_y,
                &label,
                if all_pass { AQUA } else { CORAL },
                0.09,
                0.4,
            );
            if !all_pass {
                let failed: Vec<String> = envelope
                    .checks
                    .iter()
                    .filter(|check| check.result != swarm_core::CheckResult::Pass)
                    .map(|check| check.name.clone())
                    .collect();
                let names = format!("NOT PASSING: {}", failed.join(", "));
                canvas.text(
                    content.x + chip_w + 10.0,
                    row_y + 6.0,
                    clip_text(text, &names, Font::MonoMedium, 8.6, content.w - chip_w - 12.0),
                    Font::MonoMedium,
                    8.6,
                    CORAL,
                    0.6,
                    TextAlign::Left,
                );
            }
            row_y += 30.0;
        }
        if row_y < content.bottom() - 28.0 {
            let mut x = content.x;
            if !envelope.changes.is_empty() {
                let label = format!("{} FILE{}", envelope.changes.len(), if envelope.changes.len() == 1 { "" } else { "S" });
                let w = ui::chip(canvas, text, x, row_y + 2.0, &label, TEXT_DIM, 0.06, 0.3);
                x += w + 8.0;
            }
            if let Some(artifact) = envelope
                .artifacts
                .iter()
                .find(|artifact| artifact.kind == swarm_core::ArtifactType::Tour)
            {
                let button = RectF::new(x, row_y, 134.0, 29.0);
                let label = "PLAY TOUR";
                let hovered = self.hovered(button);
                if hovered {
                    self.cursor = CursorKind::Hand;
                }
                let clicked = self.take_click_in(button);
                button_surface(canvas, button, ButtonKind::Outline, hovered, false, true);
                ui::icon_play(canvas, button.x + 20.0, button.center_y(), 8.5, if hovered { AQUA_BRIGHT } else { AQUA }, 0.95);
                let (_, th) = text.measure(label, Font::MonoBold, 9.6, 0.8);
                canvas.text(
                    button.x + 34.0,
                    button.center_y() - th * 0.5 - 1.0,
                    label,
                    Font::MonoBold,
                    9.6,
                    if hovered { AQUA_BRIGHT } else { TEXT },
                    0.8,
                    TextAlign::Left,
                );
                x += button.w + 10.0;
                if let Some(running_tour) = &self.active_tour {
                    let live = format!("LIVE :{}", running_tour.port);
                    let w = ui::chip(canvas, text, x, row_y + 3.0, &live, AQUA_BRIGHT, 0.10, 0.45);
                    let _ = w;
                }
                if clicked {
                    self.play_tour(&turn.run_id, &artifact.path);
                }
            }
        }
        self.draw_record_footer(canvas, text, content, &turn.run_id);
        let _ = &turn.rendered;
    }

    fn draw_record_footer(
        &mut self,
        canvas: &mut Canvas,
        text: &mut TextSystem,
        content: RectF,
        run_id: &str,
    ) {
        let y = content.bottom() - 9.0;
        canvas.fill_rect(content.x, y - 7.0, content.w, 1.0, LINE, 0.35);
        let left = format!("RECORD  .swarm/runs/{run_id}/envelope.json");
        canvas.text(
            content.x,
            y,
            clip_text(text, &left, Font::Mono, 8.0, (content.w - 136.0).max(60.0)),
            Font::Mono,
            8.0,
            TEXT_FAINT,
            0.0,
            TextAlign::Left,
        );
        canvas.text(
            content.right(),
            y,
            "VALIDATED · ENVELOPE V1",
            Font::MonoMedium,
            8.0,
            AQUA_DIM,
            0.6,
            TextAlign::Right,
        );
    }

    pub(super) fn draw_failure(
        &mut self,
        canvas: &mut Canvas,
        text: &mut TextSystem,
        content: RectF,
        turn: &TurnDisplay,
    ) {
        let cx = content.x + 22.0;
        let cy = content.y + 24.0;
        canvas.ring(cx, cy, 16.0, CORAL, 0.85, 1.2);
        ui::cross_mark(canvas, cx, cy, 12.0, CORAL, 0.95);
        canvas.text(
            content.x + 50.0,
            content.y + 4.0,
            if turn.envelope.is_some() { "Render blocked." } else { "Dispatch failed." },
            Font::DisplaySemi,
            18.0,
            TEXT,
            0.2,
            TextAlign::Left,
        );
        let body = "The harness rejected this turn. Nothing was delivered to the user; the raw envelope and logs stay in the run directory.";
        let lines = text.wrap(body, Font::Display, 12.2, 0.0, content.w - 54.0);
        for (index, line) in lines.iter().take(2).enumerate() {
            canvas.text(
                content.x + 50.0,
                content.y + 30.0 + index as f32 * 17.0,
                line,
                Font::Display,
                12.2,
                TEXT_DIM,
                0.0,
                TextAlign::Left,
            );
        }
        let mut y = content.y + 30.0 + lines.len().min(2) as f32 * 17.0 + 8.0;
        let errors: Vec<String> = if turn.errors.is_empty() {
            vec!["unknown failure".to_string()]
        } else {
            turn.errors.clone()
        };
        for error in errors.iter().take(3) {
            let err_lines = text.wrap(&format!("- {error}"), Font::Mono, 10.2, 0.0, content.w - 54.0);
            for line in err_lines.iter().take(2) {
                if y > content.bottom() - 4.0 {
                    break;
                }
                canvas.text(
                    content.x + 50.0,
                    y,
                    line,
                    Font::Mono,
                    10.2,
                    Rgb(255, 170, 178),
                    0.0,
                    TextAlign::Left,
                );
                y += 15.0;
            }
        }
        let meta = format!(
            "RUN {}  /  TASK {}",
            run_stamp(&turn.run_id),
            turn.task
        );
        canvas.text(
            content.x,
            content.bottom() - 12.0,
            clip_text(text, &meta, Font::MonoMedium, 8.6, content.w),
            Font::MonoMedium,
            8.6,
            TEXT_FAINT,
            0.7,
            TextAlign::Left,
        );
    }

    fn draw_hero(
        &mut self,
        canvas: &mut Canvas,
        text: &mut TextSystem,
        layout: &ConsoleLayout,
    ) {
        let r = layout.hero;
        let h0 = Instant::now();
        canvas.fill_round_rect(r.x, r.y, r.w, r.h, 12.0, Rgb(5, 21, 19), 0.985);
        canvas.stroke_round_rect(
            r.x + 0.5,
            r.y + 0.5,
            r.w - 1.0,
            r.h - 1.0,
            12.0,
            LINE,
            0.95,
            1.0,
        );
        canvas.fill_rect(r.x + 14.0, r.y + 1.0, r.w - 28.0, 1.0, AQUA, 0.12);
        ui::bracket_corners(canvas, r.shrink(8.0), 16.0, AQUA_MID, 0.45, 1.0);

        let now = Instant::now();
        let time = now.duration_since(self.started_at).as_secs_f32();
        let (status_text, status_color) = if self.startup_error.is_some() {
            ("OFFLINE", CORAL)
        } else if self.running {
            ("ASSEMBLING", AQUA_BRIGHT)
        } else if let Some(turn) = &self.last_turn {
            match turn.status {
                TurnStatus::Done => ("STRUCTURE READY", AQUA_BRIGHT),
                TurnStatus::NeedsInput => ("AWAITING INPUT", AMBER),
                TurnStatus::Blocked => ("BLOCKED", CORAL),
                TurnStatus::Failed => ("FAULT", CORAL),
                TurnStatus::Running => ("ASSEMBLING", AQUA),
            }
        } else {
            ("STANDBY", AQUA_MID)
        };

        ui::kicker(canvas, r.x + 18.0, r.y + 15.0, "CUBE REACTOR / LIVE VIEW", AQUA_MID);
        let (sw, _) = text.measure(status_text, Font::MonoBold, 9.6, 1.0);
        canvas.text(
            r.right() - 18.0,
            r.y + 15.0,
            status_text,
            Font::MonoBold,
            9.6,
            status_color,
            1.0,
            TextAlign::Right,
        );
        let pulse = 0.6 + 0.35 * (time * 2.4).sin().abs();
        ui::status_dot(canvas, r.right() - 18.0 - sw - 12.0, r.y + 20.0, 2.6, status_color, pulse);
        canvas.fill_rect(r.x + 18.0, r.y + 32.0, r.w - 36.0, 1.0, LINE, 0.55);

        let view_top = r.y + 40.0;
        let view_bottom = r.bottom() - 88.0;
        let cx = r.center_x();
        let cy = (view_top + view_bottom) * 0.5;
        let base_x = cx;
        let base_y = cy + 40.0;

        // Deep glow behind the reactor.
        canvas.radial_glow(base_x, base_y - 6.0, 188.0, AQUA_GLOW, if self.running { 0.13 } else { 0.095 });
        canvas.radial_glow(base_x, base_y + 46.0, 120.0, Rgb(16, 160, 146), 0.10);

        // Light shaft from above.
        canvas.fill_rect_vertical(
            base_x - 26.0,
            view_top,
            52.0,
            (base_y - 72.0 - view_top).max(20.0),
            (AQUA_GLOW, 0.0),
            (AQUA_GLOW, 0.055),
        );
        canvas.fill_rect_vertical(
            base_x - 9.0,
            view_top,
            18.0,
            (base_y - 72.0 - view_top).max(20.0),
            (AQUA_GLOW, 0.0),
            (AQUA_GLOW, 0.06),
        );

        // Floor platform.
        let floor_y = base_y + REACTOR_H * 2.0 * 0.98 + FLOOR_OFFSET;
        let floor_hw = 126.0;
        let floor_hh = 62.0;
        canvas.diamond(base_x, floor_y, floor_hw, floor_hh, Rgb(5, 34, 31), 0.72);
        canvas.diamond_stroke(base_x, floor_y, floor_hw, floor_hh, AQUA_MID, 0.45, 1.0);
        canvas.diamond_stroke(base_x, floor_y, floor_hw * 0.70, floor_hh * 0.70, AQUA_DIM, 0.38, 1.0);
        canvas.diamond_stroke(base_x, floor_y, floor_hw * 0.40, floor_hh * 0.40, AQUA_DIM, 0.30, 1.0);
        canvas.line(base_x - floor_hw, floor_y, base_x + floor_hw, floor_y, AQUA_DIM, 0.22, 1.0);
        canvas.line(base_x, floor_y - floor_hh, base_x, floor_y + floor_hh, AQUA_DIM, 0.22, 1.0);
        for tick in 0..8 {
            let angle = tick as f32 * std::f32::consts::PI / 4.0;
            let tx = base_x + angle.cos() * floor_hw * 1.06;
            let ty = floor_y + angle.sin() * floor_hh * 1.06;
            canvas.circle(tx, ty, 1.3, AQUA_MID, 0.55);
        }
        // Floor halo under the front edge.
        canvas.radial_glow(base_x, floor_y, 118.0, AQUA_GLOW, if self.running { 0.10 } else { 0.06 });
        canvas.text(
            base_x,
            floor_y + floor_hh + 8.0,
            "GRID 2×2×3 / 07 CUBES",
            Font::MonoMedium,
            8.2,
            AQUA_DIM,
            1.0,
            TextAlign::Center,
        );

        // Expanding rings.
        let ring_speed = if self.running { 0.85 } else { 0.32 };
        for index in 0..3 {
            let phase = ((time * ring_speed + index as f32 * 0.333) % 1.0).clamp(0.0, 1.0);
            let grow = phase;
            let alpha = (1.0 - grow) * if self.running { 0.26 } else { 0.13 };
            let hw = floor_hw * (0.55 + grow * 0.62);
            let hh = floor_hh * (0.55 + grow * 0.62);
            canvas.diamond_stroke(base_x, floor_y, hw, hh, AQUA, alpha, 1.0);
        }

        // Floating particles.
        let particle_count = 16;
        let span = (view_bottom - view_top).max(80.0);
        let speed = if self.running { 2.0 } else { 0.55 };
        for index in 0..particle_count {
            let seed = (index as f32 * 12.9898 + 4.1414).sin().abs();
            let drift = ((time * speed * (0.45 + seed * 0.5) + seed * span) % span).clamp(0.0, span);
            let x = base_x + ((index as f32 * 2.299 + time * (0.18 + seed * 0.25)).sin()) * (108.0 + seed * 50.0);
            let y = view_bottom - drift;
            let size = 1.2 + seed * 1.9;
            let alpha = (0.18 + seed * 0.34) * if self.running { 1.0 } else { 0.72 };
            canvas.diamond(x, y, size, size * 0.62, AQUA_BRIGHT, alpha);
            if index % 5 == 0 {
                canvas.radial_glow(x, y, size * 5.5, AQUA_GLOW, alpha * 0.5);
            }
        }

        // Cubes.
        let h1 = Instant::now();
        let failed_stage = self.stage_phase.iter().position(|phase| *phase == StagePhase::Failed);
        let has_timeline = self.stage_started.iter().any(|started| started.is_some());
        let mut cubes_visible = 0usize;
        let shimmer = 0.5 + 0.5 * (time * 1.4).sin();

        for &cube_index in CUBE_DRAW_ORDER.iter() {
            let slot = CUBES[cube_index];
            if let Some(stage) = failed_stage {
                if slot.stage > stage {
                    continue;
                }
            }
            let (appear, delay_visual) = if !has_timeline {
                if self.running {
                    continue;
                }
                (1.0f32, 1.0f32)
            } else {
                let Some(started) = self.stage_started[slot.stage] else {
                    continue;
                };
                let delay = slot.stage as f32 * 0.085 + slot.order as f32 * 0.07;
                let elapsed = started.elapsed().as_secs_f32() - delay;
                let t = (elapsed / 0.46).clamp(0.0, 1.0);
                if t <= 0.0 {
                    continue;
                }
                (ease_out_cubic(t), t)
            };
            let coral = failed_stage.map(|stage| stage == slot.stage).unwrap_or(false)
                && (self.running
                    || self
                        .last_turn
                        .as_ref()
                        .map(|turn| turn.status == TurnStatus::Failed)
                        .unwrap_or(false));
            let bob = if self.running || coral || appear < 0.999 {
                0.0
            } else {
                (time * 1.15 + cube_index as f32 * 0.9).sin() * 1.1
            };
            let final_x = base_x + (slot.i - slot.j) * REACTOR_W * 0.96;
            let final_y = base_y + (slot.i + slot.j) * REACTOR_H * 0.98 - slot.k * REACTOR_BODY;
            let lift = (1.0 - appear) * 36.0;
            let scale = 0.80 + 0.20 * appear;
            let cw = REACTOR_W * scale;
            let ch = REACTOR_H * scale;
            let cb = REACTOR_BODY * scale;
            let cy_cube = final_y - lift + bob;
            let alpha = appear.clamp(0.0, 1.0);
            if alpha > 0.5 {
                cubes_visible += 1;
            }
            let glow_boost = if delay_visual > 0.0 && delay_visual < 1.0 {
                (1.0 - delay_visual) * 0.35
            } else {
                0.0
            };
            if glow_boost > 0.01 {
                canvas.radial_glow(final_x, cy_cube, cw * 2.2, AQUA_GLOW, glow_boost * alpha);
            }
            if alpha < 0.99 {
                canvas.radial_glow(final_x, cy_cube, cw * 2.0, AQUA_GLOW, 0.10 * alpha);
            }
            draw_reactor_cube(
                canvas,
                final_x,
                cy_cube,
                cw,
                ch,
                cb,
                alpha,
                cube_index,
                coral,
                shimmer * 0.16,
            );
        }

        // Top beacon sparkle.
        let top_x = base_x;
        let top_y = base_y - 2.0 * REACTOR_BODY - REACTOR_H - 6.0;
        if cubes_visible >= 7 && failed_stage.is_none() {
            let beacon = if self.running { 0.55 + 0.45 * shimmer } else { 0.35 + 0.25 * shimmer };
            canvas.radial_glow(top_x, top_y, 36.0, AQUA_GLOW, 0.16 * beacon);
            gfx::sparkle(canvas, top_x, top_y, 4.2 + beacon * 2.0, AQUA_BRIGHT, 0.92);
            canvas.line(top_x - 10.0, top_y, top_x - 5.0, top_y, AQUA_BRIGHT, 0.5, 1.0);
            canvas.line(top_x + 5.0, top_y, top_x + 10.0, top_y, AQUA_BRIGHT, 0.5, 1.0);
        }

        // Bottom HUD.
        let h2 = Instant::now();
        let hud_line_y = r.bottom() - 86.0;
        canvas.fill_rect(r.x + 18.0, hud_line_y, r.w - 36.0, 1.0, LINE, 0.65);
        ui::kicker(canvas, r.x + 18.0, hud_line_y + 12.0, "PIPELINE STATE", TEXT_FAINT);
        let (state_label, state_color) = if self.running {
            let active = self
                .stage_phase
                .iter()
                .position(|phase| *phase == StagePhase::Active)
                .unwrap_or(0);
            (
                format!("STAGE {:02}/05 · {}", active + 1, swarm_harness::Stage::ALL[active].label()),
                AQUA_BRIGHT,
            )
        } else if let Some(turn) = &self.last_turn {
            match turn.status {
                TurnStatus::Done => ("STRUCTURE READY".to_string(), AQUA_BRIGHT),
                TurnStatus::NeedsInput => ("HOLDING FOR INPUT".to_string(), AMBER),
                TurnStatus::Blocked => ("BLOCKED".to_string(), CORAL),
                TurnStatus::Failed => ("FAULT".to_string(), CORAL),
                TurnStatus::Running => ("ASSEMBLING".to_string(), AQUA_BRIGHT),
            }
        } else {
            ("STANDBY".to_string(), TEXT_DIM)
        };
        canvas.text(
            r.x + 18.0,
            hud_line_y + 26.0,
            state_label,
            Font::DisplaySemi,
            18.5,
            state_color,
            0.6,
            TextAlign::Left,
        );
        let run_line = self
            .active_run_id
            .as_ref()
            .map(|id| format!("RUN {}", run_stamp(id)))
            .unwrap_or_else(|| "NO ACTIVE RUN".to_string());
        canvas.text(
            r.right() - 18.0,
            hud_line_y + 13.0,
            clip_text(text, &run_line, Font::MonoMedium, 8.8, r.w * 0.46),
            Font::MonoMedium,
            8.8,
            TEXT_FAINT,
            0.8,
            TextAlign::Right,
        );
        canvas.text(
            r.right() - 18.0,
            hud_line_y + 30.0,
            format!("{:02}/07 CUBES · ENV V1", cubes_visible),
            Font::MonoMedium,
            8.8,
            AQUA_MID,
            0.8,
            TextAlign::Right,
        );

        // Five stage bars at the very bottom of the hero.
        let bar_y = r.bottom() - 20.0;
        let gap = 5.0;
        let bar_w = (r.w - 36.0 - gap * 4.0) / 5.0;
        for index in 0..5 {
            let x = r.x + 18.0 + index as f32 * (bar_w + gap);
            let phase = self.stage_phase[index];
            let (color, alpha, width) = match phase {
                StagePhase::Pending => (LINE_BRIGHT, 0.45, bar_w),
                StagePhase::Active => {
                    let elapsed = self.stage_started[index]
                        .map(|started| started.elapsed().as_secs_f32())
                        .unwrap_or(0.0);
                    let fill = (0.25 + 0.5 * ((elapsed * 1.4).sin().abs())).clamp(0.2, 0.95);
                    (AQUA, 0.95, bar_w * fill)
                }
                StagePhase::Done => (AQUA, 0.85, bar_w),
                StagePhase::Failed => (CORAL, 0.9, bar_w),
            };
            canvas.fill_round_rect(x, bar_y, bar_w, 4.0, 2.0, BG_INK, 0.8);
            canvas.fill_round_rect(x, bar_y, width, 4.0, 2.0, color, alpha);
            if phase == StagePhase::Active {
                canvas.radial_glow(x + width, bar_y + 2.0, 20.0, AQUA_GLOW, 0.30);
            }
        }
        let h3 = Instant::now();
        if std::env::var_os("SWARM_PROFILE_FILE").is_some() && self.profile_tick() {
            profile_append(&format!(
                "hero pre={:.2} cubes={:.2} hud={:.2}",
                (h1 - h0).as_secs_f64() * 1000.0,
                (h2 - h1).as_secs_f64() * 1000.0,
                (h3 - h2).as_secs_f64() * 1000.0,
            ));
        }
    }

    fn draw_provider_menu(
        &mut self,
        canvas: &mut Canvas,
        text: &mut TextSystem,
        layout: &ConsoleLayout,
    ) {
        let menu = layout.provider_menu;
        canvas.fill_round_rect(menu.x, menu.y + 8.0, menu.w, menu.h, 10.0, BG_INK, 0.5);
        canvas.fill_round_rect_gradient(
            menu.x,
            menu.y,
            menu.w,
            menu.h,
            10.0,
            (BG_ELEV, 0.99),
            (BG_PANEL, 0.99),
        );
        canvas.stroke_round_rect(
            menu.x + 0.5,
            menu.y + 0.5,
            menu.w - 1.0,
            menu.h - 1.0,
            10.0,
            AQUA,
            0.4,
            1.0,
        );
        ui::bracket_corners(canvas, menu.shrink(4.0), 10.0, AQUA, 0.5, 1.0);
        for (index, provider) in self.providers.iter().take(5).enumerate() {
            let row = RectF::new(
                menu.x + 5.0,
                menu.y + 5.0 + index as f32 * 38.0,
                menu.w - 10.0,
                36.0,
            );
            let active = provider.id == self.provider_id;
            let hovered = self.hovered(row);
            if hovered {
                self.cursor = CursorKind::Hand;
            }
            if active || hovered {
                canvas.fill_round_rect(
                    row.x,
                    row.y,
                    row.w,
                    row.h,
                    6.0,
                    AQUA,
                    if active { 0.13 } else { 0.075 },
                );
            }
            if active {
                canvas.fill_round_rect(row.x, row.y + 8.0, 2.5, row.h - 16.0, 1.25, AQUA, 0.95);
            }
            canvas.text(
                row.x + 12.0,
                row.y + 5.0,
                &provider.label,
                Font::DisplaySemi,
                12.6,
                if active { AQUA_BRIGHT } else { TEXT },
                0.4,
                TextAlign::Left,
            );
            canvas.text(
                row.x + 12.0,
                row.y + 21.0,
                format!("{} / {}", provider.id, provider.kind_label()),
                Font::MonoMedium,
                8.2,
                TEXT_FAINT,
                0.7,
                TextAlign::Left,
            );
            ui::status_dot(
                canvas,
                row.right() - 16.0,
                row.center_y(),
                2.6,
                if provider.available { AQUA } else { AMBER },
                0.95,
            );
            if active {
                ui::check_mark(canvas, row.right() - 32.0, row.center_y(), 7.0, AQUA_BRIGHT, 0.95);
            }
        }
    }
}

impl App {
}

fn draw_reactor_cube(
    canvas: &mut Canvas,
    cx: f32,
    cy: f32,
    w: f32,
    h: f32,
    body: f32,
    alpha: f32,
    variant: usize,
    coral: bool,
    highlight: f32,
) {
    let variance = 0.93 + 0.07 * (((variant * 37 + 11) % 9) as f32 / 8.0);
    let top_pts = [(cx, cy - h), (cx + w, cy), (cx, cy + h), (cx - w, cy)];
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

    let (top0, top1, left0, left1, right0, right1) = if coral {
        (
            Rgb(255, 196, 190),
            Rgb(206, 96, 102),
            Rgb(142, 50, 58),
            Rgb(84, 26, 34),
            Rgb(190, 76, 84),
            Rgb(112, 38, 45),
        )
    } else {
        (
            Rgb(214, 255, 248),
            Rgb(108, 238, 220),
            Rgb(24, 126, 117),
            Rgb(9, 63, 60),
            Rgb(30, 162, 148),
            Rgb(10, 88, 82),
        )
    };

    polygon_gradient(
        canvas,
        &left_pts,
        (cx - w, cy),
        (cx, cy + h + body),
        &[
            (0.0, left0.scale(variance), alpha),
            (1.0, left1.scale(variance), alpha),
        ],
    );
    polygon_gradient(
        canvas,
        &right_pts,
        (cx + w, cy),
        (cx, cy + h + body),
        &[
            (0.0, right0.scale(variance), alpha),
            (1.0, right1.scale(variance), alpha),
        ],
    );
    polygon_gradient(
        canvas,
        &top_pts,
        (cx - w, cy - h),
        (cx + w, cy + h),
        &[
            (0.0, top0.scale(variance), alpha),
            (1.0, top1.scale(variance), alpha),
        ],
    );

    // Top face inner bevel.
    let inner = [
        (cx, cy - h * 0.48),
        (cx + w * 0.48, cy),
        (cx, cy + h * 0.48),
        (cx - w * 0.48, cy),
    ];
    if let Some(path) = gfx::polygon_path(&inner, true) {
        canvas.stroke_path(&path, if coral { CORAL } else { AQUA_BRIGHT }, 0.24 * alpha, 1.0);
    }

    // Edges and seam.
    let edge_color = if coral { CORAL } else { AQUA_BRIGHT };
    if let Some(path) = gfx::polygon_path(
        &[
            (cx, cy - h),
            (cx + w, cy),
            (cx + w, cy + body),
            (cx, cy + h + body),
            (cx - w, cy + body),
            (cx - w, cy),
        ],
        true,
    ) {
        canvas.stroke_path(&path, edge_color, (0.40 + highlight) * alpha, 1.0);
    }
    canvas.line(cx, cy + h, cx, cy + h + body, edge_color, 0.45 * alpha, 1.0);
    canvas.line(cx - w, cy, cx, cy - h, edge_color, (0.55 + highlight) * alpha, 1.1);
    canvas.line(cx, cy - h, cx + w, cy, edge_color, (0.32 + highlight) * alpha, 1.0);

    // Data glyph on the right face.
    let gx = cx + w * 0.36;
    let gy = cy + h * 0.42 + body * 0.34;
    let glyph_alpha = (0.55 + highlight) * alpha;
    let glyph_color = if coral { CORAL } else { AQUA_BRIGHT };
    canvas.fill_rect(gx, gy, 3.0, 3.0, glyph_color, glyph_alpha);
    canvas.fill_rect(gx, gy + 5.0, 3.0, 3.0, glyph_color, glyph_alpha * 0.55);
    canvas.fill_rect(gx + 5.0, gy + 5.0, 3.0, 3.0, glyph_color, glyph_alpha * 0.8);

    // Gate bars on the left face.
    let bx = cx - w * 0.56;
    let by = cy + h * 0.55 + body * 0.30;
    canvas.fill_rect(bx, by, w * 0.36, 1.6, edge_color, 0.38 * alpha);
    canvas.fill_rect(bx, by + 5.0, w * 0.28, 1.6, edge_color, 0.25 * alpha);
    canvas.fill_rect(bx, by + 10.0, w * 0.20, 1.6, edge_color, 0.18 * alpha);

    // Top-left glint.
    canvas.line(
        cx - w * 0.82,
        cy - h * 0.05,
        cx - w * 0.22,
        cy - h * 0.58,
        Rgb(236, 255, 251),
        (0.5 + highlight) * alpha,
        1.4,
    );
}

fn polygon_gradient(
    canvas: &mut Canvas,
    points: &[(f32, f32)],
    start: (f32, f32),
    end: (f32, f32),
    stops: &[(f32, Rgb, f32)],
) {
    let Some(path) = gfx::polygon_path(points, true) else {
        return;
    };
    let gradient_stops: Vec<GradientStop> = stops
        .iter()
        .map(|(offset, color, alpha)| GradientStop::new(*offset, color.a(*alpha)))
        .collect();
    let Some(shader) = LinearGradient::new(
        Point::from_xy(start.0, start.1),
        Point::from_xy(end.0, end.1),
        gradient_stops,
        SpreadMode::Pad,
        Transform::identity(),
    ) else {
        return;
    };
    let mut paint = Paint::default();
    paint.anti_alias = true;
    paint.shader = shader;
    canvas.fill_path_paint(&path, &paint);
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}
