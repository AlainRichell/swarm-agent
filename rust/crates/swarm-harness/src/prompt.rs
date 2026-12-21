//! Prompt construction for agent providers. The catalog task is the source of
//! truth; the prompt restates the task rules and the exact file contract.

use std::path::Path;

use swarm_core::Task;

pub struct PromptInput<'a> {
    pub task: &'a Task,
    pub project: &'a Path,
    pub run_id: &'a str,
    pub run_dir: &'a Path,
    pub request: &'a str,
    pub context: Option<&'a str>,
}

pub fn build_prompt(input: &PromptInput<'_>) -> String {
    let task = input.task;
    let statuses = task
        .allowed_statuses
        .iter()
        .map(|status| format!("\"{}\"", status.as_str()))
        .collect::<Vec<_>>()
        .join(", ");

    let mut out = String::new();
    out.push_str("You are executing a SWARM task inside a real project. Do the work, write the run artifacts, and stop. Do not write the user-facing reply: the harness validates `envelope.json` and renders it.\n\n");
    out.push_str(&format!("# TASK {} — {}\n", task.id, task.title));
    out.push_str(&format!("When this task applies: {}\n\n", task.when));

    out.push_str("## Run location\n");
    out.push_str(&format!(
        "- Project root (also the working directory): {}\n",
        input.project.display()
    ));
    out.push_str(&format!(
        "- Run directory: {}\n",
        input.run_dir.display()
    ));
    out.push_str(&format!("- Run id: {}\n", input.run_id));
    out.push_str("- Write `envelope.json` directly inside the run directory. Artifact paths are resolved from there and must stay inside it. `request.md` is already present.\n\n");

    out.push_str("## Rules the harness enforces\n");
    out.push_str(&format!("- Allowed statuses: {statuses}.\n"));
    out.push_str(&format!(
        "- `title`: 1-60 characters. `summary`: 1 to {} bullet(s), each at most {} characters.\n",
        task.summary_max, task.summary_item_max
    ));
    if task.require_checks {
        out.push_str("- For status \"done\", at least one check is required.\n");
    }
    if task.require_all_checks_pass {
        out.push_str("- For status \"done\", every check must have result \"pass\".\n");
    }
    for artifact in &task.required_artifacts {
        out.push_str(&format!(
            "- For status \"done\", the run must contain a valid \"{artifact}\" artifact.\n"
        ));
    }
    if task.question_required {
        out.push_str(&format!(
            "- For status \"needs_input\", a `question` is required with {}-{} unique choices.\n",
            task.question_choices_min, task.question_choices_max
        ));
    }
    out.push_str("- `question` is only allowed when status is \"needs_input\".\n");
    out.push_str("- Unknown fields are rejected. The envelope `task` must be \"");
    out.push_str(&task.id);
    out.push_str("\".\n\n");

    out.push_str("## Envelope contract (exact fields, version \"1\")\n");
    out.push_str("```json\n");
    out.push_str("{\n");
    out.push_str("  \"version\": \"1\",\n");
    out.push_str(&format!("  \"task\": \"{}\",\n", task.id));
    out.push_str("  \"status\": \"done\" | \"needs_input\" | \"blocked\",\n");
    out.push_str("  \"title\": \"short outcome title\",\n");
    out.push_str("  \"summary\": [\"short fact\", \"...\"],\n");
    out.push_str("  \"changes\": [{\"path\": \"relative/file\", \"what\": \"what changed\"}],\n");
    out.push_str("  \"checks\": [{\"name\": \"check-name\", \"result\": \"pass\" | \"fail\" | \"skipped\", \"detail\": \"optional\"}],\n");
    out.push_str("  \"artifacts\": [{\"type\": \"tour\", \"path\": \"tour.json\", \"label\": \"optional\"}],\n");
    out.push_str("  \"question\": {\"text\": \"one question\", \"choices\": [\"2 to 4 unique choices\"]}\n");
    out.push_str("}\n```\n");
    out.push_str("- `changes`, `checks`, `artifacts`, `question` are optional; omit them when empty.\n");
    out.push_str("- `changes`: at most 20 entries, each path at most 160 chars and what at most 90 chars.\n");
    out.push_str("- `checks`: each name at most 40 chars, detail at most 160 chars. Record only checks you actually ran.\n");
    out.push_str("- `artifacts`: at most 5 entries; `path` is relative to the run directory.\n");
    out.push_str("- Never add a free-form text field. If information does not fit these fields, it is not part of the envelope.\n\n");

    if task.required_artifacts.iter().any(|item| item == "tour") {
        out.push_str("## Tour contract (required artifact type \"tour\")\n");
        out.push_str("The tour file must be valid JSON matching this shape:\n");
        out.push_str("```json\n");
        out.push_str("{\n  \"version\": \"1\",\n  \"id\": \"lowercase-id\",\n  \"title\": \"short title\",\n  \"start\": \"http://127.0.0.1:<port>/\",\n  \"steps\": [\n    {\"id\": \"optional-step-id\", \"target\": \"stable CSS selector\", \"hint\": \"short instruction\", \"expect\": \"click\" | \"type\" | \"observe\"}\n  ]\n}\n```\n");
        out.push_str("- 1-20 steps; unique optional step ids; `hint` at most 140 chars; `start` must point at a local host.\n");
        out.push_str("- `click`: advances when the target is clicked. `type`: the user fills the field and presses Next. `observe`: read, then Next.\n");
        out.push_str("- Each `target` must match a visible element when its step becomes active; later steps may live on pages reached by earlier clicks.\n");
        out.push_str("- Use stable selectors, not layout-dependent positions. Keep credentials out of tour data.\n\n");
    }

    out.push_str("## Procedure\n");
    for (index, step) in task.procedure.iter().enumerate() {
        out.push_str(&format!("{}. {}\n", index + 1, step));
    }
    out.push('\n');

    if !task.checks.is_empty() {
        out.push_str("## Checks to run and record\n");
        for check in &task.checks {
            out.push_str(&format!("- {check}\n"));
        }
        out.push('\n');
    }

    if !task.presentation.is_empty() {
        out.push_str("## Presentation contract\n");
        out.push_str(&task.presentation);
        out.push_str("\n\n");
    }

    if let Some(context) = input.context {
        out.push_str("## Session context\n");
        out.push_str(context.trim());
        out.push_str("\n\n");
    }

    out.push_str("## Request\n");
    out.push_str(input.request.trim());
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use swarm_core::Catalog;

    #[test]
    fn prompt_carries_task_rules_and_contract() {
        let catalog = Catalog::base().unwrap();
        let task = catalog.get("guided-feature").unwrap();
        let project = PathBuf::from("C:/work/demo");
        let run_dir = project.join(".swarm/runs/20260101-120000-guided-feature");
        let prompt = build_prompt(&PromptInput {
            task,
            project: &project,
            run_id: "20260101-120000-guided-feature",
            run_dir: &run_dir,
            request: "Let users manage products.",
            context: None,
        });
        assert!(prompt.contains("# TASK guided-feature — Guided feature"));
        assert!(prompt.contains("every check must have result \"pass\""));
        assert!(prompt.contains("Tour contract"));
        assert!(prompt.contains("Run directory:"));
        assert!(prompt.contains("Let users manage products."));
        assert!(prompt.contains("Unknown fields are rejected"));
        assert!(!prompt.contains("## Session context"));
    }

    #[test]
    fn prompt_includes_follow_up_context() {
        let catalog = Catalog::base().unwrap();
        let task = catalog.get("guided-feature").unwrap();
        let prompt = build_prompt(&PromptInput {
            task,
            project: Path::new("C:/work/demo"),
            run_id: "r2",
            run_dir: Path::new("C:/work/demo/.swarm/runs/r2"),
            request: "User chose option 1: \"Product catalog\"",
            context: Some("This is a follow-up turn. Original request: I want a shop."),
        });
        assert!(prompt.contains("## Session context"));
        assert!(prompt.contains("I want a shop."));
        assert!(prompt.contains("User chose option 1"));
    }
}
