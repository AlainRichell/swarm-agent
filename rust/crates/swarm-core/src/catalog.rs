//! Task catalog loading from embedded TOML or a catalog directory.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde::Deserialize;
use thiserror::Error;

use crate::envelope::Status;

const BASE_TASKS: &[(&str, &str)] = &[
    (
        "bootstrap-slice",
        include_str!("../../../../catalog/tasks/bootstrap-slice.toml"),
    ),
    (
        "guided-feature",
        include_str!("../../../../catalog/tasks/guided-feature.toml"),
    ),
    (
        "change-flow",
        include_str!("../../../../catalog/tasks/change-flow.toml"),
    ),
];

#[derive(Debug, Error)]
pub enum CatalogError {
    #[error("cannot read catalog directory {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid task definition {origin}: {message}")]
    Invalid { origin: String, message: String },
    #[error("unknown task {0:?}")]
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub id: String,
    pub version: u32,
    pub title: String,
    pub when: String,
    pub origin: String,
    pub allowed_statuses: Vec<Status>,
    pub summary_max: usize,
    pub summary_item_max: usize,
    pub require_checks: bool,
    pub require_all_checks_pass: bool,
    pub required_artifacts: Vec<String>,
    pub question_required: bool,
    pub question_choices_min: usize,
    pub question_choices_max: usize,
    /// Task that follows a `needs_input` answer for this task, if any.
    pub after_input_task: Option<String>,
    pub procedure: Vec<String>,
    pub checks: Vec<String>,
    pub presentation: String,
}

impl Task {
    pub fn allows_status(&self, status: Status) -> bool {
        self.allowed_statuses.contains(&status)
    }

    pub fn allowed_status_names(&self) -> String {
        self.allowed_statuses
            .iter()
            .map(|status| status.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[derive(Debug, Deserialize)]
struct RawTask {
    id: String,
    #[serde(default)]
    version: Option<u32>,
    title: String,
    when: String,
    allowed_statuses: Vec<String>,
    #[serde(default)]
    summary_max: Option<usize>,
    #[serde(default)]
    summary_item_max: Option<usize>,
    #[serde(default)]
    require_checks: Option<bool>,
    #[serde(default)]
    require_all_checks_pass: Option<bool>,
    #[serde(default)]
    required_artifacts: Option<Vec<String>>,
    #[serde(default)]
    question_required: Option<bool>,
    #[serde(default)]
    question_choices_min: Option<usize>,
    #[serde(default)]
    question_choices_max: Option<usize>,
    #[serde(default)]
    after_input_task: Option<String>,
    #[serde(default)]
    procedure: Vec<String>,
    #[serde(default)]
    checks: Option<Vec<String>>,
    #[serde(default)]
    presentation: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Catalog {
    tasks: BTreeMap<String, Task>,
}

impl Catalog {
    pub fn base() -> Result<Self, CatalogError> {
        let mut tasks = BTreeMap::new();
        for (id, text) in BASE_TASKS {
            let task = parse_task(text, &format!("<embedded:{id}>"), Some(id))?;
            tasks.insert(task.id.clone(), task);
        }
        Ok(Self { tasks })
    }

    /// Replace the base catalog with every `*.toml` task in `<dir>/tasks`.
    pub fn from_dir(dir: &Path) -> Result<Self, CatalogError> {
        let tasks_dir = dir.join("tasks");
        let entries = std::fs::read_dir(&tasks_dir).map_err(|source| CatalogError::Io {
            path: tasks_dir.clone(),
            source,
        })?;
        let mut files: Vec<PathBuf> = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|source| CatalogError::Io {
                path: tasks_dir.clone(),
                source,
            })?;
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) == Some("toml") {
                files.push(path);
            }
        }
        files.sort();
        let mut tasks = BTreeMap::new();
        for path in files {
            let stem = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_default()
                .to_string();
            let text = std::fs::read_to_string(&path).map_err(|source| CatalogError::Io {
                path: path.clone(),
                source,
            })?;
            let task = parse_task(&text, &path.display().to_string(), Some(&stem))?;
            tasks.insert(task.id.clone(), task);
        }
        Ok(Self { tasks })
    }

    pub fn get(&self, id: &str) -> Result<&Task, CatalogError> {
        self.tasks
            .get(id)
            .ok_or_else(|| CatalogError::Unknown(id.to_string()))
    }

    pub fn contains(&self, id: &str) -> bool {
        self.tasks.contains_key(id)
    }

    pub fn list(&self) -> Vec<&Task> {
        self.tasks.values().collect()
    }

    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }
}

fn parse_task(text: &str, origin: &str, expected_id: Option<&str>) -> Result<Task, CatalogError> {
    let invalid = |message: String| CatalogError::Invalid {
        origin: origin.to_string(),
        message,
    };

    let raw: RawTask = toml::from_str(text).map_err(|error| invalid(format!("invalid TOML: {error}")))?;

    if let Some(expected) = expected_id {
        if raw.id != expected {
            return Err(invalid(format!(
                "id {:?} does not match its source name {:?}",
                raw.id, expected
            )));
        }
    }
    if !valid_id(&raw.id, 1, 48) {
        return Err(invalid(format!(
            "id {:?} must match ^[a-z][a-z0-9-]{{1,47}}$",
            raw.id
        )));
    }
    if raw.title.trim().is_empty() {
        return Err(invalid("title must not be empty".to_string()));
    }
    if raw.when.trim().is_empty() {
        return Err(invalid("when must not be empty".to_string()));
    }

    let mut allowed_statuses = Vec::new();
    for name in &raw.allowed_statuses {
        let status = Status::from_str(name)
            .map_err(|_| invalid(format!("unknown status {name:?} in allowed_statuses")))?;
        if !allowed_statuses.contains(&status) {
            allowed_statuses.push(status);
        }
    }
    if allowed_statuses.is_empty() {
        return Err(invalid("allowed_statuses must not be empty".to_string()));
    }

    let summary_max = raw.summary_max.unwrap_or(3);
    if !(1..=3).contains(&summary_max) {
        return Err(invalid("summary_max must be between 1 and 3".to_string()));
    }
    let summary_item_max = raw.summary_item_max.unwrap_or(90);
    if !(20..=90).contains(&summary_item_max) {
        return Err(invalid(
            "summary_item_max must be between 20 and 90".to_string(),
        ));
    }

    let required_artifacts = raw.required_artifacts.unwrap_or_default();
    for artifact in &required_artifacts {
        if artifact != "tour" {
            return Err(invalid(format!(
                "unsupported required artifact type {artifact:?} (v1 supports \"tour\")"
            )));
        }
    }

    let question_choices_min = raw.question_choices_min.unwrap_or(2);
    let question_choices_max = raw.question_choices_max.unwrap_or(4);
    if question_choices_min < 2 || question_choices_max > 4 || question_choices_min > question_choices_max {
        return Err(invalid(
            "question_choices range must sit inside 2-4 and be ordered".to_string(),
        ));
    }

    if raw.procedure.is_empty() {
        return Err(invalid("procedure must not be empty".to_string()));
    }

    if let Some(next) = &raw.after_input_task {
        if !valid_id(next, 1, 48) {
            return Err(invalid(format!("invalid after_input_task id {next:?}")));
        }
    }

    Ok(Task {
        id: raw.id,
        version: raw.version.unwrap_or(1),
        title: raw.title,
        when: raw.when,
        origin: origin.to_string(),
        allowed_statuses,
        summary_max,
        summary_item_max,
        require_checks: raw.require_checks.unwrap_or(false),
        require_all_checks_pass: raw.require_all_checks_pass.unwrap_or(false),
        required_artifacts,
        question_required: raw.question_required.unwrap_or(false),
        question_choices_min,
        question_choices_max,
        after_input_task: raw.after_input_task,
        procedure: raw.procedure,
        checks: raw.checks.unwrap_or_default(),
        presentation: raw.presentation.unwrap_or_default(),
    })
}

fn valid_id(text: &str, min_tail: usize, max_tail: usize) -> bool {
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_lowercase() {
        return false;
    }
    let tail: Vec<char> = chars.collect();
    if tail.len() < min_tail || tail.len() > max_tail {
        return false;
    }
    tail.iter()
        .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || *ch == '-')
}

impl FromStr for Status {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "done" => Ok(Status::Done),
            "needs_input" => Ok(Status::NeedsInput),
            "blocked" => Ok(Status::Blocked),
            _ => Err(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_catalog_has_the_three_tasks() {
        let catalog = Catalog::base().unwrap();
        let ids: Vec<&str> = catalog.list().iter().map(|task| task.id.as_str()).collect();
        assert_eq!(ids, vec!["bootstrap-slice", "change-flow", "guided-feature"]);

        let guided = catalog.get("guided-feature").unwrap();
        assert_eq!(guided.allowed_statuses, vec![Status::Done, Status::Blocked]);
        assert!(guided.require_checks);
        assert!(guided.require_all_checks_pass);
        assert_eq!(guided.required_artifacts, vec!["tour"]);
        assert_eq!(guided.summary_max, 3);

        let bootstrap = catalog.get("bootstrap-slice").unwrap();
        assert_eq!(bootstrap.allowed_statuses, vec![Status::NeedsInput]);
        assert_eq!(
            bootstrap.after_input_task.as_deref(),
            Some("guided-feature")
        );
    }

    #[test]
    fn unknown_task_is_an_error() {
        let catalog = Catalog::base().unwrap();
        assert!(matches!(catalog.get("missing"), Err(CatalogError::Unknown(_))));
    }

    #[test]
    fn loads_custom_catalog_dir() {
        let dir = tempfile::tempdir().unwrap();
        let tasks = dir.path().join("tasks");
        std::fs::create_dir_all(&tasks).unwrap();
        std::fs::write(
            tasks.join("mini.toml"),
            r#"
id = "mini"
title = "Mini task"
when = "Testing a custom catalog."
allowed_statuses = ["done"]
summary_max = 1
summary_item_max = 40
require_checks = false
procedure = ["Do the thing."]
"#,
        )
        .unwrap();
        let catalog = Catalog::from_dir(dir.path()).unwrap();
        let task = catalog.get("mini").unwrap();
        assert_eq!(task.title, "Mini task");
        assert_eq!(task.summary_max, 1);
    }

    #[test]
    fn rejects_id_mismatch_and_bad_limits() {
        let dir = tempfile::tempdir().unwrap();
        let tasks = dir.path().join("tasks");
        std::fs::create_dir_all(&tasks).unwrap();
        std::fs::write(
            tasks.join("one.toml"),
            "id = \"two\"\ntitle = \"T\"\nwhen = \"W\"\nallowed_statuses = [\"done\"]\nprocedure = [\"X.\"]\n",
        )
        .unwrap();
        let error = Catalog::from_dir(dir.path()).unwrap_err();
        assert!(error.to_string().contains("does not match"));
    }
}
