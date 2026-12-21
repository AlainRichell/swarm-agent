//! Envelope and tour validation: embedded JSON Schemas plus catalog task rules.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::catalog::Catalog;
use crate::envelope::{Artifact, ArtifactType, CheckResult, Envelope, Status};
use crate::schema;
use crate::tour::Tour;
use crate::url::parse_url;

const ENVELOPE_SCHEMA: &str = include_str!("../../../../schema/envelope.v1.schema.json");
const TOUR_SCHEMA: &str = include_str!("../../../../schema/tour.v1.schema.json");

fn schema_value(text: &str) -> Value {
    serde_json::from_str(text).expect("embedded schema must be valid JSON")
}

pub fn read_json_file(path: &Path) -> Result<Value, String> {
    if !path.is_file() {
        return Err(format!("file not found: {}", path.display()));
    }
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("{}: cannot read: {error}", path.display()))?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| format!("{}: invalid JSON: {error}", path.display()))?;
    if !value.is_object() {
        return Err(format!("{}: top-level value must be an object", path.display()));
    }
    Ok(value)
}

pub fn validate_tour_document(value: &Value) -> Vec<String> {
    let schema = schema_value(TOUR_SCHEMA);
    let mut errors = schema::validate(value, &schema);
    if !errors.is_empty() {
        return errors;
    }

    let tour: Tour = match serde_json::from_value(value.clone()) {
        Ok(tour) => tour,
        Err(error) => return vec![format!("$: {error}")],
    };

    match parse_url(&tour.start) {
        Ok(url) => {
            if !url.is_local() {
                errors.push(format!(
                    "$.start: the SWARM player only proxies local apps (localhost, 127.0.0.1, ::1); got {:?}",
                    if url.host.is_empty() { &tour.start } else { &url.host }
                ));
            }
            if url.path.starts_with("/__swarm") {
                errors.push("$.start: paths under /__swarm are reserved for the player".to_string());
            }
        }
        Err(error) => errors.push(format!("$.start: invalid URL: {error}")),
    }

    let mut seen_ids: HashSet<&str> = HashSet::new();
    for (index, step) in tour.steps.iter().enumerate() {
        if step.target.trim().is_empty() {
            errors.push(format!("$.steps[{index}].target: must not be blank"));
        }
        if step.hint.trim().is_empty() {
            errors.push(format!("$.steps[{index}].hint: must not be blank"));
        }
        if let Some(id) = &step.id {
            if !seen_ids.insert(id.as_str()) {
                errors.push(format!(
                    "$.steps[{index}].id: duplicate step id {id:?}"
                ));
            }
        }
    }
    errors
}

pub fn validate_tour_file(path: &Path) -> Vec<String> {
    match read_json_file(path) {
        Ok(value) => validate_tour_document(&value),
        Err(error) => vec![error],
    }
}

pub fn load_valid_tour(path: &Path) -> Result<Tour, Vec<String>> {
    let value = read_json_file(path).map_err(|error| vec![error])?;
    let errors = validate_tour_document(&value);
    if !errors.is_empty() {
        return Err(errors);
    }
    serde_json::from_value(value).map_err(|error| vec![format!("$: {error}")])
}

fn artifact_errors(base_dir: &Path, artifact: &Artifact, index: usize) -> Vec<String> {
    let mut errors = Vec::new();
    let relative = &artifact.path;
    if Path::new(relative).is_absolute() {
        return vec![format!(
            "$.artifacts[{index}].path: must stay inside the run directory ({})",
            base_dir.display()
        )];
    }
    let base = std::fs::canonicalize(base_dir).unwrap_or_else(|_| base_dir.to_path_buf());
    let joined = base.join(relative);
    let candidate = match std::fs::canonicalize(&joined) {
        Ok(candidate) => candidate,
        Err(_) => {
            return vec![format!(
                "$.artifacts[{index}].path: file not found: {}",
                joined.display()
            )];
        }
    };
    if !candidate.starts_with(&base) {
        return vec![format!(
            "$.artifacts[{index}].path: must stay inside the run directory ({})",
            base.display()
        )];
    }
    if !candidate.is_file() {
        return vec![format!(
            "$.artifacts[{index}].path: file not found: {}",
            candidate.display()
        )];
    }

    if artifact.kind == ArtifactType::Tour {
        match read_json_file(&candidate) {
            Ok(tour_value) => {
                for error in validate_tour_document(&tour_value) {
                    errors.push(format!(
                        "$.artifacts[{index}] (tour {relative}): {error}"
                    ));
                }
            }
            Err(error) => errors.push(format!(
                "$.artifacts[{index}] (tour {relative}): {error}"
            )),
        }
    }
    errors
}

pub fn validate_envelope_document(value: &Value, base_dir: &Path, catalog: &Catalog) -> Vec<String> {
    let schema = schema_value(ENVELOPE_SCHEMA);
    let mut errors = schema::validate(value, &schema);
    if !errors.is_empty() {
        return errors;
    }

    let envelope: Envelope = match serde_json::from_value(value.clone()) {
        Ok(envelope) => envelope,
        Err(error) => return vec![format!("$: {error}")],
    };

    let task = match catalog.get(&envelope.task) {
        Ok(task) => task,
        Err(error) => return vec![format!("$.task: {error}")],
    };

    let status = envelope.status;
    if !task.allows_status(status) {
        errors.push(format!(
            "$.status: task {:?} allows {}; got {:?}",
            task.id,
            task.allowed_status_names(),
            status.as_str()
        ));
    }

    if envelope.summary.len() > task.summary_max {
        errors.push(format!(
            "$.summary: task {:?} allows at most {} item(s); got {}",
            task.id,
            task.summary_max,
            envelope.summary.len()
        ));
    }
    for (index, item) in envelope.summary.iter().enumerate() {
        if item.chars().count() > task.summary_item_max {
            errors.push(format!(
                "$.summary[{index}]: task {:?} allows at most {} characters; got {}",
                task.id,
                task.summary_item_max,
                item.chars().count()
            ));
        }
    }

    if status == Status::NeedsInput {
        if task.question_required && envelope.question.is_none() {
            errors.push("$.question: status needs_input requires a question".to_string());
        }
    } else if envelope.question.is_some() {
        errors.push("$.question: only allowed when status is needs_input".to_string());
    }

    if let Some(question) = &envelope.question {
        let count = question.choices.len();
        if count < task.question_choices_min || count > task.question_choices_max {
            errors.push(format!(
                "$.question.choices: task {:?} allows {}-{} choices; got {count}",
                task.id, task.question_choices_min, task.question_choices_max
            ));
        }
        let unique: HashSet<&String> = question.choices.iter().collect();
        if unique.len() != count {
            errors.push("$.question.choices: choices must be unique".to_string());
        }
    }

    if status == Status::Done {
        if task.require_checks && envelope.checks.is_empty() {
            errors.push(format!(
                "$.checks: task {:?} requires at least one check before status done",
                task.id
            ));
        }
        if task.require_all_checks_pass {
            for (index, check) in envelope.checks.iter().enumerate() {
                if check.result != CheckResult::Pass {
                    errors.push(format!(
                        "$.checks[{index}]: {:?} has result {:?}; task requires every check to pass for status done",
                        check.name,
                        check.result.as_str()
                    ));
                }
            }
        }
        for required in &task.required_artifacts {
            let present = envelope
                .artifacts
                .iter()
                .any(|artifact| artifact.kind.as_str() == required);
            if !present {
                errors.push(format!(
                    "$.artifacts: task {:?} requires a {required:?} artifact for status done",
                    task.id
                ));
            }
        }
    }

    for (index, artifact) in envelope.artifacts.iter().enumerate() {
        errors.extend(artifact_errors(base_dir, artifact, index));
    }

    errors
}

pub fn validate_envelope_file(path: &Path, catalog: &Catalog) -> Vec<String> {
    let value = match read_json_file(path) {
        Ok(value) => value,
        Err(error) => return vec![error],
    };
    let base_dir = path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    validate_envelope_document(&value, &base_dir, catalog)
}

pub fn load_valid_envelope(path: &Path, catalog: &Catalog) -> Result<Envelope, Vec<String>> {
    let value = read_json_file(path).map_err(|error| vec![error])?;
    let base_dir = path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let errors = validate_envelope_document(&value, &base_dir, catalog);
    if !errors.is_empty() {
        return Err(errors);
    }
    serde_json::from_value(value).map_err(|error| vec![format!("$: {error}")])
}

/// Semantic tour check reused by the harness when a run reports a tour artifact.
pub fn validate_tour_artifact_in_run(
    run_dir: &Path,
    relative: &str,
) -> Result<Tour, Vec<String>> {
    let candidate = run_dir.join(relative);
    load_valid_tour(&candidate)
        .map_err(|errors| errors.into_iter().map(|error| format!("{relative}: {error}")).collect())
}
