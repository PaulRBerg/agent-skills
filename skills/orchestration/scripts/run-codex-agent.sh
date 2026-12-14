#!/bin/bash

set -euo pipefail

usage() {
  cat <<'EOF'
Usage: run-codex-agent.sh --model MODEL --effort EFFORT --timeout-seconds SECONDS [--resume SESSION_ID] [--coord-identity CLIENT/SESSION_ID] [--read-only] [--progress-file PATH] [--result-file PATH]

Read a finalized implementation prompt from stdin and run one Codex
implementation turn at the root of the current Git worktree. Outside a Git
worktree, Codex runs in the current directory with --skip-git-repo-check.
Sessions persist; use --resume SESSION_ID to continue an existing session.

With --coord-identity, the spawned Codex process runs under the specified
claude or codex ai-coord session identity.

With --read-only, Codex runs a read-only research session instead.

With --progress-file, Codex runs with --json and streams JSONL events to PATH;
the wrapper appends one terminal {"type":"handoff.completed"|"handoff.failed"}
sentinel line and leaves the file in place for inspection.

With --result-file, the structured result is written to PATH and stdout stays
empty so background-task interfaces do not display raw JSON.

Allowed models: gpt-6.3-astra, gpt-6.2-sol, gpt-6.1-terra, gpt-6-luna
Allowed efforts: medium, high, xhigh, max
EOF
}

model=""
effort=""
timeout_seconds=""
resume_session=""
coord_identity=""
coord_client=""
coord_session=""
progress_file=""
result_output_file=""
read_only=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --model)
      [[ $# -ge 2 ]] || {
        echo "ERROR: --model requires a value" >&2; exit 64
      }
      model="$2"
      shift 2
      ;;
    --model=*)
      model="${1#*=}"
      shift
      ;;
    --effort)
      [[ $# -ge 2 ]] || {
        echo "ERROR: --effort requires a value" >&2; exit 64
      }
      effort="$2"
      shift 2
      ;;
    --effort=*)
      effort="${1#*=}"
      shift
      ;;
    --timeout-seconds)
      [[ $# -ge 2 ]] || {
        echo "ERROR: --timeout-seconds requires a value" >&2; exit 64
      }
      timeout_seconds="$2"
      shift 2
      ;;
    --timeout-seconds=*)
      timeout_seconds="${1#*=}"
      shift
      ;;
    --resume)
      [[ $# -ge 2 ]] || {
        echo "ERROR: --resume requires a value" >&2; exit 64
      }
      [[ -n "$2" ]] || {
        echo "ERROR: --resume session ID must be non-empty" >&2; exit 64
      }
      resume_session="$2"
      shift 2
      ;;
    --resume=*)
      resume_session="${1#*=}"
      [[ -n "$resume_session" ]] || {
        echo "ERROR: --resume session ID must be non-empty" >&2; exit 64
      }
      shift
      ;;
    --coord-identity)
      [[ $# -ge 2 ]] || {
        echo "ERROR: --coord-identity requires a value" >&2; exit 64
      }
      [[ -n "$2" ]] || {
        echo "ERROR: --coord-identity must be CLIENT/SESSION_ID" >&2; exit 64
      }
      coord_identity="$2"
      shift 2
      ;;
    --coord-identity=*)
      coord_identity="${1#*=}"
      [[ -n "$coord_identity" ]] || {
        echo "ERROR: --coord-identity must be CLIENT/SESSION_ID" >&2; exit 64
      }
      shift
      ;;
    --progress-file)
      [[ $# -ge 2 ]] || {
        echo "ERROR: --progress-file requires a value" >&2; exit 64
      }
      progress_file="$2"
      shift 2
      ;;
    --progress-file=*)
      progress_file="${1#*=}"
      shift
      ;;
    --result-file)
      [[ $# -ge 2 ]] || {
        echo "ERROR: --result-file requires a value" >&2; exit 64
      }
      result_output_file="$2"
      shift 2
      ;;
    --result-file=*)
      result_output_file="${1#*=}"
      shift
      ;;
    --read-only)
      read_only=1
      shift
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    *)
      echo "ERROR: unknown argument: $1" >&2
      usage >&2
      exit 64
      ;;
  esac
done

case "$model" in
  gpt-6.3-astra | gpt-6.2-sol | gpt-6.1-terra | gpt-6-luna) ;;
  *)
    echo "ERROR: --model must be gpt-6.3-astra, gpt-6.2-sol, gpt-6.1-terra, or gpt-6-luna" >&2
    exit 64
    ;;
esac

case "$effort" in
  medium | high | xhigh | max) ;;
  *)
    echo "ERROR: --effort must be medium, high, xhigh, or max" >&2
    exit 64
    ;;
esac

if [[ ! "$timeout_seconds" =~ ^[1-9][0-9]*$ ]]; then
  echo "ERROR: --timeout-seconds must be a positive integer" >&2
  exit 64
fi

if [[ -n "$coord_identity" ]]; then
  if [[ "$coord_identity" != */* ]]; then
    echo "ERROR: --coord-identity must be CLIENT/SESSION_ID" >&2
    exit 64
  fi
  coord_client="${coord_identity%%/*}"
  coord_session="${coord_identity#*/}"
  case "$coord_client" in
    claude | codex) ;;
    *)
      echo "ERROR: --coord-identity client must be claude or codex" >&2
      exit 64
      ;;
  esac
  if [[ -z "$coord_session" ]]; then
    echo "ERROR: --coord-identity session ID must be non-empty" >&2
    exit 64
  fi
fi

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
schema_file="$script_dir/../references/result.schema.json"
if [[ $read_only -eq 1 ]]; then
  schema_file="$script_dir/../references/research-result.schema.json"
fi
[[ -f "$schema_file" ]] || {
  echo "ERROR: missing result schema: $schema_file" >&2; exit 66
}

# Outside a Git worktree, Codex runs in the current directory and must skip its Git repository check.
repo_root="$(git rev-parse --show-toplevel 2>/dev/null || true)"
work_dir="${repo_root:-$(pwd -P)}"

codex_bin="$(command -v codex || true)"
[[ -n "$codex_bin" ]] || {
  echo "ERROR: codex not found in PATH" >&2; exit 69
}

if ! "$codex_bin" login status >/dev/null 2>&1; then
  echo "ERROR: Codex CLI is not authenticated; run 'codex login'" >&2
  exit 69
fi

top_help="$("$codex_bin" --help 2>/dev/null || true)"
exec_help="$("$codex_bin" exec --help 2>/dev/null || true)"
if [[ $read_only -eq 1 ]]; then
  required_top_flag="--sandbox"
else
  required_top_flag="--dangerously-bypass-approvals-and-sandbox"
fi
[[ "$top_help" == *"$required_top_flag"* ]] || {
  echo "ERROR: codex lacks $required_top_flag" >&2
  exit 69
}

required_flags="--color --cd --model --disable --output-schema --output-last-message"
if [[ -z "$repo_root" ]]; then
  required_flags="$required_flags --skip-git-repo-check"
fi
if [[ -n "$progress_file" ]]; then
  required_flags="$required_flags --json"
fi
for required_flag in $required_flags; do
  if [[ "$exec_help" != *"$required_flag"* ]]; then
    echo "ERROR: codex exec lacks required flag: $required_flag" >&2
    exit 69
  fi
done

if [[ -n "$progress_file" ]]; then
  if ! : >"$progress_file" 2>/dev/null; then
    echo "ERROR: cannot create progress file: $progress_file" >&2
    exit 66
  fi
fi

if [[ -n "$result_output_file" ]]; then
  if [[ "$result_output_file" == "$progress_file" ]]; then
    echo "ERROR: --result-file and --progress-file must be different paths" >&2
    exit 64
  fi
  if ! : >"$result_output_file" 2>/dev/null; then
    echo "ERROR: cannot create result file: $result_output_file" >&2
    exit 66
  fi
fi

prompt_file="$(mktemp "${TMPDIR:-/tmp}/orchestration.prompt.XXXXXX")"
stdout_file="$(mktemp "${TMPDIR:-/tmp}/orchestration.stdout.XXXXXX")"
stderr_file="$(mktemp "${TMPDIR:-/tmp}/orchestration.stderr.XXXXXX")"
result_file="$(mktemp "${TMPDIR:-/tmp}/orchestration.result.XXXXXX")"

codex_pid=""
started_at=""
sentinel_done=0

# Append exactly one terminal sentinel line to the progress file so watchers
# never have to rely on process state to detect completion.
emit_sentinel() {
  if [[ -z "$progress_file" || $sentinel_done -eq 1 ]]; then
    return 0
  fi
  sentinel_done=1
  local separator=""
  if [[ -s "$progress_file" && $(tail -c 1 "$progress_file" | wc -l) -eq 0 ]]; then
    separator=$'\n'
  fi
  printf '%s%s\n' "$separator" "$1" >>"$progress_file" 2>/dev/null || true
}

elapsed_now() {
  if [[ -n "$started_at" ]]; then
    printf '%s' $((SECONDS - started_at))
  else
    printf '0'
  fi
}

report_elapsed() {
  echo "orchestration: elapsed=$(elapsed_now)s" >&2
}

# Surface what Codex was doing when it died: final messages and failures from
# the JSONL stream are the only forensics available after a kill.
report_last_activity() {
  if [[ -n "$progress_file" && -s "$progress_file" ]]; then
    echo "--- Codex last activity (from progress file) ---" >&2
    grep -E '"type":"(turn\.failed|error|agent_message)"' "$progress_file" 2>/dev/null | tail -n 5 >&2 || true
  fi
}

stop_codex() {
  [[ -n "$codex_pid" ]] || return 0

  kill -TERM "$codex_pid" >/dev/null 2>&1 || true
  local grace_started_at=$SECONDS
  while kill -0 "$codex_pid" >/dev/null 2>&1 && ((SECONDS - grace_started_at < 5)); do
    sleep 0.2
  done
  if kill -0 "$codex_pid" >/dev/null 2>&1; then
    kill -KILL "$codex_pid" >/dev/null 2>&1 || true
  fi
  wait "$codex_pid" >/dev/null 2>&1 || true
  codex_pid=""
}

cleanup() {
  stop_codex
  rm -f "$prompt_file" "$stdout_file" "$stderr_file" "$result_file"
}

forward_signal() {
  local signal=$1
  trap '' INT TERM
  if [[ "$signal" == INT && -n "$codex_pid" ]]; then
    kill -INT "$codex_pid" >/dev/null 2>&1 || true
  fi
  stop_codex
  if [[ -n "$started_at" ]]; then
    emit_sentinel "{\"type\":\"handoff.failed\",\"reason\":\"cancelled\",\"elapsed_seconds\":$(elapsed_now)}"
    report_elapsed
  fi
  case "$signal" in
    INT) exit 130 ;;
    TERM) exit 143 ;;
  esac
}

trap cleanup EXIT
trap 'forward_signal INT' INT
trap 'forward_signal TERM' TERM

cat >"$prompt_file"
if [[ ! -s "$prompt_file" ]]; then
  echo "ERROR: empty prompt; provide the finalized implementation brief on stdin" >&2
  exit 64
fi

if [[ $read_only -eq 1 ]]; then
  codex_args=(--sandbox read-only exec)
else
  codex_args=(--dangerously-bypass-approvals-and-sandbox exec)
fi
codex_args+=(
  --color never
  -C "$work_dir")
if [[ -n "$resume_session" ]]; then
  codex_args+=(resume "$resume_session")
fi
codex_args+=(
  -m "$model"
  -c "model_reasoning_effort=\"$effort\""
  -c 'service_tier="default"'
  -c 'notify=[]'
  --disable multi_agent_v2
  -c 'agents.enabled=false'
  --output-schema "$schema_file"
  --output-last-message "$result_file")
if [[ -z "$repo_root" ]]; then
  codex_args+=(--skip-git-repo-check)
fi
codex_stdout="$stdout_file"
if [[ -n "$progress_file" ]]; then
  codex_args+=(--json)
  codex_stdout="$progress_file"
fi
codex_args+=(-)

if [[ -n "$coord_identity" ]]; then
  AI_COORD_CLIENT="$coord_client" AI_COORD_SESSION_ID="$coord_session" \
    "$codex_bin" "${codex_args[@]}" \
    <"$prompt_file" >"$codex_stdout" 2>"$stderr_file" &
else
  "$codex_bin" "${codex_args[@]}" \
    <"$prompt_file" >"$codex_stdout" 2>"$stderr_file" &
fi
codex_pid=$!

started_at=$SECONDS
timed_out=0
while kill -0 "$codex_pid" >/dev/null 2>&1; do
  if ((SECONDS - started_at >= timeout_seconds)); then
    timed_out=1
    break
  fi
  sleep 0.2
done

codex_rc=0
if [[ $timed_out -eq 1 ]]; then
  stop_codex
else
  wait "$codex_pid" || codex_rc=$?
  codex_pid=""
fi

elapsed=$(elapsed_now)

if [[ $timed_out -eq 1 ]]; then
  emit_sentinel "{\"type\":\"handoff.failed\",\"reason\":\"timeout\",\"elapsed_seconds\":$elapsed}"
  report_elapsed
  echo "ERROR: Codex timed out after ${timeout_seconds}s" >&2
  report_last_activity
  [[ ! -s "$stderr_file" ]] || tail -n 200 "$stderr_file" >&2
  exit 124
fi

if [[ $codex_rc -ne 0 ]]; then
  emit_sentinel "{\"type\":\"handoff.failed\",\"reason\":\"error\",\"rc\":$codex_rc,\"elapsed_seconds\":$elapsed}"
  report_elapsed
  echo "ERROR: Codex exited with status $codex_rc" >&2
  report_last_activity
  if [[ -z "$progress_file" && -s "$stdout_file" ]]; then
    echo "--- Codex stdout (last 200 lines) ---" >&2
    tail -n 200 "$stdout_file" >&2
  fi
  if [[ -s "$stderr_file" ]]; then
    echo "--- Codex stderr (last 200 lines) ---" >&2
    tail -n 200 "$stderr_file" >&2
  fi
  exit "$codex_rc"
fi

if [[ ! -s "$result_file" ]]; then
  emit_sentinel "{\"type\":\"handoff.failed\",\"reason\":\"error\",\"rc\":70,\"elapsed_seconds\":$elapsed}"
  report_elapsed
  echo "ERROR: Codex completed without a structured result" >&2
  report_last_activity
  [[ ! -s "$stderr_file" ]] || tail -n 200 "$stderr_file" >&2
  exit 70
fi

if [[ -n "$result_output_file" ]]; then
  if ! cp "$result_file" "$result_output_file"; then
    emit_sentinel "{\"type\":\"handoff.failed\",\"reason\":\"error\",\"rc\":74,\"elapsed_seconds\":$elapsed}"
    report_elapsed
    echo "ERROR: cannot write result file: $result_output_file" >&2
    exit 74
  fi
else
  cat "$result_file"
  # Codex writes the result without a trailing newline; add one so the JSON
  # stays on its own line when stdout and stderr share a terminal.
  [[ -z "$(tail -c 1 "$result_file")" ]] || echo
fi

# turn.completed usage is the thread-cumulative total, so the last value is the
# run's final count; for resumed sessions it also includes prior runs.
output_tokens=""
if [[ -n "$progress_file" ]]; then
  output_tokens="$(grep -F '"type":"turn.completed"' "$progress_file" 2>/dev/null \
    | grep -o '"output_tokens":[0-9]*' \
    | tail -n 1 | cut -d: -f2 || true)"
fi
if [[ -n "$output_tokens" ]]; then
  emit_sentinel "{\"type\":\"handoff.completed\",\"elapsed_seconds\":$elapsed,\"output_tokens\":$output_tokens}"
else
  emit_sentinel "{\"type\":\"handoff.completed\",\"elapsed_seconds\":$elapsed}"
fi
report_elapsed
