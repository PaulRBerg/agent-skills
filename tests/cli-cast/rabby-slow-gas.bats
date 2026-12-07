#!/usr/bin/env bats

setup() {
  # shellcheck disable=SC2154
  repo_root=$(cd "$BATS_TEST_DIRNAME/../.." && pwd -P)
  helper=$repo_root/skills/cli-cast/scripts/rabby-slow-gas.sh
  test_root=$(mktemp -d "${TMPDIR:-/tmp}/rabby-slow-gas-tests.XXXXXX")
  fake_bin=$test_root/bin
  mkdir -p "$fake_bin"

  # The fake curl writes FAKE_BODY to the --output file, counts the call, and prints FAKE_STATUS.
  cat >"$fake_bin/curl" <<'FAKE'
#!/bin/bash
set -euo pipefail
output_file=''
while [ "$#" -gt 0 ]; do
  case "$1" in
    --output) output_file=$2; shift 2 ;;
    *) shift ;;
  esac
done
printf '%s' "$FAKE_BODY" >"$output_file"
printf 'call\n' >>"$FAKE_CALLS"
printf '%s' "$FAKE_STATUS"
FAKE
  chmod +x "$fake_bin/curl"
  export FAKE_CALLS=$test_root/calls
  export PATH="$fake_bin:$PATH"
}

teardown() {
  rm -rf "$test_root"
}

@test "returns the slow tier from a valid response" {
  export FAKE_STATUS=200
  export FAKE_BODY='[{"level":"slow","price":400,"priority_price":100,"estimated_seconds":12},{"level":"normal","price":500,"priority_price":200,"estimated_seconds":6},{"level":"fast","price":600,"priority_price":300,"estimated_seconds":3}]'
  run "$helper"
  [ "$status" -eq 0 ]
  [ "$(printf '%s\n' "$output" | jq -r '.max_fee_per_gas_wei')" = '400' ]
  [ "$(printf '%s\n' "$output" | jq -r '.max_priority_fee_per_gas_wei')" = '100' ]
}

@test "reports a rate limit with exit 75 after one request" {
  export FAKE_STATUS=429
  export FAKE_BODY='rate limited'
  run "$helper"
  [ "$status" -eq 75 ]
  [[ "$output" == *'rate limited (HTTP 429)'* ]]
  [ "$(wc -l <"$FAKE_CALLS" | tr -d ' ')" = '1' ]
}

@test "rejects another HTTP status" {
  export FAKE_STATUS=503
  export FAKE_BODY=''
  run "$helper"
  [ "$status" -eq 1 ]
  [[ "$output" == *'unexpected HTTP status 503'* ]]
}
