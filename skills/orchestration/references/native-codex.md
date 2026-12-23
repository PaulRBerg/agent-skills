# Native Codex Adapter

Use this route when Codex orchestrates Codex workers. Use the shared contract in `SKILL.md` for planning, authority,
prompts, reconciliation, and completion.

Native multi-agent support is required. Stop with a compatibility blocker if the orchestration tools become unavailable.
Never invoke `codex exec` or replace this native route with a nested Codex process. Explicit Claude workers use their
own adapter.

## Native Agent Configuration

Before routing a wave, inspect the live `spawn_agent` schema and host restrictions. Check custom agent selection,
`fork_turns`, `model`, and `reasoning_effort`. A task name labels a thread. It cannot select a custom agent.

Resolve each setting in [Codex precedence order](https://learn.chatgpt.com/docs/agent-configuration/subagents). A custom
agent's `model` or `model_reasoning_effort` overrides the corresponding spawn value. Spawn values override `[agents]`
defaults, which override parent values. If spawn or defaults select a model without either supplying effort, Codex uses
that model's default effort. A custom file that sets only the model preserves the previously resolved effort. If these
rules prevent an explicit request, apply the shared incompatibility rule before launch.

When available, call `list_agent_models` to check the efforts for each model. Intersect the presets with supported pairs
and user constraints for both [Jev configuration routing](jev-routing.md) and local fallback. Use route `native-codex`.
Follow the routing rules for explicit requests outside the presets.

If the host or custom agent fixes a setting, omit its override. For a fixed model, restrict effort choices to that
model. When only the model is selectable, use `inherit_effort: true` for routing. This helper label does not prove that
the worker inherited the parent's effort. If neither setting is selectable, skip Jev.

Use these tiers as the local fallback when Jev cannot provide a sound selection:

| Research or implementation                                                             | Model           | Effort   |
| -------------------------------------------------------------------------------------- | --------------- | -------- |
| Routine lookup or mechanical edit                                                      | `gpt-6-luna`    | `xhigh`  |
| Survey or change with a known approach                                                 | `gpt-6.2-sol`   | `medium` |
| Review or change involving unfamiliar code, conflicting evidence, or design trade-offs | `gpt-6.3-astra` | `medium` |
| Deep root-cause investigation or change with subtle failure modes                      | `gpt-6.3-astra` | `high`   |
| Analysis or change with many interacting invariants and a high cost of error           | `gpt-6.3-astra` | `xhigh`  |

Use the same tiers for research and implementation. Research gathers evidence. The parent synthesizes it. Without an
explicit user override, keep Astra at `xhigh` as the ceiling and never select `low`, `ultra`, or `max`. Keep the
highest-tier agent's scope minimal and move deferrable validation to the validation owner.

Spawn every research or implementation worker with a self-contained prompt and `fork_turns: "none"`. This avoids copying
the parent conversation. Pass only the supported, selectable settings from the brief. Use a stable lowercase task name
derived from its manifest ID and scope. Preserve the visible `R1` or `A1` ID in the prompt and report.

A worker message to the parent ends the parent's `wait_agent` call. Each such wakeup costs a full parent model turn. In
every research and implementation prompt, tell the worker to put progress, evidence, and results in its final answer.
Permit a message to the parent only for a scope warning, or for a question whose answer the worker needs while it
continues other assigned work.

Honor each live concurrency limit. Count the parent once for a limit that includes it.
`agents.max_concurrent_threads_per_session` counts only open child threads. Account for other occupied slots under each
limit. When occupancy is unclear, use `list_agents` if available. Split wider manifests into waves that preserve
dependencies. The eight-agent limit still applies across implementation waves. With no reported cap, launch one worker
at a time.

Codex workers inherit the parent turn's sandbox and approval settings. Research instructions do not create a separate
read-only sandbox. For every research brief, require the shared no-edit boundary.

## Research Mechanics

For each selected research agent, call `spawn_agent` as configured above with the shared self-contained research prompt.
Start all agents that fit the current concurrency allowance without waiting between launches. Place any remainder in a
later research wave.

Wait for native results with `wait_agent`. Incorporate the returned findings into the parent plan or research-only
response per the shared Research Phase. Do not create progress, result, stderr, sentinel, or watcher artifacts. Treat
any reported edit as a contract violation.

## Plan Manifest

Use this exact host-specific table inside the shared `## Orchestration` plan section:

```markdown
| Agent | Wave | Depends on | Scope              | Model                                      | Effort                  | Implementation brief                                   | Completion evidence                 |
| ----- | ---- | ---------- | ------------------ | ------------------------------------------ | ----------------------- | ------------------------------------------------------ | ----------------------------------- |
| `A1`  | `1`  | `none`     | `<files/behavior>` | `<gpt-6-luna\|gpt-6.2-sol\|gpt-6.3-astra>` | `<medium\|high\|xhigh>` | `<outcome, edits, constraints, and stopping criteria>` | `<commands and observable results>` |
```

Fill selectable fields from explicit requests, the accepted Jev configuration, or the local tier fallback, in that
order. For other fields, identify the host or custom agent that controls the setting. Record the selection source in
each brief. Do not add artificial timeout budgets. The harness owns native agent lifetime and waiting.

## Execution Mechanics

The ai-coord session that performs writes owns the claim. Native Codex subagents inherit the parent session identity, so
the parent owns the coordination claim for every delegated write scope. When the guard recognizes the delegate, it
rejects `ai-coord draft`, `ai-coord start`, `ai-coord extend`, `ai-coord release`, `ai-coord bundle draft`,
`ai-coord bundle start`, `ai-coord wait`, or `ai-coord done` with exit 64 and
`lifecycle commands are not allowed from a delegate of <client>/<session>; the parent's claim covers this work`. Every
worker prompt must forbid those lifecycle commands and permit only `ai-coord status`, `ai-coord touched`,
`ai-coord inbox`, `ai-coord msg`, and `ai-coord finding`. Include this fact in every worker prompt so the parent's claim
is treated as authorization rather than a conflict. Unrelated claims on the exact assigned scope can still block work.

The native thread-ID guard requires an active delegate record. Missing lifecycle records can leave it unable to reject a
child's command. Worker prompts must require stopping writes and notifying the parent on a scope warning. These prompts
must also forbid workers from repairing claims themselves. Before resuming delegated edits, the parent re-acquires the
complete manifest scope union and requires `READY`. A child must not replace the union with its own subset.

Before implementation wave 1, the parent promotes the named draft recorded over the full manifest write-scope union
during the shared Plan Phase: `ai-coord start --draft <plan-slug>` (or `ai-coord bundle start --draft <plan-slug>` for
two or more Git roots). Only when promotion reports `no draft named ...`, use the plan's explicit
`ai-coord start '<label>' '<path>'...` fallback (or `ai-coord bundle start '<label>' '<absolute-path>'...`) over that
union. Require `READY` before launch.

When the claim queues or blocks, run `ai-coord wait` as a foreground command with a command timeout above its `-t` value
(300 seconds by default). In that case, apply the shared wake handling and repeat until `READY`. Never end the turn
between waits.

After finalizing the plan and receiving `READY` from coordination, call `spawn_agent` for each implementation worker
with:

- `fork_turns: "none"`.
- the selectable `model` and `reasoning_effort` values from its manifest row.
- a stable task name and a self-contained prompt satisfying the shared implementation prompt contract.

Start all independent workers that fit the concurrency allowance without waiting between calls. Reconcile the entire
wave before launching dependents. Never spawn more workers merely because a thread is quiet.

While any agent is running, use `wait_agent` with `timeout_ms: 900000`. It returns early for mailbox updates, completed
results, or user steering. A shorter timeout or a `sleep` call does not deliver a result sooner. It only adds idle
wakeups. Codex's native thread UI is the progress surface. Do not reproduce it with custom dashboards, polling loops,
wrapper artifacts, or synthetic percentages. Ground any concise user update in an actual agent result or harness state.

Practice wait economy. When `wait_agent` returns without a settled result, an actionable mailbox message, or user
steering, immediately call it again. Before that call, give the permitted fifteen-minute status update only when one is
due. Do not add analysis, extra narration, or `list_agents` round-trips during that idle wakeup. Reserve reasoning and
user-visible status for settlements, steering-worthy evidence, or that one compact update per roughly fifteen minutes of
elapsed wave time. Every idle wakeup otherwise costs a full model turn.

The user can inspect active CLI threads with `/subagents`. Match each control to the target thread's state.

- For a running agent, use `send_message` to relay user steering, correct course, or supply missing material context.
  Delivery can wait for a tool call to finish. Skip routine check-ins and replies that require no decision.
- For an authorized continuation on an idle agent, use `followup_task` on that same thread.
- To stop a running agent, use `interrupt_agent` when available. It interrupts the current turn and leaves the thread
  open. Otherwise, send a stop instruction with `send_message`. Confirm the stop from a terminal event or a current
  `list_agents` result when available. A queued message or previous status does not confirm a stop. Apply the shared
  cancellation rule to user stops.

## Collection and Failure Handling

Read each completed agent's final message. Require every field in the shared result contract. Apply the shared scope,
validation, dependency-gating, and working-tree reconciliation rules before starting the next wave.

A returned `status: blocked` is a plan blocker, not an infrastructure failure. An agent-tool error or a final result
missing required fields is an infrastructure failure only when the harness evidence supports that classification.

For that infrastructure failure, confirm the turn has stopped and inspect partial edits. Then use exactly one
`followup_task` on that same agent. Use a short verify-and-continue prompt naming the partial files and missing
evidence. Do not spawn a replacement agent. A second infrastructure failure blocks that agent and its dependents.

## Completion Report

Rely on native thread rendering while work runs. At settlement, render `### ✅ Orchestration completed` or
`### ⛔ Orchestration blocked` with the strategy, total agent count, and wave count. Include a compact per-agent table
with model, effort, result, and summary, then `### 📦 Changed`, `### 🧪 Verification`, `### 🧹 Polish` when applicable,
automatic cross-repository commit hashes when any, and `### Issues and caveats` with the shared contract's `Resolved`
and `Open` groups. Omit empty issue groups and the whole section when empty. Write `none` for other applicable empty
values.
