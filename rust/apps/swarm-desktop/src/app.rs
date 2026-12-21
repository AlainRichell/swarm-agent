//! SWARM desktop application state, input handling and shared chrome.
//! Views live in `app/console.rs` and `app/library.rs`.

mod console;
mod library;

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use swarm_core::{
    discover_project, load_and_start_tour, open_in_browser, PlayerError, RunListEntry, Status, Task,
};
use swarm_harness::{
    ContinueRequest, DispatchRequest, Harness, HarnessEvent, LogStream, ProviderSpec, Session,
    Stage, TurnStatus,
};

use crate::gfx::Canvas;
use crate::model::*;
use crate::sys;
use crate::text::{Font, TextAlign, TextSystem};
use crate::theme::*;
use crate::ui;

pub const TITLEBAR_CONTROLS_W: f32 = 126.0;
const MAX_INPUT_CHARS: usize = 900;
const MAX_LOG_LINES: usize = 320;
static PROFILE_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) fn profile_append(line: &str) {
    if let Some(path) = std::env::var_os("SWARM_PROFILE_FILE") {
        use std::io::Write as _;
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(file, "{line}");
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Outline,
    Ghost,
}

pub struct App {
    pub width: u32,
    pub height: u32,
    pub view: View,
    pub harness: Option<Harness>,
    pub startup_error: Option<String>,

    // Console composer
    pub input: TextInput,
    pub composer_focus: bool,
    pub task_id: String,
    pub provider_id: String,
    pub provider_menu_open: bool,

    // Active turn
    pub running: bool,
    pub rx: Option<Receiver<HarnessEvent>>,
    pub tx: Option<Sender<HarnessEvent>>,
    pub stage_phase: [StagePhase; 5],
    pub stage_started: [Option<Instant>; 5],
    pub run_started: Option<Instant>,
    pub active_run_id: Option<String>,
    pub active_session_id: Option<String>,
    pub logs: Vec<LogLine>,
    pub last_turn: Option<TurnDisplay>,
    pub turn_finished_at: Option<Instant>,

    // Data
    pub runs: Vec<RunListEntry>,
    pub sessions: Vec<Session>,
    pub catalog_tasks: Vec<Task>,
    pub providers: Vec<ProviderSpec>,

    // Ledger views
    pub selected_run: Option<String>,
    pub run_detail: Option<TurnDisplay>,
    pub runs_scroll: usize,
    pub selected_session: Option<String>,
    pub sessions_scroll: usize,
    pub selected_task_id: String,
    pub catalog_scroll: usize,

    // Window / input
    pub pointer: (f32, f32),
    pub pointer_inside: bool,
    pub pointer_down: bool,
    pub click: Option<(f32, f32)>,
    pub click_handled: bool,
    pub dirty: bool,
    pub cursor: CursorKind,
    pub window_cmd: Option<WindowCmd>,
    pub maximized: bool,
    pub toast: Option<Toast>,
    pub active_tour: Option<swarm_core::RunningTour>,
    pub started_at: Instant,
    pub frame_ms: f32,
    pub fps: f32,
}

impl App {
    pub fn new(width: u32, height: u32) -> Self {
        let project = resolve_project_start();
        let mut app = Self {
            width,
            height,
            view: View::Console,
            harness: None,
            startup_error: None,
            input: TextInput::new(),
            composer_focus: true,
            task_id: "bootstrap-slice".to_string(),
            provider_id: "simulator".to_string(),
            provider_menu_open: false,
            running: false,
            rx: None,
            tx: None,
            stage_phase: [StagePhase::Pending; 5],
            stage_started: [None; 5],
            run_started: None,
            active_run_id: None,
            active_session_id: None,
            logs: Vec::new(),
            last_turn: None,
            turn_finished_at: None,
            runs: Vec::new(),
            sessions: Vec::new(),
            catalog_tasks: Vec::new(),
            providers: Vec::new(),
            selected_run: None,
            run_detail: None,
            runs_scroll: 0,
            selected_session: None,
            sessions_scroll: 0,
            selected_task_id: "guided-feature".to_string(),
            catalog_scroll: 0,
            pointer: (-1.0, -1.0),
            pointer_inside: false,
            pointer_down: false,
            click: None,
            click_handled: false,
            dirty: true,
            cursor: CursorKind::Arrow,
            window_cmd: None,
            maximized: false,
            toast: None,
            active_tour: None,
            started_at: Instant::now(),
            frame_ms: 1.8,
            fps: 60.0,
        };
        match Harness::open(&project) {
            Ok(harness) => {
                app.provider_id = harness.config().default_provider.clone();
                app.harness = Some(harness);
                app.refresh_data(false);
            }
            Err(error) => {
                app.startup_error = Some(format!("{error:#}"));
            }
        }
        app
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
        self.provider_menu_open = false;
        self.dirty = true;
    }

    pub fn set_maximized(&mut self, maximized: bool) {
        self.maximized = maximized;
        self.dirty = true;
    }

    pub fn update_telemetry(&mut self, frame_ms: f32, fps: f32) {
        self.frame_ms = frame_ms;
        self.fps = fps;
    }

    pub fn needs_animation(&self) -> bool {
        if self.running {
            return true;
        }
        if let Some(toast) = &self.toast {
            if toast.age() < 3.4 {
                return true;
            }
        }
        if let Some(finished) = self.turn_finished_at {
            if finished.elapsed().as_secs_f32() < 1.6 {
                return true;
            }
        }
        self.view == View::Console
    }

    pub fn frame_interval_ms(&self) -> u32 {
        if self.running {
            16
        } else {
            33
        }
    }

    pub fn needs_render(&self) -> bool {
        if self.dirty || self.needs_animation() {
            return true;
        }
        false
    }

    pub fn take_window_cmd(&mut self) -> Option<WindowCmd> {
        self.window_cmd.take()
    }

    pub fn cursor(&self) -> CursorKind {
        self.cursor
    }

    // ---------------------------------------------------------------- input

    pub fn pointer_move(&mut self, x: f32, y: f32) {
        self.pointer = (x, y);
        self.pointer_inside = true;
        self.dirty = true;
    }

    pub fn pointer_leave(&mut self) {
        self.pointer_inside = false;
        self.pointer = (-1.0, -1.0);
        self.dirty = true;
    }

    pub fn pointer_down(&mut self, x: f32, y: f32) {
        self.pointer = (x, y);
        self.pointer_inside = true;
        self.pointer_down = true;
        self.click = Some((x, y));
        self.dirty = true;
    }

    pub fn pointer_up(&mut self, x: f32, y: f32) {
        self.pointer = (x, y);
        self.pointer_inside = true;
        self.pointer_down = false;
        self.dirty = true;
    }

    pub fn wheel(&mut self, delta_lines: i32, x: f32, y: f32) {
        if delta_lines == 0 {
            return;
        }
        let step = if delta_lines > 0 { -1isize } else { 1isize };
        match self.view {
            View::Runs => {
                if y > TOPBAR_H && x < SIDEBAR_W + 420.0 {
                    let max_runs = self.runs.len().saturating_sub(1);
                    self.runs_scroll = (self.runs_scroll as isize + step)
                        .clamp(0, max_runs as isize) as usize;
                }
            }
            View::Sessions => {
                if y > TOPBAR_H && x < SIDEBAR_W + 380.0 {
                    let max_sessions = self.sessions.len().saturating_sub(1);
                    self.sessions_scroll = (self.sessions_scroll as isize + step)
                        .clamp(0, max_sessions as isize) as usize;
                }
            }
            View::Catalog => {
                if x > SIDEBAR_W + 280.0 {
                    self.catalog_scroll = (self.catalog_scroll as isize + step).clamp(0, 24) as usize;
                }
            }
            _ => {}
        }
        self.dirty = true;
    }

    pub fn char_input(&mut self, ch: char, ctrl: bool) {
        self.dirty = true;
        if self.provider_menu_open {
            if ch == '\r' || ch == '\n' || ch == '\x1b' {
                self.provider_menu_open = false;
            }
            return;
        }
        if self.view != View::Console
            || !self.composer_focus
            || self.running
            || self.harness.is_none()
        {
            return;
        }
        match ch {
            '\r' | '\n' => {
                if ctrl {
                    self.submit_request();
                } else {
                    self.input.insert_char('\n', MAX_INPUT_CHARS);
                }
            }
            '\x08' => self.input.backspace(),
            '\t' => {}
            c if c >= ' ' => self.input.insert_char(c, MAX_INPUT_CHARS),
            _ => {}
        }
    }

    pub fn key_down(&mut self, vk: i32, ctrl: bool, _shift: bool) {
        self.dirty = true;
        if vk == sys::VK_ESCAPE {
            if self.provider_menu_open {
                self.provider_menu_open = false;
            } else {
                self.composer_focus = false;
            }
            return;
        }
        if self.view != View::Console || self.running {
            return;
        }
        if ctrl && vk == sys::VK_RETURN {
            self.submit_request();
            return;
        }
        if !self.composer_focus {
            return;
        }
        match vk {
            sys::VK_LEFT => self.input.left(),
            sys::VK_RIGHT => self.input.right(),
            sys::VK_HOME => self.input.home(),
            sys::VK_END => self.input.end(),
            sys::VK_DELETE => self.input.delete(),
            v if ctrl && v == sys::VK_V => {
                if let Some(text) = unsafe { sys::clipboard_text() } {
                    let cleaned = text.replace("\r\n", "\n").replace('\r', "\n");
                    self.input.insert_str(&cleaned, MAX_INPUT_CHARS);
                }
            }
            _ => {}
        }
    }

    // ---------------------------------------------------------------- data

    pub fn refresh_data(&mut self, keep_selection: bool) {
        let Some(harness) = self.harness.clone() else {
            return;
        };
        self.providers = harness.providers().to_vec();
        self.catalog_tasks = harness.catalog().list().into_iter().cloned().collect();
        self.runs = harness.store().list(harness.catalog());
        self.sessions = harness.list_sessions();

        if !self.providers.iter().any(|provider| provider.id == self.provider_id) {
            self.provider_id = harness.config().default_provider.clone();
        }
        if !self.catalog_tasks.iter().any(|task| task.id == self.task_id) {
            self.task_id = "bootstrap-slice".to_string();
        }
        if !self.catalog_tasks.iter().any(|task| task.id == self.selected_task_id) {
            self.selected_task_id = self
                .catalog_tasks
                .iter()
                .find(|task| task.id == "guided-feature")
                .or_else(|| self.catalog_tasks.first())
                .map(|task| task.id.clone())
                .unwrap_or_default();
        }

        let run_ok = keep_selection
            && self
                .selected_run
                .as_ref()
                .map(|id| self.runs.iter().any(|run| &run.id == id))
                .unwrap_or(false);
        if !run_ok {
            self.selected_run = self.runs.first().map(|run| run.id.clone());
        }
        self.load_run_detail();

        let session_ok = keep_selection
            && self
                .selected_session
                .as_ref()
                .map(|id| self.sessions.iter().any(|session| &session.id == id))
                .unwrap_or(false);
        if !session_ok {
            self.selected_session = self.sessions.first().map(|session| session.id.clone());
        }
        let room = self.runs.len().saturating_sub(1);
        self.runs_scroll = self.runs_scroll.min(room);
        let session_room = self.sessions.len().saturating_sub(1);
        self.sessions_scroll = self.sessions_scroll.min(session_room);
        self.dirty = true;
    }

    pub fn load_run_detail(&mut self) {
        self.run_detail = None;
        let (Some(harness), Some(run_id)) = (self.harness.as_ref(), self.selected_run.clone()) else {
            return;
        };
        let Some(entry) = self.runs.iter().find(|run| run.id == run_id).cloned() else {
            return;
        };
        self.run_detail = TurnDisplay::from_run_entry(harness, &entry);
    }

    pub fn select_run(&mut self, run_id: &str) {
        self.selected_run = Some(run_id.to_string());
        self.load_run_detail();
        self.dirty = true;
    }

    pub fn select_session(&mut self, session_id: &str) {
        self.selected_session = Some(session_id.to_string());
        self.dirty = true;
    }

    pub fn open_session_in_console(&mut self, session_id: &str) {
        let Some(harness) = self.harness.clone() else {
            return;
        };
        let Some(session) = self.sessions.iter().find(|item| item.id == session_id).cloned() else {
            return;
        };
        self.running = false;
        self.rx = None;
        self.tx = None;
        self.active_session_id = Some(session.id.clone());
        self.logs.clear();
        self.stage_phase = [StagePhase::Pending; 5];
        self.stage_started = [None; 5];
        self.run_started = None;
        let run_id = session
            .last_run_id
            .clone()
            .or_else(|| session.pending_run_id.clone());
        if let Some(run_id) = run_id {
            if let Some(entry) = self.runs.iter().find(|run| run.id == run_id).cloned() {
                if let Some(mut detail) = TurnDisplay::from_run_entry(&harness, &entry) {
                    detail.session_id = session.id.clone();
                    detail.provider = session.provider.clone();
                    if !session.state.is_terminal()
                        && session.state != swarm_harness::SessionState::AwaitingInput
                    {
                        detail.status = TurnStatus::Running;
                    }
                    self.last_turn = Some(detail);
                    self.active_run_id = Some(run_id);
                    self.turn_finished_at = Some(Instant::now());
                }
            }
        }
        if self.last_turn.is_none() {
            self.toast(
                ToastKind::Warn,
                "Session has no completed run yet; open its record in the ledger.",
            );
        }
        self.view = View::Console;
        self.composer_focus = false;
        self.provider_menu_open = false;
        self.dirty = true;
    }

    // -------------------------------------------------------------- actions

    pub fn toast(&mut self, kind: ToastKind, text: impl Into<String>) {
        self.toast = Some(Toast {
            text: text.into(),
            kind,
            born: Instant::now(),
        });
        self.dirty = true;
    }

    fn start_turn_common(&mut self, rx: Receiver<HarnessEvent>, tx: Sender<HarnessEvent>) {
        self.rx = Some(rx);
        self.tx = Some(tx);
        self.running = true;
        self.logs.clear();
        self.stage_phase = [StagePhase::Pending; 5];
        self.stage_started = [None; 5];
        self.run_started = Some(Instant::now());
        self.turn_finished_at = None;
        self.last_turn = None;
        self.active_tour = None;
        self.provider_menu_open = false;
        self.input.clear();
        self.dirty = true;
    }

    pub fn submit_request(&mut self) {
        if self.running {
            return;
        }
        let Some(harness) = self.harness.clone() else {
            self.toast(ToastKind::Error, "Harness is offline.");
            return;
        };
        let request = self.input.text.trim().to_string();
        if request.is_empty() {
            self.toast(ToastKind::Info, "Write an outcome before dispatching.");
            self.composer_focus = true;
            return;
        }
        let (tx, rx) = channel();
        match harness.dispatch(
            DispatchRequest {
                provider: Some(self.provider_id.clone()),
                task: self.task_id.clone(),
                request,
            },
            tx.clone(),
        ) {
            Ok(start) => {
                self.active_session_id = Some(start.session.id);
                self.active_run_id = Some(start.run_id);
                self.start_turn_common(rx, tx);
            }
            Err(error) => {
                self.toast(ToastKind::Error, format!("Dispatch failed: {error:#}"));
            }
        }
    }

    pub fn continue_session(&mut self, choice_index: usize) {
        if self.running {
            return;
        }
        let Some(harness) = self.harness.clone() else {
            return;
        };
        let Some(turn) = self.last_turn.as_ref() else {
            return;
        };
        let Some(question) = turn.question.as_ref() else {
            return;
        };
        if choice_index >= question.choices.len() {
            return;
        }
        let session_id = turn.session_id.clone();
        if session_id.is_empty() {
            return;
        }
        let (tx, rx) = channel();
        match harness.continue_session(
            ContinueRequest {
                session_id,
                provider: None,
                choice_index,
                next_task: None,
            },
            tx.clone(),
        ) {
            Ok(start) => {
                self.active_session_id = Some(start.session.id);
                self.active_run_id = Some(start.run_id);
                self.start_turn_common(rx, tx);
            }
            Err(error) => {
                self.toast(ToastKind::Error, format!("Continue failed: {error:#}"));
            }
        }
    }

    pub fn poll_events(&mut self) {
        if let Some(rx) = self.rx.take() {
            let mut disconnected = false;
            loop {
                match rx.try_recv() {
                    Ok(event) => self.handle_event(event),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
            if self.running {
                if disconnected {
                    self.fail_running("Harness event channel closed unexpectedly.".to_string());
                } else {
                    self.rx = Some(rx);
                }
            } else {
                self.rx = None;
                self.tx = None;
            }
        }
        if self.running {
            if let Some(started) = self.run_started {
                if started.elapsed() > Duration::from_secs(3600) {
                    self.fail_running("Turn exceeded the one hour desktop guard.".to_string());
                }
            }
        }
        if let Some(toast) = &self.toast {
            if toast.age() > 3.4 {
                self.toast = None;
            }
        }
    }

    fn fail_running(&mut self, message: String) {
        self.running = false;
        self.rx = None;
        self.tx = None;
        let provider = self.provider_id.clone();
        self.last_turn = Some(TurnDisplay {
            run_id: self.active_run_id.clone().unwrap_or_default(),
            session_id: self.active_session_id.clone().unwrap_or_default(),
            task: self.task_id.clone(),
            provider,
            status: TurnStatus::Failed,
            envelope: None,
            rendered: None,
            errors: vec![message.clone()],
            tour_path: None,
            question: None,
        });
        self.toast(ToastKind::Error, message);
    }

    fn handle_event(&mut self, event: HarnessEvent) {
        match event {
            HarnessEvent::Stage { stage, state, .. } => {
                let index = stage.index();
                self.stage_phase[index] = StagePhase::from_harness(state);
                if matches!(state, swarm_harness::StageState::Active)
                    && self.stage_started[index].is_none()
                {
                    self.stage_started[index] = Some(Instant::now());
                }
                self.dirty = true;
            }
            HarnessEvent::AgentLine { stream, line, .. } => {
                self.logs.push(LogLine { stream, text: line });
                if self.logs.len() > MAX_LOG_LINES {
                    let overflow = self.logs.len() - MAX_LOG_LINES;
                    self.logs.drain(0..overflow);
                }
                self.dirty = true;
            }
            HarnessEvent::TurnFinished {
                session,
                run_id,
                task,
                status,
                envelope,
                rendered,
                errors,
            } => {
                self.running = false;
                self.turn_finished_at = Some(Instant::now());
                self.active_session_id = Some(session.id.clone());
                self.active_run_id = Some(run_id.clone());
                let tour_path = envelope.as_ref().and_then(|item| {
                    item.artifacts
                        .iter()
                        .find(|artifact| artifact.kind == swarm_core::ArtifactType::Tour)
                        .map(|artifact| artifact.path.clone())
                });
                let tour_path = tour_path.and_then(|relative| {
                    let harness = self.harness.as_ref()?;
                    let full = harness.store().runs_dir().join(&run_id).join(relative);
                    if full.is_file() {
                        Some(full)
                    } else {
                        None
                    }
                });
                let question = envelope.as_ref().and_then(|item| item.question.clone());
                self.last_turn = Some(TurnDisplay {
                    run_id,
                    session_id: session.id.clone(),
                    task: task.clone(),
                    provider: session.provider.clone(),
                    status,
                    envelope,
                    rendered,
                    errors,
                    tour_path,
                    question,
                });
                self.composer_focus = true;
                match status {
                    TurnStatus::Done => self.toast(ToastKind::Success, "Structure rendered and saved."),
                    TurnStatus::NeedsInput => {}
                    TurnStatus::Blocked => self.toast(ToastKind::Warn, "The agent reported a blocker."),
                    TurnStatus::Failed => {
                        let message = self
                            .last_turn
                            .as_ref()
                            .and_then(|turn| turn.errors.first().cloned())
                            .unwrap_or_else(|| "The harness rejected the envelope.".to_string());
                        self.toast(ToastKind::Error, format!("Turn failed: {message}"));
                    }
                    TurnStatus::Running => {}
                }
                self.dirty = true;
                self.refresh_data(true);
            }
        }
    }

    pub fn play_tour(&mut self, run_id: &str, relative: &str) {
        let Some(harness) = self.harness.as_ref() else {
            return;
        };
        let path = harness.store().runs_dir().join(run_id).join(relative);
        if !path.is_file() {
            self.toast(ToastKind::Error, format!("Tour artifact missing: {}", path.display()));
            return;
        }
        self.active_tour = None;
        let mut last_error = String::new();
        for port in 7777..7790u16 {
            match load_and_start_tour(&path, port) {
                Ok(running) => {
                    let url = running.url.clone();
                    let _ = open_in_browser(&url);
                    self.active_tour = Some(running);
                    self.toast(ToastKind::Success, format!("Tour player live at {url}"));
                    return;
                }
                Err(PlayerError::Bind { .. }) => {
                    last_error = format!("port {port} is busy");
                    continue;
                }
                Err(error) => {
                    self.toast(ToastKind::Error, format!("Tour player: {error}"));
                    return;
                }
            }
        }
        self.toast(
            ToastKind::Error,
            format!("No free tour player port ({last_error})."),
        );
    }

    // ---------------------------------------------------------------- render

    pub fn render(&mut self, canvas: &mut Canvas, text: &mut TextSystem) {
        self.cursor = CursorKind::Arrow;
        self.click_handled = false;
        let width = self.width as f32;
        let height = self.height as f32;

        let profile = std::env::var_os("SWARM_PROFILE_FILE").is_some();
        let p0 = Instant::now();
        self.draw_topbar(canvas, text, width);
        let p1 = Instant::now();
        self.draw_sidebar(canvas, text, width, height);
        let p2 = Instant::now();

        match self.view {
            View::Console => self.draw_console(canvas, text),
            View::Runs => self.draw_runs(canvas, text),
            View::Sessions => self.draw_sessions(canvas, text),
            View::Catalog => self.draw_catalog(canvas, text),
            View::Providers => self.draw_providers(canvas, text),
        }
        let p3 = Instant::now();

        self.draw_footer(canvas, text, width, height);
        let p4 = Instant::now();
        self.draw_overlays(canvas, text, width, height);

        // Outer hairline frame.
        canvas.stroke_rect(0.5, 0.5, width - 1.0, height - 1.0, LINE_BRIGHT, 0.45, 1.0);
        canvas.fill_rect(0.0, 0.0, width, 1.0, AQUA, 0.22);
        let p5 = Instant::now();
        if profile && self.profile_tick() {
            profile_append(&format!(
                "app topbar={:.2} sidebar={:.2} view={:.2} footer={:.2} overlays={:.2}",
                (p1 - p0).as_secs_f64() * 1000.0,
                (p2 - p1).as_secs_f64() * 1000.0,
                (p3 - p2).as_secs_f64() * 1000.0,
                (p4 - p3).as_secs_f64() * 1000.0,
                (p5 - p4).as_secs_f64() * 1000.0,
            ));
        }

        self.click = None;
        self.dirty = false;
    }

    fn profile_tick(&self) -> bool {
        let count = PROFILE_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        count % 15 == 0
    }

    fn draw_topbar(&mut self, canvas: &mut Canvas, text: &mut TextSystem, width: f32) {
        let h = TOPBAR_H;
        canvas.fill_rect_vertical(0.0, 0.0, width, h, (BG_PANEL_2, 0.88), (BG_PANEL, 0.93));
        canvas.fill_rect(0.0, h - 1.0, width, 1.0, LINE, 0.9);
        canvas.fill_rect_vertical(0.0, 0.0, width, 1.0, (AQUA, 0.28), (AQUA, 0.0));

        ui::logo_mark(canvas, 25.0, 21.0, 15.0);
        canvas.text(46.0, 7.0, "SWARM", Font::DisplaySemi, 19.0, TEXT, 2.6, TextAlign::Left);
        canvas.text(
            47.0,
            27.0,
            "AGENT HARNESS · 0.2.0",
            Font::MonoMedium,
            8.5,
            AQUA_MID,
            1.1,
            TextAlign::Left,
        );
        canvas.fill_rect(158.0, 11.0, 1.0, 20.0, LINE, 0.9);
        canvas.text(
            170.0,
            16.0,
            format!("WORKSPACE / {}", self.view.label()),
            Font::MonoMedium,
            9.5,
            TEXT_FAINT,
            1.0,
            TextAlign::Left,
        );

        let controls_x = width - TITLEBAR_CONTROLS_W;
        let provider = self
            .providers
            .iter()
            .find(|provider| provider.id == self.provider_id)
            .cloned();
        let status_text = if self.running {
            "DISPATCHING"
        } else if self.harness.is_some() {
            "ENGINE LINKED"
        } else {
            "ENGINE OFFLINE"
        };
        let status_color = if self.running {
            AMBER
        } else if self.harness.is_some() {
            AQUA
        } else {
            CORAL
        };
        let elapsed = self
            .run_started
            .map(|start| start.elapsed().as_secs_f32())
            .unwrap_or(0.0);
        let pulse = if self.running {
            0.55 + 0.35 * (elapsed * 4.0).sin().abs()
        } else {
            0.9
        };
        let right_text = format!("PROVIDER / {}", provider.as_ref().map(|p| p.label.as_str()).unwrap_or("NONE"));
        canvas.text(
            controls_x - 18.0,
            16.0,
            right_text,
            Font::MonoMedium,
            9.5,
            TEXT_DIM,
            0.9,
            TextAlign::Right,
        );
        let right_width = text.measure(
            &format!("PROVIDER / {}", provider.as_ref().map(|p| p.label.as_str()).unwrap_or("NONE")),
            Font::MonoMedium,
            9.5,
            0.9,
        ).0;
        let status_x = controls_x - 18.0 - right_width - 26.0;
        canvas.text(
            status_x,
            16.0,
            status_text,
            Font::MonoMedium,
            9.5,
            status_color,
            0.9,
            TextAlign::Right,
        );
        let (status_width, _) = text.measure(status_text, Font::MonoMedium, 9.5, 0.9);
        ui::status_dot(canvas, status_x - status_width - 11.0, 21.0, 2.4, status_color, pulse);

        // Window controls.
        let labels = [
            WindowCmd::Minimize,
            WindowCmd::ToggleMaximize,
            WindowCmd::Close,
        ];
        for (index, command) in labels.iter().enumerate() {
            let rect = RectF::new(controls_x + index as f32 * 42.0, 0.0, 42.0, h);
            let hovered = self.hovered(rect);
            if hovered {
                self.cursor = CursorKind::Hand;
            }
            if *command == WindowCmd::Close && hovered {
                canvas.fill_rect(rect.x, rect.y, rect.w, rect.h, CORAL, 0.86);
            } else if hovered {
                canvas.fill_rect(rect.x, rect.y, rect.w, rect.h, AQUA, 0.10);
                canvas.fill_rect(rect.x, rect.y + rect.h - 2.0, rect.w, 2.0, AQUA, 0.65);
            }
            let icon_color = if *command == WindowCmd::Close && hovered {
                Rgb(20, 8, 10)
            } else if hovered {
                AQUA_BRIGHT
            } else {
                TEXT_DIM
            };
            let icon = match command {
                WindowCmd::Minimize => ui::WindowIcon::Minimize,
                WindowCmd::ToggleMaximize => {
                    if self.maximized {
                        ui::WindowIcon::Restore
                    } else {
                        ui::WindowIcon::Maximize
                    }
                }
                WindowCmd::Close => ui::WindowIcon::Close,
            };
            ui::window_button_icon(canvas, icon, rect.center_x(), rect.center_y(), icon_color, 0.95);
            if self.take_click_in(rect) {
                self.composer_focus = false;
                if self.view == View::Runs {
                    // no-op
                }
                self.window_cmd = Some(*command);
            }
        }
    }

    fn draw_sidebar(&mut self, canvas: &mut Canvas, text: &mut TextSystem, _width: f32, height: f32) {
        let top = TOPBAR_H;
        let bottom = height - FOOTER_H;
        let x = 0.0;
        let w = SIDEBAR_W;
        canvas.fill_rect(x, top, w, bottom - top, BG_PANEL, 0.62);
        canvas.radial_glow(0.0, top + 160.0, 150.0, AQUA_GLOW, 0.045);
        canvas.fill_rect_horizontal(x, top, w, 1.0, (AQUA, 0.10), (AQUA, 0.0));
        canvas.fill_rect_horizontal(x + w - 1.0, top, 1.0, bottom - top, (LINE, 0.95), (LINE, 0.55));

        ui::kicker(canvas, 18.0, top + 16.0, "WORKSPACE", TEXT_FAINT);
        let mut y = top + 30.0;
        let item_h = 44.0;
        let gap = 5.0;

        let counts = [
            String::new(),
            self.runs.len().to_string(),
            self.sessions.len().to_string(),
            self.catalog_tasks.len().to_string(),
            self.providers.iter().filter(|p| p.available).count().to_string(),
        ];

        for (index, view) in View::ALL.iter().enumerate() {
            let rect = RectF::new(10.0, y, w - 20.0, item_h);
            let active = self.view == *view;
            let hovered = self.hovered(rect);
            if hovered {
                self.cursor = CursorKind::Hand;
            }
            if active {
                canvas.fill_round_rect(rect.x, rect.y, rect.w, rect.h, 8.0, AQUA, 0.085);
                canvas.stroke_round_rect(rect.x + 0.5, rect.y + 0.5, rect.w - 1.0, rect.h - 1.0, 8.0, AQUA, 0.30, 1.0);
                canvas.radial_glow(rect.x + 20.0, rect.center_y(), 70.0, AQUA_GLOW, 0.08);
                canvas.fill_round_rect(9.0, rect.y + 10.0, 3.0, rect.h - 20.0, 1.5, AQUA, 0.95);
            } else if hovered {
                canvas.fill_round_rect(rect.x, rect.y, rect.w, rect.h, 8.0, AQUA, 0.055);
            }
            let icon_color = if active {
                AQUA_BRIGHT
            } else if hovered {
                TEXT
            } else {
                TEXT_FAINT
            };
            ui::nav_icon(canvas, *view, rect.x + 22.0, rect.center_y(), icon_color, if active { 1.0 } else { 0.88 });
            canvas.text(
                rect.x + 42.0,
                rect.center_y() - 8.0,
                view.label(),
                Font::DisplaySemi,
                12.5,
                if active {
                    AQUA_BRIGHT
                } else if hovered {
                    TEXT
                } else {
                    TEXT_DIM
                },
                0.75,
                TextAlign::Left,
            );
            let badge = if *view == View::Console && self.running {
                "LIVE".to_string()
            } else {
                counts[index].clone()
            };
            if !badge.is_empty() {
                let badge_color = if *view == View::Console && self.running {
                    AMBER
                } else {
                    TEXT_FAINT
                };
                canvas.text(
                    rect.right() - 12.0,
                    rect.center_y() - 6.5,
                    badge,
                    Font::MonoMedium,
                    9.5,
                    badge_color,
                    0.4,
                    TextAlign::Right,
                );
            }
            if self.take_click_in(rect) {
                self.composer_focus = false;
                self.provider_menu_open = false;
                if self.view != *view {
                    self.view = *view;
                    self.refresh_data(true);
                } else if matches!(view, View::Runs | View::Sessions | View::Catalog | View::Providers) {
                    self.refresh_data(true);
                }
            }
            y += item_h + gap;
        }

        // Runtime provider card.
        y += 8.0;
        canvas.fill_rect(16.0, y, w - 32.0, 1.0, LINE, 0.7);
        ui::kicker(canvas, 18.0, y + 14.0, "RUNTIME", TEXT_FAINT);
        let card = RectF::new(14.0, y + 24.0, w - 28.0, 94.0);
        let hovered = self.hovered(card);
        ui::panel_tight(canvas, card, 8.0);
        if hovered {
            self.cursor = CursorKind::Hand;
            canvas.stroke_round_rect(card.x + 0.5, card.y + 0.5, card.w - 1.0, card.h - 1.0, 8.0, AQUA, 0.42, 1.0);
        }
        let provider = self
            .providers
            .iter()
            .find(|provider| provider.id == self.provider_id)
            .cloned();
        ui::kicker(canvas, card.x + 12.0, card.y + 11.0, "ACTIVE PROVIDER", TEXT_FAINT);
        canvas.text(
            card.x + 12.0,
            card.y + 24.0,
            provider.as_ref().map(|p| p.label.as_str()).unwrap_or("None"),
            Font::DisplaySemi,
            17.0,
            TEXT,
            0.5,
            TextAlign::Left,
        );
        let (available, note) = provider
            .as_ref()
            .map(|p| (p.available, p.availability_note.clone()))
            .unwrap_or((false, None));
        ui::status_dot(
            canvas,
            card.x + 15.0,
            card.y + 56.0,
            2.6,
            if available { AQUA } else { AMBER },
            0.95,
        );
        canvas.text(
            card.x + 24.0,
            card.y + 50.0,
            if available { "AVAILABLE" } else { "MISSING" },
            Font::MonoMedium,
            9.5,
            if available { AQUA_MID } else { AMBER },
            0.9,
            TextAlign::Left,
        );
        let kind = provider.as_ref().map(|p| p.kind_label()).unwrap_or("NONE");
        canvas.text(
            card.right() - 12.0,
            card.y + 50.0,
            kind,
            Font::MonoMedium,
            9.0,
            TEXT_FAINT,
            0.8,
            TextAlign::Right,
        );
        let command_line = provider
            .as_ref()
            .map(|p| p.command_preview())
            .unwrap_or_else(|| note.unwrap_or_default());
        let clipped = clip_text(text, &command_line, Font::Mono, 9.0, card.w - 24.0);
        canvas.text(
            card.x + 12.0,
            card.y + 70.0,
            clipped,
            Font::Mono,
            9.0,
            TEXT_FAINT,
            0.0,
            TextAlign::Left,
        );
        if self.take_click_in(card) {
            self.view = View::Providers;
            self.refresh_data(true);
            self.composer_focus = false;
        }

        // Telemetry block.
        let tele_y = card.bottom() + 22.0;
        canvas.fill_rect(16.0, tele_y - 10.0, w - 32.0, 1.0, LINE, 0.7);
        ui::kicker(canvas, 18.0, tele_y + 6.0, "TELEMETRY", TEXT_FAINT);
        let rows = [
            ("CATALOG", format!("{} TASKS", self.catalog_tasks.len())),
            ("RUNS", format!("{:02}", self.runs.len())),
            ("SESSIONS", format!("{:02}", self.sessions.len())),
            ("PROVIDERS", format!("{}/{}", self.providers.iter().filter(|p| p.available).count(), self.providers.len())),
        ];
        let mut ry = tele_y + 24.0;
        for (label, value) in rows {
            canvas.text(20.0, ry, label, Font::MonoMedium, 9.2, TEXT_FAINT, 1.0, TextAlign::Left);
            canvas.text(w - 20.0, ry, value, Font::MonoMedium, 9.8, TEXT_DIM, 0.5, TextAlign::Right);
            canvas.fill_rect(20.0, ry + 16.0, w - 40.0, 1.0, LINE_FAINT, 0.65);
            ry += 25.0;
        }

        // Bottom ornament.
        let ornament_y = bottom - 58.0;
        if ornament_y > ry + 6.0 {
            canvas.fill_rect(16.0, ornament_y - 8.0, w - 32.0, 1.0, LINE, 0.7);
            ui::icon_cube(
                canvas,
                31.0,
                ornament_y + 14.0,
                15.0,
                AQUA_BRIGHT,
                AQUA_MID,
                AQUA_DEEP,
                0.72,
            );
            canvas.text(
                50.0,
                ornament_y + 2.0,
                "STRUCTURE",
                Font::DisplaySemi,
                11.0,
                TEXT_DIM,
                0.9,
                TextAlign::Left,
            );
            canvas.text(
                50.0,
                ornament_y + 17.0,
                "SCHEMA V1 · RUST",
                Font::MonoMedium,
                8.5,
                AQUA_DIM,
                0.9,
                TextAlign::Left,
            );
        }
    }

    fn draw_footer(&mut self, canvas: &mut Canvas, text: &mut TextSystem, width: f32, height: f32) {
        let y = height - FOOTER_H;
        canvas.fill_rect(0.0, y, width, FOOTER_H, BG_INK, 0.94);
        canvas.fill_rect(0.0, y, width, 1.0, LINE, 0.9);
        canvas.fill_rect(0.0, y, width, 1.0, AQUA, 0.10);
        canvas.text(
            14.0,
            y + 7.0,
            "SWARM 0.2.0 / RUST NATIVE / SOFTWARE RASTER",
            Font::MonoMedium,
            8.8,
            TEXT_FAINT,
            0.7,
            TextAlign::Left,
        );
        let left_width = text
            .measure("SWARM 0.2.0 / RUST NATIVE / SOFTWARE RASTER", Font::MonoMedium, 8.8, 0.7)
            .0;
        let project_x = 14.0 + left_width + 18.0;
        let raw_project = self
            .harness
            .as_ref()
            .map(|harness| harness.project().display().to_string())
            .unwrap_or_else(|| self.startup_error.clone().unwrap_or_else(|| "no project".to_string()));
        let project = raw_project.strip_prefix(r"\\?\").unwrap_or(&raw_project);
        let project_line = format!("PROJECT  {project}");
        let project_width = (width - 230.0 - project_x).max(80.0);
        canvas.text(
            project_x,
            y + 7.0,
            clip_text(text, &project_line, Font::Mono, 8.8, project_width),
            Font::Mono,
            8.8,
            TEXT_FAINT,
            0.2,
            TextAlign::Left,
        );
        let right = format!(
            "{:.0} FPS · FRAME {:.1} ms · {}×{}",
            self.fps.max(0.0),
            self.frame_ms.max(0.0),
            self.width,
            self.height
        );
        canvas.text(
            width - 14.0,
            y + 7.0,
            right,
            Font::MonoMedium,
            8.8,
            AQUA_MID,
            0.6,
            TextAlign::Right,
        );
    }

    fn draw_overlays(&mut self, canvas: &mut Canvas, text: &mut TextSystem, width: f32, height: f32) {
        if let Some(toast) = self.toast.clone() {
            let age = toast.age();
            if age < 3.4 {
                let fade: f32 = if age > 2.9 { (3.4 - age).clamp(0.0, 1.0) / 0.5 } else { 1.0 };
                let (color, label) = match toast.kind {
                    ToastKind::Info => (AQUA, "INFO"),
                    ToastKind::Success => (AQUA_BRIGHT, "OK"),
                    ToastKind::Warn => (AMBER, "WARN"),
                    ToastKind::Error => (CORAL, "ERROR"),
                };
                let (tw, th) = text.measure(&toast.text, Font::DisplayMedium, 12.5, 0.0);
                let w = (tw + 96.0).clamp(220.0, width * 0.5);
                let rect = RectF::new(width - w - 16.0, height - FOOTER_H - 50.0, w, 38.0);
                canvas.fill_round_rect(rect.x, rect.y + 4.0, rect.w, rect.h, 8.0, BG_INK, 0.45 * fade);
                canvas.fill_round_rect_gradient(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    8.0,
                    (BG_ELEV, 0.96 * fade),
                    (BG_PANEL_2, 0.97 * fade),
                );
                canvas.stroke_round_rect(
                    rect.x + 0.5,
                    rect.y + 0.5,
                    rect.w - 1.0,
                    rect.h - 1.0,
                    8.0,
                    color,
                    0.55 * fade,
                    1.0,
                );
                canvas.fill_round_rect(rect.x, rect.y, 4.0, rect.h, 2.0, color, 0.85 * fade);
                ui::kicker(canvas, rect.x + 16.0, rect.y + 13.0, label, color);
                let message = clip_text(text, &toast.text, Font::DisplayMedium, 12.5, rect.w - 96.0);
                canvas.text(
                    rect.x + 78.0,
                    rect.y + (rect.h - th) * 0.5 - 1.0,
                    message,
                    Font::DisplayMedium,
                    12.5,
                    TEXT,
                    0.0,
                    TextAlign::Left,
                );
            }
        }
    }

    // ------------------------------------------------------------ primitives

    pub fn hovered(&self, rect: RectF) -> bool {
        self.pointer_inside && rect.contains(self.pointer.0, self.pointer.1)
    }

    pub fn take_click_in(&mut self, rect: RectF) -> bool {
        if let Some((x, y)) = self.click {
            if rect.contains(x, y) {
                self.click = None;
                self.click_handled = true;
                return true;
            }
        }
        false
    }

    pub fn button(
        &mut self,
        canvas: &mut Canvas,
        text: &mut TextSystem,
        rect: RectF,
        label: &str,
        kind: ButtonKind,
        enabled: bool,
    ) -> bool {
        let hovered = enabled && self.hovered(rect);
        if hovered {
            self.cursor = CursorKind::Hand;
        }
        let clicked = enabled && self.take_click_in(rect);
        button_surface(canvas, rect, kind, hovered, self.pointer_down && hovered, enabled);
        let (_, th) = text.measure(label, Font::MonoBold, 10.5, 0.9);
        let color = match kind {
            ButtonKind::Primary => {
                if enabled {
                    TEXT_ON_AQUA
                } else {
                    TEXT_FAINT
                }
            }
            ButtonKind::Outline | ButtonKind::Ghost => {
                if !enabled {
                    TEXT_FAINT
                } else if hovered {
                    AQUA_BRIGHT
                } else {
                    TEXT
                }
            }
        };
        canvas.text(
            rect.center_x(),
            rect.center_y() - th * 0.5 - 1.0,
            label,
            Font::MonoBold,
            10.5,
            color,
            0.9,
            TextAlign::Center,
        );
        clicked
    }
}

pub fn button_surface(
    canvas: &mut Canvas,
    rect: RectF,
    kind: ButtonKind,
    hovered: bool,
    pressed: bool,
    enabled: bool,
) {
    let y = if pressed { rect.y + 1.0 } else { rect.y };
    match kind {
        ButtonKind::Primary => {
            if enabled {
                canvas.radial_glow(rect.center_x(), y + rect.h * 0.55, rect.w * 0.62, AQUA_GLOW, if hovered { 0.20 } else { 0.11 });
                canvas.fill_round_rect(rect.x, y + 4.0, rect.w, rect.h, 8.0, BG_INK, 0.35);
                canvas.fill_round_rect_gradient(
                    rect.x,
                    y,
                    rect.w,
                    rect.h,
                    8.0,
                    if hovered { (AQUA_BRIGHT, 1.0) } else { (Rgb(152, 252, 236), 1.0) },
                    if hovered { (AQUA, 1.0) } else { (Rgb(64, 208, 190), 1.0) },
                );
                canvas.stroke_round_rect(rect.x + 0.5, y + 0.5, rect.w - 1.0, rect.h - 1.0, 8.0, AQUA_BRIGHT, 0.85, 1.0);
                canvas.fill_rect(rect.x + 10.0, y + 1.0, rect.w - 20.0, 1.0, Rgb(230, 255, 249), 0.7);
            } else {
                canvas.fill_round_rect(rect.x, y, rect.w, rect.h, 8.0, BG_ELEV, 0.78);
                canvas.stroke_round_rect(rect.x + 0.5, y + 0.5, rect.w - 1.0, rect.h - 1.0, 8.0, LINE, 0.9, 1.0);
            }
        }
        ButtonKind::Outline => {
            canvas.fill_round_rect(rect.x, y, rect.w, rect.h, 8.0, if hovered { AQUA } else { BG_ELEV }, if hovered { 0.10 } else { 0.55 });
            canvas.stroke_round_rect(
                rect.x + 0.5,
                y + 0.5,
                rect.w - 1.0,
                rect.h - 1.0,
                8.0,
                if hovered && enabled { AQUA } else { LINE_BRIGHT },
                if hovered && enabled { 0.75 } else { 0.65 },
                1.0,
            );
        }
        ButtonKind::Ghost => {
            if hovered && enabled {
                canvas.fill_round_rect(rect.x, y, rect.w, rect.h, 8.0, AQUA, 0.075);
            }
            canvas.stroke_round_rect(
                rect.x + 0.5,
                y + 0.5,
                rect.w - 1.0,
                rect.h - 1.0,
                8.0,
                if hovered && enabled { AQUA } else { LINE },
                if hovered && enabled { 0.45 } else { 0.55 },
                1.0,
            );
        }
    }
}

pub fn clip_text(text: &mut TextSystem, value: &str, font: Font, size: f32, max_width: f32) -> String {
    if text.measure(value, font, size, 0.0).0 <= max_width {
        return value.to_string();
    }
    let ellipsis = "…";
    let mut out = String::new();
    for ch in value.chars() {
        let mut candidate = out.clone();
        candidate.push(ch);
        candidate.push('…');
        if text.measure(&candidate, font, size, 0.0).0 > max_width {
            break;
        }
        out.push(ch);
    }
    if out.is_empty() {
        out.push_str(ellipsis);
    } else {
        out.push_str(ellipsis);
    }
    out
}

fn resolve_project_start() -> PathBuf {
    if let Ok(cwd) = std::env::current_dir() {
        let discovered = discover_project(&cwd);
        if discovered.join(".swarm").is_dir() || discovered.join("AGENTS.md").is_file() {
            return discovered;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut cursor = exe.parent().map(|path| path.to_path_buf());
        for _ in 0..6 {
            let Some(dir) = cursor else { break };
            if dir.join(".swarm").is_dir() || dir.join("AGENTS.md").is_file() {
                return discover_project(&dir);
            }
            cursor = dir.parent().map(|path| path.to_path_buf());
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}
