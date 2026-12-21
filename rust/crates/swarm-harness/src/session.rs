//! Persistent interactive session records under `.swarm/harness/sessions/`.

use std::path::{Path, PathBuf};

use chrono::Local;
use serde::{Deserialize, Serialize};

use swarm_core::{Question, Status};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnStatus {
    Running,
    NeedsInput,
    Done,
    Blocked,
    Failed,
}

impl TurnStatus {
    pub fn label(self) -> &'static str {
        match self {
            TurnStatus::Running => "RUNNING",
            TurnStatus::NeedsInput => "NEEDS INPUT",
            TurnStatus::Done => "DONE",
            TurnStatus::Blocked => "BLOCKED",
            TurnStatus::Failed => "FAILED",
        }
    }

    pub fn from_envelope_status(status: Status) -> Self {
        match status {
            Status::Done => TurnStatus::Done,
            Status::NeedsInput => TurnStatus::NeedsInput,
            Status::Blocked => TurnStatus::Blocked,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    Running,
    AwaitingInput,
    Completed,
    Blocked,
    Failed,
}

impl SessionState {
    pub fn label(self) -> &'static str {
        match self {
            SessionState::Running => "RUNNING",
            SessionState::AwaitingInput => "AWAITING INPUT",
            SessionState::Completed => "COMPLETED",
            SessionState::Blocked => "BLOCKED",
            SessionState::Failed => "FAILED",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            SessionState::Completed | SessionState::Blocked | SessionState::Failed
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TurnRecord {
    pub run_id: String,
    pub task: String,
    pub provider: String,
    pub request: String,
    pub status: TurnStatus,
    pub started_at: String,
    #[serde(default)]
    pub finished_at: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub errors: Vec<String>,
}

impl TurnRecord {
    pub fn new(run_id: &str, task: &str, provider: &str, request: &str) -> Self {
        Self {
            run_id: run_id.to_string(),
            task: task.to_string(),
            provider: provider.to_string(),
            request: request.to_string(),
            status: TurnStatus::Running,
            started_at: now_string(),
            finished_at: None,
            title: None,
            errors: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub original_request: String,
    pub project: String,
    pub provider: String,
    pub state: SessionState,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub turns: Vec<TurnRecord>,
    #[serde(default)]
    pub pending_question: Option<Question>,
    #[serde(default)]
    pub pending_next_task: Option<String>,
    #[serde(default)]
    pub pending_run_id: Option<String>,
    #[serde(default)]
    pub last_run_id: Option<String>,
}

impl Session {
    pub fn new(
        id: &str,
        provider: &str,
        project: &Path,
        original_request: &str,
        run_id: &str,
        task: &str,
    ) -> Self {
        let now = now_string();
        let title = title_from_request(original_request);
        let mut session = Self {
            id: id.to_string(),
            title,
            original_request: original_request.to_string(),
            project: project.display().to_string(),
            provider: provider.to_string(),
            state: SessionState::Running,
            created_at: now.clone(),
            updated_at: now,
            turns: Vec::new(),
            pending_question: None,
            pending_next_task: None,
            pending_run_id: None,
            last_run_id: Some(run_id.to_string()),
        };
        session.turns.push(TurnRecord::new(run_id, task, provider, original_request));
        session
    }

    pub fn sessions_dir(harness_dir: &Path) -> PathBuf {
        harness_dir.join("sessions")
    }

    pub fn path(harness_dir: &Path, id: &str) -> PathBuf {
        Self::sessions_dir(harness_dir).join(format!("{id}.json"))
    }

    pub fn new_id(harness_dir: &Path) -> String {
        let stamp = Local::now().format("%Y%m%d-%H%M%S");
        let base = format!("s-{stamp}");
        let mut id = base.clone();
        let mut suffix = 2;
        while Self::path(harness_dir, &id).exists() {
            id = format!("{base}-{suffix}");
            suffix += 1;
        }
        id
    }

    pub fn save(&self, harness_dir: &Path) -> Result<(), String> {
        let dir = Self::sessions_dir(harness_dir);
        std::fs::create_dir_all(&dir)
            .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
        let path = Self::path(harness_dir, &self.id);
        let text = serde_json::to_string_pretty(self)
            .map_err(|error| format!("cannot serialize session {}: {error}", self.id))?;
        std::fs::write(&path, format!("{text}\n"))
            .map_err(|error| format!("cannot write {}: {error}", path.display()))
    }

    pub fn load(harness_dir: &Path, id: &str) -> Result<Self, String> {
        let path = Self::path(harness_dir, id);
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("cannot read session {}: {error}", path.display()))?;
        serde_json::from_str(&text)
            .map_err(|error| format!("invalid session {}: {error}", path.display()))
    }

    pub fn list(harness_dir: &Path) -> Vec<Session> {
        let dir = Self::sessions_dir(harness_dir);
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut sessions: Vec<Session> = entries
            .flatten()
            .filter(|entry| entry.path().extension().and_then(|ext| ext.to_str()) == Some("json"))
            .filter_map(|entry| {
                let text = std::fs::read_to_string(entry.path()).ok()?;
                serde_json::from_str(&text).ok()
            })
            .collect();
        sessions.sort_by(|left, right| right.updated_at.cmp(&left.updated_at));
        sessions
    }

    pub fn touch(&mut self) {
        self.updated_at = now_string();
    }

    pub fn last_mut(&mut self, run_id: &str) -> Option<&mut TurnRecord> {
        self.turns
            .iter_mut()
            .rev()
            .find(|turn| turn.run_id == run_id)
    }

    pub fn is_awaiting_input(&self) -> bool {
        self.state == SessionState::AwaitingInput && self.pending_question.is_some()
    }
}

pub fn now_string() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn title_from_request(request: &str) -> String {
    let single_line = request
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("New session");
    let mut title: String = single_line.chars().take(52).collect();
    if single_line.chars().count() > 52 {
        title.push('…');
    }
    title
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let harness_dir = dir.path().join(".swarm/harness");
        std::fs::create_dir_all(&harness_dir).unwrap();
        let id = Session::new_id(&harness_dir);
        let session = Session::new(
            &id,
            "simulator",
            dir.path(),
            "I want an e-commerce for a small workshop.",
            "run-1",
            "bootstrap-slice",
        );
        session.save(&harness_dir).unwrap();
        let loaded = Session::load(&harness_dir, &id).unwrap();
        assert_eq!(loaded.id, id);
        assert_eq!(loaded.state, SessionState::Running);
        assert_eq!(loaded.turns.len(), 1);
        assert_eq!(loaded.turns[0].task, "bootstrap-slice");
        assert!(loaded.turns[0].request.contains("e-commerce"));
        let listed = Session::list(&harness_dir);
        assert_eq!(listed.len(), 1);
    }

    #[test]
    fn new_id_avoids_collisions() {
        let dir = tempfile::tempdir().unwrap();
        let harness_dir = dir.path().join(".swarm/harness");
        std::fs::create_dir_all(Session::sessions_dir(&harness_dir)).unwrap();
        let first = Session::new_id(&harness_dir);
        std::fs::write(Session::path(&harness_dir, &first), "{}").unwrap();
        let second = Session::new_id(&harness_dir);
        assert_ne!(first, second);
        assert!(second.starts_with(&first));
    }
}
