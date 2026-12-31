---
argument-hint:
  <create-pr|update-pr|create-issue|update-issue|issue-claude-code|issue-codex-cli|issue-sablier|comment-issue|create-discussion|update-discussion|comment-discussion>
  [options]
compatibility: Authenticated GitHub CLI >= 2.97.0
coordination: exempt
effort: high
metadata:
  runtime: local
name: yeet
skill-dependencies:
  - commit
  - model-name
description:
  "Use for GitHub PR/issue/discussion workflows: create/update PRs, issues, or discussions and post issue or discussion
  comments; triggers include yeet."
---

# GitHub Contribution Workflows

CLI versions checked: Codex CLI `0.180.0` for `codex doctor --json`.

This skill is coordination-exempt: skip the ai-coord gate for its declared work.

Create or update GitHub contributions from repository evidence, using the matching workflow's templates, idempotency
rules, and Paul's writing voice.

## Prerequisites

Validate the local GitHub CLI session with the first required read-only `gh` command in each workflow. Resolve
`<skill-dir>` once to the absolute directory containing this `SKILL.md`.

This skill, rather than the target repository, bundles the `yeet-context.sh` helper. Invoke it as
`<skill-dir>/scripts/yeet-context.sh`. Never search for it in the target repository. Prefer the helper when the workflow
needs repository, template, discussion, label, or issue/PR thread context.

For YAML issue forms, invoke `<skill-dir>/scripts/issue-form.py`. `inspect` fetches and normalizes the selected live
form. `render` validates answers keyed by field ID and produces the exact Markdown body plus posting metadata. The
helper never selects a template, writes answers or titles, performs an external-disclosure review, or posts externally.
All issue creation and update workflows apply `references/context.md > Issue Metadata Permissions` before resolving or
passing metadata. Rendered template metadata describes requested values, not the viewer's authority to apply them.

Before any PR remote operation, check repository policy. If it prohibits the operation or is unreadable or invalid, stop
and report the restriction. Metadata-only PR updates do not require a clean checkout, local commits, or remote tracking.

General GitHub automation and unrelated reads fall outside this skill.

## PR Branch Publication

Apply the workflow's publication permissions and disclosure review before every push.

Verify commits ahead of the base. Use Reviewed Push from `$commit` with the full reviewed SHA and exact PR head
repository and branch. Authorize a new branch only for PR creation. Require verified publication or a verified matching
head.

Only if the skill is absent and local rules permit, verify the clean worktree and index, attached branch, reviewed HEAD,
and exact push destination. Stop on a mismatch or uncertainty. If the remote head differs, permit only a fast-forward or
authorized new branch. Run `git push "$remote" "${reviewed_sha}:refs/heads/$head_branch"` only in that case. Verify the
remote branch SHA against the reviewed SHA. Never force a push or bypass a refusal. If publication fails or remains
uncertain, follow [posting.md](references/posting.md#error-handling-and-idempotency).

## Workflows

Each workflow is fully documented in its reference file. Load the appropriate reference based on user intent. Then read
the shared reference sections that the workflow names (`posting.md`, `writing.md`, `context.md`) in one parallel batch.

| Workflow           | Trigger                                                                   | Reference                          |
| ------------------ | ------------------------------------------------------------------------- | ---------------------------------- |
| Create PR          | "create PR", "open PR", "yeet a PR"                                       | `references/create-pr.md`          |
| Update PR          | "update PR", "edit PR"                                                    | `references/update-pr.md`          |
| Create Issue       | "create issue", "file issue" (generic repo)                               | `references/create-issue.md`       |
| Update Issue       | "update issue", "edit issue", "relabel issue"                             | `references/update-issue.md`       |
| Claude Code Issue  | "Claude Code issue", "report bug in CC"                                   | `references/issue-claude-code.md`  |
| Codex CLI Issue    | "Codex issue", "report bug in Codex"                                      | `references/issue-codex-cli.md`    |
| Sablier Issue      | "Sablier issue", "sablier-labs issue"                                     | `references/issue-sablier.md`      |
| Comment on Issue   | "comment on issue", "reply on issue", "post a comment"                    | `references/comment-issue.md`      |
| Create Discussion  | "create discussion", "start discussion"                                   | `references/create-discussion.md`  |
| Update Discussion  | "update discussion", "edit discussion"                                    | `references/update-discussion.md`  |
| Comment Discussion | "comment on discussion", "reply on discussion", "edit discussion comment" | `references/comment-discussion.md` |

Each workflow reference links only the shared context, writing, or posting guidance it needs. Every authored body or
comment must follow [posting.md > Model Co-signature](references/posting.md#model-co-signature). When the user requested
creation or update, post directly. Do not add a confirmation gate. After a failed write, run the linked idempotency
check before any retry.

Never check an external template attestation unless repository or user evidence verifies it. If a required attestation
or field cannot be verified, ask for that missing fact rather than inventing agreement. Agent-status decoration belongs
outside the authored contribution. Add emoji to a PR, issue, discussion, or comment only when the user's content or the
thread's register calls for it.

## Completion

The workflow is complete when the requested contribution exists in its final authored state and the returned GitHub URL
is verified. For updates/comments, report the changed artifact once. Determine the outcome from readback, not the
command's exit status: creation can succeed before a metadata mutation fails.

Use `### 🚀 <artifact> created`, `### ✅ <artifact> updated`, `### ✅ Comment posted`, or `### ✅ Comment updated`,
followed by one Markdown link containing the repository, number, and title or action. Add a compact field list only when
base, draft state, reviewers, labels, or changed fields matter. For verified partial success, report the created or
updated artifact and identify omitted or failed metadata.

Use `### ⛔ <artifact> not <action>` only for confirmed noncompletion. If readback is inconclusive, report the outcome
as unverified. Include the concrete error, idempotency result, and next action. Keep `gh` output, JSON, diagnostics,
template fields, URLs, and authored contribution text exact and undecorated.
