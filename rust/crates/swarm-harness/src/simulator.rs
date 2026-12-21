//! Deterministic demo provider. It never invents real test results: its check
//! entry is explicitly named and described as a simulator fixture.

use std::path::Path;
use std::thread::sleep;
use std::time::Duration;

use serde_json::json;

pub const DEMO_TOUR_JSON: &str =
    include_str!("../../../../.swarm/runs/20261220-shop-admin/tour.json");

const STEP_MS: u64 = 150;
const WORK_MS: u64 = 520;

pub fn run(task_id: &str, run_dir: &Path, emit: &mut dyn FnMut(&str)) -> Result<(), String> {
    let scale = std::env::var("SWARM_SIM_DELAY")
        .ok()
        .and_then(|value| value.parse::<f32>().ok())
        .unwrap_or(1.0)
        .clamp(0.1, 30.0);
    emit(&format!("simulator: task={task_id} · fixture mode (x{scale:.1})"));
    sleep(Duration::from_millis((STEP_MS as f32 * scale) as u64));
    emit("simulator: reading catalog task procedure");

    match task_id {
        "bootstrap-slice" => {
            sleep(Duration::from_millis((WORK_MS as f32 * scale) as u64));
            emit("simulator: drafting one scoping question (no plan)");
            let envelope = json!({
                "version": "1",
                "task": "bootstrap-slice",
                "status": "needs_input",
                "title": "Shop slice",
                "summary": ["Ready to scope the first slice."],
                "question": {
                    "text": "Where should we start?",
                    "choices": ["Product catalog", "Admin access", "Checkout flow"]
                }
            });
            write_json(&run_dir.join("envelope.json"), &envelope)?;
        }
        "guided-feature" => {
            sleep(Duration::from_millis((WORK_MS as f32 * scale) as u64));
            emit("simulator: writing fixture envelope and embedding the demo tour");
            std::fs::write(run_dir.join("tour.json"), DEMO_TOUR_JSON)
                .map_err(|error| format!("cannot write tour.json: {error}"))?;
            let envelope = json!({
                "version": "1",
                "task": "guided-feature",
                "status": "done",
                "title": "Catalog and admin access",
                "summary": [
                    "Product catalog served from SQLite",
                    "Admin sign-in unlocks product add and remove"
                ],
                "changes": [
                    {"path": "demo/db.py", "what": "SQLite catalog and admin seed"},
                    {"path": "demo/app.py", "what": "Session login and product management"},
                    {"path": "demo/views.py", "what": "Catalog, sign-in and admin views"}
                ],
                "checks": [{
                    "name": "simulator-fixture",
                    "result": "pass",
                    "detail": "canned demo output; no real checks were run"
                }],
                "artifacts": [
                    {"type": "tour", "path": "tour.json", "label": "Admin access"}
                ]
            });
            write_json(&run_dir.join("envelope.json"), &envelope)?;
        }
        "change-flow" => {
            sleep(Duration::from_millis((WORK_MS as f32 * scale) as u64));
            emit("simulator: writing fixture envelope (flow change)");
            let envelope = json!({
                "version": "1",
                "task": "change-flow",
                "status": "done",
                "title": "Flow updated",
                "summary": ["Orders now reserve stock before payment."],
                "checks": [{
                    "name": "simulator-fixture",
                    "result": "pass",
                    "detail": "canned demo output; no real checks were run"
                }]
            });
            write_json(&run_dir.join("envelope.json"), &envelope)?;
        }
        other => {
            return Err(format!("simulator has no fixture for task {other:?}"));
        }
    }

    sleep(Duration::from_millis((STEP_MS as f32 * scale) as u64));
    emit("simulator: envelope written; handing back to the harness");
    Ok(())
}

fn write_json(path: &Path, value: &serde_json::Value) -> Result<(), String> {
    let mut text = serde_json::to_string_pretty(value)
        .map_err(|error| format!("cannot serialize fixture: {error}"))?;
    text.push('\n');
    std::fs::write(path, text).map_err(|error| format!("cannot write {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use swarm_core::{load_valid_envelope, load_valid_tour, Catalog};

    #[test]
    fn guided_feature_fixture_is_valid() {
        let dir = tempfile::tempdir().unwrap();
        let mut lines = Vec::new();
        run("guided-feature", dir.path(), &mut |line| lines.push(line.to_string())).unwrap();
        assert!(!lines.is_empty());
        let catalog = Catalog::base().unwrap();
        let envelope = load_valid_envelope(&dir.path().join("envelope.json"), &catalog)
            .expect("fixture envelope must validate");
        assert_eq!(envelope.title, "Catalog and admin access");
        assert_eq!(envelope.checks[0].name, "simulator-fixture");
        let tour = load_valid_tour(&dir.path().join("tour.json")).unwrap();
        assert_eq!(tour.steps.len(), 5);
    }

    #[test]
    fn bootstrap_fixture_asks_one_question() {
        let dir = tempfile::tempdir().unwrap();
        run("bootstrap-slice", dir.path(), &mut |_| {}).unwrap();
        let catalog = Catalog::base().unwrap();
        let envelope = load_valid_envelope(&dir.path().join("envelope.json"), &catalog).unwrap();
        assert_eq!(envelope.question.unwrap().choices.len(), 3);
    }
}
