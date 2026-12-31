# Changelog

## [1.2.0] - 2026-12-31

### Added

- Add validation of `metadata.runtime` for local and portable skills ([`cdfc5da`](https://github.com/PaulRBerg/agent-skills/commit/cdfc5da))

## [1.1.2] - 2026-12-31

### Fixed

- Fix the default catalog exclusion for the relocated skills checkout ([`1237d26`](https://github.com/PaulRBerg/agent-skills/commit/1237d26))

## [1.1.1] - 2026-10-22

### Fixed

- Fix `.codex` state-file skipping to honor the full `*.sqlite*` glob so `*.sqlite-journal` files are excluded ([`0718565`](https://github.com/PaulRBerg/agent-skills/commit/0718565))

## [1.1.0] - 2026-10-22

### Added

- Add nested skill root discovery to `map --portfolio-root` so workspace-level `.agents/skills` and `.claude/skills` resolve in monorepos ([`8e6aca7`](https://github.com/PaulRBerg/agent-skills/commit/8e6aca7))

### Fixed

- Fix doctor to accept `Receipt` headings as completion evidence ([`a1030dc`](https://github.com/PaulRBerg/agent-skills/commit/a1030dc))

## [1.0.0] - 2026-10-14

_First release._

[1.2.0]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-skillet-v1.2.0
[1.1.2]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-skillet-v1.1.2
[1.1.1]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-skillet-v1.1.1
[1.1.0]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-skillet-v1.1.0
[1.0.0]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-skillet-v1.0.0
