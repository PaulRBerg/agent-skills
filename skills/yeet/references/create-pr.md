# Pull Request Workflow

Create GitHub pull requests with semantic change analysis, intelligent defaults, and minimal friction.

## Validate Prerequisites

See `context.md > Auth Validation` for GitHub authentication. The repository context read below is the auth check.

**Collect repo context once** (also confirms the repo and remote exist):

```bash
<skill-dir>/scripts/yeet-context.sh repo
```

Resolve `<skill-dir>` to the absolute directory containing the owning `SKILL.md`. Before pushing or creating the PR,
load `posting.md > External-disclosure Review` and review the exact title, body, reviewers, labels, and branch contents
that will be published.

Set `repo` to `repository.nameWithOwner`. Use `repository.defaultBranchRef.name` as the default base branch unless args
specify a base.

Run the existing-PR check in the same turn as the context call. Stop before any write if either check fails.

## Parse Arguments Naturally

- "draft" or "--draft" → draft mode
- "test-plan" or "--test-plan" → include test plan section
- "to X" or "base=X" → target branch X (default: repo default branch)
- If no base was passed, use `repository.defaultBranchRef.name` from repo context
- "review=X" or "reviewers=X" → add reviewer(s)
- Quoted text → custom title
- Everything else → additional context for description

## Fetch Base And Check Commits

Fetch the selected base branch only:

```bash
git fetch origin "+refs/heads/$base_branch:refs/remotes/origin/$base_branch"
```

Run `git rev-list --count "refs/remotes/origin/$base_branch..HEAD"`. If the fetch or count fails, stop and report the
error. If the count is zero, stop with "No commits to create PR from".

## Semantic Change Analysis

Follow the process in `writing.md > Semantic Change Analysis`. Write the title and body in the voice from
`writing.md > Informal Tone`.

**Test Plan** (only if `--test-plan` flag): Add a "## Test Plan" section with testing/validation approach, manual steps,
or checklist.

Request reviews only from people or teams the user named as reviewers. Leave `reviewers` empty otherwise. GitHub can
request reviews automatically from code owners.

Use an admonition only for a material warning that would otherwise be missed.

**Issue linking:** If an issue number was referenced in the conversation (e.g., "fixes #42", "for issue #100"), append
`Closes #NUMBER` to the PR body so the issue auto-closes on merge.

## Check for Existing PR

```bash
BRANCH=$(git symbolic-ref --short HEAD) || exit 1
gh pr list --repo "$repo" --state open --head "$BRANCH" --json number,url
```

If the lookup fails, stop and report the error. Continue only when the command succeeds and returns `[]`. If a PR
exists, report its URL. Do not create or update a PR.

## Create New PR

Use [PR Branch Publication](../SKILL.md#pr-branch-publication) for `$BRANCH` on the verified `origin` repository. Pass
the verified head explicitly so `gh` cannot select another push destination or create a fork.

```bash
args=(--title "$generated_title" --body "$generated_body" --base "$base_branch")
if [[ ${draft_mode:-} == true ]]; then args+=(--draft); fi
if [[ -n ${reviewers:-} ]]; then args+=(--reviewer "$reviewers"); fi
gh pr create --repo "$repo" --head "$BRANCH" "${args[@]}"
```

Read back the PR with `gh pr view "$url" --json url,headRepositoryOwner,headRepository,headRefName,headRefOid`. Verify
the head repository, branch, and reviewed SHA before displaying the `### 🚀 PR created` receipt from `SKILL.md`.

On failure: check the specific error (auth, branch protection, validation) and follow
[posting.md > Error Handling and Idempotency](posting.md#error-handling-and-idempotency) — run the idempotency check
before any retry.
