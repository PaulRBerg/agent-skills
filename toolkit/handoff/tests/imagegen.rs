mod common;

use std::{fs, os::unix::fs::symlink, path::PathBuf, process::Output, time::Duration};

use assert_cmd::Command;
use common::{Harness, stderr, stdout, write_executable};

const THREAD: &str = "019273fe-702d-74c1-918c-dcc851292a3c";
const TRACE: &str = r#"{"type":"thread.started","thread_id":"019273fe-702d-74c1-918c-dcc851292a3c"}
{"type":"turn.started"}
{"type":"item.completed","item":{"id":"item_0","type":"agent_message","phase":"commentary","text":"commentary"}}
{"type":"item.started","item":{"id":"item_1","type":"tool_call","tool":"image_generation"}}
{"type":"item.completed","item":{"id":"item_1","type":"tool_call","tool":"image_generation"}}
{"type":"item.completed","item":{"id":"item_2","type":"agent_message","phase":"final_answer","text":"Final prompt: translucent tulip. Path: /untrusted.png"}}
{"type":"turn.completed","usage":{}}
"#;

fn setup() -> Harness {
    let h = Harness::new("imagegen");
    write_executable(
        &h.root.join("shim/codex"),
        r#"#!/bin/sh
set -eu
printf '%s\n' "$@" > argv
/bin/cat > prompt
root="${CODEX_HOME:-$HOME/.codex}/generated_images"
dir="$root/$TEST_THREAD"
file="$dir/preview.png"
/bin/mkdir -p "$root"
case "$SCENARIO" in
    symlink-directory) /bin/ln -s "$PWD" "$dir" ;;
    *) /bin/mkdir -p "$dir" ;;
esac
case "$SCENARIO" in
    missing|symlink-directory) ;;
    symlink) /bin/ln -s "$PWD/preview.png" "$file" ;;
    hardlink) /bin/ln preview.png "$file" ;;
    stale) /bin/cp preview.png "$file"; /usr/bin/touch -t 200001010000 "$file" ;;
    multiple) /bin/cp preview.png "$file"; /bin/cp preview.png "$dir/second.PNG" ;;
    nested) /bin/mkdir "$dir/sub"; /bin/cp preview.png "$dir/sub/preview.png" ;;
    *) /bin/cp preview.png "$file" ;;
esac
/bin/cat trace
case "$SCENARIO" in
    race) printf 'other writer' > output.png ;;
    failure) exit 42 ;;
esac
"#,
    );
    let mut encoder = png::Encoder::new(fs::File::create(h.root.join("preview.png")).unwrap(), 1, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(&[220, 100, 25, 30]).unwrap();
    fs::write(h.root.join("trace"), TRACE).unwrap();
    h
}

fn command(h: &Harness) -> Command {
    let mut cmd = Command::cargo_bin("ai-handoff").unwrap();
    cmd.arg("imagegen")
        .env_clear()
        .timeout(Duration::from_secs(10))
        .current_dir(&h.root)
        .env("HOME", &h.home)
        .env("TEST_THREAD", THREAD)
        .env("SCENARIO", "")
        .env("PATH", h.root.join("shim"));
    cmd
}

fn directory(h: &Harness) -> PathBuf {
    h.home.join(".codex/generated_images").join(THREAD)
}

fn assert_failure(output: &Output, code: i32) {
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    assert!(stdout(output).is_empty());
    assert!(!stderr(output).is_empty());
}

#[test]
fn uses_direct_cli_and_literal_stdin_and_returns_only_the_verified_source() {
    let h = setup();
    let instruction = "--a $HOME 'quoted'\n$(touch injected) ☂\n";
    let output = command(&h).write_stdin(instruction).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(stdout(&output), format!("{}/preview.png\n", directory(&h).display()));
    assert_eq!(
        stderr(&output),
        format!("thread\t{THREAD}\nfinal_answer\tFinal prompt: translucent tulip. Path: /untrusted.png\n")
    );
    assert_eq!(
        fs::read_to_string(h.root.join("argv")).unwrap(),
        "exec\n--sandbox\nread-only\n--skip-git-repo-check\n--no-subagents\n--json\n-\n"
    );
    let prompt = fs::read_to_string(h.root.join("prompt")).unwrap();
    for control in ["$imagegen", "image_gen", "exactly once", "transparency", "final prompt", "absolute PNG path"] {
        assert!(prompt.contains(control), "{prompt}");
    }
    assert!(prompt.ends_with(instruction));
    assert!(!h.root.join("injected").exists());
}

#[test]
fn attaches_ordered_absolute_images_and_copies_exact_bytes_from_custom_codex_home() {
    let h = setup();
    let first = h.root.join("preview.png");
    let second = h.root.join("edit target.png");
    fs::copy(&first, &second).unwrap();
    let home = h.root.join("alternate home");
    let output = command(&h)
        .env("CODEX_HOME", &home)
        .args(["-i", "preview.png", "--image", "edit target.png", "--output", "new image.PNG", "paint it"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(fs::read_to_string(h.root.join("argv")).unwrap().ends_with(&format!(
        "--image\n{}\n--image\n{}\n-\n",
        first.display(),
        second.display()
    )));
    assert!(fs::read_to_string(h.root.join("prompt")).unwrap().ends_with("paint it"));
    let destination = h.root.join("new image.PNG");
    assert_eq!(stdout(&output), format!("{}\n", destination.display()));
    let expected = fs::read(first).unwrap();
    assert_eq!(fs::read(home.join("generated_images").join(THREAD).join("preview.png")).unwrap(), expected);
    assert_eq!(fs::read(destination).unwrap(), expected);
}

#[test]
fn rejects_bad_inputs_and_unavailable_destinations_before_launch() {
    let h = setup();
    fs::write(h.root.join("empty.png"), "").unwrap();
    symlink("missing", h.root.join("link.png")).unwrap();
    symlink(&h.home, h.root.join("redirect")).unwrap();
    for (flag, value) in [
        ("--image", "missing"),
        ("-i", "."),
        ("-i", "empty.png"),
        ("-o", "preview.png"),
        ("-o", "bad.jpg"),
        ("-o", "name\nline.png"),
        ("-o", "folder.png/"),
        ("-o", "no-parent/out.png"),
        ("-o", "link.png"),
        ("-o", "redirect/out.png"),
    ] {
        let output = command(&h).args([flag, value, "draw"]).output().unwrap();
        assert_failure(&output, 2);
    }
    assert!(!h.root.join("argv").exists());
}

#[test]
fn fails_closed_on_incomplete_failed_or_untrusted_events() {
    for trace in [
        String::from("non-JSON\n"),
        TRACE.replace(THREAD, "../unsafe"),
        TRACE.replace("{\"type\":\"turn.started\"}\n", ""),
        TRACE.replace("turn.started", "turn.completed"),
        TRACE.replace("turn.completed", "turn.started"),
        TRACE.replace("turn.completed", "turn.completed\",\"status\":\"failed"),
        TRACE.replace("item.completed", "item.started"),
        TRACE.replace("image_generation", "exec"),
        TRACE.replace("turn.completed", "turn.failed"),
        TRACE.lines().filter(|line| !line.contains("turn.completed")).collect::<Vec<_>>().join("\n"),
        TRACE.replace(r#""tool":"image_generation""#, r#""tool":"image_generation","status":"failed""#),
        format!("{TRACE}{TRACE}"),
        format!("{TRACE}{{\"type\":\"error\"}}"),
    ] {
        let h = setup();
        fs::write(h.root.join("trace"), trace).unwrap();
        let output = command(&h).args(["-o", "output.png", "draw"]).output().unwrap();
        assert_failure(&output, 1);
        assert!(!h.root.join("output.png").exists());
    }
}

#[test]
fn rejects_unsafe_stale_ambiguous_or_missing_artifacts_and_worker_failure() {
    for scenario in
        ["symlink-directory", "symlink", "hardlink", "stale", "multiple", "nested", "missing", "failure", "old-thread"]
    {
        let h = setup();
        let root = directory(&h);
        if scenario == "old-thread" {
            fs::create_dir_all(&root).unwrap();
        }
        let other = root.with_file_name("other-thread");
        fs::create_dir_all(&other).unwrap();
        fs::copy(h.root.join("preview.png"), other.join("preview.png")).unwrap();
        let output = command(&h).env("SCENARIO", scenario).args(["-o", "output.png", "draw"]).output().unwrap();
        assert_failure(&output, 1);
        assert!(!h.root.join("output.png").exists());
    }
}

#[test]
fn rejects_linked_generated_images_root() {
    let h = setup();
    fs::create_dir(h.home.join(".codex")).unwrap();
    symlink(&h.root, h.home.join(".codex/generated_images")).unwrap();
    let output = command(&h).arg("draw").output().unwrap();
    assert_failure(&output, 1);
    assert!(!h.root.join("argv").exists());
}

#[test]
fn rejects_truncated_or_corrupted_png_even_after_all_image_data() {
    for mode in ["truncated", "checksum", "trailing"] {
        let h = setup();
        let file = h.root.join("preview.png");
        let mut bytes = fs::read(&file).unwrap();
        match mode {
            "truncated" => bytes.truncate(bytes.len() - 12),
            "checksum" => *bytes.last_mut().unwrap() ^= 1,
            _ => bytes.push(0),
        }
        fs::write(file, bytes).unwrap();
        let output = command(&h).args(["-o", "output.png", "draw"]).output().unwrap();
        assert_failure(&output, 1);
        assert!(stderr(&output).contains("invalid PNG"), "{output:?}");
        assert!(!h.root.join("output.png").exists());
    }
}

#[test]
fn does_not_overwrite_a_destination_created_during_generation() {
    let h = setup();
    let output = command(&h).env("SCENARIO", "race").args(["-o", "output.png", "draw"]).output().unwrap();
    assert_failure(&output, 1);
    assert_eq!(fs::read_to_string(h.root.join("output.png")).unwrap(), "other writer");
}
