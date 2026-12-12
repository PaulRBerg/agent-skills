#!/usr/bin/env bats

bats_require_minimum_version 1.5.0

# shellcheck disable=SC2154 # Bats provides BATS_TEST_DIRNAME and BATS_TEST_TMPDIR.
setup() {
  cd "$BATS_TEST_TMPDIR" || exit
  mkdir -p scripts skills/other skills/orchestration/references .agents/internal-skills
  cp "$BATS_TEST_DIRNAME/../scripts/model-refs.sh" scripts/
}

@test "model-refs finds aliases in sorted unique file and line order" {
  printf '%s\n' 'model: sonnet' >.agents/internal-skills/fixture.md
  printf '%s\n' 'Astra in an unrelated skill' 'use opus_xhigh' 'use sol_medium' >skills/other/SKILL.md
  cat >skills/orchestration/references/native-codex.md <<'FIXTURE'
No model here.
Use Luna or gpt-6-luna.
Inspect contracts/Token.sol.
Use sol_high.
Use AstRa.
Inspect contracts/VAULT.SOL.
Inspect sol_utils.
No model here.
No model here.
Use Sol for the survey.
FIXTURE
  printf '%s\n' 'use luna_xhigh' 'use astra_xhigh' 'use sonnet_medium and fable_high' 'typesafe-ai/jev' \
    >skills/orchestration/references/routing.md

  run /bin/bash scripts/model-refs.sh

  [ "$status" -eq 0 ]
  [ "$output" = "$(cat <<'EXPECTED'
.agents/internal-skills/fixture.md:1:model: sonnet
skills/orchestration/references/native-codex.md:2:Use Luna or gpt-6-luna.
skills/orchestration/references/native-codex.md:4:Use sol_high.
skills/orchestration/references/native-codex.md:5:Use AstRa.
skills/orchestration/references/native-codex.md:10:Use Sol for the survey.
skills/orchestration/references/routing.md:1:use luna_xhigh
skills/orchestration/references/routing.md:2:use astra_xhigh
skills/orchestration/references/routing.md:3:use sonnet_medium and fable_high
skills/orchestration/references/routing.md:4:typesafe-ai/jev
skills/other/SKILL.md:2:use opus_xhigh
skills/other/SKILL.md:3:use sol_medium
EXPECTED
)" ]
}

@test "model-refs succeeds with an empty result" {
  printf '%s\n' 'Inspect contracts/Token.sol.' >skills/orchestration/references/native-codex.md

  run /bin/bash scripts/model-refs.sh

  [ "$status" -eq 0 ]
  [ -z "$output" ]
}

@test "model-refs propagates ripgrep errors from either search" {
  mkdir bin
  cat >bin/rg <<'STUB'
#!/bin/bash
for arg in "$@"; do
  if [ "$arg" = "$RG_FAIL_TARGET" ]; then
    printf '%s\n' 'fixture ripgrep error' >&2
    exit 7
  fi
done
exit 1
STUB
  chmod +x bin/rg

  local target
  for target in .agents/internal-skills skills/orchestration; do
    run env PATH="$PWD/bin:$PATH" RG_FAIL_TARGET="$target" /bin/bash scripts/model-refs.sh
    [ "$status" -eq 7 ]
    [ "${lines[0]}" = "fixture ripgrep error" ]
    [ "${lines[1]}" = "model-refs: rg failed with exit code 7" ]
  done
}
