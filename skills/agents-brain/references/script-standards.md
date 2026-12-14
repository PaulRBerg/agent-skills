# Skill Script Standards

Apply these rules to new, changed, and moved files under a skill's `scripts/` directory, including bundled imports.
Explicit user instructions take precedence. Respect the target repository's ownership, lifecycle, and validation rules.
For documentation-only work, leave scripts unchanged. In a dry run, report planned edits and commands without writing.

Use regular UTF-8 files with LF endings. Do not use symlinks in `scripts/`. Set CLI entry points to mode 0755. Set
imported Python modules and browser snippets to 0644.

Document runtime versions, dependencies, and invocation in the owning skill. Resolve paths from that skill's directory.
Keep authoring tools and this reference out of the resulting skill's runtime dependencies.

## Contents

- [Choose the runtime](#choose-the-runtime)
- [TypeScript and JavaScript](#typescript-and-javascript)
- [Python](#python)
- [Bash](#bash)
- [Verification](#verification)

## Choose the runtime

| Use                            | File   | Runtime                        | First line                          |
| ------------------------------ | ------ | ------------------------------ | ----------------------------------- |
| Default CLI                    | `.ts`  | Bun 1.4+                       | `#!/usr/bin/env bun`                |
| Data, text, or file processing | `.py`  | Python 3.14+ via uv by default | `#!/usr/bin/env -S uv run --script` |
| Shell commands and pipelines   | `.sh`  | macOS Bash 3.2                 | `#!/bin/bash`                       |
| CLI that requires Node.js      | `.mjs` | Node.js 24+                    | `#!/usr/bin/env node`               |
| Browser snippet                | `.js`  | Target browser                 | No shebang                          |

Use the target project's scoped commands when they implement these settings. Otherwise use the commands below. Replace
placeholders with the actual paths. Run only the tools for the affected languages.

## TypeScript and JavaScript

Run TypeScript with `bun run scripts/<name>.ts`. Use strict TypeScript, ES2024, ESM, and erasable syntax only. Use
`import type` for types. Avoid enums, parameter properties, and namespaces with runtime values. For Node.js, use ESM and
run `node scripts/<name>.mjs`. Keep browser snippets as plain scripts without module syntax.

Format all three extensions with Prettier 3 defaults and a print width of 120. For TypeScript, also run a separate type
check with Bun declarations (`@types/bun`). For example, with TypeScript 7 and the declarations available in the
project, run the applicable commands below.

```bash
prettier --no-config --no-editorconfig --print-width 120 --write <files>
tsc --ignoreConfig --noEmit --strict --target ES2024 --lib ES2024 --module ESNext \
  --moduleResolution bundler --types bun --erasableSyntaxOnly --verbatimModuleSyntax \
  --allowImportingTsExtensions --moduleDetection force --noUncheckedIndexedAccess \
  --noImplicitOverride --noFallthroughCasesInSwitch --skipLibCheck <ts-files>
```

## Python

Run entry points with `uv run scripts/<name>.py`. Put one PEP 723 block immediately after the shebang. List all
third-party requirements in `dependencies`. For standard-library code, use the empty list shown here.

```python
#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.14"
# dependencies = []
# ///
```

Omit the shebang and metadata from imported modules. Declare their dependencies in each entry point that uses them. Use
native Python 3.14 annotations, built-in generics, and `X | None`. Omit `from __future__ import annotations`. Use Ruff
0.17.1 to fix lint and import order, then format.

```bash
uvx ruff@0.17.1 check --isolated --target-version py314 --line-length 120 --select E4,E7,E9,F,I,UP --fix <files>
uvx ruff@0.17.1 format --isolated --target-version py314 --line-length 120 <files>
```

### Older Python targets

Keep 3.14 for standalone helpers even if the project uses an older Python version. Lower the minimum only when the
helper must support an older interpreter. Verify the constraint in the project's runtime, dependencies, or support
policy.

Set `requires-python` to the required minimum. Add an upper bound only when the constraint requires one. Immediately
after the metadata block, name the version and the reason as shown below.

```python
#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11,<3.12"
# dependencies = []
# ///
# Python 3.11 required by the project's CPython 3.11 extension.
```

For imported modules, put the same comment on the first line. Target the oldest interpreter that imports the module. Use
compatible annotations and standard-library APIs. Use `from __future__ import annotations` when needed. Replace `py314`
in both Ruff commands with the matching target, such as `py311`.

The checker runs separately on Python 3.14+ and uses the documented version for grammar and Ruff checks. Run the
affected tests with the required interpreter, for example `uv run --python 3.11 <test.py>`.

## Bash

Make `set -euo pipefail` the first command. Run helpers with `/bin/bash scripts/<name>.sh`. Use only Bash 3.2 features.
Avoid associative arrays, namerefs, `mapfile`, `readarray`, and `${name^^}` or `${name,,}`. Format with
`shfmt -ln bash -i 2 -ci -bn -w <files>`. The checker also runs `/bin/bash -n` and ShellCheck.

## Verification

Resolve `<agents-brain-dir>` to the directory containing this authoring skill's `SKILL.md`. Pass each affected script at
its final path. Pass a directory only when all its scripts are in scope. Require exit 0 from this command or an
equivalent repository wrapper.

```bash
uv run <agents-brain-dir>/scripts/check-scripts.py -- <script-or-scripts-directory>...
```

The checker recursively checks file types, executable bits, shebangs, syntax, and formatting without running the target
scripts. It uses uv for Python and `packaging`. Put the relevant tools on `PATH`, including `uvx` for Python, `shfmt`
and `shellcheck` for Bash, and `prettier` for TypeScript or JavaScript. TypeScript checks use Bun and Node.js 24+.
Node.js checks erasable TypeScript syntax and parses JavaScript, including browser snippets.

On failure, inspect stderr for the affected path and diagnostic. Report missing tools and failed or skipped checks.

Review language features for minimum runtime support. Run affected tests, including on the minimum versions when
available. Test browser snippets in their intended context. Syntax checks alone cannot prove runtime compatibility or
type safety.
