//! Project discovery, run directories and run history.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::Local;
use serde::Serialize;

use crate::catalog::Catalog;
use crate::envelope::{ArtifactType, Envelope, Status};
use crate::render::render_envelope;
use crate::tour::Tour;
use crate::validate::{load_valid_envelope, load_valid_tour};

/// Walk up from `start` looking for a SWARM project (`.swarm/` or `AGENTS.md`).
pub fn discover_project(start: &Path) -> PathBuf {
    let start = std::fs::canonicalize(start).unwrap_or_else(|_| start.to_path_buf());
    let mut cursor = start.clone();
    loop {
        if cursor.join(".swarm").is_dir() || cursor.join("AGENTS.md").is_file() {
            return cursor;
        }
        if !cursor.pop() {
            break;
        }
    }
    start
}

#[derive(Debug, Clone)]
pub struct RunRecord {
    pub id: String,
    pub dir: PathBuf,
    pub modified: SystemTime,
    pub request: String,
    pub envelope: Option<Envelope>,
    pub rendered: Option<String>,
    pub errors: Vec<String>,
    pub tour: Option<Tour>,
    pub tour_path: Option<PathBuf>,
}

impl RunRecord {
    pub fn title(&self) -> &str {
        self.envelope
            .as_ref()
            .map(|envelope| envelope.title.as_str())
            .unwrap_or(&self.id)
    }

    pub fn status(&self) -> Option<Status> {
        self.envelope.as_ref().map(|envelope| envelope.status)
    }

    pub fn task(&self) -> Option<&str> {
        self.envelope.as_ref().map(|envelope| envelope.task.as_str())
    }

    pub fn modified_secs(&self) -> u64 {
        self.modified
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct RunListEntry {
    pub id: String,
    pub dir: String,
    pub title: Option<String>,
    pub task: Option<String>,
    pub status: Option<String>,
    pub modified_unix: u64,
    pub has_tour: bool,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct RunStore {
    project: PathBuf,
}

impl RunStore {
    pub fn new(project: impl Into<PathBuf>) -> Self {
        Self {
            project: project.into(),
        }
    }

    pub fn project(&self) -> &Path {
        &self.project
    }

    pub fn swarm_dir(&self) -> PathBuf {
        self.project.join(".swarm")
    }

    pub fn runs_dir(&self) -> PathBuf {
        self.swarm_dir().join("runs")
    }

    pub fn harness_dir(&self) -> PathBuf {
        self.swarm_dir().join("harness")
    }

    pub fn ensure_dirs(&self) -> Result<(), String> {
        std::fs::create_dir_all(self.runs_dir())
            .map_err(|error| format!("cannot create {}: {error}", self.runs_dir().display()))?;
        std::fs::create_dir_all(self.harness_dir().join("sessions"))
            .map_err(|error| format!("cannot create harness dir: {error}"))?;
        std::fs::create_dir_all(self.harness_dir().join("turns"))
            .map_err(|error| format!("cannot create harness turns dir: {error}"))?;
        Ok(())
    }

    /// Create `.swarm/runs/<YYYYMMDD-HHMMSS>-<task>[/-N]` with `request.md`.
    pub fn create_run(&self, task_id: &str, request: &str) -> Result<(String, PathBuf), String> {
        self.ensure_dirs()?;
        let stamp = Local::now().format("%Y%m%d-%H%M%S");
        let base = format!("{stamp}-{task_id}");
        let mut id = base.clone();
        let mut dir = self.runs_dir().join(&id);
        let mut suffix = 2;
        while dir.exists() {
            id = format!("{base}-{suffix}");
            dir = self.runs_dir().join(&id);
            suffix += 1;
        }
        std::fs::create_dir_all(&dir)
            .map_err(|error| format!("cannot create run directory {}: {error}", dir.display()))?;
        let request_text = if request.ends_with('\n') {
            request.to_string()
        } else {
            format!("{request}\n")
        };
        std::fs::write(dir.join("request.md"), request_text)
            .map_err(|error| format!("cannot write request.md: {error}"))?;
        Ok((id, dir))
    }

    pub fn load(&self, id: &str, catalog: &Catalog) -> Result<RunRecord, String> {
        let dir = self.runs_dir().join(id);
        if !dir.is_dir() {
            return Err(format!("run {id:?} not found in {}", self.runs_dir().display()));
        }
        self.load_dir(id.to_string(), dir, catalog)
    }

    fn load_dir(&self, id: String, dir: PathBuf, catalog: &Catalog) -> Result<RunRecord, String> {
        let modified = std::fs::metadata(&dir)
            .and_then(|meta| meta.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        let request = std::fs::read_to_string(dir.join("request.md")).unwrap_or_default();
        let envelope_path = dir.join("envelope.json");

        let mut envelope = None;
        let mut rendered = None;
        let mut errors = Vec::new();
        let mut tour = None;
        let mut tour_path = None;

        if !envelope_path.is_file() {
            errors.push(format!("missing envelope.json in {}", dir.display()));
        } else {
            match load_valid_envelope(&envelope_path, catalog) {
                Ok(valid) => {
                    rendered = Some(render_envelope(&valid));
                    if let Some(artifact) = valid
                        .artifacts
                        .iter()
                        .find(|artifact| artifact.kind == ArtifactType::Tour)
                    {
                        let path = dir.join(&artifact.path);
                        if let Ok(loaded) = load_valid_tour(&path) {
                            tour_path = Some(path);
                            tour = Some(loaded);
                        }
                    }
                    envelope = Some(valid);
                }
                Err(list) => errors.extend(list),
            }
        }

        Ok(RunRecord {
            id,
            dir,
            modified,
            request,
            envelope,
            rendered,
            errors,
            tour,
            tour_path,
        })
    }

    pub fn list_records(&self, catalog: &Catalog) -> Vec<RunRecord> {
        let mut records = Vec::new();
        let Ok(entries) = std::fs::read_dir(self.runs_dir()) else {
            return records;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            if let Ok(record) = self.load_dir(name.to_string(), path, catalog) {
                records.push(record);
            }
        }
        records.sort_by(|left, right| {
            right
                .modified
                .cmp(&left.modified)
                .then_with(|| right.id.cmp(&left.id))
        });
        records
    }

    pub fn list(&self, catalog: &Catalog) -> Vec<RunListEntry> {
        self.list_records(catalog)
            .into_iter()
            .map(|record| {
                let modified_unix = record.modified_secs();
                RunListEntry {
                    id: record.id,
                    dir: record.dir.display().to_string(),
                    title: record.envelope.as_ref().map(|envelope| envelope.title.clone()),
                    task: record.envelope.as_ref().map(|envelope| envelope.task.clone()),
                    status: record
                        .envelope
                        .as_ref()
                        .map(|envelope| envelope.status.as_str().to_string()),
                    modified_unix,
                    has_tour: record.tour.is_some(),
                    errors: record.errors,
                }
            })
            .collect()
    }
}

/// Remove a time prefix for compact UI labels (`20261220-shop-admin` or
/// `20261220-214512-guided-feature` → `shop-admin` / `guided-feature`).
pub fn short_run_label(id: &str) -> String {
    let Some((first, rest)) = id.split_once('-') else {
        return id.to_string();
    };
    let date_ok = first.len() == 8 && first.chars().all(|ch| ch.is_ascii_digit());
    if !date_ok || rest.is_empty() {
        return id.to_string();
    }
    let (maybe_time, after) = match rest.split_once('-') {
        Some((left, right)) => (left, Some(right)),
        None => (rest, None),
    };
    let time_ok = maybe_time.len() == 6 && maybe_time.chars().all(|ch| ch.is_ascii_digit());
    if time_ok {
        match after {
            Some(label) if !label.is_empty() => label.to_string(),
            _ => rest.to_string(),
        }
    } else {
        rest.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::envelope::Status;

    fn demo_run_dir() -> PathBuf {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../..")
            .join(".swarm/runs/20261220-shop-admin");
        std::fs::canonicalize(&path).unwrap_or(path)
    }

    #[test]
    fn loads_the_demo_run() {
        let catalog = Catalog::base().unwrap();
        let dir = demo_run_dir();
        let project = dir.join("../../..");
        let store = RunStore::new(project);
        let record = store.load("20261220-shop-admin", &catalog).unwrap();
        assert!(record.errors.is_empty(), "{:?}", record.errors);
        let envelope = record.envelope.unwrap();
        assert_eq!(envelope.status, Status::Done);
        assert_eq!(envelope.title, "Catalog and admin access");
        assert!(record.rendered.as_ref().unwrap().starts_with("**Done — Catalog and admin access**"));
        let tour = record.tour.expect("demo run has a tour");
        assert_eq!(tour.id, "admin-access");
        assert_eq!(tour.steps.len(), 5);
        assert_eq!(record.tour_path.unwrap(), dir.join("tour.json"));
    }

    #[test]
    fn lists_runs_and_short_labels() {
        let catalog = Catalog::base().unwrap();
        let dir = demo_run_dir();
        let store = RunStore::new(dir.join("../../.."));
        let records = store.list_records(&catalog);
        assert!(records.iter().any(|record| record.id == "20261220-shop-admin"));
        assert_eq!(short_run_label("20261220-shop-admin"), "shop-admin");
        assert_eq!(short_run_label("20261220-214512-guided-feature"), "guided-feature");
        assert_eq!(short_run_label("my-run"), "my-run");
    }
}
