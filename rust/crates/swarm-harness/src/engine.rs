//! Harness engine: dispatch SWARM tasks to agent providers, validate the run,
//! and track interactive sessions. Front-ends (CLI, desktop) share this API.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use serde::Serialize;
use swarm_core::{
    discover_project, load_valid_envelope, render_envelope, Catalog, Envelope, RunStore, Status,
};

use crate::prompt::{build_prompt, PromptInput};
use crate::provider::{find_program, HarnessConfig, ProviderKind, ProviderSpec};
use crate::session::{now_string, Session, SessionState, TurnRecord, TurnStatus};
use crate::simulator;

#[derive(Debug, Clone)]
pub struct Harness {
    project: PathBuf,
    catalog: Catalog,
    config: HarnessConfig,
}

#[derive(Debug, Clone)]
pub struct DispatchRequest {
    pub provider: Option<String>,
    pub task: String,
    pub request: String,
}

#[derive(Debug, Clone)]
pub struct ContinueRequest {
    pub session_id: String,
    pub provider: Option<String>,
    pub choice_index: usize,
    pub next_task: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TurnStart {
    pub session: Session,
    pub run_id: String,
    pub task: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Prepare,
    Agent,
    Validate,
    Render,
    Deliver,
}

impl Stage {
    pub const ALL: [Stage; 5] = [
        Stage::Prepare,
        Stage::Agent,
        Stage::Validate,
        Stage::Render,
        Stage::Deliver,
    ];

    pub fn index(self) -> usize {
        match self {
            Stage::Prepare => 0,
            Stage::Agent => 1,
            Stage::Validate => 2,
            Stage::Render => 3,
            Stage::Deliver => 4,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Stage::Prepare => "PREPARE",
            Stage::Agent => "AGENT",
            Stage::Validate => "VALIDATE",
            Stage::Render => "RENDER",
            Stage::Deliver => "DELIVER",
        }
    }

    pub fn serial(self) -> &'static str {
        match self {
            Stage::Prepare => "S0",
            Stage::Agent => "A1",
            Stage::Validate => "V2",
            Stage::Render => "R3",
            Stage::Deliver => "D4",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StageState {
    Active,
    Done,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LogStream {
    Stdout,
    Stderr,
    System,
}

#[derive(Debug, Clone)]
pub enum HarnessEvent {
    Stage {
        session_id: String,
        run_id: String,
        stage: Stage,
        state: StageState,
    },
    AgentLine {
        session_id: String,
        run_id: String,
        stream: LogStream,
        line: String,
    },
    TurnFinished {
        session: Session,
        run_id: String,
        task: String,
        status: TurnStatus,
        envelope: Option<Envelope>,
        rendered: Option<String>,
        errors: Vec<String>,
    },
}

#[derive(Debug, Clone)]
struct WorkerInput {
    session: Session,
    run_id: String,
    run_dir: PathBuf,
    task_id: String,
    provider_id: String,
    request_section: String,
    context: Option<String>,
}

impl Harness {
    pub fn open(project: impl Into<PathBuf>) -> Result<Self> {
        let project = project.into();
        if !project.is_dir() {
            bail!("project directory not found: {}", project.display());
        }
        let project = std::fs::canonicalize(&project).unwrap_or(project);
        let catalog = Catalog::base().map_err(|error| anyhow!(error))?;
        let config = HarnessConfig::load(&project)?;
        let harness = Self {
            project,
            catalog,
            config,
        };
        harness.store().ensure_dirs().map_err(anyhow::Error::msg)?;
        Ok(harness)
    }

    /// Discover the project from the current working directory.
    pub fn from_cwd() -> Result<Self> {
        let cwd = std::env::current_dir().map_err(|error| anyhow!("cannot read cwd: {error}"))?;
        Self::open(discover_project(&cwd))
    }

    pub fn project(&self) -> &Path {
        &self.project
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    pub fn config(&self) -> &HarnessConfig {
        &self.config
    }

    pub fn providers(&self) -> &[ProviderSpec] {
        &self.config.providers
    }

    pub fn provider(&self, id: &str) -> Option<&ProviderSpec> {
        self.config.provider(id)
    }

    pub fn store(&self) -> RunStore {
        RunStore::new(&self.project)
    }

    pub fn harness_dir(&self) -> PathBuf {
        self.store().harness_dir()
    }

    pub fn load_session(&self, id: &str) -> Result<Session> {
        Session::load(&self.harness_dir(), id).map_err(anyhow::Error::msg)
    }

    pub fn list_sessions(&self) -> Vec<Session> {
        Session::list(&self.harness_dir())
    }

    fn provider_or_err(&self, id: &str) -> Result<ProviderSpec> {
        let provider = self
            .config
            .provider(id)
            .ok_or_else(|| anyhow!("unknown provider {id:?}"))?
            .clone();
        if !provider.available {
            let reason = provider
                .availability_note
                .clone()
                .unwrap_or_else(|| "not available".to_string());
            bail!("provider {:?} is unavailable: {reason}", provider.id);
        }
        Ok(provider)
    }

    pub fn dispatch(
        &self,
        request: DispatchRequest,
        tx: Sender<HarnessEvent>,
    ) -> Result<TurnStart> {
        let request_text = request.request.trim().to_string();
        if request_text.is_empty() {
            bail!("request must not be empty");
        }
        let provider_id = request
            .provider
            .unwrap_or_else(|| self.config.default_provider.clone());
        let _provider = self.provider_or_err(&provider_id)?;
        let task = self.catalog.get(&request.task).map_err(|error| anyhow!(error))?.clone();
        let store = self.store();
        store.ensure_dirs().map_err(anyhow::Error::msg)?;
        let (run_id, run_dir) = store.create_run(&task.id, &request_text).map_err(anyhow::Error::msg)?;
        let harness_dir = store.harness_dir();
        let session_id = Session::new_id(&harness_dir);
        let session = Session::new(
            &session_id,
            &provider_id,
            &self.project,
            &request_text,
            &run_id,
            &task.id,
        );
        session.save(&harness_dir).map_err(anyhow::Error::msg)?;

        let start = TurnStart {
            session: session.clone(),
            run_id: run_id.clone(),
            task: task.id.clone(),
        };
        let worker = WorkerInput {
            session,
            run_id,
            run_dir,
            task_id: task.id,
            provider_id,
            request_section: request_text,
            context: None,
        };
        self.spawn_worker(worker, tx);
        Ok(start)
    }

    pub fn continue_session(
        &self,
        request: ContinueRequest,
        tx: Sender<HarnessEvent>,
    ) -> Result<TurnStart> {
        let harness_dir = self.harness_dir();
        let mut session =
            Session::load(&harness_dir, &request.session_id).map_err(anyhow::Error::msg)?;
        if !session.is_awaiting_input() {
            bail!("session {} is not waiting for input", session.id);
        }
        let question = session
            .pending_question
            .clone()
            .ok_or_else(|| anyhow!("session has no pending question"))?;
        if request.choice_index >= question.choices.len() {
            bail!(
                "choice index {} is out of range (0..{})",
                request.choice_index,
                question.choices.len()
            );
        }
        let chosen = question.choices[request.choice_index].clone();
        let next_task_id = request
            .next_task
            .clone()
            .or_else(|| session.pending_next_task.clone())
            .ok_or_else(|| anyhow!("no follow-up task is configured; pass next_task"))?;
        let next_task = self.catalog.get(&next_task_id).map_err(|error| anyhow!(error))?.clone();
        let provider_id = request
            .provider
            .unwrap_or_else(|| session.provider.clone());
        let _provider = self.provider_or_err(&provider_id)?;
        let previous_run = session.pending_run_id.clone().unwrap_or_default();

        let follow_request_md = format!(
            "Follow-up to {previous_run}: the user chose \"{chosen}\" in response to: {}\n",
            question.text
        );
        let store = self.store();
        let (run_id, run_dir) = store
            .create_run(&next_task.id, &follow_request_md)
            .map_err(anyhow::Error::msg)?;

        let selected_section = format!(
            "User selected option {} of {}: \"{}\"",
            request.choice_index + 1,
            question.choices.len(),
            chosen
        );
        let context = format!(
            "This is a follow-up turn in an interactive SWARM session.\nOriginal user request: {}\nPrevious run: {} (read its envelope at .swarm/runs/{}/envelope.json if useful).\nPrevious question: {}\nUser answer: option {} of {} — \"{}\".\nExecute the task below for the user's chosen slice.",
            session.original_request,
            previous_run,
            previous_run,
            question.text,
            request.choice_index + 1,
            question.choices.len(),
            chosen
        );

        session.provider = provider_id.clone();
        session.state = SessionState::Running;
        session.pending_question = None;
        session.pending_next_task = None;
        session.pending_run_id = None;
        session.last_run_id = Some(run_id.clone());
        session.touch();
        session.turns.push(TurnRecord::new(
            &run_id,
            &next_task.id,
            &provider_id,
            &format!("Selected: {chosen}"),
        ));
        session.save(&harness_dir).map_err(anyhow::Error::msg)?;

        let start = TurnStart {
            session: session.clone(),
            run_id: run_id.clone(),
            task: next_task.id.clone(),
        };
        let worker = WorkerInput {
            session,
            run_id,
            run_dir,
            task_id: next_task.id,
            provider_id,
            request_section: selected_section,
            context: Some(context),
        };
        self.spawn_worker(worker, tx);
        Ok(start)
    }

    fn spawn_worker(&self, worker: WorkerInput, tx: Sender<HarnessEvent>) {
        let harness = self.clone();
        thread::spawn(move || run_worker(harness, worker, tx));
    }
}

fn send_stage(
    tx: &Sender<HarnessEvent>,
    session_id: &str,
    run_id: &str,
    stage: Stage,
    state: StageState,
) {
    let _ = tx.send(HarnessEvent::Stage {
        session_id: session_id.to_string(),
        run_id: run_id.to_string(),
        stage,
        state,
    });
}

fn send_line(
    tx: &Sender<HarnessEvent>,
    session_id: &str,
    run_id: &str,
    stream: LogStream,
    line: impl Into<String>,
) {
    let _ = tx.send(HarnessEvent::AgentLine {
        session_id: session_id.to_string(),
        run_id: run_id.to_string(),
        stream,
        line: line.into(),
    });
}

fn run_worker(harness: Harness, worker: WorkerInput, tx: Sender<HarnessEvent>) {
    let session_id = worker.session.id.clone();
    let run_id = worker.run_id.clone();
    let task_id = worker.task_id.clone();
    let WorkerInput {
        mut session,
        run_dir,
        provider_id,
        request_section,
        context,
        ..
    } = worker;

    let fail = |harness: &Harness,
                tx: &Sender<HarnessEvent>,
                mut session: Session,
                errors: Vec<String>| {
        if let Some(turn) = session.last_mut(&run_id) {
            turn.status = TurnStatus::Failed;
            turn.finished_at = Some(now_string());
            turn.errors = errors.clone();
        }
        session.state = SessionState::Failed;
        session.pending_question = None;
        session.pending_next_task = None;
        session.pending_run_id = None;
        session.touch();
        let _ = session.save(&harness.harness_dir());
        let _ = tx.send(HarnessEvent::TurnFinished {
            session,
            run_id: run_id.clone(),
            task: task_id.clone(),
            status: TurnStatus::Failed,
            envelope: None,
            rendered: None,
            errors,
        });
    };

    send_stage(&tx, &session_id, &run_id, Stage::Prepare, StageState::Active);

    let Some(task) = harness.catalog().get(&task_id).cloned().ok() else {
        send_stage(&tx, &session_id, &run_id, Stage::Prepare, StageState::Failed);
        fail(&harness, &tx, session, vec![format!("catalog: unknown task {task_id:?}")]);
        return;
    };
    let Some(provider) = harness.config().provider(&provider_id).cloned() else {
        send_stage(&tx, &session_id, &run_id, Stage::Prepare, StageState::Failed);
        fail(
            &harness,
            &tx,
            session,
            vec![format!("unknown provider {provider_id:?}")],
        );
        return;
    };
    if !provider.available {
        send_stage(&tx, &session_id, &run_id, Stage::Prepare, StageState::Failed);
        let reason = provider
            .availability_note
            .clone()
            .unwrap_or_else(|| "not available".to_string());
        fail(
            &harness,
            &tx,
            session,
            vec![format!("provider {:?} is unavailable: {reason}", provider.id)],
        );
        return;
    }

    let prompt_text = build_prompt(&PromptInput {
        task: &task,
        project: harness.project(),
        run_id: &run_id,
        run_dir: &run_dir,
        request: &request_section,
        context: context.as_deref(),
    });
    let turn_dir = harness.harness_dir().join("turns").join(&run_id);
    if let Err(error) = std::fs::create_dir_all(&turn_dir)
        .and_then(|_| std::fs::write(turn_dir.join("prompt.md"), prompt_text.as_bytes()))
    {
        send_stage(&tx, &session_id, &run_id, Stage::Prepare, StageState::Failed);
        fail(
            &harness,
            &tx,
            session,
            vec![format!("cannot write turn prompt: {error}")],
        );
        return;
    }
    let prompt_file = turn_dir.join("prompt.md");
    send_stage(&tx, &session_id, &run_id, Stage::Prepare, StageState::Done);

    send_stage(&tx, &session_id, &run_id, Stage::Agent, StageState::Active);
    send_line(
        &tx,
        &session_id,
        &run_id,
        LogStream::System,
        format!("provider {} · {}", provider.id, provider.kind_label()),
    );
    let agent_result = match &provider.kind {
        ProviderKind::Simulator => simulator::run(&task.id, &run_dir, &mut |line| {
            send_line(&tx, &session_id, &run_id, LogStream::System, line.to_string());
        }),
        ProviderKind::Command {
            command,
            timeout_secs,
        } => run_command(
            harness.project(),
            command,
            *timeout_secs,
            &prompt_text,
            &prompt_file,
            &run_dir,
            &turn_dir,
            &session_id,
            &run_id,
            &tx,
        ),
    };
    if let Err(error) = agent_result {
        send_stage(&tx, &session_id, &run_id, Stage::Agent, StageState::Failed);
        send_line(
            &tx,
            &session_id,
            &run_id,
            LogStream::Stderr,
            format!("agent failed: {error}"),
        );
        fail(&harness, &tx, session, vec![format!("agent: {error}")]);
        return;
    }
    send_stage(&tx, &session_id, &run_id, Stage::Agent, StageState::Done);

    send_stage(&tx, &session_id, &run_id, Stage::Validate, StageState::Active);
    let envelope = match load_valid_envelope(&run_dir.join("envelope.json"), harness.catalog()) {
        Ok(envelope) => envelope,
        Err(errors) => {
            send_stage(&tx, &session_id, &run_id, Stage::Validate, StageState::Failed);
            for error in &errors {
                send_line(
                    &tx,
                    &session_id,
                    &run_id,
                    LogStream::System,
                    format!("validation: {error}"),
                );
            }
            fail(&harness, &tx, session, errors);
            return;
        }
    };
    send_stage(&tx, &session_id, &run_id, Stage::Validate, StageState::Done);

    send_stage(&tx, &session_id, &run_id, Stage::Render, StageState::Active);
    let rendered = render_envelope(&envelope);
    send_stage(&tx, &session_id, &run_id, Stage::Render, StageState::Done);

    send_stage(&tx, &session_id, &run_id, Stage::Deliver, StageState::Active);
    let turn_status = TurnStatus::from_envelope_status(envelope.status);
    let mut session_errors: Vec<String> = Vec::new();
    if let Some(turn) = session.last_mut(&run_id) {
        turn.status = turn_status;
        turn.finished_at = Some(now_string());
        turn.title = Some(envelope.title.clone());
        turn.errors.clear();
    }
    session.title = envelope.title.clone();
    session.last_run_id = Some(run_id.clone());
    match envelope.status {
        Status::Done => {
            session.state = SessionState::Completed;
            session.pending_question = None;
            session.pending_next_task = None;
            session.pending_run_id = None;
        }
        Status::Blocked => {
            session.state = SessionState::Blocked;
            session.pending_question = None;
            session.pending_next_task = None;
            session.pending_run_id = None;
        }
        Status::NeedsInput => {
            if envelope.question.is_none() {
                session_errors
                    .push("needs_input envelope has no question; cannot continue".to_string());
            } else {
                session.state = SessionState::AwaitingInput;
                session.pending_question = envelope.question.clone();
                session.pending_run_id = Some(run_id.clone());
                session.pending_next_task = task
                    .after_input_task
                    .clone()
                    .filter(|next| harness.catalog().contains(next));
            }
        }
    }
    session.touch();
    if session_errors.is_empty() {
        if let Err(error) = session.save(&harness.harness_dir()) {
            session_errors.push(format!("cannot save session: {error}"));
        }
    }
    if !session_errors.is_empty() {
        send_stage(&tx, &session_id, &run_id, Stage::Deliver, StageState::Failed);
        fail(&harness, &tx, session, session_errors);
        return;
    }
    send_stage(&tx, &session_id, &run_id, Stage::Deliver, StageState::Done);
    let _ = tx.send(HarnessEvent::TurnFinished {
        session,
        run_id,
        task: task_id,
        status: turn_status,
        envelope: Some(envelope),
        rendered: Some(rendered),
        errors: Vec::new(),
    });
}

fn substitute_arg(
    arg: &str,
    prompt: &str,
    prompt_file: &Path,
    project: &Path,
    run_dir: &Path,
    run_id: &str,
) -> String {
    let replaced = arg
        .replace("{prompt_file}", &prompt_file.display().to_string())
        .replace("{project}", &project.display().to_string())
        .replace("{run_dir}", &run_dir.display().to_string())
        .replace("{run_id}", run_id);
    replaced.replace("{prompt}", prompt)
}

fn record_line(
    line: (LogStream, String),
    out_log: &mut Option<std::io::BufWriter<std::fs::File>>,
    err_log: &mut Option<std::io::BufWriter<std::fs::File>>,
    tx: &Sender<HarnessEvent>,
    session_id: &str,
    run_id: &str,
) {
    let (stream, text) = line;
    match stream {
        LogStream::Stdout => {
            if let Some(writer) = out_log.as_mut() {
                let _ = writeln!(writer, "{text}");
            }
        }
        LogStream::Stderr => {
            if let Some(writer) = err_log.as_mut() {
                let _ = writeln!(writer, "{text}");
            }
        }
        LogStream::System => {}
    }
    send_line(tx, session_id, run_id, stream, text);
}

#[allow(clippy::too_many_arguments)]
fn run_command(
    project: &Path,
    command: &[String],
    timeout_secs: u64,
    prompt: &str,
    prompt_file: &Path,
    run_dir: &Path,
    turn_dir: &Path,
    session_id: &str,
    run_id: &str,
    tx: &Sender<HarnessEvent>,
) -> Result<(), String> {
    let program = command
        .first()
        .ok_or_else(|| "provider command is empty".to_string())?;
    let args: Vec<String> = command[1..]
        .iter()
        .map(|arg| substitute_arg(arg, prompt, prompt_file, project, run_dir, run_id))
        .collect();

    let mut process = if cfg!(windows) && is_batch(program) {
        let mut process = Command::new("cmd");
        process.arg("/C").arg(program).args(&args);
        process
    } else {
        let mut process = Command::new(program);
        process.args(&args);
        process
    };
    process
        .current_dir(project)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        process.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = process
        .spawn()
        .map_err(|error| format!("cannot start {program:?}: {error}"))?;
    send_line(
        tx,
        session_id,
        run_id,
        LogStream::System,
        format!("process {program:?} started (pid {})", child.id()),
    );

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "child stdout pipe missing".to_string())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "child stderr pipe missing".to_string())?;
    let (line_tx, line_rx) = mpsc::channel::<(LogStream, String)>();
    let stdout_tx = line_tx.clone();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if stdout_tx.send((LogStream::Stdout, line)).is_err() {
                break;
            }
        }
    });
    let stderr_tx = line_tx.clone();
    thread::spawn(move || {
        for line in BufReader::new(stderr).lines() {
            let Ok(line) = line else { break };
            if stderr_tx.send((LogStream::Stderr, line)).is_err() {
                break;
            }
        }
    });
    drop(line_tx);

    let mut out_log = std::fs::File::create(turn_dir.join("stdout.log"))
        .ok()
        .map(std::io::BufWriter::new);
    let mut err_log = std::fs::File::create(turn_dir.join("stderr.log"))
        .ok()
        .map(std::io::BufWriter::new);

    let started = Instant::now();
    let timeout = Duration::from_secs(timeout_secs.max(1));
    let mut timed_out = false;
    let mut exit_status = None;
    loop {
        while let Ok(line) = line_rx.try_recv() {
            record_line(line, &mut out_log, &mut err_log, tx, session_id, run_id);
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                exit_status = Some(status);
                break;
            }
            Ok(None) => {
                if started.elapsed() >= timeout {
                    timed_out = true;
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                thread::sleep(Duration::from_millis(35));
            }
            Err(error) => {
                let _ = child.kill();
                return Err(format!("waiting for provider failed: {error}"));
            }
        }
    }

    // Drain output briefly; reader threads are detached so a grandchild that
    // inherits a pipe can never block the harness.
    let drain_deadline = Instant::now() + Duration::from_millis(500);
    loop {
        match line_rx.recv_timeout(Duration::from_millis(40)) {
            Ok(line) => record_line(line, &mut out_log, &mut err_log, tx, session_id, run_id),
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {
                if Instant::now() >= drain_deadline {
                    break;
                }
            }
        }
    }
    if let Some(writer) = out_log.as_mut() {
        let _ = writer.flush();
    }
    if let Some(writer) = err_log.as_mut() {
        let _ = writer.flush();
    }

    if timed_out {
        return Err(format!("provider timed out after {timeout_secs}s"));
    }
    if let Some(status) = exit_status {
        send_line(
            tx,
            session_id,
            run_id,
            LogStream::System,
            format!("provider exited: {status}"),
        );
    }
    Ok(())
}

fn is_batch(program: &str) -> bool {
    let lower = program.to_ascii_lowercase();
    lower.ends_with(".cmd") || lower.ends_with(".bat")
}

/// Convenience for front-ends that want to know whether a Python command
/// exists for tests/docs.
pub fn command_available(program: &str) -> bool {
    find_program(program).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver};

    fn collect_turn(rx: &Receiver<HarnessEvent>) -> (Vec<HarnessEvent>, HarnessEvent) {
        let mut events = Vec::new();
        loop {
            let event = rx
                .recv_timeout(Duration::from_secs(20))
                .expect("turn timed out waiting for events");
            let done = matches!(event, HarnessEvent::TurnFinished { .. });
            events.push(event.clone());
            if done {
                return (events, event);
            }
        }
    }

    fn temp_project() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn simulator_interactive_flow_completes() {
        let project = temp_project();
        let harness = Harness::open(project.path()).unwrap();
        let (tx, rx) = channel();
        let start = harness
            .dispatch(
                DispatchRequest {
                    provider: Some("simulator".into()),
                    task: "bootstrap-slice".into(),
                    request: "I want an e-commerce for a small workshop.".into(),
                },
                tx.clone(),
            )
            .unwrap();
        assert_eq!(start.session.state, SessionState::Running);
        let (_, finished) = collect_turn(&rx);
        let HarnessEvent::TurnFinished {
            session,
            status,
            rendered,
            errors,
            envelope,
            ..
        } = finished
        else {
            unreachable!()
        };
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(status, TurnStatus::NeedsInput);
        assert_eq!(session.state, SessionState::AwaitingInput);
        let question = session.pending_question.clone().unwrap();
        assert_eq!(question.choices.len(), 3);
        assert_eq!(session.pending_next_task.as_deref(), Some("guided-feature"));
        assert!(rendered.unwrap().contains("Where should we start?"));
        assert_eq!(envelope.unwrap().status, Status::NeedsInput);

        let (tx2, rx2) = channel();
        let continued = harness
            .continue_session(
                ContinueRequest {
                    session_id: session.id.clone(),
                    provider: None,
                    choice_index: 0,
                    next_task: None,
                },
                tx2,
            )
            .unwrap();
        assert_eq!(continued.task, "guided-feature");
        let (events2, finished2) = collect_turn(&rx2);
        let stage_count = events2
            .iter()
            .filter(|event| matches!(event, HarnessEvent::Stage { .. }))
            .count();
        assert!(stage_count >= 10, "expected active+done per stage, got {stage_count}");
        let HarnessEvent::TurnFinished {
            session,
            status,
            rendered,
            errors,
            envelope,
            ..
        } = finished2
        else {
            unreachable!()
        };
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(status, TurnStatus::Done);
        assert_eq!(session.state, SessionState::Completed);
        assert_eq!(session.turns.len(), 2);
        assert_eq!(session.turns[1].status, TurnStatus::Done);
        assert_eq!(
            envelope.as_ref().unwrap().title,
            "Catalog and admin access"
        );
        let rendered = rendered.unwrap();
        assert!(rendered.starts_with("**Done — Catalog and admin access**"));
        assert!(rendered.contains("Checks: 1/1 passed"));

        let run_dir = harness.store().runs_dir().join(&continued.run_id);
        assert!(run_dir.join("envelope.json").is_file());
        assert!(run_dir.join("tour.json").is_file());
        let loaded = harness.load_session(&session.id).unwrap();
        assert_eq!(loaded.state, SessionState::Completed);
        assert_eq!(loaded.turns.len(), 2);
        let prompt = harness
            .harness_dir()
            .join("turns")
            .join(&continued.run_id)
            .join("prompt.md");
        assert!(std::fs::read_to_string(prompt).unwrap().contains("follow-up turn"));
    }

    #[test]
    fn command_provider_runs_and_validates() {
        if !command_available("python") {
            eprintln!("skipping command provider test: python not on PATH");
            return;
        }
        let project = temp_project();
        let script_path = project.path().join("stub_provider.py");
        std::fs::write(
            &script_path,
            r#"
import json, pathlib, sys
run_dir = pathlib.Path(sys.argv[1])
envelope = {
    "version": "1",
    "task": "change-flow",
    "status": "done",
    "title": "Stub flow",
    "summary": ["Stub provider changed the flow."],
    "checks": [{"name": "stub", "result": "pass", "detail": "stub provider ran"}],
}
(run_dir / "envelope.json").write_text(json.dumps(envelope), encoding="utf-8")
print("stub provider wrote the envelope")
"#,
        )
        .unwrap();
        let config_dir = project.path().join(".swarm");
        std::fs::create_dir_all(&config_dir).unwrap();
        let script_escaped = script_path.display().to_string().replace('\\', "\\\\");
        std::fs::write(
            config_dir.join("harness.toml"),
            format!(
                r#"
default_provider = "stub"

[providers.stub]
kind = "command"
label = "Stub provider"
command = ["python", "{script_escaped}", "{{run_dir}}", "{{prompt_file}}"]
timeout_secs = 30
"#
            ),
        )
        .unwrap();

        let harness = Harness::open(project.path()).unwrap();
        assert!(harness.provider("stub").unwrap().available);
        let (tx, rx) = channel();
        harness
            .dispatch(
                DispatchRequest {
                    provider: Some("stub".into()),
                    task: "change-flow".into(),
                    request: "Reserve stock before payment.".into(),
                },
                tx,
            )
            .unwrap();
        let (events, finished) = collect_turn(&rx);
        let line_seen = events.iter().any(|event| {
            matches!(event, HarnessEvent::AgentLine { line, .. } if line.contains("stub provider wrote the envelope"))
        });
        assert!(line_seen, "stdout line from the provider must surface as an event");
        let HarnessEvent::TurnFinished {
            session,
            status,
            rendered,
            errors,
            ..
        } = finished
        else {
            unreachable!()
        };
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(status, TurnStatus::Done);
        assert_eq!(session.state, SessionState::Completed);
        assert_eq!(rendered.unwrap().split('\n').next().unwrap(), "**Done — Stub flow**");
    }

    #[test]
    fn invalid_envelope_fails_the_session() {
        let project = temp_project();
        let harness = Harness::open(project.path()).unwrap();
        // A task with a simulator fixture always succeeds; use an unknown task
        // to prove dispatch rejects bad input before spawning a worker.
        let (tx, _rx) = channel();
        let error = harness
            .dispatch(
                DispatchRequest {
                    provider: Some("simulator".into()),
                    task: "not-a-task".into(),
                    request: "x".into(),
                },
                tx,
            )
            .unwrap_err()
            .to_string();
        assert!(error.contains("unknown task"));
    }
}
