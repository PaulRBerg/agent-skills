# Writing Great Skills

Compact authoring guidance adapted from Matt Pocock's
[writing-great-skills](https://github.com/mattpocock/skills/tree/697d4ce9742da558fd1ba6697c8e9775e2e302dd/skills/productivity/writing-great-skills)
(SKILL.md + GLOSSARY.md). The link preserves the historical source layout. The exact local import revision is
unrecorded. The upstream successor is
[writing-for-agents](https://github.com/mattpocock/skills/tree/main/skills/productivity/writing-for-agents).

A skill makes a stochastic system reliably satisfy an observable contract. Predictability means reaching the intended
outcome while preserving the contract, not following an identical path.

## Contents

- [Observable contract](#define-the-observable-contract)
- [STE authoring and review](#apply-the-ste-profile)
- [Self-containment](#keep-independently-installed-skills-self-contained)
- [Shared workflows](#compose-skills-around-a-shared-operation)
- [Context and invocation](#spend-context-deliberately)
- [Structure and examples](#structure-instructions-and-examples)
- [Frontmatter dialect](#frontmatter-dialect)
- [Representation and routing](#choose-the-smallest-useful-representation)
- [Execution](#write-for-reliable-execution)
- [Background reporting](#design-background-reporting)
- [Presentation](#keep-presentation-substantive)

## Apply the STE Profile

Before writing or changing skill prose, read [asd-ste100.md](asd-ste100.md) completely. Apply its STE-based profile
during writing. Complete its meaning and style review before finishing. Preserve obligation strength, uncertainty,
conditions, technical precision, and protected literal content. Use this profile for prose in frontmatter, instructions,
references, examples, and agent-facing metadata descriptions. Do not claim official ASD dictionary compliance.

## Define the Observable Contract

Write the smallest interface that makes success checkable:

- **Outcome**: the state or artifact the user should receive. Default to a report in chat. Write a file only when the
  user asks for one or a later step reads it.
- **Invariants**: rules that must hold on every valid path.
- **Preferred defaults**: opinionated choices that explicit user intent or repository evidence may override.
- **Authority**: which reads, local writes, external writes, and destructive actions are allowed or gated.
- **Routing**: prerequisites, tools, scripts, and conditional references needed for each branch.
- **Stop conditions**: states that require a different workflow, missing authority, or user-owned input.
- **User communication**: the kickoff, progress, decision, blocker, and completion events worth surfacing, with the
  smallest useful output shape for each. For long interactive work, specify when to announce intent and report observed
  changes while work continues.
- **Completion evidence**: the command, inspection, or artifact that proves the outcome.

Let the agent choose the path inside that contract. Prescribe a sequence only when ordering is safety-critical, a
prerequisite determines the next action, or a deterministic helper is the simpler interface.

Make completion criteria both checkable and demanding enough to force the required legwork. Prefer criteria such as
"every modified model accounted for and the scoped check passes" over subjective states such as "understanding reached."

## Keep Independently Installed Skills Self-Contained

Put reusable guidance in the owning skill. Discover target-project conventions at runtime. Do not share references
across skills or depend on another repository unless that repository is required to perform the task.

## Compose Skills Around a Shared Operation

When different workflows need the same stable operation, check whether it has a useful standalone outcome. If it does,
reuse an existing skill or apply the [creation criteria](maintain-skills.md#choose-the-smallest-useful-change). Keep a
small implementation detail in a helper when the project can distribute it with its callers.

- Give the shared skill one contract for inputs, outputs, checks and failure handling. Keep its rules, scripts and
  assets together. Resolve their paths from the owning skill. Avoid dependencies back to callers.
- Each caller retains its trigger, preparation, permissions and delivery. Name the shared step, when it applies and what
  evidence the caller needs to continue. For example, a converter can run the same checks as a standalone repair skill,
  then correct its source and rebuild instead of editing the generated file.
- Declare each direct dependency in `skill-dependencies`, including conditional calls. Verify that every supported
  installation can resolve it. If users install skills separately, avoid reaching into a sibling directory.
- Check the shared operation alone and through each caller. Verify that a missing dependency or failed check cannot
  produce a false success report.

## Spend Context Deliberately

Choose whether the client can select the skill automatically. Automatic discovery can add the description to the agent's
context. Require explicit invocation when the user should decide whether the skill runs.

- **Automatic selection.** Keep the client's default invocation policy. Codex shortens descriptions first when its
  initial list reaches the context budget. It may then omit skills. Put the main use case and its trigger words first.
  Give each distinct branch one trigger phrase. [Codex skill documentation](https://learn.chatgpt.com/docs/build-skills)
- **Explicit invocation only.** In Claude Code, set `disable-model-invocation: true`. Keep `user-invocable` at its
  default so users can run `/name`. In Codex, set `policy.allow_implicit_invocation: false` in `agents/openai.yaml`.
  Users can still select the skill with `$name` in Codex CLI and IDE extensions. Write a one-line summary for the user.
  [Claude Code invocation control](https://code.claude.com/docs/en/skills#control-who-invokes-a-skill) and
  [Codex invocation policy](https://learn.chatgpt.com/docs/build-skills#optional-metadata)

If Codex omits a known skill from the initial list, use its supplied `SKILL.md` path or look up its name in the
supported skill locations. Apply the client's invocation policy before using it.

Inline what every branch needs. Route conditional detail directly from `SKILL.md`. The wording of the link must say when
to read it. Co-locate a concept's definition, rules, and caveats. Keep each meaning in one authoritative place.

Treat the environment as a source of truth. Read scripts, configuration, directory layouts, and command help directly
when a cheap lookup answers the question. Document conventions, reasons, and pitfalls that those lookups do not reveal.
Repeat discoverable facts only when the lookup cost justifies maintaining a copy.

Judge context economy relative to the current target models. Remove a sentence when it does not change their behavior.
Resolve disagreements with representative runs rather than intuition. Prioritize concise descriptions because they can
load before the skill body.

Prefer domain-first capability names such as `large-file-refactor`. Keep memorable verb-based exceptions when clearer.
Use familiar domain terms from the user's prompts, docs, and code. Omit identity the skill body already states.

## Structure Instructions and Examples

Use Markdown headings for instructions and lists for steps whose order or completeness matters. If a prompt mixes
instructions with variable inputs or examples, mark those boundaries with descriptive tags such as `<input>` and
`<example>`. Explain a constraint's purpose when that helps the agent apply it to an unfamiliar case.

Add a small set of examples when a routing decision, output shape, or tool call is easy to misread. Use realistic inputs
and vary the details that should change the result. Cover the ordinary path and any consequential exception. When a
branch requires a tool, state when to call it and which result controls the next step. Show a valid invocation when
arguments are easy to confuse.

## Frontmatter Dialect

`ai-skillet doctor` accepts an extended top-level field union:

- Portable: `name`, `description`, `license`, `compatibility`, `metadata`, `allowed-tools`.
- Claude Code: `when_to_use`, `argument-hint`, `arguments`, `disable-model-invocation`, `user-invocable`,
  `disallowed-tools`, `model`, `effort`, `context`, `agent`, `background`, `hooks`, `paths`, `shell`.
- Repository: `coordination`, `skill-dependencies`.

Unknown fields are errors. `metadata` maps strings to strings. Tool, argument, and path fields accept strings or string
lists. `hooks` is a mapping. `effort` accepts `low`, `medium`, `high`, `xhigh`, or `max`.

`context` accepts only `fork`. `shell` accepts `bash` or `powershell`. `agent` and `background` require `context: fork`.
The workflow in [create-skill.md](create-skill.md) defines invocation defaults and dependency policy.

Use portable-only validators such as `skills-ref` or `agentskills` only when a distribution target explicitly requires
the strict portable format. They do not replace the canonical local gate.

## Choose the Smallest Useful Representation

| Content                                                              | Put it in                    | Decision rule                                                                |
| -------------------------------------------------------------------- | ---------------------------- | ---------------------------------------------------------------------------- |
| Intent, authority, routing, exceptions, evidence judgment            | `SKILL.md`                   | The model must interpret it on every applicable path.                        |
| Deterministic computation, parsing, formatting, validation, recovery | `scripts/`                   | Repetition, exactness, or failure handling justifies code.                   |
| Closed structural shape                                              | Schema plus validator        | Types, required fields, enums, and relationships are mechanically checkable. |
| Conditional detail, long examples, API or schema documentation       | `references/` or `examples/` | Only some branches need the context.                                         |
| Templates, media, or files copied into output                        | `assets/`                    | Runtime uses the file without loading it as instructions.                    |

Prefer one deep helper with a small interface over scripts that mirror prose steps. Keep the caller-visible invariant in
prose. Document the CLI and compact result. Leave the implementation algorithm in code. A helper earns its place when
logic is repeated, deterministic, exact, or recovery-heavy. A shell pipeline past roughly five lines, real error
handling, or a recurring long heredoc is a strong signal.

Before selecting a runtime or writing a helper, follow [script-standards.md](script-standards.md). Keep stdout compact.
Normal runs should not require reading the source.

Aim for `SKILL.md` under 500 lines. Move sections past roughly 50 lines when they are not core workflow. Move prose,
examples, or schema documentation past roughly 100 lines into a reference when not core to every branch. Link references
directly from `SKILL.md`, one level deep, with a routing sentence. Add a table of contents to references over 100 lines.
For files over 10,000 words, give targeted search patterns in `SKILL.md`. Keep a required rule inline if a direct
pointer still fails to route reliably.

Bundle a schema only with a real validation route. Keep semantic meaning and permissions in prose. Put output templates
in `assets/`. Omit repository-style support files, scratch artifacts, and authoring notes that runtime agents do not
use.

## Write for Reliable Execution

State outcomes, invariants, and completion evidence as positive, observable acceptance criteria. Keep a negative
instruction only for an explicit user exclusion or when it is the clearest concise guard against a consequential safety,
authority, destructive-action, scope, or likely model-failure boundary.

If a workflow completes prematurely, sharpen its completion criterion first. Split later steps behind a real context
boundary only when observed behavior still justifies it.

Make authority and follow-through concrete:

- State that explicit user instructions take precedence over skill defaults. Define each approval by action and scope,
  including the target. When a clear request or prior approval covers both, proceed unless a required separate approval
  is missing. Preserve safety rules, policy, host restrictions, and required approvals for destructive or external
  actions.
- Name routine steps that existing authority covers. Assign routine verification to the agent. Do not require approval
  solely for the amount of work.
- Resolve discoverable facts before asking. Use stated assumptions for routine reversible choices. Ask when missing
  user-owned input would change scope, safety, or the intended outcome. Continue independent work.
- Before requesting approval, prepare the concrete result the user must review within existing authority. When a skill
  rule causes a pause, identify the rule and the action still lacking authorization.
- Finish authorized work through its required validation. Diagnose ordinary errors and timeouts. Retry or change the
  approach within the same authority. Name real stop conditions, including read-only scope, hard limits, and missing
  authority. Treat progress summaries, offers to continue, and milestones as updates while required work remains.
- Apply new user directions to the active task. Carry forward completed work and requirements that still apply. Keep
  one-time decisions and precautions specific to that task. When maintaining durable guidance, remove expired cautions
  and preserve standing rules.

For example, a migration skill can show how different authority changes the next action.

```text
<example>
Input: Prepare and verify the migration locally.
Action: Write the migration and test it on the local fixture. Report the test result.
</example>
<example>
Input: Prepare and apply the migration to staging.
Action: Write the migration and run local checks. If they pass, apply the migration to staging.
Verify the staging schema and report the result.
</example>
<example>
Input: Prepare and apply the migration to staging.
Policy: A separate staging approval is required and pending.
Action: Finish local checks. Ask for approval to run the specific migration on staging.
</example>
```

Choose the smallest checks that prove the changed behavior and satisfy repository requirements. Add regression tests for
meaningful failure modes, not tests that mirror a reversible text or configuration edit. Reuse passing evidence while
its inputs remain unchanged. Broaden or repeat checks only for new edits, failures, or unresolved risk. If a required
check cannot run, report the check and the reason. Credit only the behavior the evidence covers.

Specify delegation when it helps: independent scopes, dependencies, write ownership, and one owner for aggregate checks.
Use the smallest effective team. Honor the user's delegation preference and host limits. Keep dependent mutations
sequential. A file-count threshold alone is not a reason to delegate.

## Design Background Reporting

When a skill launches background jobs or agents, decide whether the wait may be long or opaque from expected runtime and
uncertainty, fan-out or waves, meaningful milestones, and the state already visible in the host. Do not use a universal
time cutoff.

Make the main agent own monitoring and user reporting until every required unit settles. Announce the units or scope in
flight and the evidence that will prove completion. Reuse a host-native progress surface only when it exposes meaningful
live state. Otherwise, report observed phase changes and milestones. Give sparse factual updates during quiet periods.

Never infer completion from elapsed time, event counts, or activity. Use a progress bar or percentage only with an exact
settled/total denominator. Finish with a compact report distinguishing completed, blocked, failed, and timed-out units,
their evidence, and the next action.

## Keep Presentation Substantive

Lead with the outcome and keep the output shape proportional to the information:

- Make the final report readable on its own. Include the outcome, material assumptions, verification, and unresolved
  issues when relevant. Use terms the reader can understand without progress updates or tool output.
- Prefer concise, direct prose for simple results. Add headings, lists, and tables when they clarify the information. Do
  not require a multi-section report for a one-line outcome. Honor the user's requested format.
- Use `🔎` preview/read-only, `⏳` running, `✅` verified success, `⚠️` caveat/approval/risk, `⛔` blocked/not written,
  `❓` unknown, and `↩` reverted/rolled back consistently. Pair every status symbol with text.
- Use at most one non-status domain icon per heading. Reserve tables for repeated fields, trees for real structure, and
  progress bars for measured numerators and denominators.
- Keep commands, machine-readable output, identifiers, confirmation tokens, diagnostics, safety wording, and copied
  downstream content undecorated.
- Keep decoration in the reporting wrapper unless the requested artifact calls for it. Do not inject emoji into code,
  product copy, user prose, external contributions, or structured data by default.
