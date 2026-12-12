#!/bin/bash

set -euo pipefail

usage() {
  cat >&2 <<'EOF'
Usage: fetch-agentskills-spec.sh [--refresh]

Reuse a fresh cached agentskills.io specification and revalidate older content.
Prints the absolute cached file path on stdout.
EOF
}

refresh=false
if [ "${1:-}" = '--refresh' ]; then
  refresh=true
  shift
fi

if [ "$#" -ne 0 ]; then
  usage
  exit 64
fi

exec /bin/bash "$(dirname "${BASH_SOURCE[0]}")/fetch-cache.sh" "$refresh" specification
