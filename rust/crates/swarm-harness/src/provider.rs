//! Provider presets and project harness configuration.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::Deserialize;

pub const DEFAULT_TIMEOUT_SECS: u64 = 900;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderKind {
    Simulator,
    Command {
        command: Vec<String>,
        timeout_secs: u64,
    },
}

#[derive(Debug, Clone)]
pub struct ProviderSpec {
    pub id: String,
    pub label: String,
    pub description: String,
    pub kind: ProviderKind,
    pub available: bool,
    pub availability_note: Option<String>,
}

impl ProviderSpec {
    pub fn is_simulator(&self) -> bool {
        matches!(self.kind, ProviderKind::Simulator)
    }

    pub fn kind_label(&self) -> &'static str {
        match self.kind {
            ProviderKind::Simulator => "SIMULATOR",
            ProviderKind::Command { .. } => "COMMAND",
        }
    }

    pub fn command_preview(&self) -> String {
        match &self.kind {
            ProviderKind::Simulator => "internal deterministic fixture".to_string(),
            ProviderKind::Command { command, .. } => command.join(" "),
        }
    }

    pub fn timeout_secs(&self) -> u64 {
        match &self.kind {
            ProviderKind::Simulator => 30,
            ProviderKind::Command { timeout_secs, .. } => *timeout_secs,
        }
    }
}

#[derive(Debug, Clone)]
pub struct HarnessConfig {
    pub default_provider: String,
    pub providers: Vec<ProviderSpec>,
}

#[derive(Debug, Deserialize, Default)]
struct RawConfig {
    default_provider: Option<String>,
    #[serde(default)]
    providers: HashMap<String, RawProvider>,
}

#[derive(Debug, Deserialize, Default)]
struct RawProvider {
    kind: Option<String>,
    label: Option<String>,
    description: Option<String>,
    command: Option<Vec<String>>,
    timeout_secs: Option<u64>,
}

impl HarnessConfig {
    pub fn load(project: &Path) -> Result<Self> {
        let mut providers = vec![
            ProviderSpec {
                id: "simulator".into(),
                label: "Simulator".into(),
                description: "Deterministic demo provider. Writes canned envelopes and copies the demo tour; never use it for real work.".into(),
                kind: ProviderKind::Simulator,
                available: true,
                availability_note: None,
            },
            command_preset(
                "hermes",
                "Hermes Agent",
                "Hermes CLI one-shot: hermes chat -q <prompt>.",
                &["hermes", "chat", "-q", "{prompt}"],
            ),
            command_preset(
                "claude",
                "Claude Code",
                "Claude Code print mode: claude -p <prompt>. Override the command to add permission flags you trust.",
                &["claude", "-p", "{prompt}"],
            ),
            command_preset(
                "opencode",
                "OpenCode",
                "OpenCode one-shot: opencode run <prompt>.",
                &["opencode", "run", "{prompt}"],
            ),
            command_preset(
                "codex",
                "Codex CLI",
                "Codex non-interactive run: codex exec <prompt>.",
                &["codex", "exec", "{prompt}"],
            ),
        ];

        let config_path = project.join(".swarm/harness.toml");
        let mut default_provider = "simulator".to_string();
        if config_path.is_file() {
            let text = std::fs::read_to_string(&config_path)
                .with_context(|| format!("cannot read {}", config_path.display()))?;
            let raw: RawConfig = toml::from_str(&text)
                .with_context(|| format!("invalid TOML in {}", config_path.display()))?;
            if let Some(default) = raw.default_provider {
                if !default.trim().is_empty() {
                    default_provider = default.trim().to_string();
                }
            }
            for (id, overlay) in raw.providers {
                apply_override(&config_path, &mut providers, &id, overlay)?;
            }
        }

        for provider in &mut providers {
            refresh_availability(provider);
        }

        if !providers.iter().any(|provider| provider.id == default_provider) {
            bail!(
                "default_provider {default_provider:?} is not defined (available: {})",
                providers
                    .iter()
                    .map(|provider| provider.id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }

        Ok(Self {
            default_provider,
            providers,
        })
    }

    pub fn provider(&self, id: &str) -> Option<&ProviderSpec> {
        self.providers.iter().find(|provider| provider.id == id)
    }

    pub fn provider_ids(&self) -> Vec<&str> {
        self.providers
            .iter()
            .map(|provider| provider.id.as_str())
            .collect()
    }
}

fn command_preset(id: &str, label: &str, description: &str, command: &[&str]) -> ProviderSpec {
    ProviderSpec {
        id: id.to_string(),
        label: label.to_string(),
        description: description.to_string(),
        kind: ProviderKind::Command {
            command: command.iter().map(|arg| arg.to_string()).collect(),
            timeout_secs: DEFAULT_TIMEOUT_SECS,
        },
        available: false,
        availability_note: None,
    }
}

fn apply_override(
    config_path: &Path,
    providers: &mut Vec<ProviderSpec>,
    id: &str,
    overlay: RawProvider,
) -> Result<()> {
    let valid_id = !id.is_empty()
        && id
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '_');
    if !valid_id {
        bail!(
            "{}: provider id {id:?} must use lowercase letters, digits, '-' or '_'",
            config_path.display()
        );
    }
    let RawProvider {
        kind,
        label,
        description,
        command,
        timeout_secs,
    } = overlay;

    let existing = providers.iter().position(|provider| provider.id == id);
    match existing {
        Some(index) => {
            let provider = &mut providers[index];
            if let Some(label) = label {
                provider.label = label;
            }
            if let Some(description) = description {
                provider.description = description;
            }

            match &mut provider.kind {
                ProviderKind::Simulator => match kind.as_deref() {
                    None | Some("simulator") => {
                        if command.is_some() {
                            bail!(
                                "{}: provider {id:?} is a simulator and cannot take a command",
                                config_path.display()
                            );
                        }
                    }
                    Some("command") => {
                        provider.kind = ProviderKind::Command {
                            command: command.unwrap_or_default(),
                            timeout_secs: timeout_secs.unwrap_or(DEFAULT_TIMEOUT_SECS),
                        };
                    }
                    Some(other) => bail!(
                        "{}: provider {id:?} has unknown kind {other:?} (expected \"command\" or \"simulator\")",
                        config_path.display()
                    ),
                },
                ProviderKind::Command {
                    command: current_command,
                    timeout_secs: current_timeout,
                } => match kind.as_deref() {
                    None | Some("command") => {
                        if let Some(next) = command {
                            if !next.is_empty() {
                                *current_command = next;
                            }
                        }
                        if let Some(next) = timeout_secs {
                            *current_timeout = next;
                        }
                    }
                    Some("simulator") => bail!(
                        "{}: provider {id:?} cannot switch from command to simulator in config; edit the base definition instead",
                        config_path.display()
                    ),
                    Some(other) => bail!(
                        "{}: provider {id:?} has unknown kind {other:?} (expected \"command\" or \"simulator\")",
                        config_path.display()
                    ),
                },
            }
            validate_provider(&providers[index], config_path)
        }
        None => {
            let kind = match kind.as_deref() {
                Some("simulator") => {
                    if command.is_some() {
                        bail!(
                            "{}: provider {id:?} is a simulator and cannot take a command",
                            config_path.display()
                        );
                    }
                    ProviderKind::Simulator
                }
                Some("command") => ProviderKind::Command {
                    command: command.unwrap_or_default(),
                    timeout_secs: timeout_secs.unwrap_or(DEFAULT_TIMEOUT_SECS),
                },
                Some(other) => bail!(
                    "{}: provider {id:?} has unknown kind {other:?} (expected \"command\" or \"simulator\")",
                    config_path.display()
                ),
                None => bail!(
                    "{}: new provider {id:?} needs kind = \"command\" or kind = \"simulator\"",
                    config_path.display()
                ),
            };
            let provider = ProviderSpec {
                id: id.to_string(),
                label: label.unwrap_or_else(|| id.to_string()),
                description: description.unwrap_or_default(),
                kind,
                available: false,
                availability_note: None,
            };
            validate_provider(&provider, config_path)?;
            providers.push(provider);
            Ok(())
        }
    }
}

fn validate_provider(provider: &ProviderSpec, config_path: &Path) -> Result<()> {
    if let ProviderKind::Command {
        command,
        timeout_secs,
    } = &provider.kind
    {
        if command.is_empty() || command[0].trim().is_empty() {
            bail!(
                "{}: provider {:?} needs a non-empty command array",
                config_path.display(),
                provider.id
            );
        }
        let has_prompt = command
            .iter()
            .any(|arg| arg.contains("{prompt}") || arg.contains("{prompt_file}"));
        if !has_prompt {
            bail!(
                "{}: provider {:?} command must include {{prompt}} or {{prompt_file}} in one of its arguments",
                config_path.display(),
                provider.id
            );
        }
        if *timeout_secs < 5 || *timeout_secs > 86_400 {
            bail!(
                "{}: provider {:?} timeout_secs must be between 5 and 86400",
                config_path.display(),
                provider.id
            );
        }
    }
    Ok(())
}

pub fn refresh_availability(provider: &mut ProviderSpec) {
    match &provider.kind {
        ProviderKind::Simulator => {
            provider.available = true;
            provider.availability_note = None;
        }
        ProviderKind::Command { command, .. } => {
            let program = &command[0];
            match find_program(program) {
                Some(_) => {
                    provider.available = true;
                    provider.availability_note = None;
                }
                None => {
                    provider.available = false;
                    provider.availability_note = Some(format!("{program:?} not found on PATH"));
                }
            }
        }
    }
}

pub fn find_program(program: &str) -> Option<PathBuf> {
    if program.is_empty() {
        return None;
    }
    let path = Path::new(program);
    if program.contains('/') || program.contains('\\') {
        return if path.is_file() {
            Some(path.to_path_buf())
        } else {
            None
        };
    }
    let path_var = std::env::var_os("PATH")?;
    let has_extension = path.extension().is_some();
    for directory in std::env::split_paths(&path_var) {
        let candidate = directory.join(program);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(target_os = "windows")]
        if !has_extension {
            for extension in ["exe", "cmd", "bat", "com"] {
                let candidate = directory.join(format!("{program}.{extension}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_include_simulator_and_cli_presets() {
        let dir = tempfile::tempdir().unwrap();
        let config = HarnessConfig::load(dir.path()).unwrap();
        assert_eq!(config.default_provider, "simulator");
        let ids = config.provider_ids();
        for expected in ["simulator", "hermes", "claude", "opencode", "codex"] {
            assert!(ids.contains(&expected), "missing {expected}");
        }
        assert!(config.provider("simulator").unwrap().available);
    }

    #[test]
    fn config_overrides_provider_command() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".swarm")).unwrap();
        std::fs::write(
            dir.path().join(".swarm/harness.toml"),
            r#"
default_provider = "hermes"

[providers.hermes]
command = ["hermes", "chat", "-q", "{prompt}", "--json"]
timeout_secs = 120

[providers.local]
kind = "command"
label = "Local script"
command = ["python", "runner.py", "{prompt_file}"]
"#,
        )
        .unwrap();
        let config = HarnessConfig::load(dir.path()).unwrap();
        assert_eq!(config.default_provider, "hermes");
        match &config.provider("hermes").unwrap().kind {
            ProviderKind::Command {
                command,
                timeout_secs,
            } => {
                assert_eq!(command.last().unwrap(), "--json");
                assert_eq!(*timeout_secs, 120);
            }
            _ => panic!("hermes must stay a command provider"),
        }
        let local = config.provider("local").unwrap();
        assert_eq!(local.label, "Local script");
        assert!(matches!(local.kind, ProviderKind::Command { .. }));
    }

    #[test]
    fn rejects_commands_without_prompt_placeholder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".swarm")).unwrap();
        std::fs::write(
            dir.path().join(".swarm/harness.toml"),
            r#"
[providers.broken]
kind = "command"
command = ["python", "runner.py"]
"#,
        )
        .unwrap();
        let error = HarnessConfig::load(dir.path()).unwrap_err().to_string();
        assert!(error.contains("must include {prompt}"), "{error}");
    }

    #[test]
    fn rejects_unknown_default_provider() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".swarm")).unwrap();
        std::fs::write(
            dir.path().join(".swarm/harness.toml"),
            "default_provider = \"nope\"\n",
        )
        .unwrap();
        let error = HarnessConfig::load(dir.path()).unwrap_err().to_string();
        assert!(error.contains("not defined"), "{error}");
    }
}
