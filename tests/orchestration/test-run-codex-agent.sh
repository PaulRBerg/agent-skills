#!/usr/bin/env bash

set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)"
script_dir="$repo_root/skills/orchestration/scripts"
runner="$script_dir/run-codex-agent.sh"
schema="$script_dir/../references/result.schema.json"
research_schema="$script_dir/../references/research-result.schema.json"
tmp_dir="$(mktemp -d "${TMPDIR:-/tmp}/orchestration-test.XXXXXX")"
fake_bin="$tmp_dir/bin"
repo="$tmp_dir/repo with spaces"
repo_root=""
args_file="$tmp_dir/args"
prompt_file="$tmp_dir/prompt"
stdout_file="$tmp_dir/stdout"
stderr_file="$tmp_dir/stderr"
result_artifact="$tmp_dir/result.json"

cleanup() {
  rm -rf "$tmp_dir"
}
trap cleanup EXIT

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

assert_file_contains() {
  needle="$1"
  file="$2"
  grep -Fq -- "$needle" "$file" || fail "expected '$needle' in $file"
}

assert_arg() {
  needle="$1"
  grep -Fxq -- "$needle" "$args_file" || fail "missing argument: $needle"
}

assert_delegation_disabled() {
  awk -v after="$1" '
    $0 == after { check = 1 }
    check && previous == "--disable" && $0 == "multi_agent_v2" { feature_disabled = 1 }
    check && previous == "-c" && $0 == "agents.enabled=false" { agents_disabled = 1 }
    { previous = $0 }
    END { exit !(feature_disabled && agents_disabled) }
  ' "$args_file" || fail "missing delegation overrides after $1"
}

rg -F --quiet '"uniqueItems"' "$schema" "$research_schema" && fail "result schemas use unsupported uniqueItems"
rg --no-config -F --quiet '"$schema"' "$schema" "$research_schema" && fail "result schemas declare a dialect unsupported by the Claude CLI"

expect_failure() {
  expected_rc="$1"
  expected_text="$2"
  shift 2

  set +e
  printf '%s\n' 'approved implementation' | "$@" >"$stdout_file" 2>"$stderr_file"
  actual_rc=$?
  set -e

  [[ $actual_rc -eq $expected_rc ]] || fail "expected exit $expected_rc, got $actual_rc"
  assert_file_contains "$expected_text" "$stderr_file"
}

mkdir -p "$fake_bin" "$repo"
git -C "$repo" init -q
repo_root="$(git -C "$repo" rev-parse --show-toplevel)"

cat >"$fake_bin/codex" <<'FAKE_CODEX'
#!/usr/bin/env bash
set -euo pipefail

print_flag() {
  flag="$1"
  [[ "${FAKE_HELP_MISSING:-}" == "$flag" ]] || printf '%s\n' "$flag"
}

if [[ "${1:-}" == "login" && "${2:-}" == "status" ]]; then
  [[ "${FAKE_AUTH_FAIL:-0}" != "1" ]] || exit 1
  echo "Logged in"
  exit 0
fi

if [[ "${1:-}" == "--help" ]]; then
  print_flag --dangerously-bypass-approvals-and-sandbox
  print_flag --sandbox
  exit 0
fi

if [[ "${1:-}" == "exec" && "${2:-}" == "--help" ]]; then
  for flag in --color --cd --model --disable --output-schema --output-last-message --json --skip-git-repo-check; do
    print_flag "$flag"
  done
  exit 0
fi

if [[ -n "${FAKE_ENV_FILE:-}" ]]; then
  printf '%s\n' "${AI_COORD_CLIENT:-}/${AI_COORD_SESSION_ID:-}" >"$FAKE_ENV_FILE"
fi

: >"$FAKE_ARGS_FILE"
for arg in "$@"; do
  printf '%s\n' "$arg" >>"$FAKE_ARGS_FILE"
done
cat >"$FAKE_PROMPT_FILE"

emit_json=0
for arg in "$@"; do
  if [[ "$arg" == "--json" ]]; then
    emit_json=1
  fi
done
if [[ $emit_json -eq 1 ]]; then
  cat <<'EVENTS'
{"type":"thread.started","thread_id":"thread_1"}
{"type":"turn.started"}
{"type":"item.completed","item":{"id":"item_1","type":"command_execution","command":"echo hi","status":"completed"}}
{"type":"item.completed","item":{"id":"item_2","type":"agent_message","text":"implementation done"}}
{"type":"item.completed","output_tokens":999,"item":{"id":"item_3","type":"agent_message","text":"token estimate"}}
{"type":"turn.completed","usage":{"input_tokens":80,"cached_input_tokens":40,"output_tokens":42}}
{"type":"turn.completed","usage":{"input_tokens":100,"cached_input_tokens":50,"output_tokens":70}}
EVENTS
fi

if [[ "${FAKE_IGNORE_TERM_FOR:-0}" -gt 0 ]]; then
  trap '' TERM
  printf '%s' '{"type":"item.completed"'
  printf '%s\n' "$$" >"${FAKE_IGNORE_PID_FILE:?}"
  ignore_started_at=$SECONDS
  while ((SECONDS - ignore_started_at < FAKE_IGNORE_TERM_FOR)); do
    sleep 0.1
  done
  : >"${FAKE_IGNORE_COMPLETED_FILE:?}"
fi

if [[ -n "${FAKE_SLEEP:-}" ]]; then
  sleep "$FAKE_SLEEP"
fi

if [[ -n "${FAKE_EXIT:-}" ]]; then
  echo "simulated codex failure" >&2
  exit "$FAKE_EXIT"
fi

if [[ "${FAKE_NO_RESULT:-0}" == "1" ]]; then
  exit 0
fi

result_file=""
while [[ $# -gt 0 ]]; do
  if [[ "$1" == "--output-last-message" ]]; then
    result_file="$2"
    break
  fi
  shift
done

[[ -n "$result_file" ]] || { echo "missing result file" >&2; exit 2; }
if [[ -n "${FAKE_RESULT:-}" ]]; then
  printf '%s\n' "$FAKE_RESULT" >"$result_file"
else
  cat >"$result_file" <<'RESULT'
{"status":"completed","summary":"done","changed_files":[],"verification":[],"residual_risks":[],"blockers":[]}
RESULT
fi
FAKE_CODEX
chmod +x "$fake_bin/codex"

export FAKE_ARGS_FILE="$args_file"
export FAKE_PROMPT_FILE="$prompt_file"
fake_path="$fake_bin:$PATH"
expected_result='{"status":"completed","summary":"done","changed_files":[],"verification":[],"residual_risks":[],"blockers":[]}'

help_output="$("$runner" --help)"
[[ "$help_output" == *'Allowed models: gpt-6.3-astra, gpt-6.2-sol, gpt-6.1-terra, gpt-6-luna'* ]] ||
  fail "runner help omits a supported model"
[[ "$help_output" != *'ephemeral'* ]] || fail "runner help incorrectly describes sessions as ephemeral"
[[ "$help_output" == *'--resume SESSION_ID'* ]] || fail "runner help omits --resume"

for model in gpt-6.3-astra gpt-6.2-sol gpt-6.1-terra gpt-6-luna; do
  for effort in medium high xhigh max; do
    actual_result="$(
      cd "$repo"
      printf '%s\n' 'approved implementation' | PATH="$fake_path" "$runner" \
        --model "$model" \
        --effort "$effort" \
        --timeout-seconds 5
    )"
    [[ "$actual_result" == "$expected_result" ]] || fail "unexpected result for $model/$effort"
    assert_arg "$model"
    assert_arg "model_reasoning_effort=\"$effort\""
  done
done

assert_arg --dangerously-bypass-approvals-and-sandbox
assert_arg exec
assert_arg --color
assert_arg never
assert_arg -C
assert_arg "$repo_root"
assert_arg -m
assert_arg gpt-6-luna
assert_arg -c
assert_arg 'model_reasoning_effort="max"'
assert_arg 'service_tier="default"'
assert_arg 'notify=[]'
assert_delegation_disabled exec
assert_arg --output-schema
assert_arg "$schema"
assert_arg --output-last-message
assert_arg -
grep -Fxq -- '--ask-for-approval' "$args_file" && fail "runner configured a separate approval policy"
grep -Fxq -- '--sandbox' "$args_file" && fail "runner configured a sandbox alongside dangerous bypass"
grep -Fxq -- '--search' "$args_file" && fail "runner enabled search"
grep -Fxq -- '--ignore-user-config' "$args_file" && fail "runner ignored user config"
grep -Fxq -- '--ephemeral' "$args_file" && fail "runner disabled session persistence"
grep -Fxq -- '--json' "$args_file" && fail "runner passed --json without --progress-file"
[[ "$(cat "$prompt_file")" == 'approved implementation' ]] || fail "prompt was not forwarded exactly"

# Resume keeps exec-owned flags before the subcommand and passes the session ID before resume-owned flags.
resume_session='019fcb20-ada2-79c1-9628-6ef651b80414'
resume_result="$(
  cd "$repo"
  printf '%s\n' 'approved continuation' | PATH="$fake_path" "$runner" \
    --model gpt-6.2-sol --effort high --timeout-seconds 5 --resume "$resume_session"
)"
[[ "$resume_result" == "$expected_result" ]] || fail "resume mode returned an unexpected result"
exec_line="$(grep -nFx -- 'exec' "$args_file" | cut -d: -f1)"
color_line="$(grep -nFx -- '--color' "$args_file" | cut -d: -f1)"
resume_line="$(grep -nFx -- 'resume' "$args_file" | cut -d: -f1)"
session_line="$(grep -nFx -- "$resume_session" "$args_file" | cut -d: -f1)"
model_line="$(grep -nFx -- '-m' "$args_file" | cut -d: -f1)"
[[ $exec_line -lt $color_line && $color_line -lt $resume_line ]] || fail "exec-owned flags must precede resume"
[[ $session_line -eq $((resume_line + 1)) ]] || fail "resume session ID must immediately follow resume"
[[ $session_line -lt $model_line ]] || fail "resume-owned flags must follow the session ID"
assert_delegation_disabled "$resume_session"
[[ "$(cat "$prompt_file")" == 'approved continuation' ]] || fail "resume prompt was not forwarded exactly"

(
  cd "$repo"
  printf '%s\n' 'approved continuation' | PATH="$fake_path" "$runner" \
    --model gpt-6.2-sol --effort high --timeout-seconds 5 --resume=thread-name >/dev/null
)
assert_arg thread-name

# --coord-identity runs Codex under the parent's ai-coord session identity.
env_file="$tmp_dir/coord-env"
(
  cd "$repo"
  printf '%s\n' 'approved implementation' | PATH="$fake_path" FAKE_ENV_FILE="$env_file" "$runner" \
    --model gpt-6.2-sol --effort high --timeout-seconds 5 --coord-identity claude/session-1 >/dev/null
)
[[ "$(cat "$env_file")" == 'claude/session-1' ]] || fail "--coord-identity was not exported to Codex"
(
  cd "$repo"
  printf '%s\n' 'approved implementation' | PATH="$fake_path" FAKE_ENV_FILE="$env_file" \
    AI_COORD_CLIENT=codex AI_COORD_SESSION_ID=inherited "$runner" \
    --model gpt-6.2-sol --effort high --timeout-seconds 5 >/dev/null
)
[[ "$(cat "$env_file")" == 'codex/inherited' ]] || fail "runner changed the identity without --coord-identity"

# Read-only research mode uses the sandbox and research schema.
readonly_result="$(
  cd "$repo"
  printf '%s\n' 'approved research' | PATH="$fake_path" "$runner" \
    --model gpt-6.2-sol --effort high --timeout-seconds 5 --read-only
)"
[[ "$readonly_result" == "$expected_result" ]] || fail "read-only mode returned an unexpected result"
assert_arg --sandbox
assert_arg read-only
assert_arg exec
assert_delegation_disabled exec
assert_arg --output-schema
assert_arg "$research_schema"
rg -Fx --quiet -- '--dangerously-bypass-approvals-and-sandbox' "$args_file" &&
  fail "read-only mode passed dangerous bypass"

# Artifact mode keeps raw result JSON out of background-task output.
(
  cd "$repo"
  printf '%s\n' 'approved implementation' | PATH="$fake_path" "$runner" \
    --model gpt-6.2-sol --effort high --timeout-seconds 5 \
    --result-file "$result_artifact"
) >"$stdout_file" 2>"$stderr_file"
[[ ! -s "$stdout_file" ]] || fail "artifact mode must keep stdout empty"
[[ "$(cat "$result_artifact")" == "$expected_result" ]] || fail "artifact mode wrote an unexpected result"
assert_file_contains 'orchestration: elapsed=' "$stderr_file"

bypass_line="$(grep -nFx -- '--dangerously-bypass-approvals-and-sandbox' "$args_file" | cut -d: -f1)"
exec_line="$(grep -nFx -- 'exec' "$args_file" | cut -d: -f1)"
[[ $bypass_line -lt $exec_line ]] || fail "--dangerously-bypass-approvals-and-sandbox must precede exec"

(
  cd "$repo"
  expect_failure 64 'must be gpt-6.3-astra, gpt-6.2-sol, gpt-6.1-terra, or gpt-6-luna' env PATH="$fake_path" \
    "$runner" --model gpt-6-unknown --effort high --timeout-seconds 5
  expect_failure 64 'must be medium, high, xhigh, or max' env PATH="$fake_path" \
    "$runner" --model gpt-6.2-sol --effort low --timeout-seconds 5
  expect_failure 64 'must be medium, high, xhigh, or max' env PATH="$fake_path" \
    "$runner" --model gpt-6.2-sol --effort ultra --timeout-seconds 5
  expect_failure 64 'must be a positive integer' env PATH="$fake_path" \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 0
  expect_failure 64 'session ID must be non-empty' env PATH="$fake_path" \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 5 --resume=
  expect_failure 64 'must be CLIENT/SESSION_ID' env PATH="$fake_path" \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 5 --coord-identity claude
  expect_failure 64 'client must be claude or codex' env PATH="$fake_path" \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 5 --coord-identity other/session-1
  expect_failure 64 'session ID must be non-empty' env PATH="$fake_path" \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 5 --coord-identity claude/
  expect_failure 69 'not authenticated' env PATH="$fake_path" FAKE_AUTH_FAIL=1 \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 5
  expect_failure 69 'lacks --dangerously-bypass-approvals-and-sandbox' env PATH="$fake_path" \
    FAKE_HELP_MISSING=--dangerously-bypass-approvals-and-sandbox \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 5
  expect_failure 69 'lacks --sandbox' env PATH="$fake_path" FAKE_HELP_MISSING=--sandbox \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 5 --read-only
  expect_failure 69 'lacks required flag: --disable' env PATH="$fake_path" FAKE_HELP_MISSING=--disable \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 5
  expect_failure 69 'lacks required flag: --output-schema' env PATH="$fake_path" FAKE_HELP_MISSING=--output-schema \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 5
  expect_failure 64 'must be different paths' env PATH="$fake_path" \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 5 \
    --progress-file "$tmp_dir/same-output" --result-file "$tmp_dir/same-output"
  expect_failure 66 'cannot create result file' env PATH="$fake_path" \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 5 \
    --result-file "$tmp_dir/missing-result-dir/result.json"
  expect_failure 17 'simulated codex failure' env PATH="$fake_path" FAKE_EXIT=17 \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 5
  expect_failure 70 'without a structured result' env PATH="$fake_path" FAKE_NO_RESULT=1 \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 5
  expect_failure 124 'timed out after 1s' env PATH="$fake_path" FAKE_SLEEP=3 \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 1
)

set +e
(
  cd "$repo"
  PATH="$fake_path" "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 5 </dev/null
) >"$stdout_file" 2>"$stderr_file"
empty_rc=$?
set -e
[[ $empty_rc -eq 64 ]] || fail "empty prompt should exit 64"
assert_file_contains 'empty prompt' "$stderr_file"

# Outside a Git worktree, Codex runs in the current directory and skips its Git repository check.
mkdir -p "$tmp_dir/non-git"
non_git_dir="$(cd "$tmp_dir/non-git" && pwd -P)"
non_git_result="$(
  cd "$non_git_dir"
  printf '%s\n' 'approved implementation' | PATH="$fake_path" "$runner" \
    --model gpt-6.2-sol --effort high --timeout-seconds 5
)"
[[ "$non_git_result" == "$expected_result" ]] || fail "non-Git directory returned an unexpected result"
assert_arg -C
assert_arg "$non_git_dir"
assert_arg --skip-git-repo-check
(
  cd "$non_git_dir"
  printf '%s\n' 'approved continuation' | PATH="$fake_path" "$runner" \
    --model gpt-6.2-sol --effort high --timeout-seconds 5 --resume "$resume_session" >/dev/null
  expect_failure 69 'lacks required flag: --skip-git-repo-check' env PATH="$fake_path" \
    FAKE_HELP_MISSING=--skip-git-repo-check \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 5
)
session_line="$(grep -nFx -- "$resume_session" "$args_file" | cut -d: -f1)"
skip_line="$(grep -nFx -- '--skip-git-repo-check' "$args_file" | cut -d: -f1)"
[[ $session_line -lt $skip_line ]] || fail "--skip-git-repo-check must follow the resume session ID"

# Inside a worktree, the runner neither requires nor passes --skip-git-repo-check.
(
  cd "$repo"
  printf '%s\n' 'approved implementation' | PATH="$fake_path" FAKE_HELP_MISSING=--skip-git-repo-check \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 5 >/dev/null
)
grep -Fxq -- '--skip-git-repo-check' "$args_file" && fail "runner skipped the Git repository check inside a worktree"

set +e
(
  cd "$repo"
  printf '%s\n' 'approved implementation' | PATH="/usr/bin:/bin" "$runner" \
    --model gpt-6.2-sol --effort high --timeout-seconds 5
) >"$stdout_file" 2>"$stderr_file"
missing_codex_rc=$?
set -e
[[ $missing_codex_rc -eq 69 ]] || fail "missing codex should exit 69"
assert_file_contains 'codex not found' "$stderr_file"

# Progress plus artifact mode streams events, appends one sentinel, and keeps stdout empty.
success_progress="$tmp_dir/success.progress.jsonl"
(
  cd "$repo"
  printf '%s\n' 'approved implementation' | PATH="$fake_path" "$runner" \
    --model gpt-6.2-sol --effort high --timeout-seconds 5 \
    --progress-file "$success_progress" --result-file "$result_artifact"
) >"$stdout_file" 2>"$stderr_file"
[[ ! -s "$stdout_file" ]] || fail "progress plus artifact mode must keep stdout empty"
[[ "$(cat "$result_artifact")" == "$expected_result" ]] || fail "progress plus artifact mode lost the result"
assert_arg --json
assert_file_contains '"type":"thread.started"' "$success_progress"
assert_file_contains '"type":"turn.completed"' "$success_progress"
assert_file_contains 'orchestration: elapsed=' "$stderr_file"
sentinel_line="$(grep '"type":"handoff.completed"' "$success_progress")"
# The last turn.completed value wins: usage totals are thread-cumulative.
case "$sentinel_line" in
*'"elapsed_seconds":'*'"output_tokens":70'*) ;;
*) fail "sentinel missing elapsed_seconds/output_tokens: $sentinel_line" ;;
esac
sentinel_count="$(grep -c '"type":"handoff\.' "$success_progress")"
[[ "$sentinel_count" == "1" ]] || fail "expected exactly one sentinel, got $sentinel_count"

# Progress mode: every failure path appends exactly one handoff.failed sentinel.
error_progress="$tmp_dir/error.progress.jsonl"
timeout_progress="$tmp_dir/timeout.progress.jsonl"
noresult_progress="$tmp_dir/noresult.progress.jsonl"
(
  cd "$repo"
  expect_failure 17 'simulated codex failure' env PATH="$fake_path" FAKE_EXIT=17 \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 5 --progress-file "$error_progress"
  assert_file_contains '--- Codex last activity' "$stderr_file"
  assert_file_contains 'implementation done' "$stderr_file"
  assert_file_contains 'orchestration: elapsed=' "$stderr_file"
  grep -Fq -- '--- Codex stdout' "$stderr_file" && fail "progress mode should not tail codex stdout"
  expect_failure 124 'timed out after 1s' env PATH="$fake_path" FAKE_SLEEP=3 \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 1 --progress-file "$timeout_progress"
  expect_failure 70 'without a structured result' env PATH="$fake_path" FAKE_NO_RESULT=1 \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 5 --progress-file "$noresult_progress"
)
assert_file_contains '"type":"handoff.failed","reason":"error","rc":17' "$error_progress"
assert_file_contains '"type":"handoff.failed","reason":"timeout"' "$timeout_progress"
assert_file_contains '"type":"handoff.failed","reason":"error","rc":70' "$noresult_progress"
for progress in "$error_progress" "$timeout_progress" "$noresult_progress"; do
  sentinel_count="$(grep -c '"type":"handoff\.' "$progress")"
  [[ "$sentinel_count" == "1" ]] || fail "expected exactly one sentinel in $progress, got $sentinel_count"
done

# --json support is required only when --progress-file is requested.
(
  cd "$repo"
  json_gate_result="$(printf '%s\n' 'approved implementation' | PATH="$fake_path" FAKE_HELP_MISSING=--json \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 5)"
  [[ "$json_gate_result" == "$expected_result" ]] || fail "missing --json help must not fail without --progress-file"
  expect_failure 69 'lacks required flag: --json' env PATH="$fake_path" FAKE_HELP_MISSING=--json \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 5 \
    --progress-file "$tmp_dir/gate.progress.jsonl"
  expect_failure 66 'cannot create progress file' env PATH="$fake_path" \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 5 \
    --progress-file "$tmp_dir/missing-dir/progress.jsonl"
)

# Cancellation writes a sentinel only after the producer exits.
cancel_progress="$tmp_dir/cancel.progress.jsonl"
ignore_completed="$tmp_dir/ignore-term-completed"
ignore_pid_file="$tmp_dir/ignore-term.pid"
(
  cd "$repo"
  printf '%s\n' 'approved implementation' | PATH="$fake_path" FAKE_IGNORE_TERM_FOR=9 \
    FAKE_IGNORE_COMPLETED_FILE="$ignore_completed" FAKE_IGNORE_PID_FILE="$ignore_pid_file" \
    "$runner" --model gpt-6.2-sol --effort high --timeout-seconds 30 \
    --progress-file "$cancel_progress" >"$stdout_file" 2>"$stderr_file" &
  runner_pid=$!
  trap 'kill -TERM "$runner_pid" 2>/dev/null || true; wait "$runner_pid" 2>/dev/null || true' EXIT
  for ((attempt = 0; attempt < 50; attempt++)); do
    [[ -s "$ignore_pid_file" ]] && break
    sleep 0.1
  done
  [[ -s "$ignore_pid_file" ]] || fail "Codex producer did not start"
  producer_pid="$(cat "$ignore_pid_file")"
  kill -TERM "$runner_pid"
  while kill -0 "$runner_pid" 2>/dev/null; do
    if [[ $(<"$cancel_progress") == *'"type":"handoff.failed"'* ]] && kill -0 "$producer_pid" 2>/dev/null; then
      fail "cancellation sentinel appeared while the Codex producer was still running"
    fi
    sleep 0.05
  done
  set +e
  wait "$runner_pid"
  cancel_rc=$?
  set -e
  trap - EXIT
  [[ $cancel_rc -eq 143 ]] || fail "expected exit 143 on TERM, got $cancel_rc"
  ! kill -0 "$producer_pid" 2>/dev/null || fail "Codex producer survived cancellation"
)
[[ ! -e "$ignore_completed" ]] || fail "cleanup waited for a Codex child that ignored TERM instead of killing it"
assert_file_contains '"type":"handoff.failed","reason":"cancelled"' "$cancel_progress"
sentinel_count="$(grep -c '^{"type":"handoff\.' "$cancel_progress")"
[[ "$sentinel_count" == "1" ]] || fail "expected exactly one sentinel after cancel, got $sentinel_count"

echo "orchestration runner tests passed"
