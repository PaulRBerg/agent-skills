# Update Pull Request Workflow

Update an existing pull request with semantic change analysis. Load [posting.md](posting.md) before any external write.

## Validate Prerequisites

Use the same checks as `create-pr.md > Validate Prerequisites`. The `gh pr view` read below is the authentication check.
Resolve `<skill-dir>` to the absolute directory containing the owning `SKILL.md`. Update only metadata by default.

## Check for Existing PR and Fetch Its Body

```bash
gh pr view --json number,url,title,body,baseRefName,headRepositoryOwner,headRepository,headRefName,headRefOid
```

If you find no PR, stop with `No PR exists for this branch. Run the create-pr workflow first.` Cache the number, URL,
title, existing body, and base branch. The existing body is required input: preserve `Closes #X`, `Fixes #X`,
`Resolves #X`, `Related to #X`, and other issue references when regenerating the description. Never regenerate from the
user's instruction alone.

## Parse Arguments Naturally

Interpret as natural language:

- References to `title` → update title
- References to `description` or `body` → regenerate description
- Quoted text → use as a new title or append to the description
- `push`, `publish`, `publish code`, `publish commits`, or `publish branch` → explicit code-publication intent; push
  only after the disclosure review
- Everything else → additional context for the description

Without an explicit push or code-publication intent, update PR metadata only. Do not run unconditional `git push`.

## Semantic Change Analysis

Follow `writing.md > Semantic Change Analysis` with these differences:

1. Get the base branch from PR metadata, not arguments.
2. For code publication, fetch only that base branch.

   ```bash
   git fetch origin "+refs/heads/$base_branch:refs/remotes/origin/$base_branch"
   ```

3. For metadata-only updates, analyze the published PR diff at the verified head SHA. Exclude local changes.
4. Read the current PR body fetched above and preserve its issue references and any requested sections.
5. If the user provided additional context, append it naturally to the description.

Write the regenerated title and body in the voice from `writing.md > Informal Tone`.

## Execute Update

Run `posting.md > External-disclosure Review` on every changed field before this command:

```bash
# Title only
gh pr edit "$url" --title "$generated_title"

# Description only
gh pr edit "$url" --body-file "$generated_body_file"

# Both
gh pr edit "$url" --title "$generated_title" --body-file "$generated_body_file"
```

Verify the URL and requested fields with `gh pr view "$url"`. For metadata-only updates, display the `### ✅ PR updated`
receipt from `SKILL.md`. If the user also requested publication, wait for the publication result.

## Explicit Code Publication

Only when the parsed intent includes push or publish, review the branch diff, commits, PR body, and any generated
artifacts again under `posting.md > External-disclosure Review`. Recheck the PR head repository, branch, and SHA with
`gh pr view "$url"` and the same JSON fields. Stop if the target changed. Use
[PR Branch Publication](../SKILL.md#pr-branch-publication) for that exact head repository and branch. Read the PR again
and verify the head repository, branch, and reviewed SHA before claiming publication. Show the updated receipt only
after both operations succeed. Otherwise report each verified change and any incomplete work.

If the push or metadata edit fails ambiguously, follow `posting.md > Error Handling and Idempotency`. For that failure,
inspect the PR in all states. Do not rerun a write until you know the resulting state.
