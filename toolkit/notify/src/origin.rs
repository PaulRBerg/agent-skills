use std::{
    env,
    fs::File,
    io::{BufReader, Read},
    num::NonZeroU32,
    path::{Path, PathBuf},
};

use serde::Deserialize;
use serde_json::Value;

pub(crate) fn has_agent_id(payload: &Value) -> bool {
    !payload["agent_id"].is_null()
}

pub(crate) fn codex_callback_is_interactive(payload: &Value) -> bool {
    !has_agent_id(payload) && matches!(payload["client"].as_str(), Some("codex-tui" | "codex_vscode" | "Codex Desktop"))
}

pub(crate) fn claude_hook_is_interactive(payload: &Value) -> bool {
    if env::var_os("CLAUDE_JOB_DIR").is_some() {
        return false;
    }
    let Some(pid) = env::var("CLAUDE_PID").ok().and_then(|value| value.parse::<NonZeroU32>().ok()) else {
        return false;
    };
    let Some(config_dir) = claude_config_dir() else {
        return false;
    };
    let path = config_dir.join("sessions").join(format!("{pid}.json"));
    read_claude_session(&path).is_some_and(|record| record.is_interactive(pid, payload))
}

fn claude_config_dir() -> Option<PathBuf> {
    if let Some(path) = env::var_os("CLAUDE_CONFIG_DIR").filter(|path| !path.is_empty()) {
        return Some(PathBuf::from(path));
    }
    env::var_os("HOME").filter(|path| !path.is_empty()).map(|path| PathBuf::from(path).join(".claude"))
}

fn read_claude_session(path: &Path) -> Option<ClaudeSession> {
    if !path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let file = File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    let max_size = 64 * 1024;
    if !metadata.is_file() || metadata.len() > max_size {
        return None;
    }
    serde_json::from_reader(BufReader::new(file.take(max_size))).ok()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeSession {
    pid: NonZeroU32,
    session_id: String,
    kind: String,
    entrypoint: String,
}

impl ClaudeSession {
    fn is_interactive(&self, pid: NonZeroU32, payload: &Value) -> bool {
        // Headless Claude can inherit an IDE or Desktop entrypoint and register as interactive.
        self.pid == pid &&
            !self.session_id.is_empty() &&
            payload["session_id"].as_str() == Some(&self.session_id) &&
            self.kind == "interactive" &&
            self.entrypoint == "cli"
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn codex_requires_known_live_client_and_no_child_id() {
        assert!(!codex_callback_is_interactive(&json!({})));
        for client in ["", "codex_exec", "codex-exec", "future-client", "codex-tui-child"] {
            assert!(!codex_callback_is_interactive(&json!({"client": client})));
        }
        for client in ["codex-tui", "codex_vscode", "Codex Desktop"] {
            assert!(codex_callback_is_interactive(&json!({"client": client})));
            assert!(!codex_callback_is_interactive(&json!({"client": client, "agent_id": "child"})));
        }
        assert!(codex_callback_is_interactive(&json!({"client": "codex-tui", "agent_id": null})));
        assert!(!codex_callback_is_interactive(&json!({"client": "codex-tui", "agent_id": ""})));
        assert!(!codex_callback_is_interactive(&json!({"client": "codex-tui", "agent_id": 42})));
    }

    #[test]
    fn claude_requires_matching_pid_session_kind_and_entrypoint() {
        let pid = NonZeroU32::new(123).unwrap();
        let payload = json!({"session_id": "s"});
        let mut record =
            ClaudeSession { pid, session_id: "s".into(), kind: "interactive".into(), entrypoint: "cli".into() };
        assert!(record.is_interactive(pid, &payload));
        assert!(!record.is_interactive(pid, &json!({"session_id": "other"})));
        assert!(!record.is_interactive(pid, &json!({})));
        assert!(!record.is_interactive(NonZeroU32::new(124).unwrap(), &payload));
        record.kind = "background".into();
        assert!(!record.is_interactive(pid, &payload));
        record.kind = "interactive".into();
        for entrypoint in
            ["sdk-cli", "sdk-py", "sdk-ts", "claude-vscode", "claude-desktop", "claude-desktop-3p", "unknown", ""]
        {
            record.entrypoint = entrypoint.into();
            assert!(!record.is_interactive(pid, &payload));
        }
    }
}
