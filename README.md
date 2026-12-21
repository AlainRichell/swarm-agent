# SWARM

**SWARM is a harness-agnostic work protocol for coding agents.** It replaces the long agent reply with three small, inspectable pieces:

| Piece | File | Job |
|---|---|---|
| **Catalog** | `catalog/tasks/*.toml` | What must happen for a kind of task: procedure, checks, allowed statuses, reply limits, required artifacts. |
| **Envelope** | `envelope.json` | The only report an agent may produce. Typed fields, no free-form paragraph. |
| **Guided tour** | `tour.json` | A deterministic walkthrough shipped with the feature: arrow, hint, waits for click/input, advances with no model call. |

`swarm render` turns an envelope into the exact short reply. `swarm serve` proxies a local app and injects the tour overlay. `swarm tour check` walks the tour in headless Chrome/Edge, on the raw app or through the overlay.

Two runtimes implement the same protocol: the **Python reference (v0.1)** used for the schema, renderer and end-to-end demo checks, and the **Rust runtime (v0.2)** — a self-contained harness, `swarm` CLI and native Windows desktop app. The Rust layer is documented in [docs/RUST.md](docs/RUST.md):

![SWARM desktop harness during a guided-feature run](docs/desktop-running.png)

![SWARM guided tour on the demo admin page](docs/admin-tour.png)

## Quickstart

Requirements: Python 3.11+ (stdlib only at runtime). Node.js 22+ and Chrome/Chromium/Edge are needed only for `swarm tour check`.

```bash
# from the SWARM repo root
python -m unittest discover -s tests -v     # unit tests + headless-browser E2E checks
python scripts/run_demo.py --no-open        # shop on :8765, player on :7777
```

Open `http://127.0.0.1:7777/` (the player URL, not the raw shop). `run_demo.py` starts both servers and prints the URLs; without `--no-open` it opens the browser for you.

The CLI is also available through the wrappers `bin/swarm` (bash) and `bin\swarm.cmd` (cmd). All examples below use `swarm`; from the repo root that means `python -m swarm ...` or `./bin/swarm ...`.

## Rust harness + desktop (v0.2)

Requirements for this layer: Rust stable (the workspace targets `x86_64-pc-windows-gnu`; `rust/.cargo/config.toml` sets `link-self-contained=yes` so rustup's GNU toolchain links without MinGW extras). Node.js 22+ and Chrome/Edge are only needed for `tour check`.

```bash
cd rust
cargo test -p swarm-core -p swarm-harness       # 21 core + 13 harness tests
cargo build --release -p swarm-cli -p swarm-desktop
cd ..
./rust/target/release/swarm.exe doctor
./rust/target/release/swarm.exe run "Quiero una tienda para un taller" --task bootstrap-slice
./rust/target/release/swarm.exe serve --tour .swarm/runs/20261220-shop-admin/tour.json --port 7777
./rust/target/release/swarm-desktop.exe
```

`swarm-desktop` is a native Win32 window with no UI framework or webview: `tiny-skia` software rasterization, GDI text with embedded Chakra Petch and JetBrains Mono, and a Cube Reactor that assembles seven isometric cubes as the pipeline advances. It dispatches through the same `Harness` as the CLI, persists sessions under `.swarm/harness/`, renders the envelope card, shows the live agent log, opens runs/sessions/catalog/providers views, and plays the run's tour in the browser. See [docs/RUST.md](docs/RUST.md) for architecture, keyboard controls, performance notes and verification.

![SWARM desktop console](docs/desktop-console.png)

### Try the guided flow

1. The catalog opens with an arrow on **Admin** (`STEP 1 OF 5 · CLICK`). Click it.
2. On the sign-in page the arrow points at **Username**. Enter `admin`, then press **Next** in the overlay.
3. Enter the password `swarm-demo`, press **Next**.
4. Click **Sign in** (highlighted).
5. The admin page opens with an arrow on the **Signed in as admin** pill. Press **Next** to finish the tour.

No model call happens between steps. The whole walkthrough is `tour.json`, played by the local player.

### The run that produced this demo

`demo/` is the storefront and admin panel. Its run lives in `.swarm/runs/20261220-shop-admin/`:

```text
.swarm/runs/20261220-shop-admin/
  request.md     the ask, in two lines
  envelope.json  what changed, checks, tour artifact
  tour.json      the five-step admin access tour
```

`python -m swarm render .swarm/runs/20261220-shop-admin/envelope.json` prints the entire user-facing reply:

```markdown
**Done — Catalog and admin access**

- Product catalog served from SQLite
- Admin sign-in unlocks product add and remove

Checks: 4/4 passed
Changed: 5 files
Tour: Admin access → tour.json
```

The agent does not write that text; it fills the envelope and the renderer lays it out.

## Tasks

The base catalog ships three tasks. Each one is a TOML file that the validator and the agent both read.

| Task | Use it for | Rules enforced |
|---|---|---|
| `bootstrap-slice` | "Let's build X" with no first step agreed | Status `needs_input`; one summary bullet; exactly one question with 2–4 choices; no checks or artifacts; no implementation in that run. |
| `guided-feature` | A visible feature or slice that the user should learn | Status `done` or `blocked`; at least one check, all checks `pass` for `done`; a valid `tour` artifact is required for `done`. |
| `change-flow` | Changing logic or behavior with no new UI flow | Status `done` or `blocked`; at least one check, all `pass` for `done`; at most two summary bullets; no tour. |

For example, "I want an e-commerce" under `bootstrap-slice` renders as a title, one bullet, one question, and 2–4 numbered choices — not a plan:

```markdown
**Shop**

- Ready for the first slice.

Where should we start?
1. Product catalog
2. Admin login

Reply with a number.
```

`python -m swarm catalog list` and `python -m swarm catalog show <task>` show the live definitions. To add a task or a project-specific catalog, see [catalog/README.md](catalog/README.md).

## CLI reference

| Command | What it does |
|---|---|
| `swarm catalog list` | List catalog tasks. |
| `swarm catalog show <task>` | Print a task: rules, procedure, checks, presentation contract. |
| `swarm validate envelope <file> [--catalog DIR]` | Validate against the envelope schema, the envelope's catalog task, and its artifact files. |
| `swarm validate tour <file>` | Validate a tour against the tour schema and local-host rule. |
| `swarm render <envelope.json> [--catalog DIR]` | Validate, then print the canonical short reply. |
| `swarm serve --tour <tour.json> [--port 7777] [--open]` | Serve a tour through the overlay player. |
| `swarm tour check <tour.json> --vars <vars.json> [--proxy URL] [--json]` | Walk the tour in headless Chrome/Edge. Without `--proxy` it runs on the raw app; with `--proxy http://127.0.0.1:7777/` it checks the overlay. The Rust CLI wraps the same Node checker. |
| `swarm run <request> [--task ID] [--provider ID] [--once] [--quiet] [--json]` | Rust CLI only: dispatch through the harness. Interactive on stdin when the agent asks a question; `--task` defaults to `guided-feature`. |
| `swarm runs list`, `swarm sessions list` | Rust CLI only: inspect `.swarm/runs/` and `.swarm/harness/sessions/`. |
| `swarm doctor`, `swarm providers` | Rust CLI only: project summary, catalog, counts and provider availability. |

The Rust CLI is a superset of the shared `catalog`, `validate`, `render`, `serve` and `tour check` verbs; `python -m swarm` remains the v0.1 reference for those. Provider selection lives in `.swarm/harness.toml` (default: `simulator`, with presets for `hermes`, `claude`, `opencode`, `codex`).

## The response contract

`envelope.json` is defined by [`schema/envelope.v1.schema.json`](schema/envelope.v1.schema.json). A minimal `change-flow` run:

```json
{
  "version": "1",
  "task": "change-flow",
  "status": "done",
  "title": "Orders reserve stock first",
  "summary": [
    "Orders now reserve stock before payment.",
    "Overselling is rejected."
  ],
  "changes": [{ "path": "src/orders.py", "what": "Reserve stock before payment" }],
  "checks": [{ "name": "tests", "result": "pass", "detail": "42 passed" }]
}
```

Rules that go beyond the JSON schema (`swarm validate envelope` enforces them):

- `status` must be allowed by the task; `question` is only valid with `status: "needs_input"`.
- Summary limits are the stricter of the schema (3 bullets × 90 characters) and the task's own limits.
- `done` on tasks with `require_all_checks_pass` fails if any check is not `pass`.
- A required artifact type must be present for `done`, its file must exist inside the run directory, and a `tour` artifact must itself pass tour validation.
- Unknown fields are rejected, so there is nowhere to hide prose.

`swarm render` is the only formatter. For `done` it emits `**Done — <title>**`, the bullets, a `Checks: n/m passed` line with failures named, a compact `Changed:` line, and one line per artifact. For `needs_input` it emits the question and numbered choices followed by `Reply with a number.`

## Guided tours

A tour is defined by [`schema/tour.v1.schema.json`](schema/tour.v1.schema.json):

```json
{
  "version": "1",
  "id": "admin-access",
  "title": "Manage products as admin",
  "start": "http://127.0.0.1:8765/",
  "steps": [
    { "id": "open-admin", "target": "header a[href='/admin']", "hint": "Open the admin area from here.", "expect": "click" },
    { "id": "username", "target": "#username", "hint": "Your username (demo: admin).", "expect": "type" }
  ]
}
```

| Step field | Meaning |
|---|---|
| `target` | CSS selector the arrow points at. Must match a visible element when the step becomes active (8 s timeout, then the overlay offers Try again / Exit). |
| `hint` | One short sentence shown in the tooltip. |
| `expect` | `click`: advance when the target is clicked. `type`: the user fills the field and presses **Next** (refused while empty). `observe`: read, then press **Next**. |
| `id` | Optional stable key for `swarm tour check --vars` (maps to a test value for `type` steps). |

### Player mechanics

`swarm serve` is a local reverse proxy:

- `/` maps to `tour.start` (the target must be a local host: `localhost`, `127.0.0.1`, or `::1`).
- HTML responses get `window.__SWARM_TOUR__` and `/__swarm/overlay.js` injected before `</body>`; `Content-Security-Policy` and `X-Frame-Options` are stripped so the overlay can run in any frame.
- Only HTML is touched. Cookies, POST bodies, headers, `Set-Cookie`, gzip/deflate HTML, and absolute redirects to the target origin are handled.
- The overlay lives in a shadow DOM. It tracks the step in `sessionStorage`, so clicking a link that navigates to a new page picks the tour up at the next step.
- Arrow placement tries right / left / bottom / top of the target, avoiding the target whenever one side has room.
- `Esc` or **Exit** clears the tour for that tab. Completion shows a short "Tour complete" toast.
- `/__swarm/health` reports `{"ok": true, "tour": "<id>"}`.

`swarm tour check` is the verifier. It launches headless Chrome/Edge (no npm dependencies; Node's built-in WebSocket drives the DevTools protocol), plays every step with real mouse events and text insertion, and returns `0` only if each target appears and behaves. In `--proxy` mode it also checks overlay state, hint text, Next buttons, step persistence across navigation, and the completion state. Values for `type` steps come from `--vars` (keyed by step `id`), so credentials stay out of `tour.json`.

### v0 limits

- One target origin and one tour per player process; HTML apps using GET/POST. No WebSockets, SSE, or streaming responses.
- The player only proxies local hosts and runs unauthenticated on loopback; it is a development tool, not an internet-facing gateway.
- Step state is per-tab `sessionStorage`; opening a link in a new tab loses the position.
- `swarm tour check` needs Node.js 22+ and a Chromium-based browser. If none is found it fails clearly instead of pretending to pass.
- Harness compliance is instruction-level in v0: the harness must call `swarm render` and relay its stdout. The validator and the tour E2E checks gate what can be delivered; per-harness hooks come next.

## Wiring into harnesses

SWARM relies on the smallest common denominator across coding harnesses: an instruction file they read, a shell command they can run, and an HTML URL they can show.

- **`AGENTS.md`** — the agent contract (read by OpenCode, Codex, Cursor, Hermes, and others). It defines task selection, run layout, validation commands, and the "reply with render stdout only" rule.
- **`CLAUDE.md`** — one-line pointer so Claude Code loads `AGENTS.md`.
- **[`adapters/README.md`](adapters/README.md)** — per-harness wiring (Claude Code, OpenCode, Codex, Cursor, Hermes) and a Cursor rule snippet.

To use SWARM from another project, put this repo's `bin/` directory on `PATH` (or alias `swarm` to it) and copy `AGENTS.md`/`CLAUDE.md` into that project. Runs are written under that project's `.swarm/runs/`. Use `--catalog` to point at a project catalog when you do not want the base tasks.

## Repository layout

```text
SWARM/
  AGENTS.md, CLAUDE.md      harness adapter contract
  adapters/                 per-harness wiring notes
  bin/swarm, bin/swarm.cmd  CLI wrappers (work from any directory)
  swarm/                    Python package: CLI, validation, renderer, player
    assets/overlay.js       injected overlay (shadow DOM, zero dependencies)
    runner/tour_check.mjs   headless browser checker (Node + CDP)
  schema/                   envelope.v1 and tour.v1 JSON Schemas
  catalog/tasks/            base tasks (bootstrap-slice, guided-feature, change-flow)
  demo/                     demo shop: SQLite + stdlib HTTP + CSS/HTML
  .swarm/runs/20261220-shop-admin/   demo guided-feature run
  .swarm/harness.toml       Rust harness provider configuration
  docs/admin-tour.png       screenshot of the running tour
  docs/RUST.md              Rust harness, CLI and desktop architecture
  docs/desktop-*.png        desktop console, question, reply and running views
  scripts/run_demo.py       one-command demo (shop + player)
  tests/                    unittest suite + browser E2E checks
  rust/                     Rust workspace: swarm-core, swarm-harness, swarm-cli, swarm-desktop
```

## Tests

```bash
python -m unittest discover -s tests -v      # Python reference (schema, renderer, player, demo, E2E)
cd rust && cargo test -p swarm-core -p swarm-harness   # Rust runtime (contracts, harness, simulator, command providers)
```

The suite covers:

- JSON Schema subset behavior, catalog loading, task rules, artifact containment, tour rules, and renderer snapshots (`tests/test_validation.py`).
- Proxy injection, header stripping, redirect rewriting, gzip HTML, cookie/POST forwarding, script breakout escaping, start-path root mapping, and 502 behavior (`tests/test_player.py`).
- SQLite seeding, password hashing, login/logout, admin redirects, add/validate/delete over HTTP, price parsing, static files (`tests/test_demo.py`).
- CLI commands and exit codes (`tests/test_cli.py`).
- Two headless-browser end-to-end checks: the demo tour on the raw app and through the overlay player (`tests/test_e2e.py`; skipped automatically when Node or Chrome/Edge is missing).

Manual checks:

```bash
python scripts/run_demo.py --no-open
python -m swarm tour check .swarm/runs/20261220-shop-admin/tour.json --vars demo/check-vars.json
python -m swarm tour check .swarm/runs/20261220-shop-admin/tour.json --vars demo/check-vars.json --proxy http://127.0.0.1:7777/
```

## Next cuts

- Package/install story (`cargo install --path rust/crates/swarm-cli`, `pip install -e .`) and a stable `swarm` entry point that picks the Rust binary when present.
- Project catalogs and packs as first-class, versioned artifacts, including remote catalog fetch and compatibility checks.
- Harness hooks that gate the final reply/commit on `swarm render` output and validated envelopes; richer command-provider presets and streamed JSON events.
- More artifact types: annotated screenshots, decision cards, diff summaries, each with a schema and deterministic renderers shared by CLI and desktop.
- Desktop: multiple session tabs, embedded tour preview, high-DPI scaling and optional GPU-backed rasterizer behind the same pixel-snapped renderer.
- Player: multi-tour support, richer failure telemetry (events posted back to the player), and SPA/WebSocket support.
