use std::{
    fs::File,
    io::{Read, Seek, Write},
    os::unix::process::CommandExt,
    process::{Child, Command, ExitStatus},
    thread,
    time::Duration,
};

use nix::{
    sys::signal::{Signal, killpg},
    unistd::Pid,
};
use signal_hook::{
    consts::{SIGINT, SIGTERM},
    iterator::Signals,
};
use tempfile::tempfile;

use crate::error::{Error, Result};

const MAX_OUTPUT: u64 = 16 * 1024 * 1024;

pub(crate) fn run(command: &mut Command, prompt: &str) -> Result<String> {
    // Anonymous files let the worker read and write in any order, even for large prompts.
    let mut input = tempfile()?;
    input.write_all(prompt.as_bytes())?;
    input.rewind()?;
    let mut output = tempfile()?;
    let diagnostics = tempfile()?;
    let mut signals = Signals::new([SIGINT, SIGTERM])?;
    let program = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .env_remove("AI_COORD_CLIENT")
        .env_remove("AI_COORD_SESSION_ID")
        .env_remove("CODEX_SESSION_ID")
        .env_remove("CODEX_THREAD_ID")
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env_remove("CLAUDECODE")
        .process_group(0)
        .stdin(input)
        .stdout(output.try_clone()?)
        .stderr(diagnostics.try_clone()?)
        .spawn()
        .map_err(|error| Error::operational(format!("cannot start {program}: {error}. Check PATH and permissions")))?;

    let status = wait(&mut child, &mut signals, &program)?;
    if !status.success() {
        let hint = failure_hint(diagnostics, output);
        return Err(Error::operational(format!("{program} failed ({status}). {hint}")));
    }
    output.rewind()?;
    let mut bytes = Vec::new();
    output.take(MAX_OUTPUT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_OUTPUT {
        return Err(Error::operational(format!("{program} output exceeded 16 MiB")));
    }
    String::from_utf8(bytes).map_err(|_| Error::operational(format!("{program} returned invalid UTF-8")))
}

// Use fixed hints because diagnostics may contain credentials, prompts, or raw events.
fn failure_hint(diagnostics: File, output: File) -> &'static str {
    for mut file in [diagnostics, output] {
        let mut bytes = Vec::new();
        if file.rewind().is_err() || file.take(32 * 1024).read_to_end(&mut bytes).is_err() {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes).to_ascii_lowercase();
        let mentions = |items: &[&str]| items.iter().any(|item| text.contains(item));
        if mentions(&["not logged in", "authentication", "unauthorized", "invalid api key", "please run /login"]) {
            return "Check CLI authentication and sign in again";
        }
        if mentions(&["rate limit", "rate_limit", "usage limit", "too many requests", "quota exceeded"]) {
            return "Check rate and usage limits before retrying";
        }
        if mentions(&["unknown option", "unrecognized option", "unexpected argument", "invalid option"]) {
            return "The CLI rejected an option. Check its version and supported flags";
        }
        if mentions(&["unsupported model", "model is not supported", "model_not_found", "access to the model"]) {
            return "Check that the requested model is available for this account";
        }
    }
    "Check the CLI version, authentication and model access"
}

fn wait(child: &mut Child, signals: &mut Signals, program: &str) -> Result<ExitStatus> {
    loop {
        if signals.pending().next().is_some() {
            // Keep the leader unreaped until escalation so the group ID cannot be reused.
            let group = Pid::from_raw(child.id() as i32);
            let _ = killpg(group, Signal::SIGTERM);
            thread::sleep(Duration::from_secs(1));
            let _ = killpg(group, Signal::SIGKILL);
            child.wait()?;
            return Err(Error::operational(format!("{program} cancelled")));
        }
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        thread::sleep(Duration::from_millis(50));
    }
}
