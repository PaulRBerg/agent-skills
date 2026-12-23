#![cfg(unix)]

//! CLI coverage for `extend`, `release`, their mutual waits, and the hint for scopes that a `start`
//! leaves out.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

use rusqlite::Connection;
use tempfile::TempDir;

const BINARY: &str = env!("CARGO_BIN_EXE_ai-coord");

struct Fixture {
    temporary: TempDir,
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let temporary = tempfile::tempdir().unwrap();
        let root = git_repository(&temporary.path().join("a-repo"));
        Self { temporary, root }
    }

    fn configure(&self, command: &mut Command, client: &str, session_id: &str, cwd: &Path) {
        command
            .current_dir(cwd)
            .env("AI_COORD_STATE_DIR", self.temporary.path().join("state"))
            .env("AI_COORD_CLIENT", client)
            .env("AI_COORD_SESSION_ID", session_id)
            .env("CODEX_HOME", self.temporary.path().join("codex"))
            .env("CLAUDE_CONFIG_DIR", self.temporary.path().join("claude"))
            .env("HOME", self.temporary.path().join("home"))
            .env("PATH", "/usr/bin:/bin")
            .env_remove("CODEX_SESSION_ID")
            .env_remove("CODEX_THREAD_ID")
            .env_remove("CLAUDE_CODE_SESSION_ID");
    }

    fn run_as(&self, client: &str, session_id: &str, arguments: &[&str]) -> Output {
        let mut command = Command::new(BINARY);
        self.configure(&mut command, client, session_id, &self.root);
        command.args(arguments).output().unwrap()
    }

    fn run(&self, arguments: &[&str]) -> (Option<i32>, String, String) {
        streams(&self.run_as("codex", "owner", arguments))
    }

    /// Run a suggested command line through a shell, as an agent would paste it.
    fn paste(&self, cwd: &Path, line: &str) -> (Option<i32>, String, String) {
        let mut command = Command::new("/bin/bash");
        self.configure(&mut command, "codex", "owner", cwd);
        command.env("BIN", BINARY).args(["-c", &format!("ai-coord() {{ \"$BIN\" \"$@\"; }}\n{line}")]);
        streams(&command.output().unwrap())
    }
}

fn git_repository(root: &Path) -> PathBuf {
    fs::create_dir_all(root.join("src")).unwrap();
    assert!(Command::new("git").args(["init", "--quiet"]).current_dir(root).status().unwrap().success());
    fs::canonicalize(root).unwrap()
}

fn streams(output: &Output) -> (Option<i32>, String, String) {
    let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).unwrap();
    (output.status.code(), text(&output.stdout), text(&output.stderr))
}

fn suggested_command(stderr: &str) -> &str {
    stderr.lines().find_map(|line| line.strip_prefix("  ")).unwrap_or_else(|| panic!("no command in: {stderr}"))
}

#[test]
fn extend_corrects_a_positional_directory_without_a_label() {
    let fixture = Fixture::new();
    let (code, stdout, stderr) = fixture.run(&["extend", "src", "a file.rs"]);
    assert_eq!((code, stdout.as_str()), (Some(64), ""));
    assert!(stderr.ends_with("re-run: ai-coord extend --recursive 'src' 'a file.rs'\n"), "{stderr}");

    let (code, _, stderr) = fixture.run(&["extend"]);
    assert_eq!((code, stderr.as_str()), (Some(64), "error: at least one scope is required\n"));
}

#[test]
fn queued_extend_prints_foreground_guidance_even_for_claude() {
    let fixture = Fixture::new();
    fixture.run(&["start", "holder", "shared.rs"]);
    fixture.run_as("claude", "waiter", &["start", "waiter", "shared.rs"]);

    let (code, stdout, stderr) = streams(&fixture.run_as("claude", "waiter", &["extend", "b.rs"]));

    assert_eq!(code, Some(3));
    assert!(stdout.starts_with("BLOCKED\t"), "{stdout}");
    assert!(stderr.contains("re-run the same command with `--wait`"), "{stderr}");
}

#[test]
fn every_acquiring_command_waits_until_its_own_timeout() {
    let fixture = Fixture::new();
    let second = git_repository(&fixture.temporary.path().join("b-repo"));
    let [shared, other] = [fixture.root.join("shared.rs"), second.join("b.rs")];
    fixture.run_as("codex", "holder", &["start", "holder", "shared.rs"]);
    fixture.run_as("codex", "extender", &["start", "extender", "mine.rs"]);
    fixture.run_as("codex", "drafter", &["draft", "drafter", "shared.rs"]);
    let bundle = ["bundle", "start", "--wait=1", "bundle", shared.to_str().unwrap(), other.to_str().unwrap()];
    let queued = "keeps its place in the queue";
    let cases = [
        ("starter", &["start", "--wait=1", "starter", "shared.rs"][..], "TIMEOUT\t1\n", queued),
        ("drafter", &["start", "--draft", "--wait=1"], "TIMEOUT\t1\n", queued),
        ("bundler", &bundle, "TIMEOUT\t1\n", queued),
        ("extender", &["extend", "--wait=1", "shared.rs"], "ACTIVE\tupdate-blocked:", "old edit scope remains active"),
    ];

    std::thread::scope(|scope| {
        for (session, arguments, expected, guidance) in cases {
            let fixture = &fixture;
            scope.spawn(move || {
                let started = std::time::Instant::now();
                let (code, stdout, stderr) = streams(&fixture.run_as("codex", session, arguments));
                assert_eq!(code, Some(3), "{session}: {stdout}{stderr}");
                assert!(stdout.starts_with(expected), "{session}: {stdout}{stderr}");
                assert!(stderr.contains(guidance), "{session}: {stderr}");
                assert!(started.elapsed().as_secs_f64() >= 1.0, "{session}");
            });
        }
    });
}

#[test]
fn releasing_a_dirty_path_names_it_and_records_residual_ownership() {
    let fixture = Fixture::new();
    fixture.run(&["start", "work", "clean.rs", "dirty.rs", "keep.rs"]);
    fs::write(fixture.root.join("dirty.rs"), "mine\n").unwrap();

    let (code, stdout, stderr) = fixture.run(&["release", "clean.rs", "dirty.rs"]);

    assert_eq!((code, stdout.as_str()), (Some(0), "READY\tkeep.rs\n"));
    assert!(
        stderr.starts_with(
            "ai-coord: Released clean.rs, dirty.rs; you keep residual ownership of the still-dirty dirty.rs, which blocks peers until committed; editing is authorized"
        ),
        "{stderr}"
    );
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    let owner = Connection::open(fixture.temporary.path().join("state/state.db"))
        .unwrap()
        .query_row("SELECT path, session_id FROM residual_owners", [], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .unwrap();
    assert_eq!(owner, ("dirty.rs".to_owned(), "owner".to_owned()));
}

#[test]
fn a_start_that_leaves_out_held_scopes_prints_a_hint_that_restores_them() {
    let fixture = Fixture::new();
    fixture.run(&["start", "work", "--recursive", "docs", "it's.rs", "b.rs"]);

    let (_, stdout, stderr) = fixture.run(&["start", "work", "new.rs"]);
    assert_eq!(stdout, "READY\tnew.rs\n");
    assert!(
        stderr.starts_with("hint: this start replaced the claim and released 3 held scope(s); restore them with:\n"),
        "{stderr}"
    );
    let (_, stdout, stderr) = fixture.paste(&fixture.root, suggested_command(&stderr));
    assert_eq!(stdout, "READY\tnew.rs\tdocs\tb.rs\tit's.rs\n");
    assert!(!stderr.contains("hint:"), "{stderr}");

    let (_, _, stderr) = fixture.run(&["start", "next task", "new.rs"]);
    assert_eq!(
        stderr.lines().next(),
        Some("hint: this start released 3 held scope(s); `ai-coord extend` adds paths without releasing any.")
    );

    let (_, _, stderr) = fixture.run(&["start", "next task", "new.rs", "more.rs"]);
    assert!(!stderr.contains("hint:"), "{stderr}");
}

#[test]
fn bundle_and_subdirectory_hints_use_absolute_paths() {
    let fixture = Fixture::new();
    let second = git_repository(&fixture.temporary.path().join("b-repo"));
    let third = git_repository(&fixture.temporary.path().join("c-repo"));
    let [a, kept, b, c] =
        [fixture.root.join("a.rs"), fixture.root.join("kept.rs"), second.join("b.rs"), third.join("c.rs")]
            .map(|path| path.to_str().unwrap().to_owned());

    fixture.run(&["start", "work", "a.rs", "kept.rs"]);
    let (_, _, stderr) = fixture.paste(&fixture.root.join("src"), "ai-coord start work ../kept.rs");
    assert_eq!(suggested_command(&stderr), format!("ai-coord extend '{a}'"));

    fixture.run(&["bundle", "start", "work", &a, &kept, &b]);
    let (_, _, stderr) = fixture.run(&["bundle", "start", "work", &kept, &b]);
    assert_eq!(suggested_command(&stderr), format!("ai-coord extend '{a}'"));

    // `extend` never adds a repository, so the hint must not offer it for a dropped one.
    let (_, _, stderr) = fixture.run(&["bundle", "start", "work", &kept, &c]);
    assert!(stderr.contains("re-run `ai-coord bundle start`"), "{stderr}");
    assert_eq!(suggested_command(&stderr), format!("'{b}'"));
}

#[test]
fn of_two_processes_that_extend_into_each_other_one_gives_up_and_its_release_grants_the_other() {
    let fixture = Fixture::new();
    for (session, path) in [("owner", "a.rs"), ("peer", "b.rs")] {
        let started = fixture.run_as("codex", session, &["start", session, path, &format!("src/{session}.rs")]);
        assert_eq!(started.status.code(), Some(0));
    }
    let mut command = Command::new(BINARY);
    fixture.configure(&mut command, "codex", "peer", &fixture.root);
    let peer =
        command.args(["extend", "--wait=60", "a.rs"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let requests = fixture.temporary.path().join("state/expansion-waits");
    let deadline = Instant::now() + Duration::from_secs(20);
    while !fs::read_dir(&requests)
        .is_ok_and(|mut entries| entries.any(|entry| entry.unwrap().path().extension().is_some()))
    {
        assert!(Instant::now() < deadline, "the peer never published its request");
        thread::sleep(Duration::from_millis(20));
    }

    let (code, stdout, stderr) = fixture.run(&["extend", "--wait=60", "b.rs"]);

    assert_eq!(code, Some(3), "{stderr}");
    assert_eq!(stdout, "ACTIVE\tupdate-blocked:codex/peer\ta.rs\tsrc/owner.rs\n");
    assert!(stderr.contains("while codex/peer in turn waits for a.rs"), "{stderr}");
    let release = stderr.split('`').find(|part| part.starts_with("ai-coord release")).unwrap();
    let (code, _, stderr) = fixture.paste(&fixture.root, release);
    assert_eq!(code, Some(0), "{stderr}");
    let (code, stdout, stderr) = streams(&peer.wait_with_output().unwrap());
    assert_eq!((code, stdout.as_str()), (Some(0), "READY\tb.rs\tsrc/peer.rs\ta.rs\n"), "{stderr}");
}
