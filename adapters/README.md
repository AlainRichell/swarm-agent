# Harness adapters

SWARM needs three things from a harness:

1. **Read an instruction file** — `AGENTS.md` (and `CLAUDE.md`, which points to it).
2. **Run the CLI** — put this repo's `bin/` on `PATH`, or invoke `python -m swarm` with the SWARM repo on `PYTHONPATH`. The wrappers work from any working directory, so runs land in the current project's `.swarm/runs/`.
3. **Show an HTML URL** — the player is a local web app. Embed it in a frame where the harness supports that; otherwise open it in the browser.

No host plugin is required for v0.

## Harness matrix

| Harness | Instruction file | How it picks it up | Display |
|---|---|---|---|
| **Hermes Agent** | `AGENTS.md` | Loaded automatically as project context from the working directory. | Inline preview frame or browser via `swarm serve`. |
| **Claude Code** | `CLAUDE.md` → `AGENTS.md` | `CLAUDE.md` is loaded from the repository root; it tells Claude to follow `AGENTS.md`. | Open the player URL in a browser. |
| **OpenCode** | `AGENTS.md` | Reads `AGENTS.md` from the project root. | Shell can open `swarm serve --open`. |
| **Codex CLI** | `AGENTS.md` | Reads `AGENTS.md` from the project root. | Browser via `swarm serve --open`. |
| **Cursor** | Cursor rule pointing at `AGENTS.md` | Add the rule below under `.cursor/rules/swarm.mdc` (project) or user rules. | Terminal `swarm serve`; open the printed URL in the browser. |

### Cursor rule snippet

Create `.cursor/rules/swarm.mdc`:

```markdown
---
description: SWARM agent contract
alwaysApply: true
---

Read AGENTS.md at the repository root and follow it for every task.
Use the SWARM CLI (`swarm catalog list`, `swarm validate ...`, `swarm render ...`,
`swarm tour check ...`, `swarm serve --tour ...`). Your final reply must be the exact
stdout of `swarm render`; show the player URL when a tour exists.
```

## Wiring a project

1. Copy `AGENTS.md` (and `CLAUDE.md`) into the target repository root, or merge the contract into its existing instruction files.
2. Make `swarm` callable from that repository:
   - bash: add `<SWARM repo>/bin` to `PATH`, or alias `swarm='<SWARM repo>/bin/swarm'`.
   - cmd/PowerShell: add `<SWARM repo>\bin` to `PATH` so `swarm.cmd` resolves, or call it by full path.
   - For a project catalog, keep it under that project and pass `--catalog <dir>` on `validate`/`render`.
3. Start the app as usual, then let the agent run its task. Runs are written to `.swarm/runs/<run-id>/` in the project.
4. When the envelope contains a tour, start the player (`swarm serve --tour .swarm/runs/<run-id>/tour.json`) and show its URL. The overlay carries the tutorial; the envelope stays short.

## Non-negotiables for adapters

- **Never rewrite the rendered reply.** The final user-facing message is `swarm render` stdout, not a paraphrase and not a summary with extra commentary.
- **Never fabricate checks.** A check is recorded only after the command ran; `done` requires every check to pass on tasks that demand it.
- **Never let the model present a tour it has not verified.** `guided-feature` requires `swarm tour check`, and `--proxy` when the overlay is part of the delivery.
- **Keep credentials out of the tour.** `type` steps get their test values from `--vars`; `tour.json` only carries selectors, hints, and actions.
- **A harness without frame support still works.** The player URL opens in any browser; no feature depends on a host-specific preview API.

## v0 enforcement boundary

SWARM v0 is prompt-and-validator driven. The harness instructions tell an agent to produce the envelope and relay the renderer output; `swarm validate` and `swarm tour check` prove the envelope and tour are real, and the run directory keeps them inspectable. Host hooks (blocking a final reply or commit until the rendered output and envelope match) are the next step, not part of v0.
