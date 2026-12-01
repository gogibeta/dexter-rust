use crate::config::dexter_dir;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionMode {
    Allow,
    Ask,
    Deny,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Classification {
    ReadOnly,
    Mutating,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionDecision {
    pub mode: PermissionMode,
    pub reason: String,
    pub command: Option<String>,
    pub classification: Option<Classification>,
    pub matched_rule: Option<String>,
    pub proposed_rule: Option<String>,
    pub session_cacheable: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PersistedRules {
    pub allow: Vec<String>,
    pub deny: Vec<String>,
}

const READ_ONLY_CMDS: &[&str] = &[
    "ls", "cat", "head", "tail", "wc", "pwd", "whoami", "date", "uname",
    "grep", "rg", "find", "which", "echo", "printf", "stat", "file", "du", "df",
];

const INTERPRETERS: &[&str] = &["bash", "sh", "zsh", "python", "python3", "node", "bun", "ruby", "perl", "eval", "exec"];

pub fn has_shell_metachars(cmd: &str) -> bool {
    cmd.contains('|')
        || cmd.contains(';')
        || cmd.contains('&')
        || cmd.contains('>')
        || cmd.contains('<')
        || cmd.contains('`')
        || cmd.contains("$(")
        || cmd.contains('\n')
}

pub fn classify_bash_command(cmd: &str) -> (Classification, bool) {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return (Classification::Unknown, false);
    }
    let meta = has_shell_metachars(trimmed);
    let first = trimmed.split_whitespace().next().unwrap_or("");
    let base = first.rsplit('/').next().unwrap_or(first);

    if INTERPRETERS.contains(&base) || meta {
        return (Classification::Mutating, false);
    }

    if base == "git" {
        let sub = trimmed.split_whitespace().nth(1).unwrap_or("");
        if matches!(sub, "status" | "log" | "diff" | "show" | "branch" | "rev-parse") {
            return (Classification::ReadOnly, true);
        }
        return (Classification::Mutating, true);
    }

    if READ_ONLY_CMDS.contains(&base) {
        return (Classification::ReadOnly, true);
    }

    if matches!(base, "rm" | "mv" | "cp" | "chmod" | "chown" | "mkdir" | "touch" | "curl" | "wget" | "kill" | "sudo") {
        return (Classification::Mutating, false);
    }

    (Classification::Unknown, !meta)
}

pub struct PermissionEngine {
    pub rules: PersistedRules,
    pub session_grants: HashSet<String>,
    pub auto_approve: bool,
}

impl PermissionEngine {
    pub fn load(auto_approve: bool) -> Self {
        let path = dexter_dir().join("permissions.json");
        let rules = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<PersistedRules>(&s).ok())
            .unwrap_or_default();
        Self {
            rules,
            session_grants: HashSet::new(),
            auto_approve,
        }
    }

    pub fn save_rules(&self) -> anyhow::Result<()> {
        let path = dexter_dir().join("permissions.json");
        if let Some(p) = path.parent() {
            fs::create_dir_all(p)?;
        }
        fs::write(&path, serde_json::to_string_pretty(&self.rules)?)?;
        Ok(())
    }

    pub fn evaluate(&self, tool: &str, args: &Value) -> PermissionDecision {
        // Explicit deny rules always win
        if tool == "bash" {
            let cmd = args["command"].as_str().unwrap_or("").trim().to_string();
            let rule_key = format!("Bash({})", cmd);
            for d in &self.rules.deny {
                if d == &rule_key || cmd.contains(d.trim_start_matches("Bash(").trim_end_matches(')')) {
                    return PermissionDecision {
                        mode: PermissionMode::Deny,
                        reason: format!("Matched deny rule: {}", d),
                        command: Some(cmd),
                        classification: Some(Classification::Mutating),
                        matched_rule: Some(d.clone()),
                        proposed_rule: None,
                        session_cacheable: false,
                    };
                }
            }
            let (class, cacheable) = classify_bash_command(&cmd);
            if self.auto_approve || self.rules.allow.contains(&rule_key) || (cacheable && self.session_grants.contains(&rule_key)) {
                return PermissionDecision {
                    mode: PermissionMode::Allow,
                    reason: "Allowed by rule or auto-approve".into(),
                    command: Some(cmd),
                    classification: Some(class),
                    matched_rule: Some(rule_key),
                    proposed_rule: None,
                    session_cacheable: cacheable,
                };
            }
            return PermissionDecision {
                mode: PermissionMode::Ask,
                reason: format!("Execute shell command ({:?})", class),
                command: Some(cmd.clone()),
                classification: Some(class),
                matched_rule: None,
                proposed_rule: if cacheable { Some(rule_key) } else { None },
                session_cacheable: cacheable,
            };
        }

        if matches!(tool, "write_file" | "edit_file") {
            let path = args["path"].as_str().unwrap_or("");
            let rule_key = format!("{}({})", tool, path);
            if self.auto_approve || self.rules.allow.contains(&rule_key) || self.session_grants.contains(&rule_key) {
                return PermissionDecision {
                    mode: PermissionMode::Allow,
                    reason: "Allowed".into(),
                    command: None,
                    classification: Some(Classification::Mutating),
                    matched_rule: Some(rule_key),
                    proposed_rule: None,
                    session_cacheable: true,
                };
            }
            return PermissionDecision {
                mode: PermissionMode::Ask,
                reason: format!("{} on {}", tool, path),
                command: None,
                classification: Some(Classification::Mutating),
                matched_rule: None,
                proposed_rule: Some(rule_key),
                session_cacheable: true,
            };
        }

        PermissionDecision {
            mode: PermissionMode::Allow,
            reason: "Read-only or safe tool".into(),
            command: None,
            classification: Some(Classification::ReadOnly),
            matched_rule: None,
            proposed_rule: None,
            session_cacheable: true,
        }
    }
}
