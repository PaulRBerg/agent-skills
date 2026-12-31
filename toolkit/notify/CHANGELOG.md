# Changelog

## [2.0.2] - 2026-12-31

### Fixed

- Fix repeated lock waits when a hook cannot initialize its session database ([`49bd43d`](https://github.com/PaulRBerg/agent-skills/commit/49bd43d))

## [2.0.1] - 2026-12-17

### Fixed

- Fix delays in hooks and completion callbacks by limiting SQLite lock waits and stopping stalled desktop notifications after one second ([`043c049`](https://github.com/PaulRBerg/agent-skills/commit/043c049))

## [2.0.0] - 2026-12-10

### Changed

- **Breaking:** Limit desktop alerts to interactive Claude CLI sessions and recognized Codex completion callbacks. Use the legacy `notify` callback for Codex alerts ([`f208fce`](https://github.com/PaulRBerg/agent-skills/commit/f208fce))

## [1.1.0] - 2026-10-24

### Added

- Add Codex approval and question alerts, silent interrupt tracking, and Claude MCP input and quota recovery alerts ([`3658f78`](https://github.com/PaulRBerg/agent-skills/commit/3658f78))
- Add native Codex hook installation with preserved settings, duplicate prevention, and optional coverage diagnostics ([`3658f78`](https://github.com/PaulRBerg/agent-skills/commit/3658f78))

## [1.0.0] - 2026-10-14

_First release._

[2.0.2]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-notify-v2.0.2
[2.0.1]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-notify-v2.0.1
[2.0.0]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-notify-v2.0.0
[1.1.0]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-notify-v1.1.0
[1.0.0]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-notify-v1.0.0
