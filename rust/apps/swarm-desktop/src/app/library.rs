//! Ledger views: runs, sessions, catalog and provider registry.

use super::*;
use crate::model::console_layout;
use crate::text::TextAlign;

impl App {
    fn draw_library_header(
        &mut self,
        canvas: &mut Canvas,
        text: &mut TextSystem,
        content: RectF,
        stats: &[(&str, String)],
    ) {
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
        let bw = 108.0;
        let bh = 38.0;
        let gap = 7.0;
        let total = bw * stats.len() as f32 + gap * (stats.len().saturating_sub(1)) as f32;
        let start_x = content.right() - total;
        let y = content.y + 5.0;
        for (index, (label, value)) in stats.iter().enumerate() {
            let x = start_x + index as f32 * (bw + gap);
            canvas.fill_round_rect(x, y, bw, bh, 7.0, BG_PANEL_2, 0.72);
            canvas.stroke_round_rect(x + 0.5, y + 0.5, bw - 1.0, bh - 1.0, 7.0, LINE, 0.85, 1.0);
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

    // ------------------------------------------------------------------ RUNS

    pub(super) fn draw_runs(&mut self, canvas: &mut Canvas, text: &mut TextSystem) {
        let layout = console_layout(self.width as f32, self.height as f32);
        self.draw_library_header(
            canvas,
            text,
            layout.content,
            &[
                ("TOTAL", format!("{:02}", self.runs.len())),
                (
                    "VALID",
                    format!("{:02}", self.runs.iter().filter(|run| run.errors.is_empty()).count()),
                ),
            ],
        );
        let body = layout.body;
        let list_w = 392.0f32.min(body.w * 0.42);
        let list = RectF::new(body.x, body.y, list_w, body.h);
        let detail = RectF::new(list.right() + 16.0, body.y, body.w - list_w - 16.0, body.h);

        ui::panel(canvas, list, 10.0);
        ui::kicker(canvas, list.x + 16.0, list.y + 13.0, "RUN RECORDS", AQUA_MID);
        canvas.text(
            list.right() - 16.0,
            list.y + 13.0,
            format!("{} TOTAL", self.runs.len()),
            Font::MonoMedium,
            8.8,
            TEXT_FAINT,
            0.8,
            TextAlign::Right,
        );
        canvas.fill_rect(list.x + 16.0, list.y + 34.0, list.w - 32.0, 1.0, LINE, 0.65);

        if self.runs.is_empty() {
            canvas.text(
                list.center_x(),
                list.center_y() - 8.0,
                "No runs recorded yet.",
                Font::DisplayMedium,
                13.0,
                TEXT_FAINT,
                0.0,
                TextAlign::Center,
            );
        } else {
            let row_h = 64.0;
            let rows_top = list.y + 42.0;
            let rows_h = (list.h - 52.0).max(row_h);
            let visible = ((rows_h / row_h).floor() as usize).max(1);
            let max_start = self.runs.len().saturating_sub(visible);
            if self.runs_scroll > max_start {
                self.runs_scroll = max_start;
            }
            let runs = self.runs.clone();
            for (offset, entry) in runs
                .iter()
                .skip(self.runs_scroll)
                .take(visible)
                .enumerate()
            {
                let row = RectF::new(list.x + 8.0, rows_top + offset as f32 * row_h, list.w - 16.0, row_h - 5.0);
                let active = self.selected_run.as_deref() == Some(entry.id.as_str());
                let hovered = self.hovered(row);
                if hovered {
                    self.cursor = CursorKind::Hand;
                }
                let color = run_status_color(entry.status.as_deref());
                if active {
                    canvas.fill_round_rect(row.x, row.y, row.w, row.h, 7.0, AQUA, 0.085);
                    canvas.stroke_round_rect(row.x + 0.5, row.y + 0.5, row.w - 1.0, row.h - 1.0, 7.0, AQUA, 0.42, 1.0);
                    canvas.fill_round_rect(row.x, row.y + 8.0, 2.5, row.h - 16.0, 1.25, color, 0.95);
                } else if hovered {
                    canvas.fill_round_rect(row.x, row.y, row.w, row.h, 7.0, AQUA, 0.05);
                }
                ui::status_dot(canvas, row.x + 20.0, row.y + 22.0, 3.0, color, 0.95);
                let status_label = run_status_label(entry.status.as_deref());
                canvas.text(
                    row.right() - 12.0,
                    row.y + 15.0,
                    status_label,
                    Font::MonoMedium,
                    8.3,
                    color,
                    0.8,
                    TextAlign::Right,
                );
                let title = entry
                    .title
                    .clone()
                    .unwrap_or_else(|| format!("INVALID · {} error(s)", entry.errors.len()));
                let title_clipped = clip_text(text, &title, Font::DisplaySemi, 13.2, row.w - 92.0);
                canvas.text(
                    row.x + 34.0,
                    row.y + 11.0,
                    title_clipped,
                    Font::DisplaySemi,
                    13.2,
                    if active { TEXT } else { TEXT_DIM },
                    0.3,
                    TextAlign::Left,
                );
                let task = entry.task.clone().unwrap_or_else(|| "—".to_string());
                let meta = format!(
                    "{} · {} · {}",
                    swarm_core::short_run_label(&entry.id),
                    task,
                    fmt_unix(entry.modified_unix)
                );
                canvas.text(
                    row.x + 34.0,
                    row.y + 33.0,
                    clip_text(text, &meta, Font::MonoMedium, 8.4, row.w - 48.0),
                    Font::MonoMedium,
                    8.4,
                    TEXT_FAINT,
                    0.5,
                    TextAlign::Left,
                );
                if entry.has_tour {
                    let tour_chip = RectF::new(row.x + 34.0, row.y + 45.0, 54.0, 15.0);
                    canvas.fill_round_rect(tour_chip.x, tour_chip.y, tour_chip.w, tour_chip.h, 3.0, AQUA_DIM, 0.16);
                    canvas.text(
                        tour_chip.x + 7.0,
                        tour_chip.y + 2.0,
                        "TOUR",
                        Font::MonoMedium,
                        7.8,
                        AQUA_MID,
                        0.8,
                        TextAlign::Left,
                    );
                }
                if self.take_click_in(row) {
                    self.select_run(&entry.id);
                }
            }
            if self.runs.len() > visible {
                draw_scrollbar(
                    canvas,
                    RectF::new(list.right() - 9.0, rows_top, 3.0, rows_h - 4.0),
                    self.runs.len(),
                    visible,
                    self.runs_scroll,
                );
            }
        }

        if self.run_detail.is_some() || self.selected_run.is_some() {
            ui::panel(canvas, detail, 10.0);
            ui::kicker(canvas, detail.x + 16.0, detail.y + 13.0, "RUN DETAIL", AQUA_MID);
            if let Some(run_id) = &self.selected_run {
                canvas.text(
                    detail.right() - 16.0,
                    detail.y + 13.0,
                    clip_text(text, run_id, Font::MonoMedium, 8.8, detail.w * 0.62),
                    Font::MonoMedium,
                    8.8,
                    TEXT_FAINT,
                    0.6,
                    TextAlign::Right,
                );
            }
            canvas.fill_rect(detail.x + 16.0, detail.y + 34.0, detail.w - 32.0, 1.0, LINE, 0.65);
            let content = RectF::new(detail.x + 16.0, detail.y + 48.0, detail.w - 32.0, (detail.h - 64.0).max(80.0));
            if let Some(turn) = self.run_detail.clone() {
                self.draw_turn(canvas, text, content, &turn, false);
            }
        } else {
            ui::panel(canvas, detail, 10.0);
            canvas.text(
                detail.center_x(),
                detail.center_y() - 8.0,
                "Select a run from the ledger.",
                Font::DisplayMedium,
                13.0,
                TEXT_FAINT,
                0.0,
                TextAlign::Center,
            );
        }
    }

    // -------------------------------------------------------------- SESSIONS

    pub(super) fn draw_sessions(&mut self, canvas: &mut Canvas, text: &mut TextSystem) {
        let layout = console_layout(self.width as f32, self.height as f32);
        self.draw_library_header(
            canvas,
            text,
            layout.content,
            &[
                ("TOTAL", format!("{:02}", self.sessions.len())),
                (
                    "WAITING",
                    format!(
                        "{:02}",
                        self.sessions
                            .iter()
                            .filter(|session| session.state == swarm_harness::SessionState::AwaitingInput)
                            .count()
                    ),
                ),
            ],
        );
        let body = layout.body;
        let list_w = 360.0f32.min(body.w * 0.4);
        let list = RectF::new(body.x, body.y, list_w, body.h);
        let detail = RectF::new(list.right() + 16.0, body.y, body.w - list_w - 16.0, body.h);

        ui::panel(canvas, list, 10.0);
        ui::kicker(canvas, list.x + 16.0, list.y + 13.0, "SESSIONS", AQUA_MID);
        canvas.text(
            list.right() - 16.0,
            list.y + 13.0,
            format!("{} TOTAL", self.sessions.len()),
            Font::MonoMedium,
            8.8,
            TEXT_FAINT,
            0.8,
            TextAlign::Right,
        );
        canvas.fill_rect(list.x + 16.0, list.y + 34.0, list.w - 32.0, 1.0, LINE, 0.65);

        if self.sessions.is_empty() {
            canvas.text(
                list.center_x(),
                list.center_y() - 8.0,
                "No interactive sessions yet.",
                Font::DisplayMedium,
                13.0,
                TEXT_FAINT,
                0.0,
                TextAlign::Center,
            );
        } else {
            let row_h = 68.0;
            let rows_top = list.y + 42.0;
            let rows_h = (list.h - 52.0).max(row_h);
            let visible = ((rows_h / row_h).floor() as usize).max(1);
            let max_start = self.sessions.len().saturating_sub(visible);
            if self.sessions_scroll > max_start {
                self.sessions_scroll = max_start;
            }
            let sessions = self.sessions.clone();
            for (offset, session) in sessions
                .iter()
                .skip(self.sessions_scroll)
                .take(visible)
                .enumerate()
            {
                let row = RectF::new(list.x + 8.0, rows_top + offset as f32 * row_h, list.w - 16.0, row_h - 5.0);
                let active = self.selected_session.as_deref() == Some(session.id.as_str());
                let hovered = self.hovered(row);
                if hovered {
                    self.cursor = CursorKind::Hand;
                }
                let color = session_state_color(session.state);
                if active {
                    canvas.fill_round_rect(row.x, row.y, row.w, row.h, 7.0, AQUA, 0.085);
                    canvas.stroke_round_rect(row.x + 0.5, row.y + 0.5, row.w - 1.0, row.h - 1.0, 7.0, AQUA, 0.42, 1.0);
                    canvas.fill_round_rect(row.x, row.y + 8.0, 2.5, row.h - 16.0, 1.25, color, 0.95);
                } else if hovered {
                    canvas.fill_round_rect(row.x, row.y, row.w, row.h, 7.0, AQUA, 0.05);
                }
                ui::status_dot(canvas, row.x + 20.0, row.y + 20.0, 3.0, color, 0.95);
                canvas.text(
                    row.right() - 12.0,
                    row.y + 14.0,
                    session.state.label(),
                    Font::MonoMedium,
                    8.3,
                    color,
                    0.7,
                    TextAlign::Right,
                );
                canvas.text(
                    row.x + 34.0,
                    row.y + 11.0,
                    clip_text(text, &session.title, Font::DisplaySemi, 13.2, row.w - 96.0),
                    Font::DisplaySemi,
                    13.2,
                    if active { TEXT } else { TEXT_DIM },
                    0.3,
                    TextAlign::Left,
                );
                let meta = format!(
                    "{} · {} · {} turn(s)",
                    session.id,
                    session.provider,
                    session.turns.len()
                );
                canvas.text(
                    row.x + 34.0,
                    row.y + 33.0,
                    clip_text(text, &meta, Font::MonoMedium, 8.3, row.w - 46.0),
                    Font::MonoMedium,
                    8.3,
                    TEXT_FAINT,
                    0.4,
                    TextAlign::Left,
                );
                let task_line = session
                    .turns
                    .last()
                    .map(|turn| format!("latest: {}", turn.task))
                    .unwrap_or_default();
                if !task_line.is_empty() {
                    canvas.text(
                        row.x + 34.0,
                        row.y + 47.0,
                        task_line,
                        Font::Mono,
                        8.2,
                        AQUA_DIM,
                        0.3,
                        TextAlign::Left,
                    );
                }
                if self.take_click_in(row) {
                    self.select_session(&session.id);
                }
            }
            if self.sessions.len() > visible {
                draw_scrollbar(
                    canvas,
                    RectF::new(list.right() - 9.0, rows_top, 3.0, rows_h - 4.0),
                    self.sessions.len(),
                    visible,
                    self.sessions_scroll,
                );
            }
        }

        ui::panel(canvas, detail, 10.0);
        ui::kicker(canvas, detail.x + 16.0, detail.y + 13.0, "SESSION DETAIL", AQUA_MID);
        canvas.fill_rect(detail.x + 16.0, detail.y + 34.0, detail.w - 32.0, 1.0, LINE, 0.65);

        let selected = self
            .selected_session
            .as_ref()
            .and_then(|id| self.sessions.iter().find(|session| &session.id == id).cloned());
        if let Some(session) = selected {
            let content = RectF::new(detail.x + 18.0, detail.y + 46.0, detail.w - 36.0, detail.h - 60.0);
            let color = session_state_color(session.state);
            let chip_w = ui::chip(canvas, text, content.x, content.y, session.state.label(), color, 0.11, 0.45);
            canvas.text(
                content.x + chip_w + 12.0,
                content.y - 3.0,
                clip_text(text, &session.title, Font::DisplaySemi, 19.0, content.w - chip_w - 16.0),
                Font::DisplaySemi,
                19.0,
                TEXT,
                0.25,
                TextAlign::Left,
            );
            let meta = format!(
                "{}  /  {}  /  UPDATED {}",
                session.id,
                session.provider,
                session.updated_at
            );
            canvas.text(
                content.x,
                content.y + 30.0,
                clip_text(text, &meta, Font::MonoMedium, 8.6, content.w),
                Font::MonoMedium,
                8.6,
                TEXT_FAINT,
                0.6,
                TextAlign::Left,
            );
            let original = format!("ORIGINAL REQUEST: {}", session.original_request.replace('\n', " "));
            canvas.text(
                content.x,
                content.y + 47.0,
                clip_text(text, &original, Font::Display, 12.0, content.w),
                Font::Display,
                12.0,
                TEXT_DIM,
                0.0,
                TextAlign::Left,
            );
            canvas.fill_rect(content.x, content.y + 68.0, content.w, 1.0, LINE, 0.6);

            let pending = session.pending_question.clone();
            let bottom_reserved = if pending.is_some() { 150.0 } else { 54.0 };
            ui::kicker(canvas, content.x, content.y + 82.0, "TURN TIMELINE", AQUA_MID);
            let turns_top = content.y + 98.0;
            let timeline_h = (content.bottom() - bottom_reserved - turns_top).max(40.0);
            let row_h = 42.0;
            let visible = ((timeline_h / row_h).floor() as usize).max(1);
            let turns = &session.turns;
            let start = turns.len().saturating_sub(visible);
            for (display_index, turn) in turns.iter().skip(start).enumerate() {
                let y = turns_top + display_index as f32 * row_h;
                let row = RectF::new(content.x, y, content.w, row_h - 4.0);
                let turn_color = turn_status_color(turn.status);
                canvas.line(content.x + 10.0, y + 4.0, content.x + 10.0, y + row.h - 4.0, LINE, 0.7, 1.0);
                canvas.diamond(content.x + 10.0, y + 12.0, 4.0, 4.0, turn_color, 0.95);
                let idx = format!("{:02}", start + display_index + 1);
                canvas.text(
                    content.x + 24.0,
                    y + 5.0,
                    idx,
                    Font::MonoMedium,
                    8.6,
                    TEXT_FAINT,
                    0.6,
                    TextAlign::Left,
                );
                let header = format!("{}  /  {}", turn.task, swarm_core::short_run_label(&turn.run_id));
                canvas.text(
                    content.x + 48.0,
                    y + 4.0,
                    clip_text(text, &header, Font::DisplaySemi, 12.8, row.w - 180.0),
                    Font::DisplaySemi,
                    12.8,
                    TEXT_DIM,
                    0.3,
                    TextAlign::Left,
                );
                canvas.text(
                    content.right(),
                    y + 5.0,
                    turn.status.label(),
                    Font::MonoMedium,
                    8.2,
                    turn_color,
                    0.7,
                    TextAlign::Right,
                );
                let request_line = turn.request.replace('\n', " ");
                canvas.text(
                    content.x + 48.0,
                    y + 20.0,
                    clip_text(text, &request_line, Font::Display, 11.6, row.w - 54.0),
                    Font::Display,
                    11.6,
                    TEXT_FAINT,
                    0.0,
                    TextAlign::Left,
                );
            }

            if let Some(ref question) = pending {
                let box_rect = RectF::new(content.x, content.bottom() - 138.0, content.w, 86.0);
                canvas.fill_round_rect(box_rect.x, box_rect.y, box_rect.w, box_rect.h, 7.0, AMBER, 0.065);
                canvas.stroke_round_rect(box_rect.x + 0.5, box_rect.y + 0.5, box_rect.w - 1.0, box_rect.h - 1.0, 7.0, AMBER, 0.42, 1.0);
                ui::kicker(canvas, box_rect.x + 12.0, box_rect.y + 10.0, "PENDING QUESTION", AMBER);
                canvas.text(
                    box_rect.x + 12.0,
                    box_rect.y + 25.0,
                    clip_text(text, &question.text, Font::DisplaySemi, 13.5, box_rect.w - 24.0),
                    Font::DisplaySemi,
                    13.5,
                    TEXT,
                    0.2,
                    TextAlign::Left,
                );
                let mut line = String::new();
                for (index, choice) in question.choices.iter().enumerate() {
                    if index > 0 {
                        line.push_str("   ");
                    }
                    line.push_str(&format!("{:02} {}", index + 1, choice));
                }
                canvas.text(
                    box_rect.x + 12.0,
                    box_rect.y + 46.0,
                    clip_text(text, &line, Font::Display, 11.8, box_rect.w - 24.0),
                    Font::Display,
                    11.8,
                    TEXT_DIM,
                    0.0,
                    TextAlign::Left,
                );
                canvas.text(
                    box_rect.x + 12.0,
                    box_rect.y + 64.0,
                    "Resume this session to answer in the harness console.",
                    Font::Display,
                    11.2,
                    TEXT_FAINT,
                    0.0,
                    TextAlign::Left,
                );
            }
            let button_rect = RectF::new(content.right() - 168.0, content.bottom() - 36.0, 168.0, 32.0);
            let label = if pending.is_some() { "RESUME IN CONSOLE" } else { "OPEN IN CONSOLE" };
            if self.button(canvas, text, button_rect, label, ButtonKind::Outline, true) {
                self.open_session_in_console(&session.id);
            }
        } else {
            canvas.text(
                detail.center_x(),
                detail.center_y() - 8.0,
                "Select a session from the ledger.",
                Font::DisplayMedium,
                13.0,
                TEXT_FAINT,
                0.0,
                TextAlign::Center,
            );
        }
    }

    // --------------------------------------------------------------- CATALOG

    pub(super) fn draw_catalog(&mut self, canvas: &mut Canvas, text: &mut TextSystem) {
        let layout = console_layout(self.width as f32, self.height as f32);
        self.draw_library_header(
            canvas,
            text,
            layout.content,
            &[
                ("TASKS", format!("{:02}", self.catalog_tasks.len())),
                ("SCHEMA", "V1".to_string()),
            ],
        );
        let body = layout.body;
        let list_w = 262.0f32.min(body.w * 0.3);
        let list = RectF::new(body.x, body.y, list_w, body.h);
        let detail = RectF::new(list.right() + 16.0, body.y, body.w - list_w - 16.0, body.h);

        ui::panel(canvas, list, 10.0);
        ui::kicker(canvas, list.x + 16.0, list.y + 13.0, "TASK CATALOG", AQUA_MID);
        canvas.text(
            list.right() - 16.0,
            list.y + 13.0,
            "BASE · READ ONLY",
            Font::MonoMedium,
            8.4,
            TEXT_FAINT,
            0.8,
            TextAlign::Right,
        );
        canvas.fill_rect(list.x + 16.0, list.y + 34.0, list.w - 32.0, 1.0, LINE, 0.65);
        let tasks = self.catalog_tasks.clone();
        let row_h = 64.0;
        for (index, task) in tasks.iter().enumerate() {
            let row = RectF::new(list.x + 8.0, list.y + 44.0 + index as f32 * row_h, list.w - 16.0, row_h - 6.0);
            if row.bottom() > list.bottom() - 8.0 {
                break;
            }
            let active = self.selected_task_id == task.id;
            let hovered = self.hovered(row);
            if hovered {
                self.cursor = CursorKind::Hand;
            }
            if active {
                canvas.fill_round_rect(row.x, row.y, row.w, row.h, 7.0, AQUA, 0.085);
                canvas.stroke_round_rect(row.x + 0.5, row.y + 0.5, row.w - 1.0, row.h - 1.0, 7.0, AQUA, 0.42, 1.0);
                canvas.fill_round_rect(row.x, row.y + 8.0, 2.5, row.h - 16.0, 1.25, AQUA, 0.95);
            } else if hovered {
                canvas.fill_round_rect(row.x, row.y, row.w, row.h, 7.0, AQUA, 0.05);
            }
            canvas.text(
                row.x + 18.0,
                row.y + 11.0,
                clip_text(text, &task.title, Font::DisplaySemi, 13.2, row.w - 30.0),
                Font::DisplaySemi,
                13.2,
                if active { TEXT } else { TEXT_DIM },
                0.3,
                TextAlign::Left,
            );
            let meta = format!("{} · v{}", task.id, task.version);
            canvas.text(
                row.x + 18.0,
                row.y + 32.0,
                clip_text(text, &meta, Font::MonoMedium, 8.4, row.w - 28.0),
                Font::MonoMedium,
                8.4,
                TEXT_FAINT,
                0.5,
                TextAlign::Left,
            );
            if self.take_click_in(row) {
                self.selected_task_id = task.id.clone();
            }
        }
        // Small structural note at the bottom of the list.
        let note_y = list.bottom() - 44.0;
        canvas.fill_rect(list.x + 16.0, note_y - 10.0, list.w - 32.0, 1.0, LINE, 0.55);
        canvas.text(list.x + 16.0, note_y, "Base tasks ship with the harness.", Font::Display, 11.0, TEXT_FAINT, 0.0, TextAlign::Left);
        canvas.text(list.x + 16.0, note_y + 15.0, "Extend by packs; never edit base.", Font::Display, 11.0, TEXT_FAINT, 0.0, TextAlign::Left);

        ui::panel(canvas, detail, 10.0);
        ui::kicker(canvas, detail.x + 16.0, detail.y + 13.0, "TASK DEFINITION", AQUA_MID);
        let selected = self
            .catalog_tasks
            .iter()
            .find(|task| task.id == self.selected_task_id)
            .cloned();
        let Some(task) = selected else {
            canvas.text(detail.center_x(), detail.center_y(), "Select a task.", Font::DisplayMedium, 13.0, TEXT_FAINT, 0.0, TextAlign::Center);
            return;
        };
        let content = RectF::new(detail.x + 18.0, detail.y + 44.0, detail.w - 36.0, detail.h - 58.0);
        canvas.text(
            content.x,
            content.y,
            clip_text(text, &task.title, Font::DisplaySemi, 21.0, content.w - 230.0),
            Font::DisplaySemi,
            21.0,
            TEXT,
            0.2,
            TextAlign::Left,
        );
        let id_chip = format!("{} · V{}", task.id, task.version);
        let chip_w = ui::chip_width(text, &id_chip);
        ui::chip(canvas, text, content.right() - chip_w, content.y + 2.0, &id_chip, AQUA_MID, 0.09, 0.4);
        let when_lines = text.wrap(&task.when, Font::Display, 12.2, 0.0, content.w);
        let mut y = content.y + 30.0;
        for line in when_lines.iter().take(2) {
            canvas.text(content.x, y, line, Font::Display, 12.2, TEXT_DIM, 0.0, TextAlign::Left);
            y += 17.0;
        }
        y += 4.0;
        canvas.fill_rect(content.x, y, content.w, 1.0, LINE, 0.65);
        y += 14.0;

        let col_gap = 24.0;
        let left_w = (content.w * 0.54).clamp(300.0, 460.0);
        let left_x = content.x;
        let right_x = content.x + left_w + col_gap;
        let right_w = content.w - left_w - col_gap;
        let col_bottom = content.bottom() - 4.0;

        ui::kicker(canvas, left_x, y, "PROCEDURE", AQUA_MID);
        let mut py = y + 20.0;
        let step_font = Font::Display;
        let step_size = 12.1;
        let line_h = 16.5;
        for (index, step) in task.procedure.iter().enumerate() {
            if py > col_bottom - 24.0 {
                break;
            }
            let step_lines = text.wrap(step, step_font, step_size, 0.0, left_w - 34.0);
            let max_lines = ((col_bottom - py) / line_h).floor().max(1.0) as usize;
            let take = step_lines.len().min(max_lines).min(4);
            canvas.fill_round_rect(left_x, py - 1.0, 22.0, 18.0, 4.0, AQUA_MID, 0.12);
            canvas.text(
                left_x + 11.0,
                py + 2.0,
                format!("{:02}", index + 1),
                Font::MonoBold,
                8.6,
                AQUA_MID,
                0.4,
                TextAlign::Center,
            );
            for (line_index, line) in step_lines.iter().take(take).enumerate() {
                canvas.text(
                    left_x + 31.0,
                    py + line_index as f32 * line_h,
                    line,
                    step_font,
                    step_size,
                    if index == 0 { TEXT } else { TEXT_DIM },
                    0.0,
                    TextAlign::Left,
                );
            }
            py += take as f32 * line_h + 9.0;
        }

        ui::kicker(canvas, right_x, y, "ENFORCED RULES", AQUA_MID);
        let mut chip_y = y + 18.0;
        let mut chip_x = right_x;
        let mut chips: Vec<(String, Rgb)> = Vec::new();
        for status in &task.allowed_statuses {
            let color = match status {
                Status::Done => AQUA,
                Status::NeedsInput => AMBER,
                Status::Blocked => CORAL,
            };
            chips.push((format!("STATUS {}", status.as_str().to_uppercase()), color));
        }
        chips.push((
            format!("SUMMARY 1..{} · {} CH", task.summary_max, task.summary_item_max),
            AQUA_MID,
        ));
        if task.require_checks {
            chips.push((
                if task.require_all_checks_pass {
                    "CHECKS · ALL PASS".to_string()
                } else {
                    "CHECKS REQUIRED".to_string()
                },
                AQUA_MID,
            ));
        }
        if !task.required_artifacts.is_empty() {
            chips.push((
                format!("ARTIFACT {}", task.required_artifacts.join("+").to_uppercase()),
                AQUA_MID,
            ));
        }
        if task.question_required {
            chips.push((
                format!("QUESTION {}-{} CHOICES", task.question_choices_min, task.question_choices_max),
                AMBER,
            ));
        }
        if let Some(next) = &task.after_input_task {
            chips.push((format!("AFTER INPUT -> {next}"), AQUA_DIM));
        }
        for (label, color) in &chips {
            let width = ui::chip_width(text, label);
            if chip_x + width > right_x + right_w {
                chip_x = right_x;
                chip_y += 27.0;
            }
            ui::chip(canvas, text, chip_x, chip_y, label, *color, 0.08, 0.36);
            chip_x += width + 6.0;
        }
        let mut ry = chip_y + 34.0;
        if !task.checks.is_empty() {
            ui::kicker(canvas, right_x, ry, "CHECKS TO RUN", AQUA_MID);
            ry += 18.0;
            for check in &task.checks {
                if ry > col_bottom - 16.0 {
                    break;
                }
                let lines = text.wrap(check, Font::Display, 11.8, 0.0, right_w - 16.0);
                canvas.circle(right_x + 3.0, ry + 8.0, 2.0, AQUA, 0.9);
                for (index, line) in lines.iter().take(2).enumerate() {
                    canvas.text(
                        right_x + 14.0,
                        ry + index as f32 * 15.5,
                        line,
                        Font::Display,
                        11.8,
                        TEXT_DIM,
                        0.0,
                        TextAlign::Left,
                    );
                }
                ry += lines.len().min(2) as f32 * 15.5 + 5.0;
            }
            ry += 4.0;
        }
        if !task.presentation.is_empty() && ry < col_bottom - 40.0 {
            ui::kicker(canvas, right_x, ry, "PRESENTATION CONTRACT", AQUA_MID);
            ry += 18.0;
            let lines = text.wrap(&task.presentation, Font::Display, 11.8, 0.0, right_w);
            let max_lines = ((col_bottom - ry) / 15.5).floor().max(1.0) as usize;
            for (index, line) in lines.iter().take(max_lines).enumerate() {
                canvas.text(
                    right_x,
                    ry + index as f32 * 15.5,
                    line,
                    Font::Display,
                    11.8,
                    TEXT_DIM,
                    0.0,
                    TextAlign::Left,
                );
            }
        }
    }

    // ------------------------------------------------------------- PROVIDERS

    pub(super) fn draw_providers(&mut self, canvas: &mut Canvas, text: &mut TextSystem) {
        let layout = console_layout(self.width as f32, self.height as f32);
        let default_provider = self
            .harness
            .as_ref()
            .map(|harness| harness.config().default_provider.clone())
            .unwrap_or_default();
        self.draw_library_header(
            canvas,
            text,
            layout.content,
            &[
                ("RUNTIMES", format!("{:02}", self.providers.len())),
                (
                    "READY",
                    format!("{:02}", self.providers.iter().filter(|p| p.available).count()),
                ),
            ],
        );
        let body = layout.body;
        let providers = self.providers.clone();
        if providers.is_empty() {
            ui::panel(canvas, body, 10.0);
            canvas.text(
                body.center_x(),
                body.center_y() - 8.0,
                "No providers registered.",
                Font::DisplayMedium,
                13.0,
                TEXT_FAINT,
                0.0,
                TextAlign::Center,
            );
            return;
        }
        let gap = 14.0;
        let card_w = (body.w - gap) / 2.0;
        let card_h = ((body.h - gap * 2.0) / 3.0).clamp(132.0, 164.0);
        for (index, provider) in providers.iter().enumerate() {
            let col = index % 2;
            let row = index / 2;
            let card = RectF::new(body.x + col as f32 * (card_w + gap), body.y + row as f32 * (card_h + gap), card_w, card_h);
            if card.bottom() > body.bottom() + 1.0 {
                break;
            }
            ui::panel(canvas, card, 10.0);
            let bound = self.provider_id == provider.id;
            if bound {
                canvas.stroke_round_rect(card.x + 0.5, card.y + 0.5, card.w - 1.0, card.h - 1.0, 10.0, AQUA, 0.5, 1.0);
                canvas.fill_round_rect(card.x, card.y + 18.0, 3.0, card.h - 36.0, 1.5, AQUA, 0.95);
            }
            let accent = if provider.available { AQUA } else { AMBER };
            canvas.radial_glow(card.x + 34.0, card.y + 32.0, 58.0, accent, 0.10);
            ui::nav_icon(canvas, View::Providers, card.x + 28.0, card.y + 28.0, accent, 0.95);
            canvas.text(
                card.x + 50.0,
                card.y + 10.0,
                clip_text(text, &provider.label, Font::DisplaySemi, 18.0, card.w - 170.0),
                Font::DisplaySemi,
                18.0,
                TEXT,
                0.35,
                TextAlign::Left,
            );
            let sub = format!("{} · {}", provider.id, provider.kind_label());
            canvas.text(
                card.x + 50.0,
                card.y + 35.0,
                sub,
                Font::MonoMedium,
                8.5,
                TEXT_FAINT,
                0.7,
                TextAlign::Left,
            );
            let status_label = if provider.available { "AVAILABLE" } else { "MISSING" };
            let status_w = ui::chip_width(text, status_label);
            ui::chip(canvas, text, card.right() - status_w - 14.0, card.y + 12.0, status_label, accent, 0.09, 0.4);
            if provider.id == default_provider {
                let def_w = ui::chip_width(text, "DEFAULT");
                ui::chip(canvas, text, card.right() - def_w - 14.0, card.y + 38.0, "DEFAULT", AQUA_MID, 0.07, 0.3);
            }
            let desc_lines = text.wrap(&provider.description, Font::Display, 12.0, 0.0, card.w - 44.0);
            let desc_top = card.y + 56.0;
            for (line_index, line) in desc_lines.iter().take(2).enumerate() {
                canvas.text(
                    card.x + 22.0,
                    desc_top + line_index as f32 * 16.5,
                    line,
                    Font::Display,
                    12.0,
                    TEXT_DIM,
                    0.0,
                    TextAlign::Left,
                );
            }
            let divider_y = card.bottom() - 66.0;
            canvas.fill_rect(card.x + 20.0, divider_y, card.w - 40.0, 1.0, LINE, 0.6);
            ui::kicker(canvas, card.x + 22.0, divider_y + 10.0, "COMMAND", TEXT_FAINT);
            let command = if provider.available {
                provider.command_preview()
            } else {
                provider
                    .availability_note
                    .clone()
                    .unwrap_or_else(|| provider.command_preview())
            };
            canvas.text(
                card.x + 22.0,
                divider_y + 24.0,
                clip_text(text, &command, Font::Mono, 9.2, card.w - 44.0),
                Font::Mono,
                9.2,
                if provider.available { AQUA_DIM } else { AMBER },
                0.0,
                TextAlign::Left,
            );
            let button_rect = RectF::new(card.right() - 112.0, card.bottom() - 33.0, 92.0, 24.0);
            if bound {
                let label = "BOUND TO CONSOLE";
                let w = ui::chip_width(text, label);
                ui::chip(canvas, text, card.right() - w - 14.0, card.bottom() - 32.0, label, AQUA, 0.10, 0.42);
            } else if provider.available {
                if self.button(canvas, text, button_rect, "BIND", ButtonKind::Outline, true) {
                    self.provider_id = provider.id.clone();
                    self.view = View::Console;
                    self.composer_focus = true;
                    self.toast(ToastKind::Success, format!("Provider bound: {}", provider.label));
                }
            } else {
                canvas.text(
                    card.right() - 14.0,
                    card.bottom() - 26.0,
                    "NOT INSTALLED",
                    Font::MonoMedium,
                    8.2,
                    AMBER,
                    0.8,
                    TextAlign::Right,
                );
            }
            canvas.text(
                card.x + 22.0,
                card.bottom() - 26.0,
                if provider.id == self.provider_id {
                    "CURRENT RUNTIME"
                } else {
                    "AGENT RUNTIME"
                },
                Font::MonoMedium,
                8.0,
                if provider.id == self.provider_id { AQUA_MID } else { TEXT_FAINT },
                0.8,
                TextAlign::Left,
            );
        }
    }
}

fn run_status_color(status: Option<&str>) -> Rgb {
    match status {
        Some("done") => AQUA,
        Some("needs_input") => AMBER,
        Some("blocked") => CORAL,
        _ => CORAL,
    }
}

fn run_status_label(status: Option<&str>) -> &'static str {
    match status {
        Some("done") => "DONE",
        Some("needs_input") => "NEEDS INPUT",
        Some("blocked") => "BLOCKED",
        _ => "INVALID",
    }
}

fn session_state_color(state: swarm_harness::SessionState) -> Rgb {
    use swarm_harness::SessionState;
    match state {
        SessionState::Running => AQUA,
        SessionState::AwaitingInput => AMBER,
        SessionState::Completed => AQUA,
        SessionState::Blocked => CORAL,
        SessionState::Failed => CORAL,
    }
}

fn turn_status_color(status: TurnStatus) -> Rgb {
    match status {
        TurnStatus::Running => AQUA,
        TurnStatus::NeedsInput => AMBER,
        TurnStatus::Done => AQUA,
        TurnStatus::Blocked => CORAL,
        TurnStatus::Failed => CORAL,
    }
}

fn fmt_unix(unix: u64) -> String {
    chrono::DateTime::from_timestamp(unix as i64, 0)
        .map(|stamp| stamp.with_timezone(&chrono::Local).format("%m-%d %H:%M").to_string())
        .unwrap_or_else(|| "—".to_string())
}

fn draw_scrollbar(canvas: &mut Canvas, track: RectF, total: usize, visible: usize, start: usize) {
    if total <= visible {
        return;
    }
    canvas.fill_round_rect(track.x, track.y, track.w, track.h, 1.5, BG_INK, 0.62);
    let ratio = visible as f32 / total as f32;
    let thumb_h = (track.h * ratio).max(18.0);
    let travel = (track.h - thumb_h).max(0.0);
    let max_start = total.saturating_sub(visible).max(1) as f32;
    let thumb_y = track.y + travel * (start as f32 / max_start).clamp(0.0, 1.0);
    canvas.fill_round_rect(track.x, thumb_y, track.w, thumb_h, 1.5, AQUA_MID, 0.72);
}
