# Claude CLI Adapter

For an explicit Fable advice request from Codex, check [Direct handoffs](direct-handoffs.md) before using this adapter.

Use this route when Codex or another harness orchestrates and the user explicitly selects Claude workers or a Claude
model. Run authenticated Claude CLI workers through the host's shell execution tool. Do not send Claude model names to
Codex's `spawn_agent` or substitute Codex workers.

The [Claude headless CLI documentation](https://code.claude.com/docs/en/headless) defines print mode, structured output,
permission controls, and session continuation. Check `claude --version`, `claude --help`, and `jq --version` before
launch. Require support for `--permission-prompts`, `--json-schema`, and the other flags you use. If a prerequisite
fails, report the incompatibility without changing worker family.

## Configuration and Plan Manifest

Before routing, check for [`CLAUDE_CODE_EFFORT_LEVEL`](https://code.claude.com/docs/en/env-vars) and any effort cap. The
environment setting overrides `--effort`. Report conflicts with explicit user choices before launch.

Follow [Jev configuration routing](jev-routing.md) with route `claude-cli` for each new brief. Honor the user's exact
model, custom agent, and effort choices. Jev selects only unconstrained dimensions from verified supported pairs. For
the local fallback, use `sonnet` for bounded research and routine implementation. Use `opus` for involved research or
cross-cutting implementation. Use `fable` for the hardest implementation, which has interacting invariants or difficult
algorithmic reasoning. On fallback, let configured Claude effort apply unless the user specifies an effort.

For a custom agent, verify `--agent <name>` support and availability. Add that option to the launch without overriding
its model unless the user requested a model too. Preserve its configured effort unless the user overrides it. Record the
selection source in each manifest brief.

Verify `--effort` support before selecting an explicit CLI effort. Supported effort flag values alone do not prove a
model supports each value. The `claude-cli` route offers Sonnet/medium, Sonnet/high, Opus/medium, Opus/high, and
Opus/xhigh for research. For implementation, it also offers Fable/high. In that ladder, Opus/xhigh serves the hardest
level only when a filter removes Fable. Remove unverified pairs with the routing filters.

If the environment fixes effort or fallback preserves configured effort, omit `--effort`. Otherwise, pass the selected
or explicit supported effort with `--effort '<agent-effort>'`.

Use this table in the shared `## Orchestration` plan section:

```markdown
| Agent | Wave | Depends on | Scope              | Model                                    | Effort                                    | Implementation brief                        | Completion evidence                 |
| ----- | ---- | ---------- | ------------------ | ---------------------------------------- | ----------------------------------------- | ------------------------------------------- | ----------------------------------- |
| `A1`  | `1`  | `none`     | `<files/behavior>` | `<sonnet\|opus\|fable\|user preference>` | `<selected\|configured\|user preference>` | `<outcome, constraints, stopping criteria>` | `<commands and observable results>` |
```

## Permissions and Coordination

The host's permissions and Plan Mode restrictions remain binding. Do not use another CLI to bypass them. For research,
expose only read tools as described below. For implementation, the template permits local shell commands and file edits,
subject to configured deny rules. The shared prompt limits those permissions to the assigned scope and prohibits
commits, external writes, deployment, and further delegation. Do not add a permission bypass to recover a denied action.

Acquire the full manifest scope in the parent and require `READY` before implementation. Pass the verified parent
identity through `AI_COORD_CLIENT=<parent-client>` and `AI_COORD_SESSION_ID=<parent-session-id>`. Obtain that identity
from `ai-coord status --json`, not the new Claude session ID. Preserve it on continuation. Research needs no write
claim. If required coordination cannot identify the parent, report that prerequisite. Do not fabricate a Claude or Codex
identity.

Every worker prompt must prohibit coordination lifecycle commands. The parent's claim authorizes the assigned writes. On
a scope warning, the worker stops writes and reports to the parent. It never repairs or replaces the parent's claim. For
blocked parent claims, run `ai-coord wait` through the host command tool and follow shared wake handling.

## Launch and Wait

Create a separate temporary artifact directory for each worker. When the
[CLI](https://code.claude.com/docs/en/cli-reference) supports `--session-id`, assign a fresh UUID per worker. Record it
with the artifact paths in the parent before launch. This preserves the session ID if the result envelope is lost. On
older CLIs without that flag, omit it and retain the returned `session_id`.

Run from the target repository. Supply the self-contained shared prompt through a quoted heredoc. Resolve the schema
relative to this skill, not the target repository.

Use this implementation template in a dedicated shell execution call. Substitute shell-quoted literal paths and values:

```sh
printf '%s\n' "$$" > '<agent-dir>/pid'
exec env AI_COORD_CLIENT='<parent-client>' AI_COORD_SESSION_ID='<parent-session-id>' \
  claude --print --session-id '<worker-uuid>' --model '<agent-model>' \
  --permission-mode acceptEdits --permission-prompts none \
  --tools 'Read,Glob,Grep,Edit,Write,Bash' --allowedTools 'Read,Glob,Grep,Edit,Write,Bash' \
  --strict-mcp-config --mcp-config '{"mcpServers":{}}' \
  --output-format json --json-schema "$(cat '<skill-dir>/references/result.schema.json')" \
  > '<agent-dir>/result.json' 2> '<agent-dir>/stderr.log' <<'AGENT_PROMPT'
<self-contained implementation prompt>
AGENT_PROMPT
```

For research, use `--permission-mode plan`, `--tools 'Read,Glob,Grep'`, and `--allowedTools 'Read,Glob,Grep'`. Select
`references/research-result.schema.json` and the shared read-only research prompt. Keep the empty MCP configuration.
These tool restrictions exclude shell execution, edits, and nested agents. If research needs an excluded tool, the
parent gathers that evidence under its own authority.

Preserve configured instructions and hooks. Do not add `--bare`, which changes context and authentication behavior. CLI
sessions can write their own session state. Keep that distinct from research edits to the task repository.

Start independent workers without waiting for earlier workers to finish. Retain each execution session handle and PID.
Use the host's continuation or wait tool to await process exit. A yielded command or quiet output is still running. Do
not create a second watcher or infer progress percentages. Keep user updates brief and evidence-based.

If the user cancels, send SIGTERM to the recorded worker PID, await exit, and verify it stopped. Never leave launched
workers running after the orchestration ends. Apply a hard runtime limit only when the user or finalized plan requires
one, and terminate that worker when it expires.
[SIGTERM](https://code.claude.com/docs/en/headless#stop-a-run-with-sigterm) leaves the turn unfinished and can produce
exit code 143 without a result. Distinguish cancellation or timeout from an unexplained termination. Exit 143 alone does
not justify a retry.

## Results and Continuation

After process exit, inspect the exit code, stderr, and any JSON envelope. Read `session_id` with
`jq -er '.session_id' '<agent-dir>/result.json'`. Verify it matches any assigned or resumed UUID. A mismatch blocks the
worker. Do not resume either session.

Check `stop_reason` before accepting a result. Treat
[`tool_deferred` and `tool_deferred_unavailable`](https://code.claude.com/docs/en/hooks#defer-a-tool-call-for-later) as
blockers even with `subtype: success`. Report the pending decision or missing tool. Do not replay the call.

A text-only `end_turn` can be a progress report. Check the brief's completion criteria and any running checks before
accepting completion. When the result lacks required evidence, use the continuation rules below.

Require exit zero, `subtype: success`, no error flag, a valid session ID, and `structured_output` matching the schema.
Use `jq '.structured_output' '<agent-dir>/result.json'` to read the result. A structured `status: blocked` remains a
task blocker. Inspect permission denials when work is incomplete. Require final evidence for every background check.

For infrastructure failures, verify the cause before retrying. Before the one continuation the shared contract permits,
inspect partial edits. Require the exact worker UUID, its saved transcript, the same account, and support for both
[resume controls](https://code.claude.com/docs/en/env-vars). If any prerequisite is unavailable, report the worker
blocked. Never use `--continue`, `--allow-account-switch`, or a duplicate worker.

1. Replace `--session-id '<worker-uuid>'` with `--resume '<worker-uuid>'`. If the launch omitted `--session-id`, add
   `--resume` with the returned UUID. Preserve the working directory, parent identity, and all other per-run controls.
2. In the retry's `exec env`, set `CLAUDE_CODE_DISABLE_DEFERRED_TOOL_RESUME=1` (v2.1.328+) and
   `CLAUDE_CODE_RESUME_INTERRUPTED_TURN=0`. These prevent automatic replay. The model can still repeat a call.
3. Use fresh artifact paths and an explicit verify-and-continue prompt. Name partial work and tell the worker to check
   prior effects before repeating any action. Apply the same exit and result checks.

Reconcile structured results under the shared contract. Report the route as Claude CLI workers, including selected
models, status, changed files, exact verification, and material permission or runtime limits. Use
`### ✅ Orchestration completed` or `### ⛔ Orchestration blocked`. Do not expose raw result envelopes.
