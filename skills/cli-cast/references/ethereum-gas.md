# Ethereum Slow Gas

This is the default policy for Ethereum mainnet transactions. The user or consuming skill may explicitly select another
policy under `SKILL.md`, including fixed legacy pricing for an exact-zero sweep. In that case, use the selected policy
instead of fetching or enforcing this fee pair. Review that selected policy. Do not treat an API failure as an implicit
override.

Rabby's keyless gas-market endpoint supplies the wallet's `slow`, `normal`, and `fast` tiers. These include separate
EIP-1559 max-fee and priority-fee values. It is a public runtime API, not a documented third-party SLA. When it rate
limits, fails, or changes schema, use the [`eth_feeHistory` fallback](#fallback-eth_feehistory) below. Do not substitute
`cast gas-price`, `eth_gasPrice`, or another third-party oracle.

## Fetch the Quote

Resolve `scripts/rabby-slow-gas.sh` relative to this skill. Run it immediately before simulation and review:

```sh
RABBY_SLOW_QUOTE=$("$CLI_CAST_SKILL_DIR/scripts/rabby-slow-gas.sh")
RABBY_SLOW_MAX_FEE_WEI=$(printf '%s\n' "$RABBY_SLOW_QUOTE" | jq -er '.max_fee_per_gas_wei')
RABBY_SLOW_PRIORITY_FEE_WEI=$(printf '%s\n' "$RABBY_SLOW_QUOTE" | jq -er '.max_priority_fee_per_gas_wei')
RABBY_SLOW_ESTIMATED_SECONDS=$(printf '%s\n' "$RABBY_SLOW_QUOTE" | jq -er '.estimated_seconds')
RABBY_SLOW_QUOTED_AT=$(printf '%s\n' "$RABBY_SLOW_QUOTE" | jq -er '.quoted_at')
```

Set `CLI_CAST_SKILL_DIR` to the absolute directory containing this `SKILL.md`. The helper calls
`https://api.rabby.io/v2/wallet/gas_market`, selects exactly one `slow` entry, and rejects malformed, non-integer,
incoherent, or incorrectly ordered tiers. Do not reuse a quote for another transaction or a restarted review.

The endpoint limits the request rate. The helper sends one request and exits `75` on HTTP 429. Each request during the
limit prolongs it, so do not retry it in a loop. Observed 2026-12-07: about a dozen quotes in six minutes started a
limit that lasted five minutes or more, and it returned after two more quotes. On exit `75` or any other helper failure,
use the [`eth_feeHistory` fallback](#fallback-eth_feehistory) for that transaction instead of waiting.

Ask `$evm-atlas` for one read packet containing the resolved Ethereum chain ID, latest block number and hash, and that
block's base fee. Require chain ID `1`. Then bind the returned values locally:

```sh
test "$EVM_ATLAS_CHAIN_ID" = '1'
RABBY_SLOW_BLOCK="$EVM_ATLAS_BLOCK_NUMBER"
RABBY_SLOW_BASE_FEE_WEI="$EVM_ATLAS_BASE_FEE_WEI"
test "$RABBY_SLOW_MAX_FEE_WEI" -ge "$RABBY_SLOW_BASE_FEE_WEI"
```

If validation fails, fetch once more. If the second result fails, use the `eth_feeHistory` fallback. Do not substitute
`cast gas-price`, `eth_gasPrice`, Normal, or Fast.

## Bind the Fees

When this policy is selected, pass both values to simulation where supported and to every transaction-building or
`cast send` command:

```sh
cast send "$CONTRACT" 'transfer(address,uint256)' "$TO" "$AMOUNT" \
  --rpc-url "$RPC_URL" \
  --gas-price "$RABBY_SLOW_MAX_FEE_WEI" \
  --priority-gas-price "$RABBY_SLOW_PRIORITY_FEE_WEI" \
  SIGNER_FLAGS
```

For EIP-1559 transactions, Cast interprets `--gas-price` as the max fee per gas. It interprets `--priority-gas-price` as
the max priority fee per gas. Start browser (`--browser`), encrypted-keystore, hardware-wallet, and environment-backed
private-key commands with the same fee pair. Use one reviewed signer suffix such as `--browser`,
`--keystore "$KEYSTORE_FILE"`, `--ledger`, or `--private-key "$ETH_PRIVATE_KEY"`. The signer preference and authority
rules in `SKILL.md` still apply. When the agent confirms through the browser, preserve the reviewed fee pair.

For user-operated browser signing, these flags are starting values. The user may deliberately edit the gas limit or fee
caps in the wallet confirmation UI. The approved final wallet values govern the transaction. Do not use `--legacy` for
this policy.

For `cast publish`, inspect the signed transaction first. Verify it already contains the reviewed fee pair. Fees cannot
change after signing. The Rabby quote covers execution gas only, so a blob transaction still needs an independently
reviewed blob-gas price.

Immediately before broadcast, have `$evm-atlas` fetch the latest block and base fee again. If the base fee exceeds the
reviewed max fee, the transaction is not currently includable. Under that condition, obtain a new Slow quote. Simulate
again. Present a revised review. For replacements or cancellations, if Slow does not satisfy the required fee bump, stop
instead of silently increasing the tier.

## Fallback: eth_feeHistory

Use this fallback only when the Rabby helper fails. It derives the slow pair from the chain itself, so it has no
third-party dependency or rate limit beyond RouteMesh's.

Ask `$evm-atlas` for `eth_feeHistory` on chain `1` with block count `0x14`, newest block `latest`, and reward
percentiles `[25]`. Pipe the response, either the JSON-RPC envelope or its bare `result`, to the helper:

```sh
FEEHISTORY_SLOW_QUOTE=$(printf '%s\n' "$EVM_ATLAS_FEE_HISTORY_JSON" | "$CLI_CAST_SKILL_DIR/scripts/feehistory-slow-gas.sh")
FEEHISTORY_SLOW_MAX_FEE_WEI=$(printf '%s\n' "$FEEHISTORY_SLOW_QUOTE" | jq -er '.max_fee_per_gas_wei')
FEEHISTORY_SLOW_PRIORITY_FEE_WEI=$(printf '%s\n' "$FEEHISTORY_SLOW_QUOTE" | jq -er '.max_priority_fee_per_gas_wei')
```

The helper makes no network request. It sets the priority fee to the median of the 20 blocks' 25th-percentile tips,
floored at 1 wei. It sets the max fee to twice the next block's base fee plus that tip. Twice the base fee covers six
consecutive full blocks of base-fee growth. The charge stays the inclusion base fee plus the tip. The helper rejects
fewer than 10 blocks, missing rewards, and malformed or oversized quantities.

Bind and use the pair exactly as for a Rabby quote, including the base-fee check before broadcast. In the review, name
the source as `eth_feeHistory` (25th-percentile median tip over 20 blocks), the newest block, and the quote time instead
of the Rabby oracle fields. A 25th-percentile tip can include more slowly than Rabby Slow. When inclusion stalls past
the review's expectation, prepare a replacement through the normal replacement rules.
