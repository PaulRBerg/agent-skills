#!/usr/bin/env bats

setup() {
  # shellcheck disable=SC2154
  repo_root=$(cd "$BATS_TEST_DIRNAME/../.." && pwd -P)
  helper=$repo_root/skills/cli-cast/scripts/feehistory-slow-gas.sh
}

# Ten blocks of history: base fees end at 0x3b9aca00 (1 gwei), and the 25th-percentile tips sort to a median of 0x64.
history() {
  cat <<'EOF'
{"jsonrpc":"2.0","id":1,"result":{"oldestBlock":"0x64","baseFeePerGas":["0x1","0x1","0x1","0x1","0x1","0x1","0x1","0x1","0x1","0x1","0x3b9aca00"],"reward":[["0x0"],["0x10"],["0x20"],["0x30"],["0x40"],["0x64"],["0x70"],["0x80"],["0x90"],["0xa0"]]}}
EOF
}

@test "derives the slow pair from the median tip and twice the next base fee" {
  run bash -c "\"$helper\" <<<'$(history)'"
  [ "$status" -eq 0 ]
  [ "$(printf '%s\n' "$output" | jq -r '.max_priority_fee_per_gas_wei')" = '100' ]
  [ "$(printf '%s\n' "$output" | jq -r '.next_base_fee_wei')" = '1000000000' ]
  [ "$(printf '%s\n' "$output" | jq -r '.max_fee_per_gas_wei')" = '2000000100' ]
  [ "$(printf '%s\n' "$output" | jq -r '.newest_block')" = '109' ]
}

@test "accepts a bare result object" {
  run bash -c "jq -c .result <<<'$(history)' | \"$helper\""
  [ "$status" -eq 0 ]
  [ "$(printf '%s\n' "$output" | jq -r '.max_priority_fee_per_gas_wei')" = '100' ]
}

@test "floors a zero median tip at one wei" {
  body='{"oldestBlock":"0x1","baseFeePerGas":["0x1","0x1","0x1","0x1","0x1","0x1","0x1","0x1","0x1","0x1","0x5"],"reward":[["0x0"],["0x0"],["0x0"],["0x0"],["0x0"],["0x0"],["0x0"],["0x0"],["0x0"],["0x0"]]}'
  run bash -c "\"$helper\" <<<'$body'"
  [ "$status" -eq 0 ]
  [ "$(printf '%s\n' "$output" | jq -r '.max_priority_fee_per_gas_wei')" = '1' ]
  [ "$(printf '%s\n' "$output" | jq -r '.max_fee_per_gas_wei')" = '11' ]
}

@test "rejects a short history" {
  body='{"oldestBlock":"0x1","baseFeePerGas":["0x1","0x1"],"reward":[["0x1"]]}'
  run bash -c "\"$helper\" <<<'$body'"
  [ "$status" -ne 0 ]
}

@test "rejects a response without rewards" {
  body='{"oldestBlock":"0x1","baseFeePerGas":["0x1","0x1"]}'
  run bash -c "\"$helper\" <<<'$body'"
  [ "$status" -ne 0 ]
}
