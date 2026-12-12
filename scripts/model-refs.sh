#!/bin/bash
# List model identifier mentions in catalog and internal skills as sorted, unique file:line:text rows.
# Run after a model release, rename, or retirement to find every file that needs the same update.
set -euo pipefail

repo_root=$(cd "$(dirname "$0")/.." && pwd -P)
cd "$repo_root"

efforts='(minimal|low|medium|high|xhigh|max)'

run_rg() {
  local rc=0
  rg --no-config --line-number --no-heading --with-filename --ignore-case \
    --max-columns 200 --max-columns-preview \
    --glob '!**/node_modules/**' --glob '!**/.cache/**' --glob '!**/tests/**' --glob '!.agents/internal-skills/sync-skills.md' \
    "$@" || rc=$?
  if [ "$rc" -gt 1 ]; then
    echo "model-refs: rg failed with exit code $rc" >&2
    exit "$rc"
  fi
}

{
  run_rg \
    -e 'claude-(opus|sonnet|haiku|fable|mythos|[0-9])[a-z0-9.-]*' \
    -e "\b(opus|sonnet|haiku|fable|mythos)(_${efforts})?\b" \
    -e '\bgpt-[0-9][a-z0-9.-]*' \
    -e '\bgpt[- ]?[0-9.]*[ -](luna|sol|astra)\b' \
    -e '\b(luna|sol|astra)[ -]gpt\b' \
    -e "\b(luna|sol|astra)_$efforts\b" \
    -e 'typesafe-ai/jev' \
    skills .agents/internal-skills
  # Bare Codex aliases are ambiguous outside orchestration. Exclude Solidity file extensions.
  run_rg -e '\b(luna|astra)\b|(^|[^.\w])sol\b' skills/orchestration
} | LC_ALL=C sort -t: -k1,1 -k2,2n -u
