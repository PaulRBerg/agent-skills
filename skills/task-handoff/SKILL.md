---
argument-hint: "[task-to-handoff]"
compatibility:
  Requires Git, `ai-handoff` on PATH, and local file-write access. Clipboard copying needs `pbcopy`/`pbpaste` on macOS,
  or `wl-clipboard` (Wayland) or `xclip` (X11) on Linux. `create --no-clipboard` needs no clipboard tools. Generated
  launch commands require an authenticated Codex CLI.
coordination: exempt
metadata:
  runtime: local
name: task-handoff
skill-dependencies:
  - orchestration
description:
  Create one decision-complete task handoff in its repository or on the Desktop for cross-repository work, return a
  command for a fresh interactive Codex session, and recommend Codex subagent delegation for complex tasks.
---

# Task Handoff

CLI versions checked: Codex CLI `0.179.0` for `codex -C` and Plan mode.

This skill is coordination-exempt: skip the ai-coord gate for its declared work.

If a slash or dollar invocation already added these instructions, follow them directly. In that case, do not invoke this
skill again through a skill tool.

Prepare one self-contained handoff for the next agent to continue the selected task. Write only the local handoff file.
Do not implement, edit tracked files, commit, push, launch Codex, or change ignore configuration.

Task-handoff writes one decision-complete file for a fresh, separate session. For a simple task, that isolated file is
enough for direct execution in the receiving session. For a complex task, resolve `~/.agents/skills/orchestration` to
its expanded absolute directory, require a readable `SKILL.md` there, and embed that absolute skill path in the handoff.
Direct the receiving session to load it from Plan mode and use the handoff as its task specification so Codex subagents
can implement it. Do not rely on bare `$orchestration` discovery.

Task-handoff still creates exactly one file and never launches orchestration itself. Use task-handoff when work
continues later or elsewhere, and orchestration when implementing requested work now.

## Select the work

Use `$ARGUMENTS` when present. Otherwise infer the next unfinished step from the last assistant response and relevant
transcript. Treat the task as a scope selector: retain only evidence needed for that work.

Resolve discoverable facts before writing. While preserving user and concurrent-agent changes, inspect every involved
repository's instructions, relevant task surface, and working-tree state, and distinguish completed work, partial work,
and remaining work. Run these reads for multiple involved repositories in one parallel batch. If the task is already
complete, report the evidence and create nothing. Ask only when an unresolved choice materially changes scope, safety,
execution approach, verification, repository membership, or handoff placement.

Classify the handoff from the user's requested outcome, expected evidence, and authorized actions. Reason about the
task. Do not keyword-match it. Select exactly one lowercase category:

- `implementation`: change code, configuration, documentation, or data to reach a defined end state.
- `investigation`: explain a bounded symptom, behavior, or failure with evidence and a recommended next action.
- `research`: answer or compare options using collected evidence and deliver a recommendation or decision record.
- `audit`: assess a defined surface against explicit criteria and report prioritized, evidence-backed findings.
- `operations`: carry out a bounded maintenance, release, migration, or coordination workflow with state checks and
  rollback boundaries.

When a task contains supporting work from another category, use the category of its primary deliverable.

Classify its execution approach as `simple` or `complex`. Mark it complex only when delegation would materially improve
latency, correctness, or verification, such as independently implementable scopes, dependency waves, multiple or
unfamiliar subsystems, or a brief likely to exceed roughly 25-30 minutes. File and repository count alone are not
complexity signals. Otherwise mark it simple.

Infer repositories from local paths and relevant context. Do not include the current repository merely because the skill
runs there when the task selects only other repositories. Create exactly one handoff file, whether the task touches one
repository or many. A single-repository handoff belongs in that repository at
`<REPOSITORY>/.ai/task-handoffs/<HANDOFF_NAME.md>`. A cross-repository handoff belongs at
`~/Desktop/.ai/task-handoffs/<HANDOFF_NAME.md>` only when it spans at least two repositories. For cross-repository work,
include every involved repository and choose the first repository to tackle as the Codex launch directory. Stop before
writing when the repository set or the required operation order is unclear.

Choose one meaningful unique filename matching `^[A-Z][A-Z0-9]*(_[A-Z0-9]+)*[.]md$`. Do not force a `PLAN_` prefix. If
the target exists, add a semantic qualifier, falling back to `_YYYY_MM_DD_HHMMSS` only when no meaningful qualifier
distinguishes it.

## Create the handoff

Compose the semantic draft body in a new scratch file outside every involved repository, for example under `$TMPDIR`.
Write it in one operation. The draft must be non-empty and begin immediately with one H1 heading. Do not add YAML
frontmatter or begin the draft with `---`. Never add `## Handoff category`, `## Execution status`, or
`## Handoff cleanup`. `ai-handoff create` reserves and appends them.

Make every body decision-complete for an agent with access to the named repositories but none of this transcript.
Include:

- objective, success criteria, and explicit exclusions.
- verified current state, partial changes, and completed prerequisites.
- changes keyed to stable paths, symbols, interfaces, schemas, or commands rather than line numbers.
- task-specific evidence, procedure, material edge cases, and failure behavior.
- targeted validation, acceptance scenarios, and rollout, compatibility, or authority requirements.
- exact repository-relative write scopes, recorded before publication with
  `ai-coord draft --name <handoff-slug> '<label>' '<path>'...`. For two or more Git roots, use
  `ai-coord bundle draft --name <handoff-slug> '<label>' '<absolute-path>'...`. Derive the name from the handoff
  filename stem: lowercase it, replace `_` and characters outside `[A-Za-z0-9._-]` with `-`, and truncate to 40
  characters (for example `NAMED_DRAFTS_IN_HANDOFF_SKILLS.md` becomes `named-drafts-in-handoff-skills`).

  Include the ready-to-run promote command `ai-coord start --draft <handoff-slug>` (or
  `ai-coord bundle start --draft <handoff-slug>`) ahead of the explicit `ai-coord start '<label>' '<path>'...` fallback
  (or `ai-coord bundle start '<label>' '<absolute-path>'...`) over the same scope union. Use the fallback only when
  promotion reports `no draft named ...`, such as after the draft expires in seven days or the ledger is replaced. Use
  `--recursive` only when the handoff genuinely cannot enumerate a subtree. Recording a draft changes coordination state
  only, grants no scope, and remains within this skill's coordination exemption. Autonomous findings triage is the
  exception: see the noninteractive triage section below.

- assumptions resolved from repository evidence or explicit user decisions.

Carry existing user approvals and their exact scope, conditions, and exclusions into the handoff. Distinguish them from
actions still awaiting approval so the receiving session can continue authorized work without repeating settled
questions. A handoff does not itself grant approval or override the receiving host's restrictions.

Add a `## Execution approach` section. For a simple task, direct the receiving session to execute this one isolated
handoff without invoking orchestration. For a complex task, write the resolved absolute directory path of
`~/.agents/skills/orchestration` into the execution approach. Reuse the earlier resolution and readable `SKILL.md`
check. Resolve and verify it again only if you have not done so or the location changed. Explicitly direct the receiving
session to enter Plan mode, load the skill from that path, and use this file as the decision-complete task
specification. Do not name only `$orchestration`. Let orchestration choose the smallest effective subagent team instead
of prescribing its manifest here.

For that complex task, retain the resolved directory for `--before-work-skill` when validating and publishing so the
generated Codex prompt also names the skill and directs the receiving session to load it before any task work. Stop
before writing the handoff if the installed skill cannot be resolved.

Tailor the body to its category. An implementation handoff specifies the intended change, data flow, and compatibility.
An investigation handoff specifies the question or symptom, available evidence, reproduction or observation method, and
the decision the findings must support. A research handoff specifies questions, sources or evidence to collect,
alternatives, and recommendation criteria. An audit handoff specifies the assessed surface, criteria, evidence method,
and severity or prioritization model. An operations handoff specifies preconditions, ordered state transitions,
authority boundaries, observability, and rollback or recovery.

For a cross-repository handoff, add a `## Repository order` section with the single bundle promote command above a
numbered sequence. Retain the explicit bundle fallback alongside it. Its first item must name the repository to tackle
first. Every item must name the canonical root, role, exact write scope, prerequisite or handoff condition,
repository-local validation, and its own ready-to-run `ai-coord start` command. Also state the combined acceptance
criteria.

For that cross-repository handoff, use literal repository-relative paths without globs. Use directories only with
`--recursive`. When exact wording is material, use direct transcript excerpts. Otherwise, summarize relevant context to
keep the handoff compact. Leave no placeholders, open task choices, or references that require the old chat. The CLI
requires the exact line `## Repository order` in every cross-repository draft.

When placement or the repository set is uncertain, pre-validate before investing in the body. Pass every involved
repository with `--repo`. For cross-repository work, pass the first repository to tackle as `--launch-repo`. Omit
`--launch-repo` only when exactly one repository is involved and its default is suitable:

```sh
ai-handoff create --check \
  --repo '<candidate-repository>' \
  [--repo '<additional-repository>' ...] \
  [--launch-repo '<first-repository-to-tackle>'] \
  [--before-work-skill '<resolved-orchestration-directory>'] \
  --category '<task-category>' \
  --task '<concise-task>' \
  '<HANDOFF_NAME.md>'
```

This validates the repository roots, optional launch repository, category, filename, target placement, and required
ignore rule without reading a draft or writing anything. For a complex handoff, include `--before-work-skill` with the
resolved absolute `orchestration` directory. For a simple handoff, omit it. The option validates that the directory is
absolute and contains a readable `SKILL.md`. The command prints tab-separated `target`, `launch_repo`, and `category`
rows.

Publish with one call after the body is complete:

```sh
ai-handoff create \
  --repo '<candidate-repository>' \
  [--repo '<additional-repository>' ...] \
  [--launch-repo '<first-repository-to-tackle>'] \
  [--before-work-skill '<resolved-orchestration-directory>'] \
  --category '<task-category>' \
  --task '<concise-task>' \
  --draft '<scratch-draft-path>' \
  '<HANDOFF_NAME.md>'
```

`ai-handoff` canonicalizes each repository to its physical Git toplevel and deduplicates them. The optional launch
repository must be involved. With exactly one repository, it defaults to that repository. For a complex handoff, pass
the same `--before-work-skill` value used during validation. This appends a final prompt sentence that directly names
`<resolved-orchestration-directory>/SKILL.md` and requires loading it before any task work.

The CLI validates the draft, appends YAML frontmatter recording `category`, `created`, `launch_repo`, `repos`, `origin`,
and `task`, plus the fixed category, execution-status, and cleanup contracts, then atomically publishes a new target
without overwriting. It copies the generated Codex command and verifies the exact bytes through the platform's clipboard
tools. Errors are written to stderr with an `ai-handoff: ` prefix. Usage errors exit 2 and operational errors exit 1. On
a correctable validation error, fix the draft or arguments and rerun the same command: failure leaves no handoff behind.
There is no temporary run directory, cancel command, or manual target cleanup.

The appended `## Handoff cleanup` section contains one command:

```sh
ai-handoff archive '<absolute-handoff-path>'
```

The receiving agent runs that command only after completing the handoff. It archives to
`$HOME/.local/share/task-handoffs/archive/<origin-name>/`, where `<origin-name>` is the basename of the directory
containing `.ai`. A collision receives a UTC `_YYYY_MM_DD_HHMMSS` suffix. This skill never archives handoffs itself.

For noninteractive ai-coord findings triage, uppercase the finding ID only in the deterministic filename
`FINDING_<UPPERCASE_ID>.md`. Preserve the ledger ID's original spelling in the exact machine-readable line
`Source finding: <ID>` in the semantic draft body, then publish without clipboard access:

```sh
ai-handoff create --no-clipboard \
  --repo '<candidate-repository>' \
  --category '<task-category>' \
  --task '<concise-task>' \
  --draft '<scratch-draft-path>' \
  'FINDING_<UPPERCASE_ID>.md'
```

This mode keeps publication and structural validation but skips clipboard copying and verification. The autonomous
triage worker runs as an ai-coord delegate that rejects lifecycle commands, so it skips `ai-coord draft` and the promote
command and records only the explicit `ai-coord start '<label>' '<path>'...` (or
`ai-coord bundle start '<label>' '<absolute-path>'...`) command over the scope union. Never overwrite an existing
deterministic finding handoff: resolve the existing handoff before creating another one. When creating a finding handoff
interactively rather than through the autonomous triage runtime, run the following only after successful publication so
the ledger record moves from `pending` to `handed-off`. Preserve the ledger ID's original spelling:

```sh
ai-coord finding handoff '<original-id>' --path '.ai/task-handoffs/FINDING_<UPPERCASE_ID>.md'
```

Read the tab-separated stdout rows as the final record: `handoff`, `launch_repo`, `category`, and `command`. Never
execute the command.

## Report

On success, finish with `### ✅ Task handoff ready — <task>`. List the final record's handoff path, canonical launch
repository, category, selected execution approach, and exact Codex command in one code block. Do not repeat the handoff
body or mention clipboard copying or verification.

For a blocker, finish with `### ⛔ Task handoff not written — <reason>` and state that no handoff file was created.
