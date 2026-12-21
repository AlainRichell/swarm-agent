//! View models shared by the desktop UI (independent from Win32 painting).

use std::path::PathBuf;
use std::time::Instant;

use swarm_core::{Envelope, Question, RunListEntry, RunningTour, Status, Task};
use swarm_harness::{Harness, Session, TurnStatus};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Console,
    Runs,
    Sessions,
    Catalog,
    Providers,
}

impl View {
    pub const ALL: [View; 5] = [
        View::Console,
        View::Runs,
        View::Sessions,
        View::Catalog,
        View::Providers,
    ];

    pub fn label(self) -> &'static str {
        match self {
            View::Console => "HARNESS",
            View::Runs => "RUNS",
            View::Sessions => "SESSIONS",
            View::Catalog => "CATALOG",
            View::Providers => "PROVIDERS",
        }
    }

    pub fn kicker(self) -> &'static str {
        match self {
            View::Console => "HARNESS CONSOLE / DISPATCH PIPELINE",
            View::Runs => "RUN LEDGER / EXECUTION RECORDS",
            View::Sessions => "SESSION LEDGER / INTERACTIVE TURNS",
            View::Catalog => "TASK CATALOG / VERSIONED PROCEDURES",
            View::Providers => "PROVIDER REGISTRY / AGENT RUNTIMES",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            View::Console => "Assemble the next structure.",
            View::Runs => "Every turn leaves a record.",
            View::Sessions => "Conversations with the harness.",
            View::Catalog => "Tasks are data, not prompts.",
            View::Providers => "One protocol, many runtimes.",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorKind {
    Arrow,
    Hand,
    IBeam,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowCmd {
    Minimize,
    ToggleMaximize,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StagePhase {
    Pending,
    Active,
    Done,
    Failed,
}

impl StagePhase {
    pub fn from_harness(state: swarm_harness::StageState) -> Self {
        match state {
            swarm_harness::StageState::Active => StagePhase::Active,
            swarm_harness::StageState::Done => StagePhase::Done,
            swarm_harness::StageState::Failed => StagePhase::Failed,
        }
    }
}

#[derive(Clone, Debug)]
pub struct LogLine {
    pub stream: swarm_harness::LogStream,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct TurnDisplay {
    pub run_id: String,
    pub session_id: String,
    pub task: String,
    pub provider: String,
    pub status: TurnStatus,
    pub envelope: Option<Envelope>,
    pub rendered: Option<String>,
    pub errors: Vec<String>,
    pub tour_path: Option<PathBuf>,
    pub question: Option<Question>,
}

impl TurnDisplay {
    pub fn from_run_entry(harness: &Harness, entry: &RunListEntry) -> Option<Self> {
        let record = harness.store().load(&entry.id, harness.catalog()).ok()?;
        let envelope = record.envelope.clone();
        let status = envelope
            .as_ref()
            .map(|item| TurnStatus::from_envelope_status(item.status))
            .unwrap_or(TurnStatus::Failed);
        let task = envelope
            .as_ref()
            .map(|item| item.task.clone())
            .unwrap_or_else(|| "unknown".to_string());
        Some(Self {
            run_id: record.id,
            session_id: String::new(),
            task,
            provider: String::new(),
            status,
            question: envelope.as_ref().and_then(|item| item.question.clone()),
            envelope,
            rendered: record.rendered,
            errors: record.errors,
            tour_path: record.tour_path,
        })
    }
}

#[derive(Clone)]
pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub born: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warn,
    Error,
}

impl Toast {
    pub fn age(&self) -> f32 {
        self.born.elapsed().as_secs_f32()
    }
}

#[derive(Clone, Debug)]
pub struct TextInput {
    pub text: String,
    /// Byte index into `text`, always on a UTF-8 boundary.
    pub cursor: usize,
    pub blink_epoch: Instant,
    pub scroll_line: usize,
}

impl TextInput {
    pub fn new() -> Self {
        Self {
            text: String::new(),
            cursor: 0,
            blink_epoch: Instant::now(),
            scroll_line: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }

    pub fn touch(&mut self) {
        self.blink_epoch = Instant::now();
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.scroll_line = 0;
        self.touch();
    }

    pub fn insert_char(&mut self, ch: char, max_chars: usize) {
        if self.text.chars().count() >= max_chars {
            return;
        }
        let mut buffer = [0u8; 4];
        let piece = ch.encode_utf8(&mut buffer);
        self.text.insert_str(self.cursor, piece);
        self.cursor += piece.len();
        self.touch();
    }

    pub fn insert_str(&mut self, value: &str, max_chars: usize) {
        let current = self.text.chars().count();
        let room = max_chars.saturating_sub(current);
        if room == 0 {
            return;
        }
        let sanitized: String = value
            .chars()
            .filter(|ch| !ch.is_control() || *ch == '\n')
            .take(room)
            .collect();
        if sanitized.is_empty() {
            return;
        }
        self.text.insert_str(self.cursor, &sanitized);
        self.cursor += sanitized.len();
        self.touch();
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let previous = self.prev_boundary(self.cursor);
        self.text.replace_range(previous..self.cursor, "");
        self.cursor = previous;
        self.touch();
    }

    pub fn delete(&mut self) {
        if self.cursor >= self.text.len() {
            return;
        }
        let next = self.next_boundary(self.cursor);
        self.text.replace_range(self.cursor..next, "");
        self.touch();
    }

    pub fn left(&mut self) {
        self.cursor = self.prev_boundary(self.cursor);
        self.touch();
    }

    pub fn right(&mut self) {
        self.cursor = self.next_boundary(self.cursor);
        self.touch();
    }

    pub fn home(&mut self) {
        self.cursor = self.text[..self.cursor]
            .rfind('\n')
            .map(|index| index + 1)
            .unwrap_or(0);
        self.touch();
    }

    pub fn end(&mut self) {
        let next_newline = self.text[self.cursor..]
            .find('\n')
            .map(|index| self.cursor + index)
            .unwrap_or(self.text.len());
        self.cursor = next_newline;
        self.touch();
    }

    fn prev_boundary(&self, index: usize) -> usize {
        if index == 0 {
            return 0;
        }
        let mut value = index - 1;
        while !self.text.is_char_boundary(value) {
            value -= 1;
        }
        value
    }

    fn next_boundary(&self, index: usize) -> usize {
        if index >= self.text.len() {
            return self.text.len();
        }
        let mut value = index + 1;
        while value < self.text.len() && !self.text.is_char_boundary(value) {
            value += 1;
        }
        value
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn center_x(&self) -> f32 {
        self.x + self.w * 0.5
    }

    pub fn center_y(&self) -> f32 {
        self.y + self.h * 0.5
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }

    pub fn inset(&self, dx: f32, dy: f32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            w: (self.w - dx * 2.0).max(0.0),
            h: (self.h - dy * 2.0).max(0.0),
        }
    }

    pub fn shrink(&self, margin: f32) -> Self {
        self.inset(margin, margin)
    }

    pub fn offset(&self, dx: f32, dy: f32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            w: self.w,
            h: self.h,
        }
    }

    pub fn intersect(&self, other: &RectF) -> Self {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = self.right().min(other.right());
        let y1 = self.bottom().min(other.bottom());
        Self {
            x: x0,
            y: y0,
            w: (x1 - x0).max(0.0),
            h: (y1 - y0).max(0.0),
        }
    }
}

pub struct ConsoleLayout {
    pub content: RectF,
    pub header: RectF,
    pub body: RectF,
    pub left: RectF,
    pub hero: RectF,
    pub composer: RectF,
    pub stage_strip: RectF,
    pub output: RectF,
    pub input_area: RectF,
    pub composer_footer: RectF,
    pub task_pills: [RectF; 3],
    pub provider_button: RectF,
    pub dispatch_button: RectF,
    pub provider_menu: RectF,
}

pub fn console_layout(width: f32, height: f32) -> ConsoleLayout {
    let content_x = crate::theme::SIDEBAR_W + crate::theme::CONTENT_PAD_X;
    let content_w = (width - content_x - crate::theme::CONTENT_PAD_X).max(640.0);
    let content_y = crate::theme::TOPBAR_H + crate::theme::CONTENT_PAD_TOP;
    let content_h = (height - content_y - crate::theme::FOOTER_H - 16.0).max(420.0);
    let content = RectF::new(content_x, content_y, content_w, content_h);
    let header_h = 54.0;
    let header = RectF::new(content.x, content.y, content.w, header_h);
    let body = RectF::new(
        content.x,
        header.bottom() + 10.0,
        content.w,
        (content.bottom() - header.bottom() - 10.0).max(200.0),
    );
    let gap = 16.0;
    let hero_w = (content.w * 0.385).clamp(360.0, 470.0);
    let left_w = (content.w - hero_w - gap).max(360.0);
    let left = RectF::new(body.x, body.y, left_w, body.h);
    let hero = RectF::new(left.right() + gap, body.y, hero_w, body.h);

    let composer_h = 166.0;
    let composer = RectF::new(left.x, left.y, left.w, composer_h);
    let footer_h = 42.0;
    let composer_footer = RectF::new(
        composer.x + 14.0,
        composer.bottom() - footer_h - 10.0,
        composer.w - 28.0,
        footer_h,
    );
    let input_area = RectF::new(composer.x + 16.0, composer.y + 28.0, composer.w - 32.0, composer.h - 28.0 - footer_h - 18.0);

    let stage_strip = RectF::new(
        left.x,
        composer.bottom() + 12.0,
        left.w,
        62.0,
    );
    let output = RectF::new(
        left.x,
        stage_strip.bottom() + 12.0,
        left.w,
        (left.bottom() - stage_strip.bottom() - 12.0).max(120.0),
    );

    // Composer footer controls: three task pills, provider chip, dispatch button.
    let footer_w = composer_footer.w;
    let dispatch_w = (footer_w * 0.21).clamp(112.0, 132.0);
    let provider_w = (footer_w * 0.23).clamp(116.0, 146.0);
    let controls_gap = 10.0;
    let pills_avail = (footer_w - dispatch_w - provider_w - controls_gap - 10.0).max(200.0);
    let pill_gap = 6.0;
    let pill_w = (pills_avail - pill_gap * 2.0) / 3.0;
    let pill_y = composer_footer.y + 4.0;
    let pill_h = 32.0;
    let task_pills = [
        RectF::new(composer_footer.x, pill_y, pill_w, pill_h),
        RectF::new(composer_footer.x + pill_w + pill_gap, pill_y, pill_w, pill_h),
        RectF::new(composer_footer.x + (pill_w + pill_gap) * 2.0, pill_y, pill_w, pill_h),
    ];
    let dispatch_button = RectF::new(
        composer_footer.right() - dispatch_w,
        composer_footer.y,
        dispatch_w,
        40.0,
    );
    let provider_button = RectF::new(
        dispatch_button.x - controls_gap - provider_w,
        composer_footer.y,
        provider_w,
        40.0,
    );
    let menu_h = 5.0 * 38.0 + 10.0;
    let provider_menu = RectF::new(
        provider_button.x,
        (provider_button.y - menu_h - 6.0).max(4.0),
        provider_w + 76.0,
        menu_h,
    );

    ConsoleLayout {
        content,
        header,
        body,
        left,
        hero,
        composer,
        stage_strip,
        output,
        input_area,
        composer_footer,
        task_pills,
        provider_button,
        dispatch_button,
        provider_menu,
    }
}

pub fn run_stamp(id: &str) -> String {
    let bytes = id.as_bytes();
    if bytes.len() >= 15
        && bytes[..8].iter().all(|value| value.is_ascii_digit())
        && bytes[8] == b'-'
        && bytes[9..15].iter().all(|value| value.is_ascii_digit())
    {
        return format!(
            "{}-{}-{} {}:{}",
            &id[0..4],
            &id[4..6],
            &id[6..8],
            &id[9..11],
            &id[11..13]
        );
    }
    swarm_core::short_run_label(id)
}

pub fn status_color(status: Status) -> crate::theme::Rgb {
    match status {
        Status::Done => crate::theme::AQUA,
        Status::NeedsInput => crate::theme::AMBER,
        Status::Blocked => crate::theme::CORAL,
    }
}
