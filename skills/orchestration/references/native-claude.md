# Native Claude Adapter

Use this route when Claude Code orchestrates Claude workers. Use the shared contract in `SKILL.md` for planning,
authority, prompts, reconciliation, and completion.

## Configuration

Before each new brief launches, follow [Jev configuration routing](jev-routing.md) with route `native-claude`. Use these
model tiers as the local fallback when Jev cannot provide a sound selection:

| Work                                                                              | Model    | Effort             |
| --------------------------------------------------------------------------------- | -------- | ------------------ |
| Bounded research or routine implementation                                        | `sonnet` | `medium` or `high` |
| Involved research across unfamiliar subsystems                                    | `opus`   | `medium` or `high` |
| Hardest research: many components with interacting invariants                     | `opus`   | `xhigh`            |
| Semantic or cross-cutting implementation                                          | `opus`   | `high`             |
| Hardest implementation: interacting invariants or difficult algorithmic reasoning | `fable`  | `high`             |

Under this default selection, Fable at `high` is the ceiling and Fable is implementation-only. Under that selection,
research agents use Sonnet or Opus. When the user excludes Fable, use `opus` at `xhigh` for the hardest implementation.

Use the Agent tool's supported model aliases or the user's exact supported model. If the user names a custom agent,
verify its availability and use that type. Its tools and instructions must support the assigned authority boundary.
Report an incompatibility before substituting.

[Claude Code v2.1.292](https://github.com/anthropics/claude-code/blob/main/CHANGELOG.md#21292) added per-call `effort`.
Inspect the callable Agent schema before selecting effort. For supported non-fork calls, this skill explicitly requests
passing the accepted Jev effort through that parameter. On local fallback, this skill explicitly requests passing the
tier's effort from the table above. An explicit user effort replaces both. Use only levels supported by the tool and
selected model.

[Claude Code v2.1.317](https://github.com/anthropics/claude-code/blob/main/CHANGELOG.md#21317) changed the default.
Without the parameter, a subagent on a model other than the parent's does not inherit the session effort. It runs at
that model's saved or default level. If the tool lacks that parameter, route with `inherit_effort: true`. The parameter
is ignored for `subagent_type: "fork"`, which inherits the parent's effort. Preserve a custom agent's configured effort
unless the user overrides it. Do not create agent files to expose effort. Record the selected effort and selection
source in each brief.

Let Claude Code select foreground or background delivery. Only a terminal result, error, or completion notification
settles an agent. A launch acknowledgement, task row, quiet period, or permission prompt does not settle it. Reconcile a
wave only after every required terminal outcome arrives.

## Research

Launch research through Agent with `subagent_type: "Explore"` and the selected explicit model. Use stable IDs `R1` to
`R3`. Pass effort according to Configuration above. Start independent agents together, within any host concurrency
limit. When Plan Mode prescribes exploration, these agents provide it. The parent writes the plan and launches no
planning agents.

Include all task-relevant repository constraints in each prompt. Explore does not load project `CLAUDE.md`. Add a
thoroughness hint: `medium` for bounded surveys or `very thorough` for multi-subsystem investigations. Require the
shared research result fields. Prohibit edits, design decisions, and plans.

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

Launch implementation through Agent with `subagent_type: "general-purpose"`, the selected model, and a description such
as `A1 — <scope>`. Pass effort according to Configuration above. An explicit compatible custom agent choice replaces
`general-purpose`. Start independent workers together. Start dependents only after reconciling their prerequisites.

Agents receive none of the planning conversation. Supply the complete shared implementation prompt contract. Require the
exact shared result keys, including `changed_files` and `residual_risks`. Retain each returned agent ID for
continuation.

## Progress and Failure Handling

Post one brief research or implementation launch update. Use Claude Code's native progress rendering. Do not build
dashboards or polling loops. A text-only progress report does not prove completion.

An Agent tool error or final message missing required fields can be an infrastructure failure. Inspect partial edits
before continuing. For that failure, use `SendMessage` addressed to the returned agent ID once. Name the partial files
and missing evidence. Preserve prior context. This retry does not count as a new implementation agent.

If no ID was returned, or continuation fails, the agent is blocked. There is one exception: after a harness stall,
verify that the assigned write scope is untouched. Only then may you relaunch once with the same brief and model. That
retry also does not count as a new implementation agent. Ordinary timeouts, task blockers, and validation failures do
not qualify.

## Completion Report

Use `### ✅ Orchestration completed` after all required work is verified, or `### ⛔ Orchestration blocked` otherwise.
Include strategy, worker family, agent and wave counts, and a compact per-agent result table. Follow the shared
completion contract for changed files, exact verification, polish, commits, and issues.
