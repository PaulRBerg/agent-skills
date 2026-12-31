use std::{env, process::Command};

use serde_json::Value;

use crate::{
    error::{Error, Result},
    worker,
};

const ADVISOR: &str = "Act as a read-only advisor. Give a recommendation with evidence and tradeoffs. \
    State what you could not verify. Do not edit files, delegate work, run coordination lifecycle commands, \
    or take external actions.";

pub(crate) fn run(effort: Option<String>, prompt: &str) -> Result<()> {
    let mut command = Command::new("claude");
    command.args([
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
        "--append-system-prompt",
        ADVISOR,
    ]);
    if let Some(level) = effort {
        if env::var_os("CLAUDE_CODE_EFFORT_LEVEL")
            .is_some_and(|setting| !setting.is_empty() && setting != level.as_str())
        {
            return Err(Error::usage(
                "--effort conflicts with CLAUDE_CODE_EFFORT_LEVEL. Unset it or choose the same level",
            ));
        }
        command.args(["--effort", &level]);
    }

    let output = worker::run(&mut command, prompt)?;
    let response: Value = serde_json::from_str(&output)
        .map_err(|_| Error::operational("expected a single JSON result from claude. Check the CLI version"))?;
    if response["type"] != "result" ||
        response["subtype"] != "success" ||
        response["is_error"] != false ||
        response["stop_reason"] != "end_turn" ||
        response.get("terminal_reason").is_some_and(|reason| reason != "completed")
    {
        return Err(Error::operational(
            "claude did not complete the turn successfully. Check model access and usage limits",
        ));
    }
    let model = fable_model(&response["modelUsage"]).ok_or_else(|| {
        Error::operational("cannot verify Fable in claude modelUsage. Check model access and configuration")
    })?;
    let session = response["session_id"]
        .as_str()
        .filter(|id| identifier(id))
        .ok_or_else(|| Error::operational("claude returned no valid session_id"))?;
    let advice = response["result"]
        .as_str()
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| Error::operational("claude returned no advice"))?;
    eprintln!("model\t{model}\nsession\t{session}");
    println!("{}", advice.trim_end_matches('\n'));
    Ok(())
}

fn fable_model(usage: &Value) -> Option<&str> {
    let usage = usage.as_object().filter(|entries| entries.len() == 1)?;
    let (model, counts) = usage.iter().next()?;
    let counts = counts.as_object()?;
    let canonical = match counts.get("canonicalModel") {
        Some(value) => value.as_str()?,
        None => model,
    };
    let is_fable = |id: &str| id.starts_with("claude-fable-") && identifier(id);
    (is_fable(model) && is_fable(canonical)).then_some(canonical)
}

fn identifier(value: &str) -> bool {
    !value.is_empty() &&
        value.len() <= 128 &&
        value.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
}
