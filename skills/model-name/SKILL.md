---
compatibility: The Codex fallback uses jq and local session storage.
coordination: exempt
metadata:
  runtime: local
name: model-name
description:
  Resolve the current model's display name for a credit, co-signature or direct question about model identity.
---

# Model Name

CLI versions checked: Codex CLI `0.180.0` for current thread and turn metadata.

This skill is coordination-exempt: skip the ai-coord gate for its declared work.

Use the exact model identifier from trusted runtime metadata for this turn. Never infer it from a prompt, an example, a
configured default or a previous turn.

If Codex gives only a family name or no identifier, run this read-only lookup in the current session. The lookup uses
`jq` and local session storage. It checks the thread ID and uses only the latest turn's context. Do not print transcript
content.

```sh
(
  id=${CODEX_THREAD_ID:-}
  case "$id" in ''|*[!0-9a-fA-F-]*) exit 1 ;; esac
  file=$(find "${CODEX_HOME:-$HOME/.codex}/sessions" -type f -name "rollout-*-$id.jsonl" -print -quit)
  test -n "$file" || exit 1
  jq -ner --arg id "$id" '
    reduce inputs as $r ({};
      if $r.type == "session_meta" then .id = $r.payload.id
      elif $r.type == "event_msg" and $r.payload.type == "task_started" then .turn = $r.payload.turn_id | del(.model)
      elif $r.type == "turn_context" and .turn and $r.payload.turn_id == .turn then .model = $r.payload.model
      else . end)
    | select(.id == $id) | .model | strings | select(length > 0)
  ' "$file"
)
```

## Output

Return only the display name. Preserve the family, version and variant. For example, format `gpt-6.3-astra` as
`GPT-6.3-Astra`. If you cannot verify the exact model, return `unknown`. Leave attribution wording to the caller.
