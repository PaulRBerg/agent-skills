# Direct handoffs

The parent runs `ai-handoff` 1.1+ in the relevant directory with shell access and the authenticated target CLI. Neither
command requires a Git worktree. Omit the prompt argument to read multiline input from stdin. Send only necessary
context. Exclude secrets and unrelated transcript material.

Respect host permissions, Plan Mode, and the user's choices. The parent owns decisions, coordination, and delivery.
Forbid child delegation, sibling launches or resumes, and coordination lifecycle commands. After checking the result,
continue the overall task.

## Fable advice from Codex

```sh
ai-handoff fable <<'QUESTION'
Review src/cache.rs for stale reads after invalidation.
Cite the relevant code and state any uncertainty.
QUESTION
```

Give the question, relevant paths or excerpts, constraints, and evidence needed. Run independent questions in parallel
when useful. Keep implementation with the parent or general delegation.

The command selects `--model fable` and allows only Read, Glob, and Grep. Leave effort configured unless the user
requests `--effort LEVEL`. Check for conflicts with `CLAUDE_CODE_EFFORT_LEVEL` or effort limits before an explicit
override. The wrapper checks success and Fable usage in `modelUsage`. Read advice from stdout and model and session
details from stderr. Check the advice against the evidence before using it. Explain material disagreements or
uncertainty.

## Codex images from Claude Code

```sh
ai-handoff imagegen -o coast.png 'Generate a wide watercolor of a rocky coast at dawn. Empty sky on the left. No text.'
ai-handoff imagegen -i coast.png -o dusk.png 'Change only the sky to dusk. Preserve the coastline and brushwork.'
```

Describe one image per call. Specify composition, style, text, and constraints as needed. Repeat `-i` (`--image`) for
references or edits. Identify each input's role and what must stay unchanged. Codex uses built-in `$imagegen` in a
read-only sandbox. The wrapper verifies a successful `image_generation` event and one PNG from that thread under
`$CODEX_HOME/generated_images`.

By default, keep the preview there. For a new PNG in an existing directory, use `-o` (`--output`). Before any repository
output, the parent must claim the destination and obtain `READY`. The wrapper copies atomically without overwriting.
Read the absolute path from stdout. Check stderr for the thread ID and any final prompt reported by Codex. Inspect the
image against the brief. Deliver the final path, identify the built-in mode, and include the final prompt when
available.

## Waiting and recovery

For long calls, use a resumable shell task, such as background Bash in Claude Code. Wait for each command through its
original session or task handle. A timeout does not establish exit. On cancellation, stop affected calls, confirm exit,
and inspect partial outputs before releasing claims. Never retry or resume canceled work. Report any unconfirmed stop.

Require exit zero and the expected result. On failure, report the specific error and any missing evidence. For
authentication or access errors, identify only the affected CLI and required access. Never request an API key or switch
to an API fallback. Do not retry automatically. Check for an existing result before another authorized call. Ask before
substituting a provider, agent, model, or effort.
