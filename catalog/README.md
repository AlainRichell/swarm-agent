# SWARM task catalog

A task is a TOML file at `catalog/tasks/<id>.toml`. The file name must match the `id` field. The catalog is read by agents (for procedure and presentation) and by `swarm validate` (for enforced rules).

## Fields

| Field | Required | Used by validator | Meaning |
|---|---|---|---|
| `id` | yes | yes | Task id; must match the file name. |
| `version` | no (default 1) | — | Task revision. |
| `title` | yes | — | Human label. |
| `when` | yes | — | One-line trigger that tells an agent when to pick this task. |
| `allowed_statuses` | yes | yes | Subset of `done`, `needs_input`, `blocked`. |
| `summary_max` | no (default 3) | yes | Maximum summary bullets (1–3). |
| `summary_item_max` | no (default 90) | yes | Maximum characters per bullet (20–90). |
| `require_checks` | no (default false) | yes | `done` needs at least one check. |
| `require_all_checks_pass` | no (default false) | yes | Every check must be `pass` for `done`. |
| `required_artifacts` | no (default `[]`) | yes | Artifact types that must be present and valid for `done`. v0 supports `tour`. |
| `question_required` | no (default false) | yes | When a status is `needs_input`, a `question` is mandatory. |
| `question_choices_min` / `question_choices_max` | no (default 2 / 4) | yes | Allowed number of choices, inside the schema range 2–4. |
| `after_input_task` | no | Rust harness | Task id used to continue the session after a `needs_input` turn. |
| `procedure` | yes | — | Ordered steps the agent must follow. |
| `checks` | no | — | Checks the agent must run and record. |
| `presentation` | no | — | How the rendered reply should read. |

The validator enforces the task rules together with `schema/envelope.v1.schema.json`; descriptive fields (`when`, `procedure`, `checks`, `presentation`) are the instructions the agent reads.

## Base tasks

- **`bootstrap-slice`** — start a product with one question. Allowed status: `needs_input`. One summary bullet, 2–4 choices (question required). No checks, no artifacts, no implementation. `after_input_task = "guided-feature"` continues the session once the user picks a choice.
- **`guided-feature`** — ship a visible slice plus a tour. Allowed statuses: `done`, `blocked`. At least one check, all must pass for `done`; a valid `tour` artifact is required for `done`, at most 3 bullets.
- **`change-flow`** — change existing logic without a new UI flow. Allowed statuses: `done`, `blocked`. At least one check, all must pass for `done`; at most 2 bullets; no artifact required.

Base tasks are versioned with SWARM. Do not edit them to fit a single request; add a task or use a separate catalog.

## Adding a task

1. Create `catalog/tasks/<id>.toml` (or a new directory `<my-catalog>/tasks/<id>.toml`).
2. Fill the fields above. Keep `procedure` imperative and concrete; list the checks you expect in `checks`.
3. Confirm it loads:

   ```bash
   swarm catalog show <id> --catalog <catalog-dir>
   ```

4. Give agents the catalog location when validating or rendering:

   ```bash
   swarm validate envelope .swarm/runs/<run-id>/envelope.json --catalog <catalog-dir>
   swarm render .swarm/runs/<run-id>/envelope.json --catalog <catalog-dir>
   ```

   `SWARM_CATALOG` in the environment also overrides the default catalog directory.

A task file with an unknown status, an id that disagrees with its file name, an empty `procedure`, or out-of-range limits is rejected by the loader before any envelope reaches the renderer.
