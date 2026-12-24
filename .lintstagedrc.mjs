/**
 * @type {import("lint-staged").Configuration}
 */
export default {
  "{scripts/generate-evm-atlas.ts,skills/evm-atlas/references/atlas-overlays.json,skills/evm-atlas/references/generated/**,skills/evm-atlas/scripts/resolve-chain.sh,.prettierrc.yml,bun.lock}":
    "bash -c 'just evm-atlas-check' --",
  "skills/*/scripts/**/*": "just skill-scripts-check",
  "{scripts/**/*.ts,skills/*/scripts/**/*.ts,tests/**/*.ts}": "bash -c 'just typescript-check' --",
  "{scripts/*.sh,skills/*/scripts/**/*.sh,tests/**/*.sh,tests/**/*.bats}": "shellcheck",
  "**/*.py": "just python-check",
  "**/*.{md,json,jsonc,yaml,yml}":
    "bunx --no-install prettier --write --cache --cache-location .cache/prettier/.prettier-cache --log-level warn",
  "{skills/**/{SKILL.md,agents/openai.yaml},README.md}": "bash -c 'just skill-check' --",
};
