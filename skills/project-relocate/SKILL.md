---
argument-hint: <new-name> | <source-path> <destination-path> [--local-move] [--dry-run]
disable-model-invocation: true
metadata:
  runtime: local
name: project-relocate
description:
  "Preview, move or rename a project folder with or without Git. Preserve Codex and Claude Code session references. For
  GitHub renames, update the repository and origin URL."
---

# Project Relocate

CLI versions checked: Claude Code `2.1.358` and Codex CLI `0.180.0` for Claude project directories, Codex rollout
metadata, and `codex resume -C`.

If a slash or dollar invocation already added these instructions to the conversation, follow them directly. In that
case, do not invoke this skill again through a skill tool.

Review all planned changes to the folder, its files, Git, GitHub, and agent sessions before you apply them. Keep
user-facing previews and completion reports to affected surfaces and aggregate file and occurrence counts. Do not list
replacement paths or per-file counts unless the user explicitly requests them.

## Scope

- With one name, rename the current project folder. Run the local relocation helper from that project's root.
- With two paths, move the source folder to the destination. By default, both paths must have the same folder name. If
  the folder names differ and the project identity stays the same, pass `--local-move` to both preview and apply. A move
  preserves the project name, GitHub identity, and `origin` when present. Preview missing parent directories before
  creating them.
- For a non-Git project or a repository without remotes, change only local files, folders, and continuity references.
- For a repository with any remote, require a valid GitHub context. A rename also changes the GitHub repository and the
  `origin` URL.
- When the project has an active Claude Code or Codex transcript, update literal old paths in
  `${CLAUDE_CONFIG_DIR:-~/.claude}/projects`, `~/claude/projects` when present, and
  `${CODEX_HOME:-~/.codex}/config.toml`.
- Treat Codex rollouts, archives, history, and session databases such as `state_5.sqlite` as read-only. Use active
  rollout metadata to find threads that can resume from the destination workspace.
- Even without active transcripts, update Codex Desktop workspace paths under `${CODEX_HOME:-~/.codex}`. Limit these
  edits to the `settings` table in `.codex-global-state.sqlite` and the legacy `.codex-global-state.json` file. Skip
  symlinks. Check workspace roots, sidebar settings, and working directories for Claude imports. Update a Desktop
  project name only when its sole root equals the source and its name equals the source folder name. Preserve custom
  names and names of projects with multiple roots.
- On rename, update absolute project paths, exact name fields, whole-line project names or headings, and matching GitHub
  URLs. Preserve other old-name occurrences, including imports, prose, and command selectors.
- For any move, replace only the old absolute project path inside project files.
- By default, use tracked files in Git and ordinary text files in non-Git folders. In both cases, skip `PROMPT.md`,
  `TODO.md`, and symlinks before reading replacement candidates. Prune VCS directories, dependencies (including Python
  virtual environments), caches, and generated build directories during discovery.
- When the user explicitly authorizes updates to notes, dependencies, caches, or generated files, pass
  `--include-local-state` to both preview and apply. This includes those text files while preserving file permissions.
  Symlinks, binary files, and `.git` remain excluded.
- The helper honors `CLAUDE_CONFIG_DIR` and `CODEX_HOME`. In Claude stores and Codex config, it replaces only the
  absolute project path.
- Do not modify other transcript stores, archives, remotes, or repositories.

## Workflow

1. Resolve the source project from the first of two path arguments, or from the current directory for a rename. Use the
   helper's preview to check the continuity scope.
   - For Claude Code, the helper requires a regular `*.jsonl` file directly inside the
     [project directory](https://code.claude.com/docs/en/sessions.md#where-transcripts-are-stored). The helper skips
     symlinks. Claude Code keeps ASCII letters and digits in the absolute path. It replaces each other UTF-16 code unit
     with `-`. For names longer than 200 units, it keeps the first 200 and appends `-` and a hash of the full path.
   - With a nonempty `CLAUDE_CONFIG_DIR`, a valid `CLAUDE_CODE_PROJECT_DIR_NAME` pins the directory. Otherwise the
     helper uses the derived name. Different projects can share a derived name, such as `foo-bar` and `foo_bar`.
   - The helper checks top-level `cwd` values in the first 100 lines, up to 4 MiB per file. A transcript matches if its
     working directories all resolve to the project or its subdirectories. A pinned directory requires a match. A
     derived directory also qualifies if no transcript supplies a `cwd`.
   - The helper updates paths in place for pinned directories, identical derived names, and derived directories with
     both matching and unrelated transcripts. If a different destination directory already exists for a move, the helper
     stops.
   - For Codex, the helper reads `session_meta` from `.jsonl` and `.jsonl.zst` rollouts in
     `${CODEX_HOME:-~/.codex}/sessions`. The saved working directory must be the project root or a subdirectory. The
     helper requires a valid thread ID.
   - If neither store has an active transcript for the project, skip Claude store and Codex config edits. Still check
     Codex Desktop settings.

2. Resolve the skill directory and run the helper from the project root to produce a read-only preview. Use `uv` to
   select Python 3.14 or later for standard library Zstandard support.

   ```sh
   uv run <skill-dir>/scripts/project-relocate.py <new-name> --dry-run
   ```

   For a move, run from any directory. If the folder names differ, add `--local-move` to preserve the project identity.

   ```sh
   uv run <skill-dir>/scripts/project-relocate.py <source-path> <destination-path> --dry-run
   ```

   Require a real source directory and a vacant destination outside the source. Reject source symlinks. Check the
   preview for commands, directory moves, replacement files, occurrence counts, rollback coverage, source and
   destination paths, and the exact confirmation token.

   - For a non-Git folder, expect `"non_git": true` and `"local_only": true`. Keep both paths outside Git. Reject
     non-Git folders that contain nested repositories.
   - For Git, require a clean worktree. Linked worktrees and external Git directories are unsupported. For a GitHub
     rename, require the source folder name to match the GitHub repository name. Moves preserve the GitHub identity even
     when these names differ. For repositories without remotes, expect `"local_only": true`.
   - Local renames use `local:<old>-><new>`. GitHub renames use `<owner>/<old>-><owner>/<new>`. Moves use
     `move:<absolute-source>-><absolute-destination>`.

   If a rename reported Codex threads, use `--renamed-from <old_root>` only on the move immediately after that rename.
   Pass the rename preview's absolute `old_root` to both the move preview and apply. That sibling path must still be
   vacant. The helper also matches rollout headers at the original path. The token becomes
   `move:<old_root>-><absolute-source>-><absolute-destination>`.

3. If `--dry-run` was requested, summarize the preview as described below and stop. A successful dry run must not change
   the GitHub repo, remote, folder, config, transcripts, or project files.

4. Present a compact preview, then continue in the same turn unless `--dry-run` was requested. Treat the rename or move
   request as authorization for the planned mutations. Do not require a separate confirmation message. For a local-only
   preview, state that no GitHub or `origin` change occurs. Lead with `### 🔎 Relocation preview — no changes made`.
   Summarize GitHub, source and destination folders, origin, aggregate replacement counts, and rollback coverage. Use
   short prose or a compact table. If any preview fact changes, regenerate the preview and continue within the requested
   scope.

   For moves, state whether parent directories need creation. If applicable, show the unchanged GitHub identity and
   `origin`.

   Summarize the Codex Desktop files and occurrences in `codex_desktop`. Report the number of Codex thread IDs in
   `codex_resume`. Keep the IDs and their destination directories in the helper output unless the user requests them. If
   `shared_claude_directory` is true, report that the helper will leave the shared Claude directory in place.

5. Pass the preview's exact token to the helper internally:

   ```sh
   uv run <skill-dir>/scripts/project-relocate.py <new-name> --apply --confirm '<exact-preview-token>'
   ```

   For a move, pass both paths and the preview's `move:` token instead. If the folder names differ, repeat
   `--local-move`.

   The helper re-runs preflight, backs up every replacement file, applies deterministic literal replacements, and
   attempts rollback on failure. The helper commits Codex Desktop settings after file replacements. If the transaction
   fails, it attempts to restore the previous settings and reverse the move. Avoid concurrent workspace edits in Codex
   Desktop. If the settings change during the operation, check the rollback result before you repeat the preview. Never
   bypass its clean-tree, target-path, or token checks.

6. Verify the destination with `pwd -P` from the new folder. Search the eligible files for remaining old paths or names.
   Report intentional remaining matches separately. For repositories with remotes, also run `gh repo view` and
   `git remote get-url origin`.

   If a moved Python environment retains old paths, reinstall its locked packages with the project's existing package
   manager. Then rerun the project's test command.

## Completion

Dry-run completion is a summarized mutation preview with zero writes. Apply completion requires the destination folder
and affected continuity references to agree with the preview. Verify the GitHub identity and `origin` for repositories
with remotes. Require a clean verification report. If rollback is incomplete, stop and lead with
`### ⛔ Rollback incomplete`, then report every failed rollback action before doing anything else. On success, use
`### ✅ Project relocated` and a surface/expected/verified table. Keep helper JSON, confirmation tokens, commands,
paths, URLs, and rollback errors exact and undecorated.

If `shared_claude_directory` is true, report that the helper kept sessions from multiple projects in the original
directory. Give the user `claude --resume <session-id>` to
[resume by ID across project directories](https://code.claude.com/docs/en/sessions.md#resume-by-session-id-or-name).

Verify the Codex Desktop settings against the `codex_desktop` preview. If the app still shows cached paths, tell the
user that a reload may be necessary.

Report the number of Codex thread IDs in the apply result. A folder-filtered session list can still use the previous
working directory. To resume a specific thread from the moved workspace, give the user the
[Codex resume command](https://learn.chatgpt.com/docs/developer-commands?surface=cli#cli-codex-resume) in the form
`codex resume -C '<destination-cwd>' '<thread-id>'`. The explicit `-C` overrides `tui.resume_cwd`. Use the ID and its
destination directory from `codex_resume`. If an ID has multiple destination directories, use the directory for the
workspace the user wants to resume. Shell-quote both arguments and verify that the destination directory exists.
