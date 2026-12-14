# Native Claude Adapter

Use this route when Claude Code orchestrates Claude workers. Use the shared contract in `SKILL.md` for planning,
authority, prompts, reconciliation, and completion.

## Configuration

Before routing each new brief, inspect the callable Agent schema and the
[subagent settings](https://code.claude.com/docs/en/sub-agents#choose-a-model). Apply these constraints to Jev and the
local fallback. Report any conflict with the user's choices before launch.

- If the user names a custom agent, verify its availability, instructions, and tools against the assigned authority. Use
  it as `subagent_type`. Preserve its model and effort unless the user overrides them.
- With `CLAUDE_CODE_SUBAGENT_MODEL_FORCE=1`, omit `model`. Claude Code ignores the definition's model and uses
  `CLAUDE_CODE_SUBAGENT_MODEL`. If that variable is unset, expect the parent model except for built-in Explore, which
  keeps its default.
- If the model is adjustable, pass the selected alias through `model`. An alias cannot guarantee a version. For an exact
  ID, verify that the effective settings or an existing compatible agent definition select it. Omit the per-call model
  in that case.
- `CLAUDE_CODE_EFFORT_LEVEL` overrides per-call and agent effort. Respect the effective setting and any cap.
- For `subagent_type: "fork"`, skip Jev. Forks inherit the parent's model and effort.

Follow [Jev configuration routing](jev-routing.md) with route `native-claude` for the remaining choices. Use these tiers
as the local fallback:

| Work                                                                              | Model    | Effort             |
| --------------------------------------------------------------------------------- | -------- | ------------------ |
| Bounded research or routine implementation                                        | `sonnet` | `medium` or `high` |
| Involved research across unfamiliar subsystems                                    | `opus`   | `medium` or `high` |
| Hardest research: many components with interacting invariants                     | `opus`   | `xhigh`            |
| Semantic or cross-cutting implementation                                          | `opus`   | `high`             |
| Hardest implementation: interacting invariants or difficult algorithmic reasoning | `fable`  | `high`             |

Under this default selection, Fable at `high` is the ceiling and Fable is implementation-only. Under that selection,
research agents use Sonnet or Opus. When the user excludes Fable, use `opus` at `xhigh` for the hardest implementation.

For non-fork calls with adjustable [`effort`](https://code.claude.com/docs/en/sub-agents#choose-an-effort-level)
(v2.1.292+), this skill explicitly requests the accepted Jev effort or the fallback tier's effort. An explicit user
effort replaces both. Verify support for the level on the selected model and pass it through `effort`.

If the tool lacks that parameter, route with `inherit_effort: true`. Without a per-call or agent effort, check
`CLAUDE_CODE_EFFORT_LEVEL`, then any turn override, then `CLAUDE_CODE_SUBAGENT_EFFORT`. If none applies, only a worker
on the parent's model inherits the session effort. Do not create agent files to expose settings. Record the selected
effort and selection source in each brief.

Put the manifest ID and scope in `description`, for example `A1 — <scope>`. Omit
[`name`](https://code.claude.com/docs/en/sub-agents#subagent-names), which can launch a teammate when agent teams are
enabled. Let Claude Code select foreground or background delivery. Respect the session's concurrency limit. If Agent
reports `Concurrent subagent limit reached`, wait for a free slot before launching pending briefs.

## Research

Launch research through Agent with `subagent_type: "Explore"` by default. Use stable IDs `R1` to `R3`. Apply
Configuration above. Start independent agents together, within any host concurrency limit. When Plan Mode prescribes
exploration, these agents provide it. The parent writes the plan and launches no planning agents.

Include all task-relevant repository constraints in each prompt. Built-in Explore skips
[project instructions at startup](https://code.claude.com/docs/en/sub-agents#what-loads-at-startup). If a custom
definition overrides Explore, verify its tools and instructions before use. Request `medium` thoroughness for bounded
surveys or `very thorough` for multi-subsystem investigations. Require the shared research result fields. Prohibit
edits, design decisions, and plans.

Explore agents can refuse to create files and to run state-changing commands, including scratch files and throwaway
processes. Then they return `blocked`. Keep research briefs to read-only probes. When evidence needs disposable
fixtures, a throwaway process, or a scratch script, assign that probe to the parent or to an implementation agent's
validation.

An Explore agent can finish without a reusable agent ID. When its launch or result gives an ID, use `SendMessage`
addressed to that ID for the one continuation that the shared Research Phase permits. Without an ID, the agent is
one-shot. In that case, carry the missing evidence into the consolidated open questions or blockers.

## Plan Manifest

Use this table in the shared `## Orchestration` plan section:

```markdown
| Agent | Wave | Depends on | Scope              | Model                                    | Effort                                                  | Implementation brief                        | Completion evidence                 |
| ----- | ---- | ---------- | ------------------ | ---------------------------------------- | ------------------------------------------------------- | ------------------------------------------- | ----------------------------------- |
| `A1`  | `1`  | `none`     | `<files/behavior>` | `<sonnet\|opus\|fable\|user preference>` | `<selected\|fallback tier\|inherited\|user preference>` | `<outcome, constraints, stopping criteria>` | `<commands and observable results>` |
```

Keep table cells to one line. Put longer briefs under per-agent headings. Do not invent native runtime limits.

## Implementation

The parent acquires and retains the full manifest write-scope claim. Require `READY` before launch. For a blocked claim,
run `ai-coord wait` with Bash `run_in_background: true`. On each wake, follow the shared coordination rules and resubmit
the complete claim.

Claude subagents inherit the parent session identity. The claim authorizes their assigned writes. The delegate guard
cannot distinguish them from the parent, so every brief must prohibit coordination lifecycle commands. Name the parent
session and explain that disjoint siblings are not conflicts. An unrelated claim on the exact assigned files can block
writes. On a scope warning, workers must stop writes and notify the parent instead of repairing claims themselves.

Launch implementation through Agent with `subagent_type: "general-purpose"` by default. Apply Configuration above. Start
independent workers together. Start dependents only after reconciling their prerequisites.

Only forks inherit the planning conversation. Supply the complete shared implementation prompt contract. Require the
exact shared result keys, including `changed_files` and `residual_risks`. Retain each returned agent ID for
continuation.

## Progress and Failure Handling

Post one brief research or implementation launch update. Use Claude Code's native progress rendering. Do not build
dashboards or polling loops. A text-only progress report does not prove completion.

For a mid-task correction, use [`SendMessage`](https://code.claude.com/docs/en/sub-agents#resume-subagents) with `to`
set to the running agent's ID. A message does not grant permissions. If the agent finishes before delivery, the message
can restart it. Count that restart as the one continuation.

On cancellation, use `TaskStop` with the affected background task ID and confirm exit. Never resume a worker the user
stopped. Do not message a canceled agent, even after `TaskStop`.

Wait for a terminal result, error, or completion notification from each required agent. A launch acknowledgement, task
row, quiet period, or permission prompt does not settle it. Require final outcomes from background checks before
reconciling the wave. Check for model substitution warnings and fallback notices. The user can inspect model and effort
in `/tasks`. When available, check
[`resolvedModel` and `modelsUsed`](https://code.claude.com/docs/en/hooks#pretooluse-input) against the request.
Resolving an alias to a matching full ID is expected.

Treat output cut short by an API error or `maxTurns` as partial, even if it includes a final message. A turn limit alone
does not prove infrastructure failure. For a tool error or missing fields, verify the cause and inspect partial edits.
When the shared contract permits continuation, use `SendMessage` once with `to` set to the returned agent ID. Name the
partial files and missing evidence. Wait for the resumed run's terminal outcome. This retry does not count as a new
implementation agent.

If a needed continuation fails or lacks an ID, the implementation agent is blocked. The only exception is a harness
stall. Verify that the worker stopped and the assigned write scope is untouched. Only then may you relaunch once with
the same brief and model. That retry also does not count as a new implementation agent. Ordinary timeouts, task
blockers, and validation failures do not qualify.

## Completion Report

Use `### ✅ Orchestration completed` after all required work is verified, or `### ⛔ Orchestration blocked` otherwise.
Include strategy, worker family, agent and wave counts, and a compact per-agent result table. Follow the shared
completion contract for changed files, exact verification, polish, commits, and issues.
