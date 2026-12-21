//! Deterministic text rendering of an envelope. The agent never writes this
//! layout; it only fills the typed contract.

use crate::envelope::{ArtifactType, Envelope, Status};

pub fn render_envelope(envelope: &Envelope) -> String {
    let mut lines: Vec<String> = Vec::new();

    match envelope.status {
        Status::Done => lines.push(format!("**Done — {}**", envelope.title)),
        Status::Blocked => lines.push(format!("**Blocked — {}**", envelope.title)),
        Status::NeedsInput => lines.push(format!("**{}**", envelope.title)),
    }
    lines.push(String::new());

    for item in &envelope.summary {
        lines.push(format!("- {item}"));
    }

    if !envelope.checks.is_empty() {
        let passed = envelope.passed_checks();
        let failed: Vec<&str> = envelope
            .checks
            .iter()
            .filter(|check| check.result != crate::envelope::CheckResult::Pass)
            .map(|check| check.name.as_str())
            .collect();
        let mut line = format!("Checks: {passed}/{} passed", envelope.checks.len());
        if !failed.is_empty() {
            line.push_str(" — not passing: ");
            line.push_str(&failed.join(", "));
        }
        lines.push(String::new());
        lines.push(line);
    }

    if !envelope.changes.is_empty() {
        let suffix = if envelope.changes.len() == 1 {
            format!(" ({})", envelope.changes[0].path)
        } else {
            String::new()
        };
        let noun = if envelope.changes.len() == 1 { "file" } else { "files" };
        lines.push(format!(
            "Changed: {} {noun}{suffix}",
            envelope.changes.len()
        ));
    }

    for artifact in &envelope.artifacts {
        match artifact.kind {
            ArtifactType::Tour => {
                let label = artifact.label.as_deref().unwrap_or("guided tour");
                lines.push(format!("Tour: {label} → {}", artifact.path));
            }
        }
    }

    if let Some(question) = &envelope.question {
        lines.push(String::new());
        lines.push(question.text.clone());
        for (index, choice) in question.choices.iter().enumerate() {
            lines.push(format!("{}. {choice}", index + 1));
        }
        lines.push(String::new());
        lines.push("Reply with a number.".to_string());
    }

    let mut output = lines.join("\n");
    let trimmed_len = output.trim_end().len();
    output.truncate(trimmed_len);
    output.push('\n');
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::envelope::{Check, CheckResult};

    fn base_envelope() -> Envelope {
        Envelope {
            version: "1".into(),
            task: "change-flow".into(),
            status: Status::Done,
            title: "Flow updated".into(),
            summary: vec!["Orders now reserve stock first.".into()],
            changes: vec![],
            checks: vec![],
            artifacts: vec![],
            question: None,
        }
    }

    #[test]
    fn done_render_exact() {
        let mut envelope = base_envelope();
        envelope.checks.push(Check {
            name: "tests".into(),
            result: CheckResult::Pass,
            detail: None,
        });
        let expected = "**Done — Flow updated**\n\n- Orders now reserve stock first.\n\nChecks: 1/1 passed\n";
        assert_eq!(render_envelope(&envelope), expected);
    }

    #[test]
    fn needs_input_render_exact() {
        let envelope = Envelope {
            version: "1".into(),
            task: "bootstrap-slice".into(),
            status: Status::NeedsInput,
            title: "Shop".into(),
            summary: vec!["Ready for the first slice.".into()],
            changes: vec![],
            checks: vec![],
            artifacts: vec![],
            question: Some(crate::envelope::Question {
                text: "Where should we start?".into(),
                choices: vec!["Catalog".into(), "Admin".into()],
            }),
        };
        let expected = "**Shop**\n\n- Ready for the first slice.\n\nWhere should we start?\n1. Catalog\n2. Admin\n\nReply with a number.\n";
        assert_eq!(render_envelope(&envelope), expected);
    }

    #[test]
    fn blocked_render_names_failures() {
        let mut envelope = base_envelope();
        envelope.status = Status::Blocked;
        envelope.checks.push(Check {
            name: "tests".into(),
            result: CheckResult::Fail,
            detail: Some("2 failures".into()),
        });
        let output = render_envelope(&envelope);
        assert!(output.starts_with("**Blocked — Flow updated**\n"));
        assert!(output.contains("Checks: 0/1 passed — not passing: tests"));
    }
}
