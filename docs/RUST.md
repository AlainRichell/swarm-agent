# SWARM Rust runtime (v0.2)

SWARM ships two runtimes over the same protocol:

- **Python reference (v0.1)** — schema validation, renderer, overlay player and the headless-browser tour checker. It remains the compliance reference and powers the demo flow.
- **Rust runtime (v0.2)** — a self-contained harness, CLI (`swarm`) and native Windows desktop app (`swarm-desktop`) built around the same catalog, envelope and tour artifacts.

This document covers the Rust layer. For the catalog and envelope rules themselves see [`README.md`](../README.md), [`AGENTS.md`](../AGENTS.md) and the schemas under [`schema/`](../schema).

![SWARM desktop harness during an active run](desktop-running.png)

## Workspace

```text
rust/
  Cargo.toml                     workspace (0.2.0)
  .cargo/config.toml             GNU target: -C link-self-contained=yes
  crates/
    swarm-core/                  library: contracts and local protocol
      src/{url,envelope,tour,schema,catalog,validate,render,run,player,lib}.rs
    swarm-harness/               library: providers, sessions and dispatch engine
      src/{provider,prompt,session,simulator,engine,lib}.rs
    swarm-cli/                   binary: swarm
      src/main.rs
  apps/
    swarm-desktop/               binary: swarm-desktop (native Win32 window)
      src/{main,sys,theme,text,gfx,model,ui,app}.rs
      src/app/{console,library}.rs
```

| Crate | Responsibility |
|---|---|
| `swarm-core` | Embeds the catalog TOMLs and JSON Schemas at compile time. Validates envelopes/tours, renders canonical replies, reads/writes `.swarm/runs/<run-id>/`, and serves guided tours through the local overlay proxy. |
| `swarm-harness` | Loads `.swarm/harness.toml`, resolves providers (`simulator` fixture or any CLI command), persists sessions in `.swarm/harness/`, builds prompts from the catalog, and dispatches turns through five stages: Prepare → Agent → Validate → Render → Deliver. |
| `swarm-cli` | `swarm` command-line interface: doctor, catalog, validate, render, run, runs, sessions, providers, serve, tour check. |
| `swarm-desktop` | Native desktop console over the harness: composer, task pills, provider menu, stage pipeline, live agent log, rendered envelope card, runs/sessions/catalog/providers views and the Cube Reactor. |

## Build and test

```bash
cd rust
cargo test -p swarm-core -p swarm-harness      # 34 unit tests
cargo build --release -p swarm-cli -p swarm-desktop
```

On Windows, `rust/.cargo/config.toml` applies `-C link-self-contained=yes` to the `x86_64-pc-windows-gnu` target so the rustup GNU toolchain links without an external MinGW `libgcc_eh.a`.

Artifacts on this workspace:

- `rust/target/release/swarm.exe` — single-binary CLI (~3.2 MB)
- `rust/target/release/swarm-desktop.exe` — desktop console (~4.4 MB)

## Harness

`swarm run` drives one request through the catalog task's contract and writes an auditable run:

```text
.swarm/
  harness.toml
  runs/<run-id>/
    request.md
    envelope.json
    tour.json             (guided-feature)
  harness/
    sessions/<session-id>.json
    turns/<session-id>/<turn-id>/{prompt.md,stdout.log,stderr.log}
```

- **Providers** come from `.swarm/harness.toml`. Built-ins: `simulator` (default, deterministic fixtures), plus `hermes`, `claude`, `opencode`, and `codex` command presets. Missing programs show as `missing` in `swarm doctor` / `swarm providers`; they are never executed until selected.
- **Command providers** run with `stdin` closed and the project root as cwd. Arguments support `{prompt}`, `{prompt_file}`, `{project}`, `{run_dir}` and `{run_id}`; a command must include `{prompt}` or `{prompt_file}`. Timeouts default to 900 s and are clamped to 5–86 400 s.
- **Sessions are interactive.** When a turn ends in `needs_input`, the session becomes `awaiting_input`. `swarm run` asks the numbered question on stdin; the desktop highlights the choices as buttons. Answering continues the same session, and `bootstrap-slice` advances to its `after_input_task` (`guided-feature`) automatically.
- **Validation is the gate.** A provider response is only accepted if it parses as an envelope and passes schema + catalog validation, including summary limits, allowed statuses and required artifacts. A failed response produces a `failed` turn with the validation errors and a rendered failure card.
- **Simulator fixtures.** `bootstrap-slice` returns a one-question scope envelope; `guided-feature` writes the demo catalog/admin envelope plus the `admin-access` tour; `change-flow` returns a logic-change envelope. For QA, `SWARM_SIM_DELAY=<factor>` scales the fixture sleeps (0.1–30×).

Example CLI session:

```bash
./rust/target/release/swarm.exe doctor
./rust/target/release/swarm.exe run "Quiero una tienda para un taller" --task bootstrap-slice
#   → renders the question above and waits for a number
./rust/target/release/swarm.exe runs list
./rust/target/release/swarm.exe sessions list
```

## CLI

```text
swarm doctor                      project, catalog, run/session counts, provider availability
swarm catalog list|show <task>    inspect embedded or --catalog definitions
swarm validate envelope <file>    schema + task + artifact checks
swarm validate tour <file>        tour schema + local-host rule
swarm render <envelope.json>      canonical short reply (the only formatter)
swarm run <request> [--task ID] [--provider ID] [--once] [--quiet] [--json]
swarm runs list|show <run-id>
swarm sessions list|show <session-id>
swarm providers [--json]
swarm serve --tour <tour.json> [--port 7777] [--open]
swarm tour check <tour.json> [--vars FILE] [--proxy URL] [--browser BIN] [--json]
```

`tour check` runs the real headless-browser walk from `swarm/runner/tour_check.mjs` through Node (override Node with `SWARM_NODE`), so the CLI keeps the same end-to-end check as the Python reference: direct against the app or through the overlay player with `--proxy`.

## Desktop app

`swarm-desktop` is a native Windows application with no UI framework or webview:

- **Win32 host** (`sys.rs`, `main.rs`): native window, custom title bar with drag/minimize/maximize/close, resize and keyboard/mouse/clipboard handling.
- **Software rasterizer** (`gfx.rs`): `tiny-skia` draws vector panels, gradients, charts, outlined cubes and glows into a premultiplied RGBA pixmap; a u32 swizzle converts to a 32-bit DIB and `BitBlt` presents it.
- **Crisp text** (`text.rs`): Chakra Petch and JetBrains Mono are embedded in the binary and registered privately with `AddFontMemResourceEx`; the text engine wraps/measures with GDI and draws with `TextOutW` plus `SetTextCharacterExtra` for tracking. Text widths and positions are measured, clipped and integer-snapped, not guessed.
- **State** (`model.rs`, `app.rs`, `app/console.rs`, `app/library.rs`): five views (`HARNESS`, `RUNS`, `SESSIONS`, `CATALOG`, `PROVIDERS`) driven by the same `Harness` API the CLI uses. Titles, counts and cards come from real runs/sessions; nothing is seeded in the UI.

### Console anatomy

- **Composer** — task pills (`SCOPE` → `bootstrap-slice`, `FEATURE` → `guided-feature`, `FLOW` → `change-flow`), provider selector with a dropdown, multiline input with caret/selection, and `DISPATCH`. `Ctrl+Enter` dispatches, `Ctrl+V` pastes, `Esc` closes the provider menu or leaves the composer.
- **Stage pipeline** — five cards (`PREPARE`, `AGENT`, `VALIDATE`, `RENDER`, `DELIVER`) fed by harness stage events. Active stages scan; completed stages fill; failed stages turn coral.
- **Live view** — while the agent runs, the output panel becomes `AGENT STREAM / LIVE` with timestamped log lines and a timer. When the turn ends it becomes `RENDER OUTPUT` with status badge, title, at most three bullets, checks chip, changed-file chip, `PLAY TOUR` when the run carries a tour, and a footer naming the immutable record on disk.
- **Cube Reactor** — a 2×2×3 structure of seven isometric cubes built stage by stage: one cube on Prepare, two on Agent, one on Validate, two on Render, one on Deliver. Cubes spawn with eased scale/glow, then settle; a failed stage leaves coral cubes and hides later ones. When idle with no run, the complete structure stands on a soft grid.
- **Other views** — `RUNS` lists every record under `.swarm/runs/` with status checks and changed-file preview; `SESSIONS` inspects persisted turns and can reopen a session's last reply in the console; `CATALOG` shows each task's rule card and procedure; `PROVIDERS` shows all providers with availability and command lines.

`PLAY TOUR` starts the embedded overlay proxy on `127.0.0.1:7777` (the same `TourPlayerServer` as `swarm serve`) and opens the player URL in the default browser. Closing the app stops the player thread and releases the port.

### Performance notes

The renderer repaints the whole 1344×700 frame in software. The measurements below are from the reference laptop (1366×768 work area, release build):

| Frame path | Before tuning | Current |
|---|---|---|
| App draw (tiny-skia + layout) | ~37.8 ms | ~18–20 ms |
| GDI text submit (77 commands) | ~22.9 ms | ~4.8 ms |
| Composite + present | ~5 ms | ~3.2 ms |
| Total (`FRAME ms` in status bar) | ~66–70 ms (~14 FPS) | ~25–32 ms (~30–38 FPS) |

Key changes:

- Text: one `TextOutW` per run instead of per-character tracking; widths cached/measured only when alignment needs them; tracking applied through GDI `SetTextCharacterExtra`.
- Glows: radial glows are generated once per (size, color) as coverage sprites and blended with a 256-entry LUT instead of running a radial shader per pixel every frame.
- Large panels use solid premultiplied fills instead of gradient shaders; redundant panel shadows were removed to keep the vector path count low.
- Compositing converts RGBA→BGRX with u32 words instead of per-channel bytes.
- The message loop sleeps in `MsgWaitForMultipleObjects`. The console repaints on a 33 ms cadence and 16 ms while a turn is running; other views sleep up to 80 ms until input, toast, or post-turn animation needs a frame. The status bar reports live FPS and frame milliseconds.

Set `SWARM_PROFILE_FILE=<path>` when launching the desktop binary to append per-stage timing lines (`frame`, `app`, `hero`, `console`) every few frames. With no profiling variables set, the app runs without file I/O or console allocation.

## Verified flows

The v0.2 layer was exercised end to end before delivery:

- `cargo test -p swarm-core -p swarm-harness` — 34/34 passing (21 core + 13 harness).
- CLI: `doctor`, `catalog list/show`, `validate envelope/tour`, `render`, `run --task bootstrap-slice` (interactive stdin answer continues into `guided-feature`), `runs list`, `sessions list`, `tour check` direct (5/5) and `--proxy` (5/5).
- Desktop: text entry and `Ctrl+Enter`, task pill selection, provider menu (Simulator ↔ Hermes), dispatch through `bootstrap-slice`, question choice buttons, continued `guided-feature` reply, `PLAY TOUR` hitting `/__swarm/health` on `:7777`, sidebar views (`RUNS`, `SESSIONS` → `OPEN IN CONSOLE`, `CATALOG`, `PROVIDERS`), maximize/restore and close cleanup.
