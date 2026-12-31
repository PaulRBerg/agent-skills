---
argument-hint: "[--dry-run] [package ...] [repo-path ...]"
compatibility: The plan and catalog helpers require uv and Python 3.14+. The direct writer requires Node.js 24+.
effort: medium
metadata:
  runtime: local
model: sonnet
name: node-deps-bumper
skill-dependencies:
  - commit
description: "Use for dependency updates: bump npm/pnpm/yarn/bun packages, check outdated, or run taze."
---

# Node Dependency Bumper

Use local Taze results to build one structured update plan. Apply compatible ranged updates and make major-version
decisions as a batch.

## Adding Dependencies

For a new package or CLI, use the repository's package manager and existing range convention instead of Taze. Installing
`package@latest` and retaining the package manager's resulting `^x.y.z` range is allowed. Do not replace a caret range
with an exact version merely because it can admit future releases.

When an effective package-manager minimum-release-age policy exists, it provides the freshness boundary for candidate
versions. In that case, read [references/conditional-workflows.md](references/conditional-workflows.md). The committed
lockfile and frozen deployment install provide reproducibility. Exact-pin only when the user or repository requires it,
a known compatibility constraint justifies it, or the package will run without a committed lockfile and frozen install.

## Multiple Repositories

When the user names two or more repositories or asks to sync or align dependencies across repositories, read
[references/multi-repo-alignment.md](references/multi-repo-alignment.md). It runs the Workflow below per repository and
adds shared-target selection, one cross-repository major batch, and per-repository commits.

## Workflow

1. Resolve the skill directory and save the helper plan from the target repository:

   ```sh
   bash <skill-dir>/scripts/run-taze.sh --plan [--include package-a,package-b] > <taze-plan.json>
   ```

   The JSON plan classifies updates as `apply`, `review-major`, `review`, `skip-fixed`, or `skip-age`. The helper
   detects monorepos and includes locked versions during scans. With a Bun lockfile and an active age policy, it also
   uses the installed Bun CLI to test transitive resolution in a temporary directory. If the repository uses
   package-manager age gates or Bun catalogs, read
   [references/conditional-workflows.md](references/conditional-workflows.md) for that active branch only.

2. If `--dry-run` was requested, present the plan and counts, then stop without changing manifests or lockfiles.

3. Keep `skip-age` rows out of accepted plans. Report the blocked dependency from `reason` and continue with eligible
   updates. Select every ranged minor/patch update marked `apply`. Reuse explicit approval of package/version
   transitions. Never auto-approve a major merely from its package name. Present unresolved `review-major` and unknown
   updates in one decision batch with current version, target version, package role, and relevant migration/release
   notes. Apply only authorized majors.

4. If nothing is selected, report the no-op and stop. Save selected direct dependency rows in an `updates` array. For
   selected Bun catalog rows, save a separate plan with the same shape. Keep each row's exact `package`, `current`, and
   `available` values. Omit holds and rows with unresolved or declined transitions. For Bun catalogs, preserve catalogs
   used for public peer ranges. Select catalogs used for installed dependencies with repeatable `--catalog` arguments.
   Use `default` for the unnamed catalog. Pass only selected packages present in those catalogs. If that subset is
   nonempty, use the helper to preview those transitions.

   ```sh
   uv run <skill-dir>/scripts/update-bun-catalogs.py \
     --root <repo> --accepted-plan <accepted-catalogs.json> --include package-a,package-b \
     --catalog default --catalog dev
   ```

   The preview is read-only. Each selected transition must match a catalog entry's exact current range. Unknown
   catalogs, missing entries, ambiguous targets, or stale current values fail before writes.

5. Before the first manifest or lockfile write, select and run a baseline that can detect regressions from the chosen
   updates. Honor repository-required checks. Otherwise, select dependency-resolution, build, test, typecheck, lint,
   formatting, codegen, or invariant checks from the updated packages' actual consumers and risk. Use an aggregate suite
   for shared toolchain or runtime changes, not merely because it exists. Use frozen or non-writing modes where
   available, and record the exact commands and coverage for the post-bump rerun.

   Attribute every failure before deciding whether it blocks. Proceed when an unrelated pre-existing failure is
   reproducible, can be compared after the bump, and does not prevent dependency resolution or the checks needed to
   detect regressions. Do not fix that failure as part of the bump. Dependency or peer-resolution conflicts, actionable
   unsafe behavior, or a baseline that cannot provide trustworthy before/after signal block the bump. In that case, stop
   with `### ⛔ Dependency bump blocked — baseline unusable` and report the exact prerequisite and diagnostics without
   asking for redundant authorization. Informational notices such as unavoidable deprecations do not block.

6. For Bun catalogs, apply the previewed transitions first. Run `update-bun-catalogs.py` with the same accepted plan,
   catalog and package selections, and `--write`. For a nonempty direct plan, use the accepted-plan writer.

   ```sh
   bash <skill-dir>/scripts/run-taze.sh --write --accepted-plan <accepted-direct.json> --include package-a,package-b
   ```

   This write preserves Bun catalogs and public peer ranges. It checks every accepted transition against a fresh scan
   before writing. If a candidate changed, refresh the plan and review the changed transition before retrying. This
   writer requires Node.js 24+ and Taze `>=21.3.0 <22`. If the Node.js version, Taze version, or project configuration
   is unsupported, use [Targeted Manifest Edits](references/conditional-workflows.md#targeted-manifest-edits).

7. Run `ni` so the repository's package manager updates its lockfile.

8. Inspect the manifest and lockfile diff. Rerun the exact baseline commands, plus the narrowest checks that exercise
   the updated dependencies and any required migrations. Treat every newly introduced error, type issue, check failure
   (including tests, builds, lint, formatting, codegen, and repository invariants), dependency or peer-resolution
   conflict, and actionable compatibility or safety warning as caused by the bump unless evidence shows otherwise.

9. Fix every issue caused by the bump, including required source or configuration migrations, while preserving intended
   behavior. Do not suppress diagnostics, weaken validation, or change expected behavior merely to make checks pass.
   After each fix, rerun checks whose inputs or behavior changed. At completion, require valid results for the entire
   recorded suite against the final state, with no new failures against the accepted baseline. Reuse passing results
   whose inputs remain unchanged. Only unrelated pre-existing failures meeting step 5's comparison requirements may
   remain.

   If no clear safe fix exists within the task's authority, stop with `### ⚠️ Dependency regression decision required`.
   Present all such issues in one table with the evidence, affected locations, fix and revert options, and likely
   effects. Do not report completion until the user chooses, the fix is applied or the offending update is reverted, the
   lockfile is regenerated, and the complete suite meets that same baseline-comparison requirement.

## User-Facing Output

Present plans as `### 📦 Dependency plan` with counts and a compact table:

| ID  | Plan value | Decision | Package | Current → target | Type | Notes |
| --- | ---------- | -------- | ------- | ---------------- | ---- | ----- |

Use the plan's exact `apply`, `review-major`, `review`, `skip-fixed`, and `skip-age` values alongside plain-language
decisions. Assign stable IDs to rows needing a choice so the user can answer once. Use
`### 🔎 Dry run — no files written` for a preview and `### ✅ No selected updates` for a no-op.

Finish applied work with `### 🏁 Dependencies updated`, a tree of changed manifests/lockfiles, and
`### 🧪 Verification`. Use `### ⚠️ Remaining review` only for non-blocking informational matters, never for an
unresolved issue caused by the bump. Keep helper JSON, package/version strings, commands, and diagnostics exact and
undecorated.

## Invariants

- Fixed versions and non-semver protocols remain unchanged unless the user explicitly asks otherwise.
- Caret ranges are valid for new dependencies and CLIs. Do not describe them as unreproducible when a committed lockfile
  and frozen install control resolution.
- Package arguments constrain both scan and write phases.
- The same maturity-period policy applies to scan and write.
- Manifest writes require an accepted package, current range, and target range.
- Bun catalog preview and write use the same accepted plan, catalog selection, and package set. Stale plans never write.
- Peer declarations describe supported consumer versions. They are not installed versions. Preserve public peer ranges
  unless the user authorizes a contract change.
- Do not infer compatibility from SemVer alone when repository evidence, peer ranges, or release notes indicate
  otherwise.

Completion requires an attributed, comparison-safe pre-write baseline, a reviewed plan, the retained selected updates, a
regenerated lockfile, no new failure in the recorded suite or dependency-specific checks, and no unresolved issue caused
by the bump. Dry-run completion requires the structured plan and zero writes.
