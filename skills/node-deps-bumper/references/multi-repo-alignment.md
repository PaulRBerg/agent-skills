# Multi-Repository Alignment

Use when the user names two or more repositories or asks to sync or align dependency versions across repositories. Each
repository keeps its own package manager, range style, age policy, and validation suite. Alignment only chooses shared
targets. Treat an argument that resolves to a directory containing `package.json` as a repository root.

## 1. Plan Every Repository

Save one plan per repository:

```sh
bash <skill-dir>/scripts/run-taze.sh --plan <repo> > <repo-plan.json>
```

The helper applies each repository's minimum-release-age policy. A `skip-age` row records a blocked candidate. Use its
current version as the ceiling for that repository. Plans list only packages with updates. Also record every direct
dependency and catalog entry from each manifest so packages that are already current still count as shared.

## 2. Respect Holds

Search each repository for documented holds: `overrides`, `resolutions`, or `pnpm.overrides` entries, exact pins, and
guidance, changelog, or code comments explaining a pin or version cap. A hold caps that repository's ceiling or excludes
the package. Never override it silently. Report every hold with its source and effect on the shared target.

## 3. Choose One Shared Target

For every package declared directly in two or more repositories:

- A repository's ceiling is its plan row's `available`, or its current version for a missing or held row.
- The shared target is the highest version every repository's plan allows: the lowest ceiling.
- Never move a repository below its current version. When one repository is already ahead of another's ceiling, leave
  the package unaligned and report why.
- Fixed versions and non-semver protocols stay unchanged unless the user asks otherwise.

Packages found in only one repository follow that repository's plan exactly as in the single-repository workflow.

## 4. Review Majors Once

Present every shared target that crosses a major version in any repository, plus every `review` or unknown row, in one
cross-repository decision batch: package, per-repository current → target, package role, and migration notes. Reuse
explicit approval of those transitions. Ask only about unresolved rows. Never infer major approval from a package name.
A declined major leaves that package unchanged everywhere.

## 5. Apply Per Repository

Run the single-repository baseline (Workflow step 5) in each repository before its first write. Then, from each root:

- Save separate accepted plans for direct dependencies and Bun catalogs. Include only selected `package`, `current`, and
  `available` transitions. When alignment selects a lower target, use that target in the accepted row. Keep the existing
  range prefix in `available`.
- For Bun catalogs, preview and write the accepted catalog plan as described in the single-repository workflow. Keep the
  `catalog:` references in workspaces unchanged.
- For direct dependencies whose targets match the scan, use
  `run-taze.sh --write --accepted-plan <accepted-direct.json> --include <packages>`. When the writer cannot honor the
  project configuration or alignment selects a lower target, use
  [Targeted Manifest Edits](conditional-workflows.md#targeted-manifest-edits). For a lower target, recheck the selected
  source range and confirm that the repository's effective policy admits the exact target before editing.
- Regenerate the lockfile with the repository's package manager.

## 6. Validate and Commit Per Repository

Rerun each repository's recorded baseline plus the narrowest checks that exercise the updated packages, fixing or
escalating regressions exactly as in Workflow steps 8-9. When a parent workflow owns polish or commits, return the
validated paths and results to that owner. Reuse its receipts.

For each validated Git repository, the commit owner runs `$commit` there when authorized. Include only its manifest,
catalog, lockfile, and required migration changes. Follow the repository's commit conventions. If the skill is absent,
use only a repository-approved process with the same scope. Never bypass a failure. Verify the commit ID and any
separately authorized push from the receipt. Report any blocked step.

## Report

Use one table: package, shared target, per-repository current → new, and notes. List unaligned packages, declined
majors, and holds with their sources, then per-repository verification and commit receipts.
