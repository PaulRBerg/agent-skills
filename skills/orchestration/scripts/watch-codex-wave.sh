#!/bin/bash
set -euo pipefail

exec "$(dirname "$0")/watch-codex-wave.py" "$@"
