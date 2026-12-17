use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    time::Duration,
};

use assert_cmd::{Command, assert::Assert};
use predicates::prelude::*;
use rusqlite::Connection;
use tempfile::TempDir;

struct TestEnv {
    _root: TempDir,
    home: PathBuf,
    xdg: PathBuf,
    project: PathBuf,
    bin: PathBuf,
}

impl TestEnv {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        let xdg = root.path().join("xdg");
        let project = root.path().join("project");
        let bin = root.path().join("bin");
        for path in [&home, &xdg, &project, &bin] {
            fs::create_dir_all(path).unwrap();
        }
        Self { _root: root, home, xdg, project, bin }
    }

    fn config_path(&self) -> PathBuf {
        self.xdg.join("ai-notify/config.yaml")
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ai-notify"));
        command
            .env("HOME", &self.home)
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CLAUDE_JOB_DIR")
            .env_remove("CLAUDE_PID")
            .env_remove("CODEX_HOME")
            .env("XDG_CONFIG_HOME", &self.xdg)
            .env("PATH", &self.bin)
            .env("AI_NOTIFY_LOG", "0")
            .current_dir(&self.project);
        command
    }

    fn run(&self, arguments: &[&str], input: &str) -> Assert {
        let mut command = self.command();
        command.args(arguments).write_stdin(input);
        command.assert()
    }

    fn fake_notifier(&self) -> PathBuf {
        let notifier = self.bin.join("terminal-notifier");
        fs::write(&notifier, "#!/bin/sh\nprintf '%s\\n' \"$@\" >> .delivered-notifications\n").unwrap();
        fs::set_permissions(notifier, fs::Permissions::from_mode(0o755)).unwrap();
        self.project.join(".delivered-notifications")
    }

    fn write_runtime_config(&self, database: &Path, log: &Path) {
        self.write_runtime_config_with_export(database, log, false);
    }

    fn write_runtime_config_with_export(&self, database: &Path, log: &Path, export_before_cleanup: bool) {
        let path = self.config_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            path,
            format!(
                "cleanup:\n  auto_cleanup_enabled: false\n  export_before_cleanup: {export_before_cleanup}\n\
                 database:\n  path: {}\n\
                 logging:\n  level: DEBUG\n  path: {}\n\
                 notification:\n  threshold_seconds: 0\n",
                database.display(),
                log.display()
            ),
        )
        .unwrap();
    }

    fn export_dir(&self) -> PathBuf {
        self.xdg.join("ai-notify/exports")
    }

    fn export_files(&self) -> Vec<PathBuf> {
        match fs::read_dir(self.export_dir()) {
            Ok(entries) => entries.map(|entry| entry.unwrap().path()).collect(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => panic!("cannot read export directory: {error}"),
        }
    }
}

#[test]
fn version_and_usage_exit_codes_are_stable() {
    let environment = TestEnv::new();
    environment
        .run(&["--version"], "")
        .success()
        .stdout(predicate::str::contains(concat!("ai-notify ", env!("CARGO_PKG_VERSION"))));

    environment.run(&["codex"], "").code(2).stderr(predicate::str::contains("Missing JSON payload"));

    environment.run(&["cleanup", "--days", "0", "--dry-run"], "").code(2);
}

#[test]
fn config_show_edit_and_reset_are_isolated_and_confirmed() {
    let environment = TestEnv::new();
    let config = environment._root.path().join("custom/config.yaml");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    fs::write(&config, "notification:\n  threshold_seconds: 17\n").unwrap();

    environment.run(&["config", "show", "--path", config.to_str().unwrap()], "").success().stdout(
        predicate::str::contains("Current Configuration").and(predicate::str::contains("Notification Threshold: 17s")),
    );

    environment
        .run(&["config", "show", "--path", environment._root.path().join("missing.yaml").to_str().unwrap()], "")
        .code(2);

    let editor = environment.bin.join("fake-editor");
    fs::write(&editor, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&editor, fs::Permissions::from_mode(0o755)).unwrap();
    let edit_target = environment._root.path().join("edited/config.yaml");
    let mut edit = environment.command();
    edit.env("EDITOR", &editor).args(["config", "edit", "--path", edit_target.to_str().unwrap()]);
    edit.assert().success().stdout(predicate::str::contains("Configuration is valid"));
    assert!(edit_target.exists());

    // An EDITOR value with its own arguments (e.g. "code -w") must be split like git does,
    // instead of being run as a single program named "fake-editor --flag".
    fs::write(&editor, "#!/bin/sh\n[ \"$1\" = \"--flag\" ] || exit 1\ntest -f \"$2\" || exit 1\nexit 0\n").unwrap();
    let flagged_target = environment._root.path().join("edited2/config.yaml");
    let mut edit_with_flag = environment.command();
    edit_with_flag.env("EDITOR", format!("{} --flag", editor.display())).args([
        "config",
        "edit",
        "--path",
        flagged_target.to_str().unwrap(),
    ]);
    edit_with_flag.assert().success().stdout(predicate::str::contains("Configuration is valid"));
    assert!(flagged_target.exists());

    environment.run(&["config", "reset", "--path", config.to_str().unwrap()], "n\n").code(1);
    assert!(fs::read_to_string(&config).unwrap().contains("17"));

    environment
        .run(&["config", "reset", "--path", config.to_str().unwrap()], "y\n")
        .success()
        .stdout(predicate::str::contains("reset to defaults"));
    assert!(fs::read_to_string(config).unwrap().contains("threshold_seconds: 10"));
}

#[test]
fn test_notification_succeeds_when_notifier_is_unavailable() {
    let environment = TestEnv::new();
    environment
        .run(&["test"], "")
        .success()
        .stdout(predicate::str::contains("Test notification").and(predicate::str::contains("unavailable")));
}

#[test]
fn codex_accepts_argument_and_stdin_payloads_and_rejects_bad_json_as_nonblocking() {
    let environment = TestEnv::new();
    let payload = r#"{"type":"agent-turn-complete","input-messages":["hello"],"last-assistant-message":"done"}"#;

    environment.run(&["codex", payload], "").success();
    environment.run(&["codex", "--stdin"], payload).success();

    let no_reply = r#"{"type":"agent-turn-complete","input-messages":["hello"],"last-assistant-message":null}"#;
    environment.run(&["codex", no_reply], "").success();
    environment.run(&["codex", "--stdin"], no_reply).success();

    // Payload parse/validation failures must exit 1 (non-blocking), never exit 2: Codex treats a
    // blocking hook exit differently from a plain callback failure.
    environment.run(&["codex", "{"], "").code(1).stderr(predicate::str::contains("Failed to parse JSON"));
    environment
        .run(&["codex", "{}"], "")
        .code(1)
        .stderr(predicate::str::contains("Codex payload must include type \"agent-turn-complete\""));
    environment
        .run(&["codex", r#"{"type":"agent-turn-complete","input-messages":42}"#], "")
        .code(1)
        .stderr(predicate::str::contains("Codex input-messages must be a string or an array of strings or objects"));
    environment
        .run(&["codex", r#"{"type":"agent-turn-complete","last-assistant-message":42}"#], "")
        .code(1)
        .stderr(predicate::str::contains("Codex last-assistant-message must be a string, array, or object"));
}

#[test]
fn legacy_codex_only_delivers_for_recognized_interactive_clients() {
    use serde_json::json;

    let environment = TestEnv::new();
    let delivery = environment.fake_notifier();
    let mut payload =
        json!({"type": "agent-turn-complete", "input-messages": ["test"], "last-assistant-message": "done"});
    environment.run(&["codex", "--stdin"], &payload.to_string()).success();
    for client in ["", "codex_exec", "codex-exec", "future-client", "codex-tui-child"] {
        payload["client"] = json!(client);
        environment.run(&["codex", "--stdin"], &payload.to_string()).success();
    }
    payload["client"] = json!("codex-tui");
    payload["agent_id"] = json!("child");
    environment.run(&["codex", "--stdin"], &payload.to_string()).success();
    assert!(!delivery.exists());

    payload.as_object_mut().unwrap().remove("agent_id");
    for client in ["codex-tui", "codex_vscode", "Codex Desktop"] {
        payload["client"] = json!(client);
        environment.run(&["codex", &payload.to_string()], "").success();
    }
    if cfg!(target_os = "macos") {
        let alerts = fs::read_to_string(delivery).unwrap();
        assert_eq!(alerts.lines().filter(|line| *line == "Codex completed").count(), 3);
    }
}

#[test]
#[cfg(target_os = "macos")]
fn codex_callback_reaps_a_stalled_notifier_without_forwarding_its_output() {
    let environment = TestEnv::new();
    let notifier = environment.bin.join("terminal-notifier");
    fs::write(&notifier, "#!/bin/sh\necho $$ > notifier.pid\necho noise\necho noise >&2\nexec /bin/sleep 4\n").unwrap();
    fs::set_permissions(notifier, fs::Permissions::from_mode(0o755)).unwrap();
    environment
        .command()
        .args(["codex", r#"{"type":"agent-turn-complete","client":"codex-tui","input-messages":["test"]}"#])
        .timeout(Duration::from_secs(2))
        .assert()
        .success()
        .stdout("")
        .stderr("");
    let pid = fs::read_to_string(environment.project.join("notifier.pid")).unwrap();
    Command::new("/bin/kill").args(["-0", pid.trim()]).assert().failure();
}

#[test]
fn codex_hooks_return_promptly_under_database_contention() {
    let environment = TestEnv::new();
    let database = environment._root.path().join("sessions.db");
    environment.write_runtime_config(&database, &environment._root.path().join("events.log"));
    let hook = |event: &str| {
        environment
            .command()
            .args(["event", "codex"])
            .write_stdin(
                serde_json::json!({"hook_event_name":event, "session_id":"s", "turn_id":"t", "prompt":"test"})
                    .to_string(),
            )
            .timeout(Duration::from_secs(1))
            .assert()
            .success()
            .stdout("");
    };
    hook("UserPromptSubmit");
    let db = Connection::open(database).unwrap();
    db.execute_batch("BEGIN IMMEDIATE").unwrap();
    hook("Stop");
    hook("Interrupt");
    db.execute_batch("ROLLBACK; PRAGMA journal_mode=DELETE; BEGIN EXCLUSIVE").unwrap();
    hook("Stop");
    db.execute_batch("ROLLBACK").unwrap();
    hook("Stop");
    assert!(db.query_row("SELECT stopped_at IS NOT NULL FROM sessions", [], |row| row.get::<_, bool>(0)).unwrap());
}

#[test]
fn native_codex_hooks_read_stdin_and_complete_the_tracked_turn_silently() {
    let environment = TestEnv::new();
    let delivery = environment.fake_notifier();
    let database = environment._root.path().join("state/sessions.db");
    let log = environment._root.path().join("logs/ai-notify.log");
    environment.write_runtime_config(&database, &log);
    environment
        .run(
            &["event", "codex"],
            r#"{"hook_event_name":"UserPromptSubmit","session_id":"s","turn_id":"t","prompt":"fix tests"}"#,
        )
        .success()
        .stdout("");
    for child in [
        r#"{"hook_event_name":"UserPromptSubmit","session_id":"s","turn_id":"t","agent_id":"child","prompt":"child task"}"#,
        r#"{"hook_event_name":"Stop","session_id":"s","turn_id":"t","agent_id":"child","last_assistant_message":"child done"}"#,
    ] {
        environment.run(&["event", "codex"], child).success().stdout("");
    }
    environment
        .run(
            &["event", "codex"],
            r#"{"hook_event_name":"Stop","session_id":"s","turn_id":"t","agent_id":"child","last_assistant_message":42}"#,
        )
        .code(1)
        .stderr(predicate::str::contains("Codex last_assistant_message must be a string, array, or object"));
    let connection = Connection::open(database).unwrap();
    let tracked = || {
        connection
            .query_row(
                "SELECT prompt, stopped_at IS NOT NULL FROM sessions WHERE session_id = 'codex:s:t'",
                [],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?)),
            )
            .unwrap()
    };
    assert_eq!(tracked(), ("fix tests".into(), false));
    environment
        .run(
            &["event", "codex"],
            r#"{"hook_event_name":"Stop","session_id":"s","turn_id":"t","last_assistant_message":"done"}"#,
        )
        .success()
        .stdout("");
    assert_eq!(tracked(), ("fix tests".into(), true));
    for payload in [
        r#"{"hook_event_name":"PermissionRequest","session_id":"s","turn_id":"t","tool_name":"shell","tool_input":{"command":"echo ok"}}"#,
        r#"{"hook_event_name":"PreToolUse","session_id":"s","turn_id":"t","tool_name":"request_user_input","tool_input":{"questions":[{"question":"Continue?"}]}}"#,
    ] {
        environment.run(&["event", "codex"], payload).success().stdout("");
    }
    assert!(!delivery.exists());
}

#[test]
fn claude_hook_alerts_require_matching_interactive_host_and_main_agent() {
    use serde_json::json;

    let environment = TestEnv::new();
    let delivery = environment.fake_notifier();
    let config_dir = environment._root.path().join("claude-config");
    let record_path = config_dir.join("sessions/123.json");
    fs::create_dir_all(record_path.parent().unwrap()).unwrap();

    let host = json!({"pid": 123, "sessionId": "s", "kind": "interactive", "entrypoint": "cli"});
    let payload = r#"{"session_id":"s","agent_type":"custom-main-agent","message":"API unavailable"}"#;
    let command = |input: &str| {
        let mut command = environment.command();
        command
            .args(["event", "stop-failure"])
            .env("CLAUDE_PID", "123")
            .env("CLAUDE_CONFIG_DIR", &config_dir)
            .write_stdin(input);
        command
    };
    command(payload).assert().success().stdout("");
    fs::write(&record_path, "{").unwrap();
    command(payload).assert().success().stdout("");
    for (field, values) in [
        ("pid", vec![json!(124), json!("123")]),
        ("sessionId", vec![json!("other"), json!(""), json!(null)]),
        ("kind", vec![json!("background"), json!(null)]),
        (
            "entrypoint",
            vec![
                json!("sdk-cli"),
                json!("sdk-ts"),
                json!("sdk-py"),
                json!("claude-vscode"),
                json!("claude-desktop"),
                json!("claude-desktop-3p"),
                json!("unknown"),
                json!(null),
            ],
        ),
    ] {
        for value in values {
            let mut other = host.clone();
            other[field] = value;
            fs::write(&record_path, other.to_string()).unwrap();
            command(payload).assert().success().stdout("");
        }
    }
    fs::write(&record_path, host.to_string()).unwrap();
    command(payload).env("CLAUDE_PID", "../123").assert().success().stdout("");
    command(payload).env_remove("CLAUDE_PID").assert().success().stdout("");
    command(payload).env("CLAUDE_JOB_DIR", "job-dir").assert().success().stdout("");
    command(r#"{"session_id":"s","agent_id":"child","message":"API unavailable"}"#).assert().success().stdout("");
    assert!(!delivery.exists());

    command(payload).assert().success().stdout("");
    let default_record = environment.home.join(".claude/sessions/123.json");
    fs::create_dir_all(default_record.parent().unwrap()).unwrap();
    fs::write(default_record, host.to_string()).unwrap();
    command(payload).env_remove("CLAUDE_CONFIG_DIR").assert().success().stdout("");
    if cfg!(target_os = "macos") {
        let alerts = fs::read_to_string(&delivery).unwrap();
        assert_eq!(alerts.lines().filter(|line| *line == "Claude failed").count(), 2);
        environment
            .run(&["test"], "")
            .success()
            .stdout(predicate::str::contains("Test notification sent successfully"));
    }
}

#[test]
fn claude_host_record_must_be_a_regular_file() {
    let environment = TestEnv::new();
    let delivery = environment.fake_notifier();
    let record_path = environment.home.join(".claude/sessions/123.json");
    fs::create_dir_all(record_path.parent().unwrap()).unwrap();
    assert!(std::process::Command::new("mkfifo").arg(&record_path).status().unwrap().success());
    environment
        .command()
        .args(["event", "stop-failure"])
        .env("CLAUDE_PID", "123")
        .timeout(Duration::from_secs(2))
        .write_stdin(r#"{"session_id":"s","message":"API unavailable"}"#)
        .assert()
        .success()
        .stdout("");
    assert!(!delivery.exists());
}

#[test]
fn claude_child_events_leave_the_parent_prompt_active() {
    let environment = TestEnv::new();
    let database = environment._root.path().join("state/sessions.db");
    let log = environment._root.path().join("logs/ai-notify.log");
    environment.write_runtime_config(&database, &log);
    environment.run(&["event", "user-prompt-submit"], r#"{"session_id":"s","prompt":"parent"}"#).success();
    environment
        .run(&["event", "user-prompt-submit"], r#"{"session_id":"s","agent_id":"child","prompt":"child"}"#)
        .success();
    environment.run(&["event", "stop"], r#"{"session_id":"s","agent_id":"child"}"#).success();
    environment
        .run(&["event", "stop"], r#"{"agent_id":"child"}"#)
        .code(1)
        .stderr(predicate::str::contains("Missing session_id in input"));
    let connection = Connection::open(database).unwrap();
    let rows = connection
        .query_row("SELECT count(*), count(stopped_at), min(prompt) FROM sessions WHERE session_id = 's'", [], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, String>(2)?))
        })
        .unwrap();
    assert_eq!(rows, (1, 0, "parent".into()));
}

#[test]
fn attention_and_interrupt_hook_commands_keep_stdout_empty_and_errors_nonblocking() {
    let environment = TestEnv::new();
    let database = environment._root.path().join("state/sessions.db");
    let log = environment._root.path().join("logs/ai-notify.log");
    environment.write_runtime_config(&database, &log);
    let config = environment.config_path();
    let contents = fs::read_to_string(&config).unwrap();
    fs::write(config, format!("{contents}  mode: disabled\n")).unwrap();
    for (event, payload) in [
        ("elicitation", r#"{"session_id":"s","mcp_server_name":"docs","message":"Continue?"}"#),
        ("notification", r#"{"session_id":"s","notification_type":"agent_needs_input","message":"Please reply"}"#),
        (
            "notification",
            r#"{"session_id":"s","notification_type":"quota_auto_resume_stale","message":"Resume manually"}"#,
        ),
        (
            "notification",
            r#"{"session_id":"s","notification_type":"quota_auto_resume_disabled","message":"Resume manually"}"#,
        ),
        (
            "codex",
            r#"{"hook_event_name":"PermissionRequest","session_id":"s","turn_id":"t","tool_name":"shell","tool_input":{"command":"echo ok"}}"#,
        ),
        (
            "codex",
            r#"{"hook_event_name":"PreToolUse","session_id":"s","turn_id":"t","tool_name":"request_user_input","tool_input":{"questions":[{"question":"Continue?"}]}}"#,
        ),
        ("codex", r#"{"hook_event_name":"Interrupt","session_id":"s","turn_id":"t"}"#),
    ] {
        environment.run(&["event", event], payload).success().stdout("");
    }
    for event in ["elicitation", "notification", "codex"] {
        for payload in ["{", "[]", r#"{"session_id":42}"#] {
            environment.run(&["event", event], payload).code(1).stdout("");
        }
    }
    for payload in [
        r#"{"hook_event_name":"PermissionRequest","session_id":"s"}"#,
        r#"{"hook_event_name":"PreToolUse","session_id":"s"}"#,
        r#"{"hook_event_name":"Interrupt","session_id":"s"}"#,
    ] {
        environment.run(&["event", "codex"], payload).code(1).stdout("");
    }
}

#[test]
fn link_claude_supports_dry_run_updates_and_schema_failures() {
    let environment = TestEnv::new();
    let settings = environment.home.join(".claude/settings.json");

    environment
        .run(&["link", "claude", "--path", settings.to_str().unwrap(), "--dry-run"], "")
        .success()
        .stdout(predicate::str::contains("Would update hooks"));
    assert!(!settings.exists());

    environment.run(&["link", "claude", "--path", settings.to_str().unwrap()], "").success();
    let contents = fs::read_to_string(&settings).unwrap();
    assert!(contents.contains("ai-notify event stop"));
    assert!(contents.contains("AskUserQuestion"));

    let malformed = environment.home.join(".claude/bad.json");
    fs::write(&malformed, r#"{"hooks":[]}"#).unwrap();
    environment
        .run(&["link", "claude", "--path", malformed.to_str().unwrap()], "")
        .code(1)
        .stderr(predicate::str::contains("hooks field must be an object"));
}

#[test]
fn link_claude_refuses_generated_settings_for_default_and_explicit_paths() {
    let environment = TestEnv::new();
    let settings = environment.home.join(".claude/settings.json");
    let source = environment.home.join(".claude/settings/hooks.jsonc");
    fs::create_dir_all(source.parent().unwrap()).unwrap();
    fs::write(&settings, "{\"model\":\"opus\"}\n").unwrap();
    fs::write(&source, "// canonical hooks\n{}\n").unwrap();
    let settings_before = fs::read(&settings).unwrap();
    let source_before = fs::read(&source).unwrap();
    let message = format!(
        "update canonical hook source {} and run its normal settings generator to regenerate {}",
        source.display(),
        settings.display()
    );

    environment.run(&["link", "claude"], "").code(1).stderr(predicate::str::contains(&message));
    environment
        .run(&["link", "claude", "--path", settings.to_str().unwrap()], "")
        .code(1)
        .stderr(predicate::str::contains(&message));
    environment
        .run(&["link", "claude", "--path", settings.to_str().unwrap(), "--dry-run"], "")
        .code(1)
        .stderr(predicate::str::contains(&message));

    assert_eq!(fs::read(&settings).unwrap(), settings_before);
    assert_eq!(fs::read(&source).unwrap(), source_before);
}

#[cfg(unix)]
#[test]
fn link_claude_refuses_generated_settings_through_final_symlinks() {
    use std::os::unix::fs::symlink;

    let environment = TestEnv::new();

    let lexical_settings = environment._root.path().join("lexical/settings.json");
    let lexical_source = environment._root.path().join("lexical/settings/hooks.jsonc");
    let lexical_target = environment._root.path().join("backing.json");
    fs::create_dir_all(lexical_source.parent().unwrap()).unwrap();
    fs::write(&lexical_target, "{\"model\":\"opus\"}\n").unwrap();
    fs::write(&lexical_source, "// canonical hooks\n{}\n").unwrap();
    symlink(&lexical_target, &lexical_settings).unwrap();
    let lexical_target_before = fs::read(&lexical_target).unwrap();
    let lexical_source_before = fs::read(&lexical_source).unwrap();

    environment
        .run(&["link", "claude", "--path", lexical_settings.to_str().unwrap()], "")
        .code(1)
        .stderr(predicate::str::contains(lexical_source.to_str().unwrap()));
    assert!(lexical_settings.symlink_metadata().unwrap().file_type().is_symlink());
    assert_eq!(fs::read(&lexical_target).unwrap(), lexical_target_before);
    assert_eq!(fs::read(&lexical_source).unwrap(), lexical_source_before);

    let generated_settings = environment._root.path().join("generated/settings.json");
    let generated_source = environment._root.path().join("generated/settings/hooks.jsonc");
    let alias = environment._root.path().join("alias.json");
    fs::create_dir_all(generated_source.parent().unwrap()).unwrap();
    fs::write(&generated_settings, "{\"model\":\"sonnet\"}\n").unwrap();
    fs::write(&generated_source, "// canonical hooks\n{}\n").unwrap();
    symlink(&generated_settings, &alias).unwrap();
    let generated_settings_before = fs::read(&generated_settings).unwrap();
    let generated_source_before = fs::read(&generated_source).unwrap();

    environment
        .run(&["link", "claude", "--path", alias.to_str().unwrap()], "")
        .code(1)
        .stderr(predicate::str::contains(generated_source.to_str().unwrap()));
    assert!(alias.symlink_metadata().unwrap().file_type().is_symlink());
    assert_eq!(fs::read(&generated_settings).unwrap(), generated_settings_before);
    assert_eq!(fs::read(&generated_source).unwrap(), generated_source_before);
}

#[cfg(unix)]
#[test]
fn link_claude_preserves_broken_final_symlink_errors() {
    use std::os::unix::fs::symlink;

    let environment = TestEnv::new();
    let settings = environment._root.path().join("broken/settings.json");
    let source = environment._root.path().join("broken/settings/hooks.jsonc");
    fs::create_dir_all(source.parent().unwrap()).unwrap();
    fs::write(&source, "// canonical hooks\n{}\n").unwrap();
    symlink(environment._root.path().join("missing.json"), &settings).unwrap();
    let source_before = fs::read(&source).unwrap();

    environment
        .run(&["link", "claude", "--path", settings.to_str().unwrap()], "")
        .code(1)
        .stderr(predicate::str::contains("cannot resolve symlink"));
    assert!(settings.symlink_metadata().unwrap().file_type().is_symlink());
    assert_eq!(fs::read(&source).unwrap(), source_before);
}

#[test]
fn link_codex_preserves_conflicts_and_supports_force_and_profiles() {
    let environment = TestEnv::new();
    let config = environment.home.join(".codex/config.toml");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    fs::write(&config, "# keep\nnotify = [\"other\"]\n").unwrap();

    environment
        .run(&["link", "codex", "--path", config.to_str().unwrap()], "")
        .code(1)
        .stdout(predicate::str::contains("Refusing to replace"));
    assert!(fs::read_to_string(&config).unwrap().contains("other"));

    environment
        .run(&["link", "codex", "--path", config.to_str().unwrap(), "--force"], "")
        .success()
        .stdout(predicate::str::contains("Replaced previous notify"));
    assert!(fs::read_to_string(&config).unwrap().contains("[\"ai-notify\", \"codex\"]"));

    environment.run(&["link", "codex", "--path", config.to_str().unwrap(), "--profile", "quiet"], "").success();
    assert!(config.with_file_name("quiet.config.toml").exists());
}

#[test]
fn link_codex_hooks_installs_five_passive_hooks_and_is_idempotent() {
    let environment = TestEnv::new();
    let path = environment.home.join(".codex/hooks.json");
    environment.run(&["link", "codex-hooks"], "").success().stdout(
        predicate::str::contains(path.to_str().unwrap())
            .and(predicate::str::contains(
                "Added events: UserPromptSubmit, Stop, PermissionRequest, PreToolUse, Interrupt",
            ))
            .and(predicate::str::contains("/hooks"))
            .and(predicate::str::contains("Native hooks track turns silently")),
    );
    let contents = fs::read(&path).unwrap();
    let data: serde_json::Value = serde_json::from_slice(&contents).unwrap();
    assert_eq!(data["hooks"].as_object().unwrap().len(), 5);
    assert_eq!(data["hooks"]["PreToolUse"][0]["matcher"], "^request_user_input$");
    assert!(data["hooks"]["PermissionRequest"][0].get("matcher").is_none());
    for event in ["UserPromptSubmit", "Stop", "PermissionRequest", "PreToolUse", "Interrupt"] {
        let hook = &data["hooks"][event][0]["hooks"][0];
        assert_eq!(hook["command"], "ai-notify event codex");
        assert_eq!(hook["timeout"], if event == "Interrupt" { 1 } else { 5 });
    }
    environment.run(&["link", "codex-hooks"], "").success().stdout(predicate::str::contains("already set"));
    assert_eq!(fs::read(&path).unwrap(), contents);
    assert!(!path.with_file_name("config.toml").exists());
}

#[test]
fn link_codex_hooks_respects_custom_paths_codex_home_and_dry_run() {
    let environment = TestEnv::new();
    let codex_home = environment._root.path().join("custom-codex");
    environment
        .command()
        .env("CODEX_HOME", &codex_home)
        .args(["link", "codex-hooks", "--dry-run"])
        .assert()
        .success()
        .stdout(predicate::str::contains("DRY RUN"));
    assert!(!codex_home.exists());
    environment.command().env("CODEX_HOME", &codex_home).args(["link", "codex-hooks"]).assert().success();
    assert!(codex_home.join("hooks.json").exists());
    environment
        .command()
        .env("CODEX_HOME", &codex_home)
        .arg("check")
        .assert()
        .success()
        .stdout(predicate::str::contains("Codex CLI notify: OK"));
    assert!(!environment.home.join(".codex").exists());

    let custom_path = environment._root.path().join("other/hooks.json");
    let arguments = ["link", "codex-hooks", "--path", custom_path.to_str().unwrap()];
    environment.run(&[arguments.as_slice(), &["--dry-run"]].concat(), "").success();
    assert!(!custom_path.exists());
    environment.run(&arguments, "").success();
    assert!(custom_path.exists());
    environment.command().env("CODEX_HOME", "").args(["link", "codex-hooks"]).assert().success();
    assert!(environment.home.join(".codex/hooks.json").exists());
}

#[test]
fn link_codex_hooks_preserves_unrelated_fields_and_consolidates_owned_definitions() {
    use serde_json::json;
    let environment = TestEnv::new();
    let path = environment.home.join(".codex/hooks.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let handler =
        json!({"type": "command", "command": "/opt/bin/ai-notify event codex", "timeout": 11, "custom_option": true});
    let unrelated = json!({"type":"command", "command":"echo keep", "timeout":3});
    let original = json!({"other": {"enabled": true}, "hooks": {
        "UserPromptSubmit": [{"matcher": "irrelevant", "hooks": [handler]}],
        "PermissionRequest": [
            {"matcher": "Bash", "group_option": "keep", "hooks": [handler, unrelated]},
            {"matcher": "Read", "hooks": [handler]}
        ],
        "PreToolUse": [
            {"matcher": "other|request_user_input", "group_option": "keep", "hooks": [unrelated, handler]},
            {"matcher": "other", "hooks": [handler]}
        ],
        "CustomEvent": [{}, {"matcher":null}, {"matcher":"Bash"}, {"hooks": [{"type": "future", "extra": "keep"}]}]
    }});
    fs::write(&path, serde_json::to_string(&original).unwrap()).unwrap();
    let notify_path = path.with_file_name("config.toml");
    let notify = "notify = [\"ai-notify\", \"codex\"]\n";
    fs::write(&notify_path, notify).unwrap();
    let before = fs::read(&path).unwrap();
    environment.run(&["link", "codex-hooks", "--dry-run"], "").success();
    assert_eq!(fs::read(&path).unwrap(), before);
    environment.run(&["link", "codex-hooks"], "").success().stdout(
        predicate::str::contains("Consolidated events: PermissionRequest, PreToolUse")
            .and(predicate::str::contains("Added events: Stop, Interrupt")),
    );
    let data: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(data["other"], original["other"]);
    assert_eq!(data["hooks"]["CustomEvent"], original["hooks"]["CustomEvent"]);
    assert_eq!(data["hooks"]["UserPromptSubmit"], original["hooks"]["UserPromptSubmit"]);
    for event in ["PermissionRequest", "PreToolUse"] {
        let groups = data["hooks"][event].as_array().unwrap();
        assert_eq!(groups.len(), 3);
        for (before, after) in original["hooks"][event].as_array().unwrap().iter().zip(groups) {
            let mut expected = before.clone();
            expected["hooks"].as_array_mut().unwrap().retain(|hook| hook != &handler);
            assert_eq!(&expected, after);
        }
        let owned = groups
            .iter()
            .flat_map(|group| group["hooks"].as_array().unwrap())
            .filter(|hook| hook["command"] == handler["command"])
            .collect::<Vec<_>>();
        assert_eq!(owned, vec![&handler]);
        assert_eq!(groups[2]["hooks"], json!([handler]));
        if event == "PermissionRequest" {
            assert!(groups[2].get("matcher").is_none());
        } else {
            assert_eq!(groups[2]["matcher"], "^request_user_input$");
        }
    }
    let before = fs::read(&path).unwrap();
    environment.run(&["link", "codex-hooks"], "").success();
    assert_eq!(before, fs::read(&path).unwrap());
    assert_eq!(fs::read_to_string(notify_path).unwrap(), notify);
}

#[test]
fn link_codex_hooks_keeps_equivalent_definitions_without_timeout_changes() {
    use serde_json::json;
    let environment = TestEnv::new();
    let path = environment.home.join(".codex/hooks.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let handler = json!({"type":"command", "command":"ai-notify event codex"});
    let data = json!({"hooks": {
        "UserPromptSubmit": [{"hooks":[handler]}],
        "Stop": [{"hooks":[handler]}],
        "PermissionRequest": [{"matcher":null, "hooks":[handler]}],
        "PreToolUse": [{"matcher":"request_user_input", "hooks":[handler]}],
        "Interrupt": [{"matcher":"ignored", "hooks":[handler]}]
    }});
    let original = serde_json::to_string(&data).unwrap();
    fs::write(&path, &original).unwrap();
    environment.run(&["link", "codex-hooks"], "").success().stdout(predicate::str::contains("already set"));
    assert_eq!(fs::read_to_string(path).unwrap(), original);
}

#[test]
fn link_codex_hooks_refuses_conflicting_owned_definitions_without_any_write() {
    use serde_json::json;
    let environment = TestEnv::new();
    let path = environment.home.join(".codex/hooks.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let handler = json!({"type":"command", "command":"ai-notify event codex", "timeout":5});
    for event in ["PermissionRequest", "PreToolUse"] {
        for conflicting in [
            json!({"type":"command", "command":"/opt/bin/ai-notify event codex", "timeout":5}),
            json!({"type":"command", "command":"ai-notify event codex", "timeout":8}),
            json!({"type":"command", "command":"ai-notify event codex", "timeout":5, "extra":true}),
        ] {
            let mut hooks = serde_json::Map::new();
            hooks.insert(
                event.to_owned(),
                json!([
                    {"matcher":"Bash", "hooks":[handler]},
                    {"matcher":"other|request_user_input", "hooks":[conflicting]}
                ]),
            );
            let original = serde_json::to_string(&json!({"hooks":hooks, "keep":true})).unwrap();
            fs::write(&path, &original).unwrap();
            for flags in [vec!["link", "codex-hooks"], vec!["link", "codex-hooks", "--dry-run"]] {
                environment.run(&flags, "").code(1).stderr(
                    predicate::str::contains("conflicting ai-notify definitions")
                        .and(predicate::str::contains(event))
                        .and(predicate::str::contains("before rerunning link codex-hooks")),
                );
                assert_eq!(fs::read_to_string(&path).unwrap(), original);
            }
        }
    }
}

#[test]
fn link_codex_hooks_refuses_malformed_data_without_writing() {
    let environment = TestEnv::new();
    let path = environment.home.join(".codex/hooks.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    for malformed in [
        "{",
        "[]",
        r#"{"hooks":[]}"#,
        r#"{"hooks":{"Stop":{}}}"#,
        r#"{"hooks":{"Stop":[null]}}"#,
        r#"{"hooks":{"Stop":[{"hooks":{}}]}}"#,
        r#"{"hooks":{"Stop":[{"matcher":42,"hooks":[]}]}}"#,
        r#"{"hooks":{"Stop":[{"hooks":["bad"]}]}}"#,
    ] {
        fs::write(&path, malformed).unwrap();
        environment.run(&["link", "codex-hooks"], "").code(1);
        assert_eq!(fs::read_to_string(&path).unwrap(), malformed);
        environment.run(&["check"], "").code(1).stdout(predicate::str::contains("Native hooks error:"));
        assert_eq!(fs::read_to_string(&path).unwrap(), malformed);
    }
}

#[test]
fn check_codex_optional_coverage_is_matcher_aware_and_keeps_completion_compatibility() {
    use serde_json::json;
    let environment = TestEnv::new();
    let path = environment.home.join(".codex/hooks.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let handler = json!({"type":"command", "command":"ai-notify event codex"});
    let mut data = json!({"hooks": {
        "UserPromptSubmit": [{"matcher":"anything", "hooks":[handler]}],
        "Stop": [{"matcher":"anything", "hooks":[handler]}],
        "PermissionRequest": [{"matcher":"Bash", "hooks":[handler]}],
        "PreToolUse": [{"matcher":"request_.*", "hooks":[handler]}],
        "Interrupt": [{"hooks":[handler]}]
    }});
    fs::write(&path, serde_json::to_string(&data).unwrap()).unwrap();
    environment.run(&["check"], "").success().stdout(
        predicate::str::contains("Codex CLI notify: OK")
            .and(predicate::str::contains("Missing optional native hook events: PermissionRequest, PreToolUse"))
            .and(predicate::str::contains("Present optional native hook events: Interrupt"))
            .and(predicate::str::contains("Configure the legacy notify callback for interactive Codex alerts."))
            .and(predicate::str::contains("trust are unverified")),
    );
    for matcher in ["", "*", ".*", "^.*$"] {
        data["hooks"]["PermissionRequest"][0]["matcher"] = json!(matcher);
        data["hooks"]["PreToolUse"][0]["matcher"] = json!(matcher);
        fs::write(&path, serde_json::to_string(&data).unwrap()).unwrap();
        environment
            .run(&["check"], "")
            .success()
            .stdout(predicate::str::contains("Native optional attention/lifecycle coverage: COMPLETE"));
    }
    for matcher in ["request_user_input", "^request_user_input$"] {
        data["hooks"]["PreToolUse"][0]["matcher"] = json!(matcher);
        fs::write(&path, serde_json::to_string(&data).unwrap()).unwrap();
        environment
            .run(&["check"], "")
            .success()
            .stdout(predicate::str::contains("Native optional attention/lifecycle coverage: COMPLETE"));
    }
    fs::write(path.with_file_name("config.toml"), "notify = [\"ai-notify\", \"codex\"]\n").unwrap();
    environment.run(&["check"], "").success().stdout(predicate::str::contains("Native hooks track turns silently"));
    data["hooks"].as_object_mut().unwrap().remove("UserPromptSubmit");
    fs::write(&path, serde_json::to_string(&data).unwrap()).unwrap();
    environment.run(&["check"], "").success().stdout(
        predicate::str::contains("Codex CLI notify: OK")
            .and(predicate::str::contains("Native hooks track turns silently"))
            .and(predicate::str::contains("Missing native hook events: UserPromptSubmit")),
    );
}

#[test]
fn check_treats_missing_as_diagnostic_and_parse_errors_as_failures() {
    let environment = TestEnv::new();
    environment.run(&["check"], "").success().stdout(
        predicate::str::contains("Claude Code hooks: MISSING")
            .and(predicate::str::contains("Codex CLI notify: MISSING")),
    );

    let settings = environment.home.join(".claude/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(&settings, "{").unwrap();
    environment.run(&["check"], "").code(1).stdout(predicate::str::contains("Errors:"));

    let second = TestEnv::new();
    let codex = second.home.join(".codex/config.toml");
    fs::create_dir_all(codex.parent().unwrap()).unwrap();
    fs::write(codex, "notify = [\"broken\"\n").unwrap();
    second.run(&["check"], "").code(1).stdout(predicate::str::contains("Codex CLI notify: ERROR"));

    let third = TestEnv::new();
    let hooks = third.home.join(".codex/hooks.json");
    fs::create_dir_all(hooks.parent().unwrap()).unwrap();
    let handler = r#"[{"hooks": [{"type": "command", "command": "ai-notify event codex"}]}]"#;
    fs::write(&hooks, format!(r#"{{"hooks": {{"UserPromptSubmit": {handler}, "Stop": {handler}}}}}"#)).unwrap();
    third.run(&["check", "--profile", "review"], "").code(1).stdout(
        predicate::str::contains("Codex CLI notify (profile 'review'): ERROR")
            .and(predicate::str::contains("Profile config not found")),
    );
    fs::write(third.home.join(".codex/review.config.toml"), "").unwrap();
    third.run(&["check", "--profile", "review"], "").success().stdout(
        predicate::str::contains("Codex CLI notify (profile 'review'): OK")
            .and(predicate::str::contains("~/.codex/hooks.json (native hooks: UserPromptSubmit, Stop)")),
    );
}

#[test]
fn cleanup_dry_run_cancellation_and_deletion_use_configured_database() {
    let environment = TestEnv::new();
    let database = environment._root.path().join("state/sessions.db");
    let log = environment._root.path().join("logs/ai-notify.log");
    environment.write_runtime_config(&database, &log);

    let prompt = r#"{"session_id":"cleanup-session","prompt":"old work","cwd":"/tmp/project"}"#;
    environment.run(&["event", "user-prompt-submit"], prompt).success();
    let connection = Connection::open(&database).unwrap();
    connection.execute("UPDATE sessions SET created_at = datetime('now', '-40 days')", []).unwrap();
    drop(connection);

    environment
        .run(&["cleanup", "--days", "30", "--dry-run"], "")
        .success()
        .stdout(predicate::str::contains("Sessions to delete: 1"));

    environment
        .run(&["cleanup", "--days", "30", "--no-export"], "n\n")
        .success()
        .stdout(predicate::str::contains("Cleanup cancelled"));

    environment
        .run(&["cleanup", "--days", "30", "--no-export"], "y\n")
        .success()
        .stdout(predicate::str::contains("Sessions deleted: 1"));
    let remaining: i64 =
        Connection::open(database).unwrap().query_row("SELECT COUNT(*) FROM sessions", [], |row| row.get(0)).unwrap();
    assert_eq!(remaining, 0);
}

#[test]
fn cleanup_exports_only_the_deleted_rows_and_skips_the_file_when_none_expire() {
    let environment = TestEnv::new();
    let database = environment._root.path().join("state/sessions.db");
    let log = environment._root.path().join("logs/ai-notify.log");
    environment.write_runtime_config_with_export(&database, &log, true);

    // Nothing is expired yet: cleanup must not write an export file at all.
    environment
        .run(&["cleanup", "--days", "30"], "y\n")
        .success()
        .stdout(predicate::str::contains("Sessions deleted: 0").and(predicate::str::contains("Sessions exported: 0")));
    assert!(environment.export_files().is_empty());

    let old = r#"{"session_id":"expired","prompt":"old work","cwd":"/tmp/project"}"#;
    let recent = r#"{"session_id":"kept","prompt":"recent work","cwd":"/tmp/project"}"#;
    environment.run(&["event", "user-prompt-submit"], old).success();
    environment.run(&["event", "user-prompt-submit"], recent).success();
    let connection = Connection::open(&database).unwrap();
    connection
        .execute("UPDATE sessions SET created_at = datetime('now', '-40 days') WHERE session_id = 'expired'", [])
        .unwrap();
    drop(connection);

    environment
        .run(&["cleanup", "--days", "30"], "y\n")
        .success()
        .stdout(predicate::str::contains("Sessions deleted: 1").and(predicate::str::contains("Sessions exported: 1")));

    let files = environment.export_files();
    assert_eq!(files.len(), 1);
    let exported: serde_json::Value = serde_json::from_slice(&fs::read(&files[0]).unwrap()).unwrap();
    let rows = exported.as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["session_id"], "expired");

    let remaining: i64 =
        Connection::open(&database).unwrap().query_row("SELECT COUNT(*) FROM sessions", [], |row| row.get(0)).unwrap();
    assert_eq!(remaining, 1);
}

#[test]
fn cleanup_dry_run_and_cancellation_do_not_create_a_missing_database() {
    let environment = TestEnv::new();
    let database = environment._root.path().join("state/missing.db");
    let log = environment._root.path().join("logs/ai-notify.log");
    environment.write_runtime_config(&database, &log);

    environment.run(&["cleanup", "--dry-run"], "").success().stdout(predicate::str::contains("Sessions to delete: 0"));
    assert!(!database.exists());

    environment.run(&["cleanup", "--no-export"], "n\n").success();
    assert!(!database.exists());
}

#[test]
fn state_commands_reject_newer_database_schema_as_operational_error() {
    let environment = TestEnv::new();
    let database = environment._root.path().join("state/newer.db");
    let log = environment._root.path().join("logs/ai-notify.log");
    environment.write_runtime_config(&database, &log);
    fs::create_dir_all(database.parent().unwrap()).unwrap();
    let connection = Connection::open(&database).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE sentinel (value TEXT NOT NULL);
             INSERT INTO sentinel (value) VALUES ('preserved');
             PRAGMA user_version = 2;",
        )
        .unwrap();
    drop(connection);
    let original = fs::read(&database).unwrap();
    let error = format!(
        "unsupported session database schema at {}: found version 2, supported version 1; move or remove the database file before retrying",
        database.display()
    );
    let prompt = r#"{"session_id":"newer-schema","prompt":"work","cwd":"/tmp/project"}"#;

    environment.run(&["event", "user-prompt-submit"], prompt).code(1).stderr(predicate::str::contains(&error));
    environment.run(&["cleanup", "--no-export"], "y\n").code(1).stderr(predicate::str::contains(&error));

    assert_eq!(fs::read(&database).unwrap(), original);
}

#[test]
fn every_claude_event_path_runs_with_custom_database_and_log_paths() {
    let environment = TestEnv::new();
    let database = environment._root.path().join("custom/state.db");
    let log = environment._root.path().join("custom/logs/notify.log");
    environment.write_runtime_config(&database, &log);

    let mut logged_prompt = environment.command();
    logged_prompt
        .env("AI_NOTIFY_LOG", "1")
        .args(["event", "user-prompt-submit"])
        .write_stdin(br#"{"session_id":"s1","prompt":"do work","cwd":"/tmp/project"}"#);
    logged_prompt.assert().success();
    assert!(database.exists());
    assert!(log.exists());

    let cases = [
        ("stop", r#"{"session_id":"s1","cwd":"/tmp/project","last_assistant_message":"done"}"#),
        ("user-prompt-submit", r#"{"session_id":"s2","prompt":"retry","cwd":"/tmp/project"}"#),
        ("stop-failure", r#"{"session_id":"s2","cwd":"/tmp/project","error":"rate limit"}"#),
        ("notification", r#"{"session_id":"s1","notification_type":"idle_prompt","message":"waiting for input"}"#),
        ("permission-request", r#"{"cwd":"/tmp/project","tool_name":"Bash","tool_input":{"command":"echo ok"}}"#),
        ("ask-user-question", r#"{"cwd":"/tmp/project","tool_input":{"questions":[{"question":"Continue?"}]}}"#),
    ];
    for (event, payload) in cases {
        environment.run(&["event", event], payload).success();
    }
}

#[test]
fn event_payload_failures_never_exit_2() {
    let environment = TestEnv::new();
    let database = environment._root.path().join("state/sessions.db");
    let log = environment._root.path().join("logs/ai-notify.log");
    environment.write_runtime_config(&database, &log);

    environment.run(&["event", "stop"], "not json").code(1).stderr(predicate::str::contains("Failed to parse JSON"));
    environment.run(&["event", "stop"], "[]").code(1).stderr(predicate::str::contains("must be an object"));
    environment
        .run(&["event", "stop"], r#"{"cwd":"/tmp/../etc"}"#)
        .code(1)
        .stderr(predicate::str::contains("Path traversal detected in cwd"));
    environment
        .run(&["event", "stop"], r#"{"cwd":42}"#)
        .code(1)
        .stderr(predicate::str::contains("cwd must be a string"));
    environment
        .run(&["event", "stop"], r#"{"session_id":""}"#)
        .code(1)
        .stderr(predicate::str::contains("Invalid session_id"));
    environment
        .run(&["event", "stop"], r#"{"cwd":"/tmp/project"}"#)
        .code(1)
        .stderr(predicate::str::contains("Missing session_id in input"));
    environment
        .run(&["event", "codex"], r#"{"hook_event_name":"UserPromptSubmit","session_id":"s"}"#)
        .code(1)
        .stderr(predicate::str::contains("Codex hook payload must include turn_id"));
    environment
        .run(&["event", "codex"], r#"{"hook_event_name":"Other","session_id":"s","turn_id":"t"}"#)
        .code(1)
        .stderr(predicate::str::contains("Codex hook"));
}
