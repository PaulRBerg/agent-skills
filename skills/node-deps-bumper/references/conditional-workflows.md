# Conditional Workflows

Read a section below when its condition in `SKILL.md` is met.

## Minimum Release Age Mode

Use this mode for projects that configure a package-manager minimum-age policy.

Discover the effective project and user-level package-manager configuration. A configured age gate makes `@latest` a
valid initial selector and `^x.y.z` a valid retained manifest range: the installer filters out releases inside the
cooldown. Do not exact-pin solely to impose the same freshness boundary. Bun still age-gates exact requests, but they
bypass its rapid-release stability check.

The age gate is not a reproducibility mechanism. Commit the lockfile and use frozen installs in deployment. If the
deployment resolves dependencies without that lockfile, require the same effective age policy there or exact-pin for
that workflow.

Taze calls this `maturityPeriod`:

- `--maturity-period [days]` filters out package versions newer than the given number of days
- `--maturity-period-exclude <packages>` excludes packages from that filter, when supported by the installed Taze
  version

```bash
# 7-day cooldown
taze major -r --no-write --no-interactive --maturity-period 7
```

For Bun `minimumReleaseAge`, convert seconds to whole days using a ceiling division. Example: `604800` seconds becomes
`--maturity-period 7`. If the configured seconds are not a whole number of days, round up so Taze is not weaker than the
package manager policy.

Taze v19.13.0+ auto-infers maturity periods from pnpm and Yarn workspace config, but not from Bun `bunfig.toml`. For Bun
projects, pass `--maturity-period` explicitly.

For Bun lockfile projects, `run-taze.sh` uses Python 3.14+ through `uv` to parse the global `.bunfig.toml` under
`$XDG_CONFIG_HOME` (or `$HOME` when unset), then overlay project `[install]` keys. Multiline exclusion arrays are
supported. An explicit local `0` or empty array overrides the inherited value. See
[Bun configuration](https://bun.sh/docs/runtime/bunfig#global-vs-local). Verify the installer actually enforces
inherited age settings. If it ignores them, preserve the policy in project configuration before installing.

When the package manager config has an exclude list, pass matching Taze excludes if available:

```bash
taze major -r --no-write --no-interactive --maturity-period 7 --maturity-period-exclude react,webpack
```

`run-taze.sh` adds these flags for Bun lockfile projects. Taze infers them for pnpm and Yarn. For a direct Taze scan,
pass the same maturity flags. An exclusion for a direct dependency does not exempt its children.

With an active Bun age policy, `--plan` runs `bun install --dry-run --ignore-scripts` on temporary copies of manifests,
lockfiles, registry settings and patches. If Bun reports an age failure, the helper checks the original graph and
isolates blocked updates. Keep `skip-age` rows on hold. Report the target and Bun diagnostic. Preserve the age floor and
exclusions. Continue with the remaining updates only after their combined preflight passes.

For these Bun projects, use `--accepted-plan` for direct writes. The direct and catalog helpers repeat resolution with
the selected ranges before writing. If a check fails, correct the plan or the reported prerequisite and retry. For
manual edits, new packages or another package manager, test the proposed manifest and lockfile in a temporary copy with
the same configuration before editing the project. Include local dependencies if resolution needs them. Run the normal
install and frozen verification after applying the selected changes.

### Approved Release-Age Exceptions

Preserve the configured age floor and existing effective exclusions. Limit an approved exception to the selected version
when supported. For pnpm, use `package@version` in the project's `minimumReleaseAgeExclude` list in
`pnpm-workspace.yaml`. Preserve inherited exclusions when the project setting replaces them. See the
[pnpm exclusion settings](https://pnpm.io/settings/dependency-resolution#minimumreleaseageexclude).

After regenerating the lockfile, run the project's ordinary frozen install without temporary age overrides. An update
command, printed configuration, or lockfile does not prove that this install succeeds. Require its final successful exit
status. If it rejects the approved release, correct the narrow exception and rerun the install. Do not lower the age
floor.

## Update Bun Catalogs

When the root `package.json` contains `catalog` or `catalogs`, use `scripts/update-bun-catalogs.py` with the accepted
catalog plan. Select the packages and catalogs used for installed dependencies. Use repeatable `--catalog <name>`
arguments and `--catalog default` for the unnamed catalog. Preserve catalogs used for public peer ranges.

```sh
uv run <skill-dir>/scripts/update-bun-catalogs.py \
  --root <repo> --accepted-plan <accepted-catalogs.json> --include package-a,package-b \
  --catalog default --catalog dev
```

Skip the helper when no selected package occurs in the selected catalogs. Preview before manifest writes. After the
baseline passes, run the same command with `--write`. Then apply the accepted direct plan as described in the
[workflow](../SKILL.md#workflow).

For each selected package, the catalog helper compares the full current range with the accepted rows. It writes the
exact accepted target range and keeps the prefix. Each accepted row must match at least one entry in the selected
catalogs. If rows give different targets for the same package and current range, narrow the plan and catalog selection.
The helper validates all transitions before atomic replacement. Keep `catalog:` references and unselected catalog
entries unchanged.

## Targeted Manifest Edits

The Taze API used for accepted direct writes does not expose the CLI configuration resolver. The writer rejects Taze
config files, pnpm or Yarn config files, and pnpm or Yarn package-manager declarations in the project or its ancestors.
Rerun `run-taze.sh --plan` with the original project and package selection. Confirm that each selected transition from
the original scan still appears in the fresh plan. If any selected transition changed, review it before applying edits.
For an approved alignment target below the scan candidate, also confirm that the effective project policy admits it.

Identify each matching manifest and dependency field from the scan. If you need file and field details and Taze supports
JSON, run Taze directly with `--json --no-write`. Keep the same package filters, recursion and maturity settings. Check
the full current value in each manifest before editing it. Set only the selected entry to its accepted target range.
Preserve the dependency section and existing range prefix. Keep holds and public peer ranges unchanged unless the user
approves that exact edit. Apply Bun catalog transitions through the catalog helper above. Regenerate the lockfile after
the manifest edits.
