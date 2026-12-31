# Codex CLI Adapter

For image generation or editing from Claude Code, check [Direct handoffs](direct-handoffs.md) before using this adapter.

Use this route when Claude Code explicitly selects Codex workers, or another harness selects Codex workers by default or
user choice. Default Claude Code workers use the native Claude adapter. Apply the shared contract in `SKILL.md`
throughout this route.

On other harnesses, map Bash background tasks to the host's shell execution and task-continuation tools. Use the
foreground watcher path when Monitor is unavailable. Preserve runner arguments, artifact handling, and settlement rules.

This adapter requires Git, `/bin/bash`, and an authenticated Codex CLI that supports the launch controls below. Research
requires the read-only sandbox. Implementation requires dangerous bypass support. The wave watcher requires `uv` and
Python 3.14+. Claude Code 2.1.98+ is recommended for live progress through the Monitor tool. Stop with a compatibility
error when a required runner prerequisite is unavailable.

## Research Mechanics

For each research agent selected by the shared contract, resolve `../scripts/run-codex-agent.sh` relative to this file
and use the implementation launch template with `--read-only`. Give every agent separate `<agent-id>.progress.jsonl`,
`<agent-id>.result.json`, and `<agent-id>.stderr.log` artifacts. Start all selected agents as background Bash tasks
(`run_in_background: true`) in the same turn. Then watch the wave through the implementation watcher and Monitor flow
below. The runner-enforced read-only sandbox permits this launch in any host mode.

Give each research agent a self-contained prompt containing the open questions, exact investigation scope, read-only
boundary, relevant repository constraints, and stopping rule from the shared prompt contract. Require every field in
`research-result.schema.json`. Prohibit plans, design decisions, and edits.

Before each new research brief launches, follow [Jev configuration routing](jev-routing.md) with route `codex-cli`. Use
these research tiers as the local fallback when Jev cannot provide a sound selection:

| Investigation                                                     | Model           | Effort   | Baseline timeout |
| ----------------------------------------------------------------- | --------------- | -------- | ---------------- |
| Bounded, routine survey                                           | `gpt-6-luna`    | `xhigh`  | 10 minutes       |
| Survey with a known approach                                      | `gpt-6.2-sol`   | `medium` | 15 minutes       |
| Review of unfamiliar code or conflicting evidence                 | `gpt-6.3-astra` | `medium` | 15 minutes       |
| Deep root-cause investigation                                     | `gpt-6.3-astra` | `high`   | 15 minutes       |
| Analysis of many interacting invariants with a high cost of error | `gpt-6.3-astra` | `xhigh`  | 15 minutes       |

Research gathers evidence. The parent synthesizes it. Without an explicit user override, never select `low`, `ultra`, or
`max`.

Research should normally use shorter budgets than implementation. Keep the baseline between 10 and 15 minutes unless
repository evidence says otherwise.

When the research wave settles, parse each result against `research-result.schema.json`. After that wave settles, read
each result's stderr artifact for failure forensics. Then return the findings to the shared Research Phase for the plan
or research-only response. Do not reconcile the working tree.

## Plan Manifest and Configuration

Use this exact host-specific table inside the shared `## Orchestration` plan section:

```markdown
| Agent | Wave | Depends on | Scope              | Model                                      | Effort                  | Timeout             | Implementation brief                                   | Completion evidence                 |
| ----- | ---- | ---------- | ------------------ | ------------------------------------------ | ----------------------- | ------------------- | ------------------------------------------------------ | ----------------------------------- |
| `A1`  | `1`  | `none`     | `<files/behavior>` | `<gpt-6-luna\|gpt-6.2-sol\|gpt-6.3-astra>` | `<medium\|high\|xhigh>` | `<minutes> minutes` | `<outcome, edits, constraints, and stopping criteria>` | `<commands and observable results>` |
```

Before each new implementation brief launches, follow [Jev configuration routing](jev-routing.md) with route
`codex-cli`. Use these implementation tiers as the local fallback:

| Work                                                             | Model           | Effort   | Baseline timeout |
| ---------------------------------------------------------------- | --------------- | -------- | ---------------- |
| Bounded, routine implementation                                  | `gpt-6-luna`    | `xhigh`  | 10 minutes       |
| Change with a known approach                                     | `gpt-6.2-sol`   | `medium` | 20 minutes       |
| Change involving unfamiliar code or design trade-offs            | `gpt-6.3-astra` | `medium` | 20 minutes       |
| Change with subtle failure modes                                 | `gpt-6.3-astra` | `high`   | 40 minutes       |
| Change with many interacting invariants and a high cost of error | `gpt-6.3-astra` | `xhigh`  | 40 minutes       |

Preserve explicit model and effort preferences. Jev selects only unconstrained dimensions from supported pairs. On
routing failure or uncertainty, use the applicable local work tier. Record the selection source in each manifest brief.
Timeout still follows the applicable work tier. Without an explicit user override, never select `low`, `ultra`, or
`max`.

Use a 40-minute baseline for semantic or cross-cutting changes. Adjust a timeout when repository evidence shows that
required validation needs materially more or less time. The timeout is a kill-switch. It does not set the pace. Codex
never sees it, and an early finish costs nothing. Size the timeout only to bound how long a hung agent can block its
wave.

Keep the highest-tier agent's scope minimal and move deferrable validation to the validation owner.

## Execution Mechanics

### Launch

Resolve `../scripts/run-codex-agent.sh` to an absolute path relative to this file. Never search for it in the target
repository. Each invocation is one Codex agent.

The runner disables [subagent tools](https://learn.chatgpt.com/docs/agent-configuration/subagents) on launch and resume
with `--disable multi_agent_v2` and `-c agents.enabled=false`. Keep both overrides. The
[Codex configuration schema](https://learn.chatgpt.com/docs/config-schema.json) gives an enabled `multi_agent_v2`
precedence over `agents.enabled`.

Without `--read-only`, the runner deliberately disables Codex approvals and sandboxing. Agents can read, modify, or
delete any files accessible to the host account. An implementation request authorizes this runner mode without a
separate acceptance step, subject to host restrictions and existing confirmation requirements. Keep each agent within
its assigned scope. The runner pins every Codex process to the `default` service tier, overriding inherited fast or
priority selection without changing persisted Codex configuration.

Before implementation wave 1, the parent promotes the named draft recorded over the full manifest write-scope union
during the shared Plan Phase: `ai-coord start --draft <plan-slug>` (or `ai-coord bundle start --draft <plan-slug>` for
two or more Git roots). Only when promotion reports `no draft named ...`, use the plan's explicit
`ai-coord start '<label>' '<path>'...` fallback (or `ai-coord bundle start '<label>' '<absolute-path>'...`) over that
union. Name exact files individually and use `--recursive` only for true subtrees. Require `READY` before launch.

Obtain the parent's verified client and session ID from `ai-coord status --json`. Use that identity in
`--coord-identity`, including in another harness. If required coordination cannot identify the parent, report that
prerequisite. Do not fabricate a Claude or Codex identity.

When the claim queues or blocks, run `ai-coord wait` as a background Bash task (`run_in_background: true`) so its return
wakes the session. In that case, apply the shared wake handling and never end the turn to pause. Hold that claim through
reconciliation, required polish, and commit. The parent claim authorizes each delegate's assigned writes and is not a
conflict.

One work item per session requires the full union at the start. When follow-on work expands the scope, add the new paths
with `ai-coord extend --wait`, as the shared Failure Classification requires.

For every agent, create separate per-agent artifact paths ending in `<agent-id>.progress.jsonl`,
`<agent-id>.result.json`, and `<agent-id>.stderr.log` under `${TMPDIR:-/tmp}`. Convert its configured whole-minute
timeout to seconds only at the wrapper boundary. Then start the runner from anywhere inside the target Git worktree as a
background Bash task (`run_in_background: true`) with a description like
`Codex A1/3: <scope> (<model>, <effort>, ≤<minutes>m)`:

```bash
bash <skill-dir>/scripts/run-codex-agent.sh \
  --model <agent-model> \
  --effort <agent-effort> \
  --timeout-seconds <agent-minutes-times-60> \
  --coord-identity <parent-client>/<parent-session-id> \
  --progress-file <agent-progress-file> \
  --result-file <agent-result-file> \
  2> <agent-stderr-file> <<'CODEX_PROMPT'
<agent implementation prompt>
CODEX_PROMPT
```

`--result-file` keeps structured JSON out of stdout, and redirecting stderr keeps wrapper diagnostics out of the
background task display. Do not set a Bash-tool timeout. The wrapper's `--timeout-seconds` is the sole timeout
authority. The wrapper always terminates itself.

Inside a Git worktree, the runner starts Codex at the worktree root. Outside one, it starts Codex in the current
directory and passes `--skip-git-repo-check`. For deliverables outside every Git worktree, such as a folder on the
Desktop, start the runner from the destination directory. Give each agent absolute destination paths. Omit
`--coord-identity` and the claim steps above, because non-Git work has no coordination claim.

Start sequential agents only after reconciling their dependencies. Start every agent in a parallel wave in the same
turn. Pass the same `--coord-identity` on every fresh or resumed implementation launch.

Research launches omit it because read-only agents make no writes and remain separately visible.

Delegates launched with `--coord-identity` share the orchestrating session's coordination identity. The guard rejects a
delegate's `ai-coord draft`, `ai-coord start`, `ai-coord extend`, `ai-coord release`, `ai-coord bundle draft`,
`ai-coord bundle start`, `ai-coord wait`, or `ai-coord done` with exit 64 and
`lifecycle commands are not allowed from a delegate of <client>/<session>; the parent's claim covers this work`. Every
implementation prompt must state the shared lifecycle prohibition and permitted `ai-coord` commands explicitly.

Delegate claims and work do not appear as separate `ai-coord status` work rows. Transient Codex thread inventory may
remain visible while delegates run. Handoff artifacts contain per-delegate progress.

Add these host constraints to the shared implementation prompt:

- Honor `~/.codex/rules/*.rules`, which the CLI enforces even under the bypass flag. Non-interactive runs reject
  `prompt`-gated commands outright. Skim existing rules and include relevant restrictions in the prompt.
- Baseline command conventions: use `rg`, not `grep` variants. Use `uv run python` and `uv add` or `uv run --with`,
  never bare Python or pip. Keep Bash-only constructs inside an explicit `bash <<'EOF'` block. Avoid recursive removal,
  worktree-destroying or history-rewriting Git, secret-reading commands, and package deploy or release scripts.
- Require every field in `result.schema.json`. The wrapper passes that schema to Codex and writes the structured result
  to the selected artifact.

### Watch

Research and implementation waves share this watcher. Read `progress-events.md` for the progress-event, sentinel,
settlement, and quiet/failure contracts.

Resolve `../scripts/watch-codex-wave.sh` relative to this file. Arm one Monitor per wave around one watcher invocation,
passing each agent's stable ID, budget in seconds, and progress path as a repeated triple:

```sh
bash <skill-dir>/scripts/watch-codex-wave.sh \
  --agent A1 <budget-seconds> <A1.progress.jsonl> \
  --agent A2 <budget-seconds> <A2.progress.jsonl>
```

The watcher tolerates delayed file creation and emits stable JSONL `watcher.digest`, `watcher.sentinel`, and
`watcher.settlement` records. It owns elapsed time, event counts, last relevant activity, settled percentage, and the
ten-cell bar. Set the Monitor `timeout_ms` above the wave's largest budget plus the 120-second no-sentinel grace. On
each digest or settlement, post one short wave-status block using those exact facts. If Monitor is unavailable, run the
same watcher in a foreground command. Do not recreate its loop or arithmetic.

Once Monitor is armed, wait for Monitor events. Do not launch Bash sleeps, tail artifacts, poll result or progress
files, or add any second wait loop. Inspect artifacts only after settlement.

The watcher settles an agent as failed with reason `no-sentinel` once elapsed exceeds its budget plus 120 seconds of
grace. Silence is never evidence of safety buffering or model rerouting. Keep watching until the wrapper sentinel or
configured timeout. Never cancel, retry, extend, or downgrade because of silence. Report `no recent activity` during
quiet periods.

### Collect and Reconcile

When a sentinel arrives, read the result artifact and the stderr artifact for the `orchestration: elapsed=<seconds>s`
line or failure forensics. Do not read or print background-task output. Artifact-mode stdout is intentionally empty.
Parse implementation results against `result.schema.json` before applying the shared reconciliation rules.

At each wave boundary, if `ai-coord status` shows that a delegate narrowed the parent's claim, re-run the parent's full
`ai-coord start` before continuing. This recovery applies only if a delegate bypassed the guard, for example with an
unrelated identity. Normally the guard rejects the lifecycle attempt with exit 64 in the delegate's stderr artifact.

Treat timeouts, nonzero runner exits, and watcher `no-sentinel` settlements as failed settlements, not returned plan
blockers. For a `handoff.failed` sentinel with reason `error`, inspect stderr first. When stderr shows a transport,
stream, or API death and no Codex-reported task failure, inspect partial edits with `git status` and `git diff`. For
that infrastructure failure, use the `thread_id` from the progress file's `thread.started` event as the session ID. With
that exact ID, perform the shared one allowed same-agent continuation through `--resume <session-id>` with a fresh
budget. Use a short verify-and-continue prompt naming the partially edited files.

For that infrastructure failure, fall back to one fresh relaunch only when no session ID is recoverable. For either
retry, use fresh progress, result, and stderr paths. Returned `blocked` results and timeouts are never infrastructure
failures.

Classify non-interactive approval rejections as task failures. Preserve approval, sandbox, and trust settings during
recovery.

### Commit Delegated Work

Delegated writes are attributed to the parent session, so they cannot create a delegate residual or stale-dirt baseline
for those paths. Reconcile, perform required polish, and commit under the held parent claim. Release the claim only
afterward.

Legacy troubleshooting: validate an unexpected residual session ID against `thread.started` and its dirt blob hashes
against the reconciled diff. Ask before clearing coordination state. If matching auto-baselines exclude verified
delegate edits, re-prepare with `--no-auto-baseline` and disclose it.

## Status Reporting

These dashboards and the shared completion report are mandatory. Host-rendered background-task and Monitor banners are
transport notifications, not status reports. Do not expose task IDs, raw JSON, sentinels, or monitor payloads.

Use this legend consistently: 🔎 research · 🚀 kickoff · ⏳ running · ✅ completed · ⛔ blocked · ⏱️ timed out · 💥
runner error · 🧹 polish · 🏁 final report. Keep each update to one compact rendered block.

Prefix every wave-scoped kickoff, digest, and completion update with the watcher's exact ten-cell bar, percentage, and
settled counts. Progress means sentinel settlement, including failed sentinels. Never infer progress from elapsed time,
event count, or activity.

Kickoff, once per wave:

```markdown
### 🚀 Wave 1/2 [░░░░░░░░░░] 0% (0/3 settled) — 3 agents launched

| Agent | Scope               | Model · effort           | Budget | State       |
| ----- | ------------------- | ------------------------ | ------ | ----------- |
| A1    | `internal/pricing`  | `gpt-6.3-astra` · medium | ≤20m   | 🚀 launched |
| A2    | `internal/backfill` | `gpt-6.2-sol` · medium   | ≤20m   | 🚀 launched |
| A3    | `internal/evidence` | `gpt-6.3-astra` · high   | ≤40m   | 🚀 launched |
```

Research waves use 🔎 in their heading and investigation scopes in their rows.

Wave status, on each digest or completion:

```markdown
### ⏳ Wave 1/2 [███░░░░░░░] 33% (1/3 settled) — 15m elapsed

| Agent · model/effort      | Status     | Activity                   |
| ------------------------- | ---------- | -------------------------- |
| A1 · gpt-6.3-astra/medium | ⏳ 15m/20m | ran `cargo test`           |
| A2 · gpt-6.2-sol/medium   | ✅ 8m      | done — 3 files, tests pass |
| A3 · gpt-6.3-astra/high   | ⏳ 15m/40m | no recent activity         |
```

At full settlement, use the final watcher settlement record. A wave with failures still reaches 100%. Its heading and
rows must expose those failures.

## Completion Report

Render `### 🏁 Orchestration [██████████] 100% (<settled>/<total> settled) — <completed|blocked>`. Include strategy,
agent count, and wave count, then one row per agent with result, requested model and effort, timeout budget versus
actual elapsed, output tokens when available, and summary. If the preceding run has a complete total for the same
thread, subtract it from the resumed retry's sentinel total. Otherwise, report the retry sentinel's total as cumulative.
A `handoff.failed` sentinel provides no baseline.

Follow the table with `### 📦 Changed`, `### 🧪 Verification`, `### 🧹 Polish` when applicable, automatic
cross-repository commit hashes when any, and `### Issues and caveats` with the shared contract's `Resolved` and `Open`
groups. Omit empty issue groups and the whole section when empty. Write `none` for other applicable empty values. Never
expose result JSON.
