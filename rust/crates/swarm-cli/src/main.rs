//! `swarm` — the Rust CLI for the SWARM harness.

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::{Command as ProcessCommand, ExitCode};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use clap::{Args, Parser, Subcommand};
use serde_json::json;

use swarm_core::{
    discover_project, load_and_start_tour, load_valid_envelope, load_valid_tour, open_in_browser,
    render_envelope, short_run_label, validate_envelope_file, validate_tour_file, Catalog,
    RunStore, Status,
};
use swarm_harness::{
    ContinueRequest, DispatchRequest, Harness, HarnessEvent, LogStream, Session, SessionState,
    StageState, TurnStatus,
};

#[derive(Parser)]
#[command(
    name = "swarm",
    version,
    about = "SWARM harness: task catalog, typed envelopes, guided tours and agent providers",
    long_about = None
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Show project, catalog, runs and provider availability
    Doctor(ProjectArgs),
    /// Inspect the task catalog
    Catalog {
        #[command(subcommand)]
        action: CatalogAction,
    },
    /// Validate an envelope or a tour
    Validate {
        #[command(subcommand)]
        action: ValidateAction,
    },
    /// Render a validated envelope as the canonical short reply
    Render {
        path: PathBuf,
        #[arg(long)]
        catalog: Option<PathBuf>,
    },
    /// List or inspect runs under .swarm/runs
    Runs {
        #[command(subcommand)]
        action: RunsAction,
    },
    /// List providers and their availability
    Providers(ProvidersArgs),
    /// Dispatch a SWARM task through the harness (interactive when the agent asks a question)
    Run(RunArgs),
    /// Serve a guided tour through the local overlay player
    Serve(ServeArgs),
    /// Run or validate guided tours
    Tour {
        #[command(subcommand)]
        action: TourAction,
    },
    /// List or inspect interactive sessions under .swarm/harness/sessions
    Sessions {
        #[command(subcommand)]
        action: SessionsAction,
    },
}

#[derive(Args, Clone)]
struct ProjectArgs {
    /// Project root (default: discover from the current directory)
    #[arg(long)]
    project: Option<PathBuf>,
    /// Machine-readable output where supported
    #[arg(long)]
    json: bool,
}

#[derive(Subcommand)]
enum CatalogAction {
    /// List tasks in the catalog
    List {
        #[arg(long)]
        catalog: Option<PathBuf>,
    },
    /// Show one task definition
    Show {
        task: String,
        #[arg(long)]
        catalog: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum ValidateAction {
    /// Validate envelope.json against the schema and its catalog task
    Envelope {
        path: PathBuf,
        #[arg(long)]
        catalog: Option<PathBuf>,
    },
    /// Validate tour.json against the tour schema and local-host rule
    Tour { path: PathBuf },
}

#[derive(Subcommand)]
enum RunsAction {
    /// List runs, newest first
    List(ProjectArgs),
    /// Print one run's canonical reply and artifacts
    Show {
        run_id: String,
        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args)]
struct ProvidersArgs {
    #[arg(long)]
    project: Option<PathBuf>,
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct RunArgs {
    /// Natural-language request for the task
    request: String,
    /// Catalog task id
    #[arg(long, default_value = "guided-feature")]
    task: String,
    /// Provider id (default: project default_provider)
    #[arg(long)]
    provider: Option<String>,
    #[arg(long)]
    project: Option<PathBuf>,
    /// Stop after the first turn, even if the agent asks a question
    #[arg(long)]
    once: bool,
    /// Suppress progress and agent log lines (the rendered reply still prints)
    #[arg(long)]
    quiet: bool,
    /// Print the questions/choices to answer in non-interactive order
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct ServeArgs {
    /// Path to tour.json
    #[arg(long)]
    tour: PathBuf,
    #[arg(long, default_value_t = 7777)]
    port: u16,
    /// Open the player URL in the default browser
    #[arg(long)]
    open: bool,
}

#[derive(Subcommand)]
enum TourAction {
    /// Validate a tour end-to-end in a real browser
    Check(TourCheckArgs),
}

#[derive(Args)]
struct TourCheckArgs {
    /// Path to tour.json
    path: PathBuf,
    /// JSON file with typed-input values
    #[arg(long)]
    vars: Option<PathBuf>,
    /// Run through the local overlay player proxy (for example http://127.0.0.1:7777/)
    #[arg(long)]
    proxy: Option<String>,
    /// Browser executable (default: auto-detect Chrome or Edge)
    #[arg(long)]
    browser: Option<String>,
    /// Per-step timeout in milliseconds
    #[arg(long, default_value_t = 15000)]
    timeout_ms: u64,
    /// Print the raw checker result JSON
    #[arg(long)]
    json: bool,
    #[arg(long)]
    project: Option<PathBuf>,
}

#[derive(Subcommand)]
enum SessionsAction {
    /// List saved interactive sessions
    List(ProjectArgs),
    /// Print one saved session as JSON
    Show {
        session_id: String,
        #[arg(long)]
        project: Option<PathBuf>,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run_cli(cli) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::from(1)
        }
    }
}

fn run_cli(cli: Cli) -> Result<u8> {
    match cli.command {
        Commands::Doctor(args) => cmd_doctor(args),
        Commands::Catalog { action } => cmd_catalog(action),
        Commands::Validate { action } => cmd_validate(action),
        Commands::Render { path, catalog } => cmd_render(&path, catalog.as_deref()),
        Commands::Runs { action } => cmd_runs(action),
        Commands::Providers(args) => cmd_providers(args),
        Commands::Run(args) => cmd_run(args),
        Commands::Serve(args) => cmd_serve(args),
        Commands::Tour { action } => match action {
            TourAction::Check(args) => cmd_tour_check(args),
        },
        Commands::Sessions { action } => cmd_sessions(action),
    }
}

fn load_catalog(catalog: Option<&PathBuf>) -> Result<Catalog> {
    match catalog {
        Some(dir) => Catalog::from_dir(dir).map_err(|error| anyhow!(error)),
        None => Catalog::base().map_err(|error| anyhow!(error)),
    }
}

fn open_harness(project: Option<PathBuf>) -> Result<Harness> {
    match project {
        Some(path) => Harness::open(path),
        None => Harness::from_cwd(),
    }
}

fn cmd_doctor(args: ProjectArgs) -> Result<u8> {
    let harness = open_harness(args.project)?;
    let runs = harness.store().list_records(harness.catalog());
    println!("SWARM harness doctor");
    println!("version:   {}", env!("CARGO_PKG_VERSION"));
    let project_display = harness.project().display().to_string();
    let project_display = project_display
        .strip_prefix(r"\\?\")
        .unwrap_or(&project_display);
    println!("project:   {project_display}");
    println!(
        "catalog:   {} task(s): {}",
        harness.catalog().list().len(),
        harness
            .catalog()
            .list()
            .iter()
            .map(|task| task.id.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!("runs:      {}", runs.len());
    println!("sessions:  {}", harness.list_sessions().len());
    println!("providers:");
    for provider in harness.providers() {
        if provider.available {
            println!(
                "  {:<10} available  [{}] {}",
                provider.id,
                provider.kind_label(),
                provider.command_preview()
            );
        } else {
            println!(
                "  {:<10} missing    {}",
                provider.id,
                provider
                    .availability_note
                    .as_deref()
                    .unwrap_or("not available")
            );
        }
    }
    Ok(0)
}

fn cmd_catalog(action: CatalogAction) -> Result<u8> {
    match action {
        CatalogAction::List { catalog } => {
            let catalog = load_catalog(catalog.as_ref())?;
            let width = catalog
                .list()
                .iter()
                .map(|task| task.id.len())
                .max()
                .unwrap_or(0);
            for task in catalog.list() {
                println!("{:<width$}  {}", task.id, task.title);
            }
            Ok(0)
        }
        CatalogAction::Show { task, catalog } => {
            let catalog = load_catalog(catalog.as_ref())?;
            let task = catalog.get(&task).map_err(|error| anyhow!(error))?;
            println!("{} — {} (v{})", task.id, task.title, task.version);
            println!("When: {}", task.when);
            println!(
                "Statuses: {}",
                task.allowed_statuses
                    .iter()
                    .map(|status| status.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            println!(
                "Summary: max {} item(s), {} chars each",
                task.summary_max, task.summary_item_max
            );
            let checks = if task.require_checks {
                if task.require_all_checks_pass {
                    "required, all must pass"
                } else {
                    "required"
                }
            } else {
                "not required"
            };
            println!("Checks: {checks}");
            println!(
                "Artifacts: {}",
                if task.required_artifacts.is_empty() {
                    "none required".to_string()
                } else {
                    task.required_artifacts.join(", ")
                }
            );
            if let Some(next) = &task.after_input_task {
                println!("After input: {next}");
            }
            if task.question_required {
                println!(
                    "Question: required, {}-{} choices",
                    task.question_choices_min, task.question_choices_max
                );
            }
            println!("Procedure:");
            for (index, step) in task.procedure.iter().enumerate() {
                println!("  {}. {}", index + 1, step);
            }
            if !task.checks.is_empty() {
                println!("Checks to run:");
                for check in &task.checks {
                    println!("  - {check}");
                }
            }
            if !task.presentation.is_empty() {
                println!("Presentation: {}", task.presentation);
            }
            Ok(0)
        }
    }
}

fn cmd_validate(action: ValidateAction) -> Result<u8> {
    match action {
        ValidateAction::Envelope { path, catalog } => {
            let catalog = load_catalog(catalog.as_ref())?;
            let errors = validate_envelope_file(&path, &catalog);
            if !errors.is_empty() {
                eprintln!("INVALID envelope: {}", path.display());
                for error in &errors {
                    eprintln!("- {error}");
                }
                return Ok(1);
            }
            let envelope = load_valid_envelope(&path, &catalog)
                .map_err(|errors| anyhow!(errors.join("\n")))?;
            println!(
                "OK envelope: {}, {}, {} summary item(s), {} check(s), {} artifact(s)",
                envelope.task,
                envelope.status.as_str(),
                envelope.summary.len(),
                envelope.checks.len(),
                envelope.artifacts.len()
            );
            Ok(0)
        }
        ValidateAction::Tour { path } => {
            let errors = validate_tour_file(&path);
            if !errors.is_empty() {
                eprintln!("INVALID tour: {}", path.display());
                for error in &errors {
                    eprintln!("- {error}");
                }
                return Ok(1);
            }
            let tour = load_valid_tour(&path).map_err(|errors| anyhow!(errors.join("\n")))?;
            println!("OK tour: {}, {} step(s)", tour.id, tour.steps.len());
            Ok(0)
        }
    }
}

fn cmd_render(path: &PathBuf, catalog: Option<&std::path::Path>) -> Result<u8> {
    let catalog = match catalog {
        Some(dir) => Catalog::from_dir(dir).map_err(|error| anyhow!(error))?,
        None => Catalog::base().map_err(|error| anyhow!(error))?,
    };
    match load_valid_envelope(path, &catalog) {
        Ok(envelope) => {
            print!("{}", render_envelope(&envelope));
            Ok(0)
        }
        Err(errors) => {
            eprintln!("invalid envelope: {}", path.display());
            for error in &errors {
                eprintln!("- {error}");
            }
            Ok(1)
        }
    }
}

fn cmd_runs(action: RunsAction) -> Result<u8> {
    match action {
        RunsAction::List(project) => {
            let harness = open_harness(project.project)?;
            if project.json {
                println!("{}", serde_json::to_string_pretty(&harness.store().list(harness.catalog()))?);
                return Ok(0);
            }
            let runs = harness.store().list_records(harness.catalog());
            if runs.is_empty() {
                println!("No runs under {}", harness.store().runs_dir().display());
                return Ok(0);
            }
            println!(
                "{:<28} {:<10} {:<16} {}",
                "RUN", "STATUS", "TASK", "TITLE"
            );
            for run in runs {
                let status = run
                    .envelope
                    .as_ref()
                    .map(|envelope| envelope.status.label().to_string())
                    .unwrap_or_else(|| "INVALID".to_string());
                let task = run
                    .envelope
                    .as_ref()
                    .map(|envelope| envelope.task.clone())
                    .unwrap_or_else(|| "-".to_string());
                let title = run
                    .envelope
                    .as_ref()
                    .map(|envelope| envelope.title.clone())
                    .unwrap_or_else(|| format!("{} error(s)", run.errors.len()));
                println!("{:<28} {:<10} {:<16} {}", run.id, status, task, title);
            }
            Ok(0)
        }
        RunsAction::Show { run_id, project, json } => show_run(&run_id, project, json),
    }
}

fn show_run(run_id: &str, project: Option<PathBuf>, json_output: bool) -> Result<u8> {
    let harness = open_harness(project)?;
    let record = harness
        .store()
        .load(run_id, harness.catalog())
        .map_err(|error| anyhow!(error))?;
    if json_output {
        let payload = json!({
            "id": record.id,
            "dir": record.dir.display().to_string(),
            "title": record.envelope.as_ref().map(|envelope| envelope.title.clone()),
            "task": record.envelope.as_ref().map(|envelope| envelope.task.clone()),
            "status": record.envelope.as_ref().map(|envelope| envelope.status.as_str()),
            "rendered": record.rendered,
            "errors": record.errors,
            "tour_path": record.tour_path.as_ref().map(|path| path.display().to_string()),
        });
        println!("{}", serde_json::to_string_pretty(&payload)?);
        return Ok(if record.errors.is_empty() { 0 } else { 1 });
    }
    if !record.errors.is_empty() {
        eprintln!("INVALID run {}:", record.id);
        for error in &record.errors {
            eprintln!("- {error}");
        }
        return Ok(1);
    }
    if let Some(rendered) = &record.rendered {
        print!("{rendered}");
    }
    if let Some(tour) = &record.tour_path {
        eprintln!("tour: {}", tour.display());
    }
    eprintln!("dir:  {}", record.dir.display());
    Ok(0)
}

fn cmd_providers(args: ProvidersArgs) -> Result<u8> {
    let harness = open_harness(args.project)?;
    if args.json {
        let payload: Vec<serde_json::Value> = harness
            .providers()
            .iter()
            .map(|provider| {
                json!({
                    "id": provider.id,
                    "label": provider.label,
                    "kind": provider.kind_label(),
                    "available": provider.available,
                    "note": provider.availability_note,
                    "command": provider.command_preview(),
                    "default": provider.id == harness.config().default_provider,
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&payload)?);
        return Ok(0);
    }
    for provider in harness.providers() {
        let marker = if provider.id == harness.config().default_provider {
            "*"
        } else {
            " "
        };
        let state = if provider.available { "available" } else { "missing" };
        println!(
            "{marker} {:<10} {:<9} {:<22} {}",
            provider.id,
            provider.kind_label(),
            state,
            provider.command_preview()
        );
        if let Some(note) = &provider.availability_note {
            println!("    {note}");
        }
    }
    Ok(0)
}

fn status_word(state: StageState) -> &'static str {
    match state {
        StageState::Active => "..",
        StageState::Done => "ok",
        StageState::Failed => "!!",
    }
}

struct FinishedTurn {
    session: Session,
    status: TurnStatus,
    rendered: Option<String>,
    errors: Vec<String>,
}

fn pump_turn(
    rx: &Receiver<HarnessEvent>,
    quiet: bool,
    json_output: bool,
) -> Result<FinishedTurn> {
    let mut lines_json: Vec<serde_json::Value> = Vec::new();
    loop {
        let event = rx
            .recv()
            .map_err(|_| anyhow!("harness event channel closed before the turn finished"))?;
        match event {
            HarnessEvent::Stage { stage, state, .. } => {
                if json_output {
                    lines_json.push(json!({"event":"stage","stage":stage.label(),"state":format!("{state:?}").to_lowercase()}));
                } else if !quiet {
                    eprintln!("[{}] {}", status_word(state), stage.label().to_ascii_lowercase());
                }
            }
            HarnessEvent::AgentLine { stream, line, .. } => {
                if json_output {
                    lines_json.push(json!({"event":"line","stream":format!("{stream:?}").to_lowercase(),"line":line}));
                } else if !quiet {
                    match stream {
                        LogStream::Stdout => eprintln!("  agent | {line}"),
                        LogStream::Stderr => eprintln!("  agent ! {line}"),
                        LogStream::System => eprintln!("  swarm | {line}"),
                    }
                }
            }
            HarnessEvent::TurnFinished {
                session,
                status,
                rendered,
                errors,
                ..
            } => {
                if json_output {
                    let payload = json!({
                        "session_id": session.id,
                        "state": session.state.label(),
                        "status": format!("{status:?}").to_lowercase(),
                        "rendered": rendered,
                        "errors": errors,
                        "events": lines_json,
                    });
                    println!("{}", serde_json::to_string_pretty(&payload)?);
                }
                return Ok(FinishedTurn {
                    session,
                    status,
                    rendered,
                    errors,
                });
            }
        }
    }
}

fn cmd_run(args: RunArgs) -> Result<u8> {
    let harness = open_harness(args.project.clone())?;
    let (tx, rx) = channel();
    let _start = harness.dispatch(
        DispatchRequest {
            provider: args.provider.clone(),
            task: args.task.clone(),
            request: args.request.clone(),
        },
        tx.clone(),
    )?;

    #[allow(unused_assignments)]
    let mut exit_code = 0u8;
    loop {
        let finished = pump_turn(&rx, args.quiet, args.json)?;
        if !args.json {
            if let Some(rendered) = &finished.rendered {
                print!("{rendered}");
                let _ = io::stdout().flush();
            }
            for error in &finished.errors {
                eprintln!("error: {error}");
            }
        }

        match finished.status {
            TurnStatus::Done => {
                exit_code = 0;
                break;
            }
            TurnStatus::Blocked => {
                exit_code = 2;
                break;
            }
            TurnStatus::Failed => {
                exit_code = 1;
                break;
            }
            TurnStatus::NeedsInput => {
                if args.once || args.json {
                    exit_code = 0;
                    break;
                }
                let Some(question) = finished.session.pending_question.clone() else {
                    eprintln!("session is waiting for input but has no question");
                    exit_code = 1;
                    break;
                };
                let mut selected: Option<usize> = None;
                loop {
                    eprint!(
                        "Select 1-{} for \"{}\" (empty line aborts): ",
                        question.choices.len(),
                        question.text
                    );
                    let _ = io::stderr().flush();
                    let mut line = String::new();
                    let read = io::stdin()
                        .read_line(&mut line)
                        .context("cannot read choice from stdin")?;
                    if read == 0 {
                        break;
                    }
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        break;
                    }
                    match trimmed.parse::<usize>() {
                        Ok(value) if (1..=question.choices.len()).contains(&value) => {
                            selected = Some(value - 1);
                            break;
                        }
                        _ => eprintln!(
                            "Enter a number between 1 and {}.",
                            question.choices.len()
                        ),
                    }
                }
                let Some(choice_index) = selected else {
                    eprintln!(
                        "No choice made. Session {} is waiting; answer later with `swarm run` flow or the desktop app.",
                        finished.session.id
                    );
                    exit_code = 0;
                    break;
                };
                let _next = harness.continue_session(
                    ContinueRequest {
                        session_id: finished.session.id.clone(),
                        provider: None,
                        choice_index,
                        next_task: None,
                    },
                    tx.clone(),
                )?;
            }
            TurnStatus::Running => {
                unreachable!("a finished turn cannot still be running");
            }
        }
    }
    Ok(exit_code)
}

fn cmd_tour_check(args: TourCheckArgs) -> Result<u8> {
    let harness = open_harness(args.project)?;
    let project = harness.project().to_path_buf();
    if let Err(errors) = load_valid_tour(&args.path) {
        return Err(anyhow!(
            "invalid tour {}: {}",
            args.path.display(),
            errors.join("; ")
        ));
    }
    let runner = project.join("swarm").join("runner").join("tour_check.mjs");
    if !runner.is_file() {
        return Err(anyhow!(
            "tour checker not found at {} (run from the SWARM project root)",
            runner.display()
        ));
    }
    let node = std::env::var("SWARM_NODE")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "node".to_string());
    let tour_abs = std::fs::canonicalize(&args.path)
        .with_context(|| format!("tour file not found: {}", args.path.display()))?;
    let mut command = ProcessCommand::new(&node);
    command
        .arg(&runner)
        .arg("--tour")
        .arg(&tour_abs)
        .arg("--timeout-ms")
        .arg(args.timeout_ms.to_string());
    if let Some(vars) = &args.vars {
        let vars_abs = std::fs::canonicalize(vars)
            .with_context(|| format!("vars file not found: {}", vars.display()))?;
        command.arg("--vars").arg(vars_abs);
    }
    if let Some(proxy) = &args.proxy {
        command.arg("--proxy").arg(proxy);
    }
    if let Some(browser) = &args.browser {
        command.arg("--browser").arg(browser);
    }
    let output = command
        .output()
        .with_context(|| format!("could not start Node.js (`{node}`) for the browser checker"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let Some(line) = stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .last()
    else {
        let detail = if stderr.trim().is_empty() {
            format!("node exited with code {}", output.status.code().unwrap_or(-1))
        } else {
            stderr.trim().to_string()
        };
        return Err(anyhow!("tour check produced no result: {detail}"));
    };
    let value: serde_json::Value = serde_json::from_str(line)
        .map_err(|error| anyhow!("tour check produced invalid JSON: {error}"))?;
    if value.get("ok").is_none() {
        return Err(anyhow!(
            "tour check returned an unexpected result: {}",
            line.chars().take(300).collect::<String>()
        ));
    }
    if args.json {
        println!("{line}");
        return Ok(if value["ok"].as_bool().unwrap_or(false) { 0 } else { 1 });
    }
    let ok = value["ok"].as_bool().unwrap_or(false);
    let mode = value["mode"].as_str().unwrap_or("direct");
    let tour = value["tour"].as_str().unwrap_or("tour");
    if ok {
        let completed = value["steps_completed"].as_u64().unwrap_or(0);
        let steps = value["steps"].as_u64().unwrap_or(0);
        let duration = value["duration_ms"].as_f64().unwrap_or(0.0) / 1000.0;
        let browser = browser_display_name(value["browser"].as_str().unwrap_or("browser"));
        println!(
            "OK tour '{tour}': {completed}/{steps} steps via {mode} ({browser}, {duration:.1}s)"
        );
    } else {
        let mut message = format!("FAILED tour '{tour}' via {mode}");
        if let Some(step) = value["step"].as_u64() {
            message.push_str(&format!(" at step {step}"));
            if let Some(step_id) = value["step_id"].as_str() {
                message.push_str(&format!(" ({step_id})"));
            }
            if let Some(selector) = value["selector"].as_str() {
                message.push_str(&format!(" [{selector}]"));
            }
        }
        message.push_str(&format!(": {}", value["error"].as_str().unwrap_or("unknown error")));
        if let Some(completed) = value["steps_completed"].as_u64() {
            message.push_str(&format!(" ({completed} step(s) completed)"));
        }
        println!("{message}");
    }
    Ok(if ok { 0 } else { 1 })
}

fn browser_display_name(raw: &str) -> String {
    let name = raw
        .rsplit(|character| character == '/' || character == '\\')
        .next()
        .unwrap_or(raw)
        .to_ascii_lowercase();
    match name.as_str() {
        "chrome.exe" | "chrome" => "Chrome".to_string(),
        "msedge.exe" | "msedge" => "Edge".to_string(),
        "firefox.exe" | "firefox" => "Firefox".to_string(),
        _ => raw.to_string(),
    }
}

fn cmd_serve(args: ServeArgs) -> Result<u8> {
    let running = load_and_start_tour(&args.tour, args.port)
        .map_err(|error| anyhow!(error))
        .with_context(|| format!("cannot serve {}", args.tour.display()))?;
    println!(
        "SWARM player: \"{}\" ({} steps)",
        running.tour.title,
        running.tour.steps.len()
    );
    println!("Target: {}", running.tour.start);
    println!("Open:   {}", running.url);
    println!("Press Ctrl+C to stop.");
    if args.open {
        let _ = open_in_browser(&running.url);
    }
    loop {
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn cmd_sessions(action: SessionsAction) -> Result<u8> {
    match action {
        SessionsAction::List(project) => {
            let harness = open_harness(project.project)?;
            let sessions = harness.list_sessions();
            if sessions.is_empty() {
                println!("No sessions under {}", harness.harness_dir().join("sessions").display());
                return Ok(0);
            }
            println!("{:<24} {:<14} {:<12} {:<4} {}", "SESSION", "STATE", "PROVIDER", "TURNS", "TITLE");
            for session in sessions {
                println!(
                    "{:<24} {:<14} {:<12} {:<4} {}",
                    session.id,
                    session.state.label(),
                    session.provider,
                    session.turns.len(),
                    session.title
                );
            }
            Ok(0)
        }
        SessionsAction::Show { session_id, project } => {
            let harness = open_harness(project)?;
            let session = harness.load_session(&session_id)?;
            println!("{}", serde_json::to_string_pretty(&session)?);
            Ok(0)
        }
    }
}

// Keep helpers referenced so future CLI views can use them without warnings.
#[allow(dead_code)]
fn _unused_helpers() {
    let _ = discover_project(std::path::Path::new("."));
    let _ = short_run_label("20261220-shop-admin");
    let _ = Status::Done;
    let _ = SessionState::Completed;
    let _ = RunStore::new(".");
}
