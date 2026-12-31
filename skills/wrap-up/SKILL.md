---
argument-hint: "[deadline-or-note]"
compatibility:
  Requires an interactive Claude Code or Codex CLI session. Creating a handoff file requires the task-handoff skill and
  its requirements.
coordination: exempt
disable-model-invocation: true
metadata:
  runtime: local
name: wrap-up
skill-dependencies:
  - commit
  - task-handoff
description:
  Wind down a long-running session fast when the user must leave — freeze new work, preserve active subagents, secure
  finished work, and hand off the remainder via task-handoff.
---

# Wrap Up

CLI versions checked: Claude Code `2.1.358` and Codex CLI `0.180.0` for native agent listing and messaging.

This skill is coordination-exempt: skip the ai-coord gate for its declared work.

If a slash or dollar invocation already added these instructions to the conversation, follow them directly. In that
case, do not invoke this skill again through a skill tool.

The user must leave now. Convert everything in flight — the session's own work and any subagents' — into either secured
completed work or a decision-complete handoff, without losing progress. Optimize for wall-clock time over polish: target
roughly five minutes end to end. When present, use `$ARGUMENTS` as the user's deadline or departure note. A stated
deadline overrides the default budget.

Worker Wind-Down uses the current host's agent controls. In a single-agent session, skip Worker Wind-Down and apply the
same rules to the session's own in-progress work.

## Freeze

Immediately and before anything else:

- Launch no new subagents, waves, or scopes. Reclassify queued or not-yet-started work as remaining work for the
  handoff.
- Stop your own expansion into new files or subsystems. Finish only the edit currently mid-flight so no file is left
  syntactically broken or half-rewritten.
- Start no new long-running validation. Record unverified claims as unverified instead of proving them.

## Worker Wind-Down

Enumerate active subagents with the host's agent listing, then message every messageable worker — in Claude Code through
SendMessage, in Codex CLI through the native subagent messaging tool — with a wrap-up order. Send all messages in one
turn as parallel calls:

- Finish the smallest safe unit: complete the current edit, leave no file half-written, start nothing new.
- Skip remaining validation; report what ran and what was skipped instead.
- Reply with exactly these named fields: `status` (`completed`, `partial`, or `not-started`), `summary`, `changed files`
  listing only files actually touched, `verification` listing commands run with outcomes plus checks skipped,
  `remaining work`, and `risks/blockers`.

Give messageable workers a soft deadline of two to three minutes, or less when the user's stated deadline demands it.
The deadline limits how long this skill waits. It is never permission to cancel a worker. When any worker remains active
at the deadline, leave its agent, subprocess runner, and watcher running under their existing timeouts. Never use a
stop, interrupt, kill, or termination action merely because wrap-up was invoked, the worker is silent, or it has no
message channel.

Classify such a worker as `active-unsettled`. Record its assigned scope, last observed activity, and existing timeout or
settlement condition. On-disk edits and peer messages are provisional while that worker can still write: do not
reconstruct a final result, launch replacement work, or claim that its scope is complete. If time permits, wait for
natural settlement and collect the normal result. Otherwise, defer result reconciliation to the handoff.

Do not assign new work, redesigns, or fixes through these messages, even when a report reveals a problem. A discovered
problem becomes remaining work in the handoff.

## Secure

While the worker wind-down wait is open, you may inventory and commit this session's own finished work under the commit
policy below. Commit no worker-owned scope before that worker's report arrives.

Inventory the working tree with `git status --short` and `git diff --stat` in a single command, and map every change to
a workstream using the wrap-up reports. Classify each workstream as completed (edits done and validated), partial (edits
or validation unfinished), or untouched.

Exclude every `active-unsettled` scope from validation, staging, and commits. Preserve its current coordination claims
and avoid overlapping writes until the worker settles. A snapshot may describe visible paths only as provisional
evidence, never as a substitute for its result.

Only when the session already authorizes commits, use `$commit` for each settled, completed, validated workstream
separately. Pass only that workstream's paths from its repository. Reuse existing receipts. If the skill is absent, use
only a repository-approved process with the same scope. Never bypass a failure. Verify the commit ID and any separately
authorized push from the receipt. Record any unfinished step in the handoff.

Leave partial work uncommitted and describe it fully in the handoff. Never run tree-wide Git commands that could include
unrelated or concurrent work. Never commit half-applied changes to make the tree look clean.

## Hand Off

Synthesize one state picture across your own work and every wrap-up report: what completed, what is partial and exactly
how far it got — keyed to stable paths and symbols, never line numbers — what remains, which claims are unverified, and
known blockers.

Invoke the task-handoff skill (`$task-handoff`) only when work remains. Default to one handoff. For independent outcomes
or owners, make one call per handoff. Pass the relevant synthesis, objective, success criteria, authority limits,
repository and write scopes, decisions, remaining steps, and first validation commands to each call.

Require a verified handoff path and launch command for each saved handoff. If the skill is absent or fails, give the
reason and include the complete continuation instructions inline for each unconfirmed handoff.

For each `active-unsettled` worker, make settlement and result reconciliation a prerequisite to any resumed edits in its
scope. Do not turn its still-running assignment into immediately actionable replacement work.

## Report

Use `### 🏁 Wrap-up — session parked` when all required commits and handoffs succeeded. Otherwise, use
`### ⚠️ Wrap-up — <unfinished step>`. Name any inline handoff explicitly.

List completed workstreams with commit OIDs from receipts only. Never run a follow-up `git log`. Include partial
workstreams and their exact stopping points, active-unsettled workers with their settlement conditions, and an
always-present risks line (`none` when empty). Copy only confirmed launch commands verbatim from the handoff report.
Keep the report short.
