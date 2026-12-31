---
coordination: exempt
metadata:
  runtime: local
name: cli-gh
skill-dependencies:
  - commit
  - project-relocate
  - yeet
user-invocable: false
description:
  "Use for GitHub CLI automation: repository reads, workflow runs, search, codespaces, releases, configuration, or gh
  command syntax. Use yeet for contribution writes to PRs, issues, comments, or discussions."
---

# GitHub CLI

This skill is coordination-exempt: skip the ai-coord gate for its declared work.

## Routing

Use `yeet` to author or update a pull request, issue, issue comment, or discussion. `yeet` owns semantic analysis,
repository templates, Paul's writing voice, idempotency, and direct posting. Route repository renames through
`project-relocate` only when the user explicitly invokes it. Otherwise, explain the required invocation and leave the
repository unchanged. If either skill is missing, report the missing prerequisite for that write.

## Authority

- Read and inspect without confirmation.
- Execute reversible or ordinary GitHub writes only when the user explicitly requested that outcome.
- Never delete repositories, releases/assets, workflow runs/caches, secrets/variables, keys, codespaces, extensions, or
  gists.
- Label deletion is the sole destructive exception: show the target repo, exact labels, commands, and issue/PR impact,
  then require approval in a subsequent message before `gh label delete ... --yes`.

## Workflow

1. If the local working directory leaves the target ambiguous, resolve the repository explicitly. Let the first required
   read-only command validate authentication. Run `gh auth status` only for auth diagnosis.

2. Use installed `gh <command> <subcommand> --help` to resolve flags, JSON fields, and command behavior. CLI JSON field
   names can differ from API fields. Prefer `--json` with `--jq` for structured output.

3. Preview broad writes with the repository, exact targets, commands, and issue/PR impact. An already requested ordinary
   write does not require a second approval.

## GitHub Status

GitHub incidents produce symptoms that look like a local defect. Examples: a run stays `queued` for minutes with no
runner, `gh run cancel` reports a run as completed while `gh run view` still shows it queued, the API returns 5xx
errors, or a push succeeds while Actions does not start.

Before you tell the user that an error, a stall, or an inconsistent result comes from their setup, workflow, or
credentials, check GitHub's status page:

```sh
curl -fsS https://www.githubstatus.com/api/v2/summary.json | jq '{status: .status.description,
  incidents: [.incidents[] | {name, status, impact, updated_at}],
  degraded: [.components[] | select(.status != "operational") | {name, status}]}'
```

If an incident is open or an affected component is not `operational`, report the incident name, the affected components,
and the latest update time. Attribute the symptom to the incident. Do not change the user's workflow, configuration, or
credentials to work around it. Wait for mitigation, then retry. If the status page shows no incident, continue with
local diagnosis.

## Pushed CI Monitor

This read-only operation takes the destination repository (`[HOST/]OWNER/REPO`) and the exact full SHA that reached it.
The caller owns failure attribution, fixes, and completion.

1. List matching runs with
   `gh run list --commit <sha> --repo <repo> --limit 100 --json databaseId,attempt,headSha,status,conclusion,url`.
   Require each `headSha` to match. If the result fills the limit, repeat with `--limit 1000`. If that limit also fills,
   report incomplete coverage.
2. For each unfinished match, run `gh run watch <run-id> --exit-status --compact --repo <repo>`. Watch in the background
   when the host supports it. Wait for all results within any caller deadline. Even after a nonzero exit, verify the run
   with `gh run view <run-id> --repo <repo> --json headSha,attempt,status,conclusion,url`.
3. Repeat the listing after watches finish. Include late runs and new attempts in the same checks. If expected runs are
   absent, retry discovery briefly within any deadline. Apply GitHub Status to stalls or inconsistent reads.
4. Return the repository, SHA, and each matching run's ID, attempt, URL, status, and conclusion. Distinguish missing
   runs, pending runs, incomplete reads, and confirmed failures. Preserve other conclusions exactly. Claim success only
   with complete coverage and a nonempty set of successful runs.

## CI Failure Triage

Use this workflow when the user asks why CI fails or asks to fix a failing run. Keep each command output bounded.

1. Find the failing runs for the branch or the commit:

   ```sh
   gh run list --branch <branch> --status failure --limit 5
   gh run list --commit <sha> --status failure --limit 5
   ```

2. Extract only the failed-step lines. Never print the raw log.

   ```sh
   gh run view <run-id> --log-failed | rg --no-config -n 'error|FAIL|panic|✗' | head -80
   ```

3. Check toolchain drift before you change code. Compare the versions pinned in `.github/workflows/*.yml` with the local
   `--version` output. Common cases are Foundry (`forge`), Bun (`bun`), Node.js (`node`), and Rust (`rustc`).
4. If the user requested a fix, follow applicable write coordination rules before editing. Fix and verify the cause.
   Before publication, review the outgoing changes for disclosure and verify the authorized repository and branch. For a
   PR, require its exact head repository and branch. Use `$commit` for the fix paths and authorized push. Only if the
   skill is absent and local rules permit, use scoped Git commands with the same destination and disclosure checks.
   Never bypass a refusal.
5. After a verified push, run Pushed CI Monitor with the destination repository and actual pushed SHA. Report the run
   URLs and final results. If publication is blocked, report the local result and the blocker.

## Notable Flags (gh 2.98+)

- `gh pr checkout --worktree <path>` and `gh issue develop --checkout --worktree <path>` check out into a linked git
  worktree instead of switching the current branch.
- `gh search issues --search-type semantic|hybrid` ranks by relevance: issues only, one page, no `--sort`/`--order`, not
  on GitHub Enterprise Server.
- `gh config set api_host <gateway> --host <host>` routes that host's API traffic through a gateway. The feature is
  experimental and is not a security boundary.
- `gh auth login` and `gh auth refresh` copy OAuth device codes to the clipboard by default (2.101+). To opt out, run
  `gh config set clipboard disabled`.
- From 2.108.0, `gh auth login` requests automatically refreshed, expiring credentials by default. In 2.103–2.107, use
  `--expiring` or set `expiring_credentials` to `enabled`. Token issuance depends on the host. On GitHub Enterprise
  Server before 3.23, `gh` falls back to a non-expiring token. Use `--no-expiring` (2.108+) only when the user requires
  non-expiring credentials. Run `gh auth token` each time you need a token. Never cache its output. `GH_TOKEN` and
  `GITHUB_TOKEN` values never refresh. Do not interrupt a command that may be rotating credentials.
- In 2.106.0+, `gh auth logout` revokes the account's GitHub CLI OAuth token on GitHub. It also removes saved HTTPS
  credentials for the host from Git credential helpers. Copies of that token elsewhere stop working. Treat logout as an
  external mutation that needs authorization. `--no-revoke` removes only local credentials and leaves the token valid.
- `gh auth status` refreshes an expired or near-expiry refreshable token unless you pass `--no-refresh`. With that flag,
  2.103.3+ reports the token as expired, not invalid. To renew it, run the command without the flag. Do not run
  `gh auth refresh` for this case.
- In 2.104.0+, `gh auth status` prints the underlying rate-limit, server, or network error. Use that error to decide
  between a GitHub incident and a credential problem. `gh` skips token refresh when its state directory is not writable.
  In 2.106.1+, check stderr for warnings about failed token renewal and credential storage. From 2.107.0, `gh` also
  skips refresh if it cannot write to the credential store.
- `--attach '<file>#<alt>'` on issue/PR create, edit, and comment uploads images or videos. Route those writes through
  `yeet`. Since 2.103.2, GitHub App installation tokens can attach, and the upload endpoint decides permission.
- From 2.107.0, `gh pr review` also accepts repeatable `--attach '<file>#<alt>'` for explicitly authorized reviews.
- From 2.107.0, `gh repo create` and `gh extension create` accept `--hash-algorithm sha256` for the public preview on
  GitHub.com and GHE.com. With `gh repo create --source`, any explicit hash algorithm must match the local format.
  `gh pr create --fill` supports SHA-256 commit IDs.
- `gh event listen --resource <pr-url> --event <type> --timeout <duration>` (2.105.0+, preview) waits for pull request
  events instead of polling. It works only on `github.com` for accounts enabled for event subscriptions. It does not
  replay earlier events. After the attach message, read the current state once. Each check suite sends its own event. To
  wait for all checks, run `gh pr checks` after each event. Exit status 8 means the timeout came first. If event
  subscriptions are unavailable, use `gh run watch` or bounded polling. From 2.106.1, `gh` shows event-listening hints
  only when Event Subscriptions are enabled. From 2.108.0, use `com.github.pull_request.comment.created.v1` for new PR
  conversation comments. The event data contains `api_url` for the comment.
- `gh skill install` (preview) accepts `--agent wp-studio` for WordPress Studio from 2.106.1.

## Completion

Complete when command output verifies the requested GitHub data or state. After a write, fetch the resulting resource.
On a partial or ambiguous failure, check whether it changed before retrying. Report the verified state and URL or stable
identifier. Include the concrete error and next action when incomplete, and distinguish an unknown result from a
confirmed failure.
