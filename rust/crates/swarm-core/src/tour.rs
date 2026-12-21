//! Guided tour spec (v1).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Expect {
    Click,
    Type,
    Observe,
}

impl Expect {
    pub fn as_str(self) -> &'static str {
        match self {
            Expect::Click => "click",
            Expect::Type => "type",
            Expect::Observe => "observe",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TourStep {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub target: String,
    pub hint: String,
    pub expect: Expect,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Tour {
    pub version: String,
    pub id: String,
    pub title: String,
    pub start: String,
    pub steps: Vec<TourStep>,
}

impl Tour {
    pub fn step_label(&self, index: usize) -> String {
        format!("{}/{}", index + 1, self.steps.len())
    }
}
