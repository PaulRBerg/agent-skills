#!/bin/bash
# run-taze.sh - Run taze in non-interactive mode
#
# Usage: run-taze.sh [--include pkg1,pkg2] [--concurrency n]
#                    [--plan|--write [--accepted-plan file] [--direct-only]] [path]
#
# Automatically detects monorepo projects (workspaces in package.json
# or pnpm-workspace.yaml) and enables recursive mode.
#
# Bun projects with local or global minimumReleaseAge get matching Taze
# maturity-period flags. Taze does not auto-infer Bun's age gate.
#
# Exit codes:
#   0 - Success (updates displayed)
#   1 - taze not installed
#   2 - No package.json found
#   64 - Usage error
#   Other nonzero - Bun policy, taze, or plan parser failure

set -euo pipefail

include=""
concurrency=""
write=false
plan=false
accepted_plan=""
direct_only=false
target_dir="."
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --include)
      include="${2:?ERROR: --include requires a value}"
      shift 2
      ;;
    --include=*)
      include="${1#*=}"
      shift
      ;;
    --concurrency)
      concurrency="${2:?ERROR: --concurrency requires a value}"
      shift 2
      ;;
    --concurrency=*)
      concurrency="${1#*=}"
      shift
      ;;
    --write)
      write=true
      shift
      ;;
    --direct-only)
      direct_only=true
      shift
      ;;
    --plan)
      plan=true
      shift
      ;;
    --accepted-plan)
      accepted_plan="${2:?ERROR: --accepted-plan requires a value}"
      shift 2
      ;;
    -*)
      echo "ERROR: Unknown option: $1" >&2
      exit 64
      ;;
    *)
      if [[ "$target_dir" != "." ]]; then
        echo "ERROR: Only one target path is supported" >&2
        exit 64
      fi
      target_dir="$1"
      shift
      ;;
  esac
done

# Check for package.json
if [[ ! -f "$target_dir/package.json" ]]; then
  echo "ERROR: No package.json found in $target_dir" >&2
  exit 2
fi

if [[ -n "$accepted_plan" && "$accepted_plan" != /* ]]; then
  accepted_plan="$PWD/$accepted_plan"
fi
cd "$target_dir"

# Refresh registry metadata so cached scans cannot hide newly published releases. Skip the GitHub Actions and
# Node version-file scans: this workflow bumps npm dependencies, and those scans dominate runtime in large repos.
taze_args=(major --force --no-github-actions --no-node-version)

# Auto-detect monorepo
if grep -q '"workspaces"' package.json 2>/dev/null \
  || [[ -f pnpm-workspace.yaml ]]; then
  taze_args+=("-r")
fi

# Check taze availability
if ! command -v taze &>/dev/null; then
  cat >&2 <<'EOF'
ERROR: taze CLI is not installed.

Install taze globally:
  npm install -g taze

Or run via bunx:
  bunx taze

Documentation: https://github.com/antfu-collective/taze
EOF
  exit 1
fi

if [[ -n "$include" ]]; then
  taze_args+=("--include" "$include")
fi

if [[ -n "$concurrency" ]]; then
  taze_args+=("--concurrency" "$concurrency")
fi

if [[ "$write" == true && -z "$include" ]]; then
  echo "ERROR: --write requires --include with the selected package list" >&2
  exit 64
fi

if [[ "$write" == true && "$plan" == true ]]; then
  echo "ERROR: --plan and --write are mutually exclusive" >&2
  exit 64
fi

if [[ "$direct_only" == true && "$write" != true ]]; then
  echo "ERROR: --direct-only requires --write" >&2
  exit 64
fi

if [[ -n "$accepted_plan" && "$write" != true ]]; then
  echo "ERROR: --accepted-plan requires --write" >&2
  exit 64
fi

taze_help=""
if [[ "$plan" == true || -f bun.lock || -f bun.lockb ]]; then
  taze_help="$(taze --help 2>/dev/null || true)"
fi

# Mirror Bun's delayed-resolution policy for direct dependency candidates.
# bunfig.toml stores seconds; Taze expects whole days.
if [[ -f bun.lock || -f bun.lockb ]]; then
  policy_args=()
  if [[ "$taze_help" == *--maturity-period-exclude* ]]; then
    policy_args+=("--exclude-supported")
  fi
  if [[ -n "$accepted_plan" ]]; then
    policy_args+=("--accepted-plan" "$accepted_plan")
  fi
  # Parse TOML rather than lines: lists may span lines and local keys override global keys.
  maturity_args="$(uv run "$script_dir/bun-maturity.py" ${policy_args[@]+"${policy_args[@]}"})"
  if [[ -n "$maturity_args" ]]; then
    if [[ "$write" == true && -z "$accepted_plan" ]]; then
      echo "ERROR: Bun release-age checks require --accepted-plan for writes" >&2
      exit 64
    fi
    while IFS= read -r argument; do
      taze_args+=("$argument")
    done <<<"$maturity_args"
  fi
fi

if [[ "$write" == true ]]; then
  taze_args+=("--write")
else
  # Override project write and install settings for scans, including fixed versions.
  taze_args+=("--include-locked" "--no-write" "--no-interactive" "--no-install" "--no-update")
fi

if [[ "$direct_only" == true || -n "$accepted_plan" ]]; then
  if [[ -n "$accepted_plan" ]]; then
    taze_args+=("--accepted-plan" "$accepted_plan")
  fi
  node "$script_dir/write-taze-direct.mjs" "$(command -v taze)" "${taze_args[@]}"
elif [[ "$plan" == true ]]; then
  # The plan parser consumes table output even when project config requests JSON.
  if [[ "$taze_help" == *--json* ]]; then
    taze_args+=("--no-json")
  fi
  plan_output="$(mktemp "${TMPDIR:-/tmp}/taze-plan.XXXXXX")"
  trap 'rm -f "$plan_output"' EXIT
  NO_COLOR=1 taze "${taze_args[@]}" --no-group --no-timediff --no-nodecompat --sort name-asc >"$plan_output" 2>&1 || {
    rc=$?
    cat "$plan_output" >&2
    exit "$rc"
  }
  uv run "$script_dir/parse-taze-plan.py" --input "$plan_output"
else
  taze "${taze_args[@]}" 2>&1
fi
