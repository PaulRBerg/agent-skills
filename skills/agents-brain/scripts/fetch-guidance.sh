#!/bin/bash

set -euo pipefail

usage() {
  cat >&2 <<'EOF'
Usage: fetch-guidance.sh [--refresh] <anthropic|openai>

Reuse fresh cached prompting guides and revalidate older fixed official artifacts.
Prints the absolute cached file path on stdout.
EOF
}

refresh=false
if [ "${1:-}" = '--refresh' ]; then
  refresh=true
  shift
fi

if [ "$#" -ne 1 ]; then
  usage
  exit 64
fi

case "$1" in
  anthropic | openai)
    exec /bin/bash "$(dirname "${BASH_SOURCE[0]}")/fetch-cache.sh" "$refresh" "$1"
    ;;
  *)
    printf "agents-brain: unknown artifact '%s'\n" "$1" >&2
    exit 64
    ;;
esac
