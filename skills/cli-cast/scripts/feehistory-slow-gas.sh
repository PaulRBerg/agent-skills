#!/bin/bash
set -euo pipefail

# Derive an Ethereum slow EIP-1559 fee pair from an eth_feeHistory response on stdin.
# Request: eth_feeHistory with blockCount 0x14, newest block "latest", and reward percentiles [25].
# Accepts the JSON-RPC envelope or its bare result object. Makes no network request.

command -v jq >/dev/null 2>&1 || {
  echo 'feehistory-slow-gas: jq is required' >&2
  exit 1
}

quoted_at_unix=$(date +%s)
quoted_at=$(date -u '+%Y-%m-%dT%H:%M:%SZ')

jq -ce \
  --arg quoted_at "$quoted_at" \
  --argjson quoted_at_unix "$quoted_at_unix" '
  # Hex quantities stay below 2^53 for gas prices, so jq numbers hold them exactly.
  def hex:
    if type == "string" and test("^0x[0-9a-fA-F]{1,13}$") then
      ltrimstr("0x") | ascii_downcase | explode
      | reduce .[] as $c (0; . * 16 + (if $c >= 97 then $c - 87 else $c - 48 end))
    else error("expected a hex quantity below 2^53") end;
  def median: sort | .[(length / 2 | floor)];

  (if type == "object" and has("result") then .result else . end) as $r
  | if ($r | type) != "object" then error("expected an eth_feeHistory result") else . end
  | ($r.reward // error("missing reward; request percentile 25")) as $reward
  | ($r.baseFeePerGas // error("missing baseFeePerGas")) as $base
  | ($reward | length) as $n
  | if $n < 10 then error("expected at least 10 blocks of history")
    elif ($base | length) != $n + 1 then error("baseFeePerGas must have one entry more than reward")
    elif any($reward[]; (type != "array") or (length != 1)) then error("each reward entry must hold exactly one percentile")
    else . end
  | ([$reward[][0] | hex] | median) as $median_tip
  | (if $median_tip < 1 then 1 else $median_tip end) as $tip
  | ($base[-1] | hex) as $next_base
  | if $next_base < 1 then error("next base fee must be positive") else . end
  | ($r.oldestBlock | hex) as $oldest
  | {
      source: "eth_feeHistory",
      tier: "slow",
      reward_percentile: 25,
      block_count: $n,
      newest_block: ($oldest + $n - 1),
      next_base_fee_wei: ($next_base | tostring),
      max_fee_per_gas_wei: (2 * $next_base + $tip | tostring),
      max_priority_fee_per_gas_wei: ($tip | tostring),
      quoted_at_unix: $quoted_at_unix,
      quoted_at: $quoted_at
    }
'
