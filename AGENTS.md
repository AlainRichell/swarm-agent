# SWARM agent contract

Read this file before acting in a repository that uses SWARM. It defines how a request becomes a SWARM run.

Commands below use `swarm`. Inside this repository, run `python -m swarm ...` (or `./bin/swarm ...` in bash, `bin\swarm.cmd ...` in cmd) from the repository root.

## The loop

1. **Pick the task.** Run `swarm catalog list` and `swarm catalog show <task>`.
   - `bootstrap-slice`: start a product with one question. Never write a plan.
   - `guided-feature`: ship a user-visible slice plus a guided `tour`.
   - `change-flow`: change existing logic without a new UI flow.

   The catalog task is the source of truth for allowed statuses, summary limits, required checks, required artifacts, and procedure.

2. **Do the work.** Follow the task's procedure exactly. The catalog defines what must be implemented, tested, and shown.

3. **Write the run** into `.swarm/runs/<run-id>/`:
   - `request.md`: the user's request in one or two lines.
   - `envelope.json`: the only response contract (`schema/envelope.v1.schema.json`).
   - `tour.json` when the task requires a tour (`schema/tour.v1.schema.json`).

4. **Validate everything with real commands.**
   - `swarm validate envelope .swarm/runs/<run-id>/envelope.json`
   - `swarm validate tour .swarm/runs/<run-id>/tour.json`
   - Start the app, then run `swarm tour check .swarm/runs/<run-id>/tour.json --vars <vars.json>`.
   - When the overlay is part of the delivery: start `swarm serve --tour .swarm/runs/<run-id>/tour.json` and run `swarm tour check ... --proxy http://127.0.0.1:7777/`.

5. **Render and reply.** Run `swarm render .swarm/runs/<run-id>/envelope.json`. Your entire final message is that stdout. Do not add prose, do not restate the request, do not add follow-ups that the envelope does not contain.

6. **Blocked is a valid ending.** Use `status: "blocked"`, put the blocker in `summary`, record failing checks, and still render. Never ship a `done` envelope with failing or missing required checks.

## Hard rules

- The envelope is the only report. No free-form paragraphs, no fields outside the schema, no TODOs.
- Do not claim a check you did not run. Record the real command and its real result.
- A `guided-feature` run is not done until its tour passes `swarm tour check` and, for interactive delivery, the `--proxy` check.
- Use stable CSS selectors for tour targets. Invalid tours are rejected before delivery.
- Put test input values for `type` steps in a vars JSON keyed by step `id`. Keep credentials out of `tour.json`.
- `bootstrap-slice` must ask exactly one question with 2-4 choices and must not implement anything in that run.
- Keep artifacts inside `.swarm/runs/<run-id>/`. Artifact paths are relative to the envelope and must stay inside the run directory.
- Never edit a base catalog task to fit one request. Add a task file, or use a separate catalog directory with `--catalog`.
- If a harness preview is available, show the player URL. The tour is the tutorial; the envelope stays short.

## Task selection quick guide

| User asks | Task |
|---|---|
| "Let's build X" with no first step agreed | `bootstrap-slice` |
| A visible feature or slice that needs a guided walkthrough | `guided-feature` |
| A behavior or logic change with no new UI flow | `change-flow` |

If none fits, stop and say so in one sentence. Do not invent a task id; propose a new catalog task instead.
