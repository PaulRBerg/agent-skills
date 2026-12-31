mod common;

use std::{fs, time::Duration};

use assert_cmd::Command;
use common::{stderr, stdout, write_executable};
use serde_json::{Value, json};
use tempfile::TempDir;

const CLAUDE: &str = r#"#!/bin/sh
set -eu
printf '%s\n' "$@" > arguments
/bin/cat > prompt
printf '%s' "$RESPONSE"
printf '%s' 'private diagnostics' >&2
exit "${EXIT_CODE:-0}"
"#;

fn success() -> Value {
    json!({
        "type": "result",
        "subtype": "success",
        "is_error": false,
        "stop_reason": "end_turn",
        "terminal_reason": "completed",
        "session_id": "test-session",
        "modelUsage": {"claude-fable-5-2": {"outputTokens": 12}},
        "result": "Recommendation\nEvidence"
    })
}

fn command(root: &TempDir) -> Command {
    let mut command = Command::cargo_bin("ai-handoff").unwrap();
    command
        .env_clear()
        .current_dir(root.path())
        .env("HOME", root.path())
        .env("PATH", root.path())
        .env("RESPONSE", success().to_string())
        .arg("fable")
        .timeout(Duration::from_secs(10));
    command
}

#[test]
fn uses_read_only_fable_in_cwd_and_passes_literal_stdin() {
    let root = TempDir::new().unwrap();
    write_executable(&root.path().join("claude"), CLAUDE);
    let prompt = "--model opus\n$(touch injected) 'quoted' $HOME\n";
    let output = command(&root).env("CLAUDE_CODE_EFFORT_LEVEL", "high").write_stdin(prompt).output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(stdout(&output), "Recommendation\nEvidence\n");
    assert_eq!(stderr(&output), "model\tclaude-fable-5-2\nsession\ttest-session\n");
    assert_eq!(fs::read_to_string(root.path().join("prompt")).unwrap(), prompt);
    let arguments = fs::read_to_string(root.path().join("arguments")).unwrap();
    let (flags, instructions) = arguments.split_once("--append-system-prompt\n").unwrap();
    assert_eq!(
        flags.lines().collect::<Vec<_>>(),
        [
            "--print",
            "--model",
            "fable",
            "--permission-mode",
            "plan",
            "--permission-prompts",
            "none",
            "--tools",
            "Read,Glob,Grep",
            "--allowedTools",
            "Read,Glob,Grep",
            "--strict-mcp-config",
            "--mcp-config",
            r#"{"mcpServers":{}}"#,
            "--output-format",
            "json",
            "--no-session-persistence",
        ]
    );
    assert!(instructions.contains("read-only advisor"));
    assert!(!arguments.contains("--effort"));
    assert!(!arguments.contains("injected"));
}

#[test]
fn forwards_explicit_effort_and_positional_prompt_without_parent_identity() {
    let root = TempDir::new().unwrap();
    write_executable(
        &root.path().join("claude"),
        &CLAUDE.replace(
            "set -eu",
            r#"set -eu
test -z "${CODEX_SESSION_ID-}${CODEX_THREAD_ID-}${CLAUDECODE-}${CLAUDE_CODE_SESSION_ID-}"
test -z "${AI_COORD_CLIENT-}${AI_COORD_SESSION_ID-}""#,
        ),
    );
    let output = command(&root)
        .env("CODEX_SESSION_ID", "outer")
        .env("CODEX_THREAD_ID", "outer")
        .env("CLAUDECODE", "1")
        .env("CLAUDE_CODE_SESSION_ID", "outer")
        .env("AI_COORD_CLIENT", "codex")
        .env("AI_COORD_SESSION_ID", "outer")
        .args(["--effort", "xhigh", "Which option?"])
        .write_stdin("ignore this")
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(fs::read_to_string(root.path().join("prompt")).unwrap(), "Which option?");
    assert!(fs::read_to_string(root.path().join("arguments")).unwrap().ends_with("--effort\nxhigh\n"));
}

#[test]
fn rejects_empty_prompts_and_invalid_or_conflicting_effort_before_launch() {
    let root = TempDir::new().unwrap();
    write_executable(&root.path().join("claude"), CLAUDE);
    command(&root).write_stdin(" \n\t").assert().code(2);
    command(&root).arg(" ").assert().code(2);
    command(&root).args(["--effort", "none", "task"]).assert().code(2);
    command(&root).env("CLAUDE_CODE_EFFORT_LEVEL", "high").args(["--effort", "low", "task"]).assert().code(2);
    assert!(!root.path().join("arguments").exists());
}

#[test]
fn reports_missing_cli_and_failed_worker_without_exposing_output() {
    let root = TempDir::new().unwrap();
    let output = command(&root).arg("task").output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("cannot start claude"));
    write_executable(&root.path().join("claude"), CLAUDE);
    let output = command(&root).arg("task").env("EXIT_CODE", "17").output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(stdout(&output).is_empty());
    assert!(stderr(&output).contains("17"));
    assert!(!stderr(&output).contains("private diagnostics"));
    assert!(!stderr(&output).contains("Recommendation"));
}

#[test]
fn classifies_failures_without_echoing_diagnostics_or_response() {
    let root = TempDir::new().unwrap();
    write_executable(&root.path().join("claude"), CLAUDE);
    for (message, hint) in [
        ("not logged in", "sign in again"),
        ("rate_limit_error", "usage limits"),
        ("unknown option", "supported flags"),
        ("unsupported model", "available for this account"),
    ] {
        let output = command(&root)
            .arg("task")
            .env("RESPONSE", format!(r#"{{"result":"{message} private content"}}"#))
            .env("EXIT_CODE", "1")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(stderr(&output).contains(hint), "{}", stderr(&output));
        assert!(!stderr(&output).contains("private"));
    }
}

#[test]
fn bounds_output_and_avoids_pipe_deadlock_when_worker_writes_first() {
    let root = TempDir::new().unwrap();
    write_executable(
        &root.path().join("claude"),
        "#!/bin/sh\n/bin/dd if=/dev/zero bs=1048576 count=17\n/bin/cat > prompt\n",
    );
    let prompt = "a".repeat(256 * 1024);
    let output = command(&root).write_stdin(prompt.clone()).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("exceeded 16 MiB"), "{}", stderr(&output));
    assert_eq!(fs::read_to_string(root.path().join("prompt")).unwrap(), prompt);
}

#[test]
fn rejects_invalid_incomplete_or_substituted_results_without_printing_advice() {
    let root = TempDir::new().unwrap();
    write_executable(&root.path().join("claude"), CLAUDE);
    let mut cases = vec!["not JSON".to_string(), format!("{}\n{}", success(), success())];
    for (field, invalid) in [
        ("type", json!("assistant")),
        ("subtype", json!("error_during_execution")),
        ("is_error", json!(true)),
        ("is_error", Value::Null),
        ("stop_reason", json!("max_tokens")),
        ("terminal_reason", json!("interrupted")),
        ("session_id", json!(" ")),
        ("result", json!(" \n")),
        ("modelUsage", json!({})),
        ("modelUsage", json!({"claude-fable-5-2": null})),
        ("modelUsage", json!({"claude-fable-5-2": {"canonicalModel": "claude-opus-5"}})),
        ("modelUsage", json!({"claude-opus-5": {}})),
        ("modelUsage", json!({"claude-fable-5-2": {}, "claude-opus-5": {}})),
    ] {
        let mut response = success();
        response[field] = invalid;
        cases.push(response.to_string());
    }
    for case in cases {
        let output = command(&root).arg("task").env("RESPONSE", &case).output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{case}");
        assert!(stdout(&output).is_empty());
        assert!(!stderr(&output).contains("Recommendation"));
    }
}

#[test]
fn cancellation_terminates_the_worker_group_and_reaps_the_worker() {
    for signal in ["INT", "TERM"] {
        let root = TempDir::new().unwrap();
        write_executable(
            &root.path().join("claude"),
            r#"#!/bin/sh
# Start cancellation from the child after exec. The child can exit before the worker handles TERM.
trap 'wait; exit 0' TERM
trap 'echo stopped > reaped' EXIT
/bin/sh -c 'kill -"$SIGNAL" "$1"; exec /bin/sleep 15' child "$PPID" &
wait
"#,
        );
        let output = command(&root).arg("task").env("SIGNAL", signal).output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{signal}: {}", stderr(&output));
        assert!(stderr(&output).contains("cancelled"));
        assert!(root.path().join("reaped").exists(), "{signal}: worker did not finish waiting for its child");
    }
}
