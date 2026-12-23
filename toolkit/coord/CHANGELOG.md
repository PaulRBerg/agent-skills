# Changelog

## [1.2.1] - 2026-12-23

### Fixed

- Fix `--wait` running until its timeout when sessions wait on each other: the latest expansion now ends at once and names the scopes to release ([`b2fb903`](https://github.com/PaulRBerg/agent-skills/commit/b2fb9039b5e27c2f63c753499f77e053beab6649))
- Fix `READY` omitting the stale-dirt advisory when the background waker promoted the work first ([`b2fb903`](https://github.com/PaulRBerg/agent-skills/commit/b2fb9039b5e27c2f63c753499f77e053beab6649))
- Fix the `--wait` stale-dirt advisory omitting deleted files after such a promotion ([`b2fb903`](https://github.com/PaulRBerg/agent-skills/commit/b2fb9039b5e27c2f63c753499f77e053beab6649))

## [1.2.0] - 2026-12-23

### Changed

- Point the out-of-claim hook warning to `extend` when the session holds an active claim in that repository ([`6bc190c`](https://github.com/PaulRBerg/agent-skills/commit/6bc190cba589ea0caa2a8c5d186bf2170a00dfc1))
- Point queued and refused-expansion guidance to `--wait` ([`a8a3305`](https://github.com/PaulRBerg/agent-skills/commit/a8a330563194a28fb7bb96f18d283b3b6f6eb482))

### Added

- Add `extend` to add scopes to the held claim without listing it again ([`6bc190c`](https://github.com/PaulRBerg/agent-skills/commit/6bc190cba589ea0caa2a8c5d186bf2170a00dfc1))
- Add `release` to give back part of the held claim ([`6bc190c`](https://github.com/PaulRBerg/agent-skills/commit/6bc190cba589ea0caa2a8c5d186bf2170a00dfc1))
- Add a hint, with the command that restores them, when `start` or `bundle start` releases held scopes ([`6bc190c`](https://github.com/PaulRBerg/agent-skills/commit/6bc190cba589ea0caa2a8c5d186bf2170a00dfc1))
- Add `--wait` to `start`, `bundle start` and `extend` to block until the scopes are granted, including refused expansions ([`a8a3305`](https://github.com/PaulRBerg/agent-skills/commit/a8a330563194a28fb7bb96f18d283b3b6f6eb482))
- Add `who` to show which session holds, queues for, or left dirt on a path ([`a8a3305`](https://github.com/PaulRBerg/agent-skills/commit/a8a330563194a28fb7bb96f18d283b3b6f6eb482))
- Add usage hints for the guessed `ack` and `bundle done` commands ([`a8a3305`](https://github.com/PaulRBerg/agent-skills/commit/a8a330563194a28fb7bb96f18d283b3b6f6eb482))

## [1.1.4] - 2026-12-12

### Changed

- Start the Tokio runtime only for `serve` to reduce startup work for hooks and other commands ([`a813c63`](https://github.com/PaulRBerg/agent-skills/commit/a813c63ee03d9d1fe64063cedd99af5f4bd7e5e7))

### Fixed

- Preserve the first valid hook and its settings when removing stale or duplicate handlers ([`76894bb`](https://github.com/PaulRBerg/agent-skills/commit/76894bb7b998f125d39459244bc6a9ad1bc3daba))
- Return exit code 1 from `status`, `baseline`, `scope` and `touched` when the output pipe closes early ([`a813c63`](https://github.com/PaulRBerg/agent-skills/commit/a813c63ee03d9d1fe64063cedd99af5f4bd7e5e7))

## [1.1.3] - 2026-12-07

### Fixed

- Fix ignored files producing out-of-claim warnings when a touched path starts with pathspec magic such as `:!` ([`a667891`](https://github.com/PaulRBerg/agent-skills/commit/a667891))

## [1.1.2] - 2026-12-07

### Fixed

- Fix scopes containing `[` or `]` being rejected, so bracketed route paths such as `app/[id]/page.tsx` can be claimed exactly ([`7203e2d`](https://github.com/PaulRBerg/agent-skills/commit/7203e2d))

## [1.1.1] - 2026-11-13

### Fixed

- Fix blocked active-scope expansion guidance so agents queue the full scope with `done` and `start` instead of looping on `wait` ([`5c3d66e`](https://github.com/PaulRBerg/agent-skills/commit/5c3d66e))

## [1.1.0] - 2026-11-11

### Added

- Add usage-error hints that name a misplaced flag's subcommands, map bare option names to flags, and print the intended subcommand's help ([`c8474da`](https://github.com/PaulRBerg/agent-skills/commit/c8474da))

## [1.0.6] - 2026-11-06

### Changed

- Resolve each distinct Claude working directory once per inventory response ([`8cd819c`](https://github.com/PaulRBerg/agent-skills/commit/8cd819c))

### Fixed

- Fix unchanged queued rechecks triggering repeated provider and dashboard refreshes through ledger generation updates ([`8cd819c`](https://github.com/PaulRBerg/agent-skills/commit/8cd819c))
- Fix blocked stdin delivery bypassing inspection command deadlines ([`cb9909e`](https://github.com/PaulRBerg/agent-skills/commit/cb9909e))
- Fix failed or timed-out inspection commands leaving descendants running with inherited output pipes ([`cb9909e`](https://github.com/PaulRBerg/agent-skills/commit/cb9909e))

## [1.0.5] - 2026-11-06

### Changed

- Reduce dirty-settling provider refreshes to the remaining hold time, capped at 20 seconds, while preserving prompt wakes and fresh queued-grant checks ([`5d70af8`](https://github.com/PaulRBerg/agent-skills/commit/5d70af8))
- Deduplicate Git status paths in linear expected time while preserving their order ([`5d70af8`](https://github.com/PaulRBerg/agent-skills/commit/5d70af8))

### Fixed

- Fix repeated overlap-holder messages when another claim in the same bundle is blocked by settling dirt ([`5d70af8`](https://github.com/PaulRBerg/agent-skills/commit/5d70af8))

## [1.0.4] - 2026-11-06

### Changed

- Reduce post-tool Git scans to claimed and written paths, share one inspection, and disable optional index writes ([`7fed9d8`](https://github.com/PaulRBerg/agent-skills/commit/7fed9d8))

### Fixed

- Fix directories and special files forcing per-file Git hash retries across an entire batch ([`7fed9d8`](https://github.com/PaulRBerg/agent-skills/commit/7fed9d8))

## [1.0.3] - 2026-10-28

### Fixed

- Fix an authoritative `claude agents --json` listing deleting live Claude sessions it omits, which failed `start` with `FOREIGN KEY constraint failed` ([`f86ec58`](https://github.com/PaulRBerg/agent-skills/commit/f86ec58))

## [1.0.2] - 2026-10-22

### Fixed

- Fix `start --recursive` over an active exact claim on the same path skipping arbitration and returning READY over peer child claims ([`3f24015`](https://github.com/PaulRBerg/agent-skills/commit/3f24015))
- Fix overlap diagnostics reporting `.` instead of the inner path for a root recursive scope ([`3f24015`](https://github.com/PaulRBerg/agent-skills/commit/3f24015))
- Fix `serve` accepting trailing text after a bracketed IPv6 `Host` header ([`733eadf`](https://github.com/PaulRBerg/agent-skills/commit/733eadf))

## [1.0.1] - 2026-10-22

### Fixed

- Fix Claude provider coverage after Claude Code auto-updates prune the pinned binary ([`dd244b6`](https://github.com/PaulRBerg/agent-skills/commit/dd244b6))
- Fix waker hook health outside Git worktrees ([`6029561`](https://github.com/PaulRBerg/agent-skills/commit/6029561))

## [1.0.0] - 2026-10-14

_First release._

[1.2.1]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-coord-v1.2.1
[1.2.0]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-coord-v1.2.0
[1.1.4]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-coord-v1.1.4
[1.1.3]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-coord-v1.1.3
[1.1.2]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-coord-v1.1.2
[1.1.1]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-coord-v1.1.1
[1.1.0]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-coord-v1.1.0
[1.0.6]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-coord-v1.0.6
[1.0.5]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-coord-v1.0.5
[1.0.4]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-coord-v1.0.4
[1.0.3]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-coord-v1.0.3
[1.0.2]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-coord-v1.0.2
[1.0.1]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-coord-v1.0.1
[1.0.0]: https://github.com/PaulRBerg/agent-skills/releases/tag/ai-coord-v1.0.0
