---
argument-hint: "[path] [--dry-run]"
compatibility: macOS 15 or later only. Deletions use the system `/usr/bin/trash` command.
disable-model-invocation: true
metadata:
  runtime: local
name: ai-prune
description:
  Prune agent scratch directories on macOS. Trash clearly outdated `.ai/` and `.cache/` entries. Leave `.ai/todos`
  untouched.
---

# AI Prune

If a slash or dollar invocation already added these instructions to the conversation, follow them directly. In that
case, do not invoke this skill again through a skill tool.

Review everything under `.ai/` and `.cache/`. Decide which entries are clearly outdated relative to the repository's
current state. Prefer to keep entries. Change only entries with concrete evidence that they are outdated.

This skill runs only on macOS. If `uname -s` is not `Darwin` or `/usr/bin/trash` is missing, stop and report. Outside a
dry run, move the matching entries to the macOS Trash.

## Arguments

- `path` (optional): Repository root or any path inside the repository. Default to the current directory.
- `--dry-run` (optional): Report the entries that a real run would trash without changing the filesystem.

## Never Touch

- `.ai/todos/` (including everything beneath it).
- `TODO.md` and `PROMPT.md` files anywhere: they are user-owned notes. Do not read or move them.
- Live agent state: coordination ledgers, leases, locks, inboxes, and notification queues (for example `.ai/coord/`,
  `.cache/job-leases/`). If another agent may currently write to a directory, treat it as live, not outdated.
- Tool-managed caches that the repository's configuration still uses (prettier, ruff, pytest, uv, vitest, coverage,
  bundler and package-manager caches). Tools regenerate them on demand. They are never "outdated".
- Anything modified within the last 24 hours, unless it is unambiguously a leftover of finished work.

## Workflow

1. Resolve the root. For a supplied file, use its containing directory. For a supplied directory, use that directory.
   Inside Git, resolve the Git root with `git -C "$start_dir" rev-parse --show-toplevel`. Outside Git, use the directory
   itself.

   Store the root as `repo_root`. If neither `.ai/` nor `.cache/` exists, stop.

2. Inventory both trees with modification times, excluding the protected paths:

   ```sh
   fd -H -I -l -t f -E todos -E TODO.md -E PROMPT.md . "$repo_root/.ai"
   fd -H -I -l -t f . "$repo_root/.cache"
   ```

   Keep `-I` because these trees are usually Git-ignored. Without it, nested ignore patterns (for example a global
   `PLAN.md` rule) silently omit entries from the inventory.

   Do not run per-file commands over the inventory. Read the listing. Open only files whose relevance is unclear.

3. Establish the present state of the repository: `git log --oneline -30`, the current tree, `README.md`, `AGENTS.md` or
   `CLAUDE.md`, and the task runner or tool configuration. Then assess each entry. Assess a whole directory only when
   the same decision applies to all its contents. Treat an entry as clearly outdated only when evidence such as the
   following applies:
   - A plan, handoff, thread, or report whose work is visibly complete in the Git history or the current tree.
   - Notes that reference files, symbols, branches, PRs, or tools that no longer exist.
   - Debriefs, evidence captures, renders, logs, or temporary directories (random suffixes, `.tmp`, dated run folders)
     from a task that has finished.
   - Caches or outputs for tooling the repository no longer configures.

   An earlier prune already judged the entries in a dated `.ai/archive/YYYY-MM-DD/` folder to be outdated. Treat each of
   these entries as clearly outdated, with two exceptions. Keep an entry that live docs, scripts, or configuration
   reference. Keep an entry that holds the only copy of a conclusion, an unfinished task, or a document that the user
   supplied. Raw captures, logs, scripts, screenshots, and intermediate data do not qualify for the second exception.
   Assess all other `.ai/archive/` entries by the evidence listed above.

   Keep and list as uncertain anything without such evidence, anything still referenced by live docs, scripts, or
   configuration, and anything protected above.

4. Apply the decisions unless `--dry-run` was given:
   - Move the outdated `.ai/` and `.cache/` entries to the Trash with `/usr/bin/trash -s <path>...` in one call for all
     entries. `-s` fails on the first path that cannot be moved. Never use `rm`. Finder can restore trashed entries.
     Still classify any borderline entry as "kept".
   - Do not move entries to `.ai/archive/`.
   - Remove directories under `.ai/` that became empty, except the protected ones.

5. Verify by re-running the inventory from step 2. Every path you acted on must be absent from its source. These
   directories are usually Git-ignored. Verify on the filesystem rather than with `git diff`.

## Completion

Report one outcome line, then a table with columns `Path`, `Action` (`trashed`, `kept`), and `Reason`. Include kept
entries only when you considered them and judged them uncertain. Do not list protected or obviously live paths. Keep
paths, commands, and diagnostics undecorated.

- Success: `🗑️ Trashed <n> from .ai and <m> from .cache · Kept <k> uncertain`
- No-op: `✅ Nothing outdated under .ai or .cache · Kept <k> uncertain`
- Dry run: `🔎 Would trash <n> from .ai and <m> from .cache · Kept <k> uncertain`
