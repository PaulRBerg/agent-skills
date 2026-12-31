# ai-notify

`ai-notify` sends macOS desktop alerts for interactive Claude CLI sessions and Codex completion callbacks. Native Codex
hooks track turn state silently. Keep notification delivery macOS-specific and pure logic platform-independent. Run
validation locally with the workspace's nightly Rust toolchain.

## Upstream Documentation

- OpenAI Codex CLI `notify` callback: <https://learn.chatgpt.com/docs/config-file/config-advanced#notifications>
- OpenAI Codex native hooks: <https://learn.chatgpt.com/docs/hooks>
- Claude Code hook configuration and event schemas: <https://code.claude.com/docs/en/hooks>

## Development Workflow

- Use the rolling nightly toolchain and lockfile declared in `toolkit/` for every Cargo build, test, and install.
- Run the package from `toolkit/` with `cargo run -p ai-notify --locked -- ...`.
- Prefer `cargo test -p ai-notify --locked` for focused verification and `just rust-check` for the aggregate Rust gate.
- Do not run `just install-cli` for ordinary verification. It installs every CLI supported on this OS under `~/.local`.

## Architecture and Invariants

- Commands under `ai-notify event` read hook JSON from stdin. `event codex` handles native `UserPromptSubmit`, `Stop`,
  `PermissionRequest`, `PreToolUse`, and `Interrupt`. It tracks prompts under a `codex:<session_id>:<turn_id>` key in
  the existing SQLite schema. The legacy `ai-notify codex` callback accepts JSON as its final argument or via `--stdin`
  without creating a tracked SQLite session.
- Require a recognized interactive origin for hook and callback alerts. Validate child hook payloads without changing
  their parent session state. A nonempty `agent_id` identifies a child.
- Hook event commands (`ai-notify event ...` and the legacy `ai-notify codex` callback) never exit 2 on an invalid
  payload. Parse and validation failures there exit 1. Claude Code and Codex treat a hook's exit 2 as a blocking
  decision. For example, Stop would keep the agent going and PreToolUse would block the tool. Only clap CLI usage
  errors, a missing or blank `ai-notify codex` payload, and non-hook commands (`config`, `link`, `check`, `cleanup`,
  `test`) still use exit 2.
- `integrations::HOOK_SPECS` is the source of truth for installed Claude hooks. The integration inspector derives its
  required event set from that list so `link claude` and `check` stay aligned. `CODEX_HOOK_SPECS` defines all five
  native Codex hooks. `CODEX_HOOK_EVENTS` retains the two required completion events.
- Preserve unrelated settings and hooks when changing integration writers. `link codex` must continue to refuse a
  different root `notify` value unless forced. Profile names resolve to sibling `<profile>.config.toml` files.
- Configuration respects `XDG_CONFIG_HOME` and defaults to `~/.config/ai-notify`. `ConfigLoader` caches the loaded
  configuration for its own lifetime (one load per CLI invocation).
- Claude `Stop` defers completion while `background_tasks` or `session_crons` are present. `StopFailure` alerts only in
  `all` mode and bypasses duration and prompt filters. The Codex completion callback suppresses internal
  title-generation prompts and applies notification mode and prompt-prefix exclusions. Codex does not report turn
  duration. Claude attention alerts use `all` and `permission_only` modes without duration or prompt filters. `disabled`
  suppresses every alert. Codex `Interrupt` only marks the tracked turn stopped and sends no alert.
- SQLite uses WAL mode with `synchronous=NORMAL`. Session data is transient. Limit each hook's SQLite lock waits to 100
  ms per operation, including the first schema read. If initialization fails, process that hook without tracking and
  retry initialization on the next hook. A newer unsupported schema remains an error. Manual cleanup allows three
  seconds per operation.
- Keep `terminal-notifier` separate from the hook's standard streams. If delivery takes more than one second, stop the
  notifier and reap it. A missed alert must not block the turn.

## Testing

- Keep focused unit tests beside their Rust modules and CLI contract tests in `tests/cli.rs`. Use
  `cargo test -p ai-notify --locked <filter>` for targeted verification.
- Isolate configuration and database paths with temporary directories. Tests must not write to the user's actual XDG
  configuration directory.
- Inject or mock the macOS platform check, `terminal-notifier` discovery, and subprocess calls. Tests must not require
  the real notifier or send desktop alerts.
- For hook or Codex configuration changes, cover idempotence, preservation of unrelated configuration, and conflict
  behavior.

## CLI reference

ai-notify is a desktop notification system for Claude Code and Codex CLI. It tracks Claude Code session activity and
sends macOS notifications for key events.

![ai-notify notification demo](demo.png)

### Installation

> [!NOTE]
>
> This CLI works only on macOS at the moment.

#### Prerequisites

- Rust nightly (including `rustfmt` and Clippy)
- [terminal-notifier](https://github.com/julienXX/terminal-notifier) app: Install with `brew install terminal-notifier`
- (optional) [it2](https://github.com/mkusaka/it2) CLI with iTerm2's Python API enabled
  (`iTerm2 > Settings > General > Magic > Enable Python API`): clicking a notification can focus the exact iTerm2
  session that produced it, instead of only activating the app

#### Installation

Install the CLI directly from the agent-skills repository:

```bash
cargo install --git https://github.com/PaulRBerg/agent-skills ai-notify --locked --root "$HOME/.local"
```

Re-run the command to update. Installation targets `~/.local/bin`. Configure integrations separately with
`ai-notify link claude`, `ai-notify link codex-hooks`, or the legacy `ai-notify link codex`.

### Features

- **Smart Notifications**: ai-notify filters Claude Code completion alerts by a configurable duration threshold
  (default: 10s).
- **Prompt Filtering**: Exclude specific prompt patterns, such as slash commands like `/commit`, from notifications.
- **Session Tracking**: The SQLite database tracks Claude Code prompts, durations, and job numbers.
- **Auto-cleanup**: ai-notify cleans data automatically, with optional export before deletion.
- **Event Handlers**: CLI subcommands handle Claude Code hooks and Codex CLI notify integration.
- **Configuration**: ai-notify uses YAML configuration with defaults.
- **Context-rich Notifications**: Notifications include project, agent status, task, and result/action excerpts with
  custom agent icons.

#### Comparison with CCNotify

ai-notify was inspired by [CCNotify](https://github.com/dazuiba/CCNotify). It differs in these ways:

- **Independent CLI** — ai-notify runs as a standalone Rust binary instead of a script symlink.
- **Fully configurable** — ai-notify uses YAML config with `ai-notify config` commands.
- **More events** — ai-notify adds permission, API failure, question, and MCP elicitation alerts.
- **Smart filtering** — ai-notify provides a configurable duration threshold and prompt exclusion patterns.
- **Notification modes** — ai-notify supports all/permission_only/disabled.

### Configuration

ai-notify uses YAML configuration stored under `$XDG_CONFIG_HOME/ai-notify`, defaulting to
`~/.config/ai-notify/config.yaml` when `XDG_CONFIG_HOME` is unset.

#### View current configuration

```bash
ai-notify config show
```

#### Edit configuration

```bash
ai-notify config edit
```

#### Reset to defaults

```bash
ai-notify config reset
```

#### Configuration options

```yaml
cleanup:
  auto_cleanup_enabled: true # Enable automatic cleanup of old data
  export_before_cleanup: true # Export data before cleanup
  retention_days: 30 # Number of days to retain session data (older data will be auto-cleaned)

database:
  path: ~/.config/ai-notify/ai-notify.db # Path to SQLite database file

logging:
  level: INFO # Log level (DEBUG, INFO, WARNING, ERROR, CRITICAL)
  path: ~/.config/ai-notify/ai-notify.log # Path to log file

notification:
  app_bundle: com.googlecode.iterm2 # Application bundle ID to focus on notification click
  mode: all # Notification mode: 'all' (default), 'permission_only', or 'disabled'
  sound: default # Notification sound (see /System/Library/Sounds for options)
  threshold_seconds: 10 # Minimum job duration in seconds to trigger notification (0 = notify all)
  exclude_patterns: # List of prompt prefixes to exclude from notifications (case-sensitive)
    - /commit
    - /update-pr
    - /fix-issue
```

**Database durability note**

ai-notify uses SQLite WAL mode with `synchronous=NORMAL` for speed. ai-notify can lose the latest session writes after a
sudden power loss or crash. This is acceptable for transient session tracking data, but consider it if you require
strict durability.

**Prompt Pattern Filtering**

The `exclude_patterns` configuration lets you exclude notifications for specific prompts:

- **Prefix matching**: Patterns match prompts that _start with_ the pattern (case-sensitive)
- **Common use case**: Exclude slash commands like `/commit`, `/update-pr`, etc.
- **Examples**:
  - Pattern `/commit` matches: `/commit`, `/commit --all`, `/commit -m "message"`
  - Pattern `/commit` does NOT match: `Commit changes`, `run /commit`, `/Commit` (different case)
- **Default**: Empty list (no filtering)

### Usage

#### Test notifications

```bash
ai-notify test
```

#### Clean up old data

```bash
# Preview cleanup (dry run)
ai-notify cleanup --dry-run

# Clean up with confirmation
ai-notify cleanup

# Clean up with custom retention
ai-notify cleanup --days 60

# Clean up without export
ai-notify cleanup --no-export
```

#### Event handlers (Claude Code integration)

The following commands support Claude Code hooks:

```bash
# Track user prompt submission
ai-notify event user-prompt-submit < event_data.json

# Handle stop event (sends notifications)
ai-notify event stop < event_data.json

# Handle API failure event (sends failure notifications)
ai-notify event stop-failure < event_data.json

# Handle notification event
ai-notify event notification < event_data.json

# Handle permission request
ai-notify event permission-request < event_data.json

# Notify when Claude asks a question (PreToolUse / AskUserQuestion)
ai-notify event ask-user-question < event_data.json

# Notify when an MCP server requests input
ai-notify event elicitation < event_data.json
```

For native Codex tracking, use `ai-notify event codex`. The legacy `notify` setting uses `ai-notify codex` to send
alerts for supported interactive Codex clients.

### Claude Code Hook Integration

Claude Code reads hooks from its settings files — `~/.claude/settings.json` (all projects) or a project's
`.claude/settings.json` / `.claude/settings.local.json`. Install the ai-notify hooks automatically:

```bash
ai-notify link claude
```

This merges the hooks into `~/.claude/settings.json` without changing your other settings. Use `--path` to target a
project or local settings file. Use `--dry-run` to preview. Use `--force` to replace a conflicting entry. For more
information about Claude Code hooks, see the [official documentation](https://code.claude.com/docs/en/hooks).

Alerts require a matching `sessions/<CLAUDE_PID>.json` record under `CLAUDE_CONFIG_DIR` or `~/.claude`. The record must
match the hook's `session_id` and identify an interactive CLI session. Headless runs can register as interactive when
they inherit a VS Code or Desktop entrypoint. Hooks from these entrypoints remain silent.

If a `settings.json` has a sibling `settings/hooks.jsonc`, ai-notify treats it as generated and refuses to overwrite it,
including when that file is selected with `--path`. Update `settings/hooks.jsonc` through its owning configuration and
run that configuration's normal settings generator to regenerate `settings.json`.

The resulting `hooks` section uses Claude Code's nested schema (each event maps to a list of matcher groups):

```json
{
  "hooks": {
    "UserPromptSubmit": [{ "hooks": [{ "type": "command", "command": "ai-notify event user-prompt-submit" }] }],
    "Stop": [{ "hooks": [{ "type": "command", "command": "ai-notify event stop" }] }],
    "StopFailure": [{ "hooks": [{ "type": "command", "command": "ai-notify event stop-failure" }] }],
    "Notification": [{ "hooks": [{ "type": "command", "command": "ai-notify event notification" }] }],
    "Elicitation": [{ "hooks": [{ "type": "command", "command": "ai-notify event elicitation" }] }],
    "PermissionRequest": [{ "hooks": [{ "type": "command", "command": "ai-notify event permission-request" }] }],
    "PreToolUse": [
      {
        "matcher": "AskUserQuestion",
        "hooks": [{ "type": "command", "command": "ai-notify event ask-user-question" }]
      }
    ]
  }
}
```

> **Upgrading:** Claude Code does not read standalone `~/.claude/hooks/hooks.json` or global
> `~/.claude/settings.local.json` files. Re-run `ai-notify link claude` to install into `~/.claude/settings.json`, then
> remove stale hook configuration from those ignored locations. `ai-notify check` reports them when present.

Claude Code fires `StopFailure` instead of `Stop` when an API error ends a turn. ai-notify marks the tracked prompt
failed and, in `all` mode, alerts immediately without applying the duration threshold or prompt exclusions. Normal
`Stop` events do not complete the tracked prompt while the payload lists background tasks or session crons. A user
interrupt fires neither `Stop` nor `StopFailure`, so it cannot produce a completion notification.

Claude `Notification` alerts on `agent_needs_input`, `quota_auto_resume_stale`, and `quota_auto_resume_disabled`. It
suppresses `idle_prompt`, `permission_prompt`, `auth_success`, and unknown types. `PermissionRequest` supplies approval
alerts. Delayed approval reminders stay suppressed to avoid duplicate alerts. Claude sandbox network approvals emit only
`permission_prompt`, so this integration does not cover them. `Elicitation` reports MCP server input requests. Re-run
`ai-notify link claude` to add its hook.

### Codex CLI Integration

#### Native hooks

Install passive native hook definitions with:

```bash
ai-notify link codex-hooks
ai-notify link codex-hooks --dry-run
ai-notify link codex-hooks --path /path/to/hooks.json
```

The default path is `$CODEX_HOME/hooks.json` when `CODEX_HOME` is nonempty, otherwise `~/.codex/hooks.json`. The command
preserves unrelated root keys, events, and handlers. It rejects malformed JSON or hook containers without writing.
Re-run it to add missing coverage to an existing setup. If coverage is missing, the installer consolidates identical
ai-notify handlers into one group with the required matcher. It preserves their command path, timeout, and other
options. It removes only those handler elements from their old groups, preserving unrelated handlers and group fields.
If owned handler definitions differ, it refuses the update without writing. Make their command and options identical
before retrying. Equivalent coverage stays unchanged, including timeouts. The command changes neither trust settings nor
the legacy `notify` callback.

| Event               | Matcher                | Timeout   | Purpose                           |
| ------------------- | ---------------------- | --------- | --------------------------------- |
| `UserPromptSubmit`  | None                   | 5 seconds | Track turn context                |
| `Stop`              | None                   | 5 seconds | Mark a tracked turn complete      |
| `PermissionRequest` | None                   | 5 seconds | Observe approval requests         |
| `PreToolUse`        | `^request_user_input$` | 5 seconds | Observe attempts to ask questions |
| `Interrupt`         | None                   | 1 second  | Stop tracking                     |

Every definition runs `ai-notify event codex`. The handler writes no approval decision and keeps stdout empty. Review
and trust new or changed definitions through Codex's `/hooks` interface. Definition changes invalidate prior trust, so
installation does not prove activation. An unchanged definition retains its existing trust state.

Native hooks track turns silently. Their payloads lack a live client identifier for each turn. The same session can
receive both interactive input and requests from `codex exec resume`. Keep the legacy `notify` callback for interactive
completion alerts, including its ai-notify forwarding if Codex Desktop uses a `SkyComputerUseClient` wrapper.

`UserPromptSubmit` retains task context for later events. ai-notify ignores a repeated stop for a tracked turn.

`PreToolUse` observes attempted `request_user_input` calls before the tool validates or displays the questions. It does
not prove that the user saw a question. Only `request_user_input` has question support. This integration does not cover
other connector input paths or MCP elicitations. See the [native hook contract](https://learn.chatgpt.com/docs/hooks).
`ai-notify link codex` continues to configure only the legacy callback described below.

#### Legacy notify callback

Codex CLI can invoke ai-notify through the `notify` setting in your root config file (`~/.codex/config.toml`).

```toml
notify = ["ai-notify", "codex"]
```

You can also set this automatically:

```bash
ai-notify link codex
```

An existing different root `notify` command is left unchanged and causes a nonzero exit. Review the reported previous
value, then replace it explicitly if intended:

```bash
ai-notify link codex --force
```

`ai-notify check` accepts an argv array whose first program has the basename `ai-notify` and whose later arguments
include the standalone argument `codex`. It also accepts the same argv shape in a whitespace-delimited string, and the
Codex Desktop `SkyComputerUseClient` wrapper when its `--previous-notify` value is exactly `["ai-notify", "codex"]`.
`ai-notify link codex` writes the canonical array shown above. Without `--force`, other existing representations remain
conflicts, except for that exact Codex Desktop wrapper.

Codex profiles are separate files next to the base config, not `[profiles.<name>]` tables. To configure
`~/.codex/review.config.toml`:

```bash
ai-notify link codex --profile review
```

Profile names may contain letters, numbers, hyphens, and underscores. The profile file overlays the base
`~/.codex/config.toml`, so it only needs a `notify` value when it should override the base. See the official
[profile](https://learn.chatgpt.com/docs/config-file/config-advanced#profiles) and
[notification](https://learn.chatgpt.com/docs/config-file/config-advanced#notifications) documentation.

Codex appends the JSON payload as the final CLI argument, so the effective command looks like:

```bash
ai-notify codex '<json payload>'
```

The callback sends alerts only for `codex-tui`, `codex_vscode`, and `Codex Desktop` clients. Callbacks with a child
`agent_id`, an exec client, or no recognized client are silent.

The Codex notify payload does not include job duration, so `notification.threshold_seconds` is not applied for Codex
notifications. Exclude patterns and notification mode still apply. ai-notify uses specific prompt envelopes to suppress
internal automatic-title and rename-suggestion requests. Ordinary user requests to write titles still notify.

Codex 0.155.1 runs these requests in hidden ephemeral threads that disable `features.hooks` but inherit the legacy
`notify` command. Its callback carries no ephemeral/thread-source marker, so ai-notify recognizes the two prompts in
[Codex's title generator](https://github.com/openai/codex/blob/rust-v0.155.1/codex-rs/tui/src/app/thread_title.rs).

### Integration Check

Use the built-in checker to see whether Claude Code hooks and Codex notifications are configured:

```bash
ai-notify check

# Check the effective base + profile configuration
ai-notify check --profile review
```

Codex configuration is OK when user `hooks.json` has `ai-notify event codex` handlers for `UserPromptSubmit` and `Stop`,
or the effective legacy `notify` runs `ai-notify codex`. The checker reports configuration coverage. Native hooks track
turns silently. The legacy callback can send completion alerts for recognized interactive clients. Codex ignores
matchers for the two native lifecycle events.

The checker separately reports optional `PermissionRequest`, `PreToolUse`, and `Interrupt` coverage. Permission coverage
requires an all-tool matcher. Question coverage accepts an all-tool matcher, `request_user_input`, or
`^request_user_input$`. The checker recognizes absent, null, empty, `*`, `.*`, and `^.*$` as all-tool matchers. It does
not infer coverage from other regular expressions. The installer consolidates identical ai-notify handlers when it
changes a narrower matcher, so one tool invocation does not run both old and new handlers.

`check` resolves Codex paths from nonempty `CODEX_HOME`, otherwise `~/.codex`. It inspects only user `hooks.json` and
the base config with any selected profile. It does not inspect inline hooks or project `.codex/hooks.json` files. Static
definitions do not prove effective enablement or trust. Review those states through `/hooks` in Codex. Malformed JSON,
hook containers, or Codex config, and missing profile files report `ERROR` and exit 1.

### How It Works

1. **UserPromptSubmit**: When you submit a prompt to Claude Code, ai-notify tracks it in the database.
2. **Stop**: When Claude finishes with no pending background tasks or session crons, ai-notify:
   - Calculates the duration.
   - Checks if duration >= threshold.
   - Checks if the prompt starts with any excluded pattern.
   - Sends the task and Claude's final response when both checks pass (by default, when the job took at least 10
     seconds).
   - Optionally runs auto-cleanup (every 24 hours).
3. **StopFailure**: When an API error ends the turn, ai-notify marks the prompt stopped and sends the task, duration,
   and documented error text in `all` mode, even for short or excluded prompts. If the prompt was not tracked, ai-notify
   sends a generic failure notification.
4. **Notification**: ai-notify alerts when Claude needs input or cannot resume after a quota pause. It suppresses idle
   notifications and delayed approval reminders to avoid duplicate alerts.
5. **PermissionRequest**: ai-notify sends the current task and the command, path, URL, query, or description that needs
   approval.
6. **PreToolUse / AskUserQuestion**: ai-notify sends the current task, first question, and count of any remaining
   questions.
7. **Elicitation**: ai-notify reports MCP input requests with the current task and server name when available.

Notifications use the project as the title and the agent state as the subtitle. Prompt sequence numbers remain in the
transient session database but are not displayed. Task excerpts are capped at 100 characters and result, error, request,
and question excerpts at 180 characters.

For Codex CLI, ai-notify runs on the `agent-turn-complete` notify event and sends the latest user message and assistant
message using the same layout. Codex payloads do not provide turn duration.

### Runtime Files

When `XDG_CONFIG_HOME` is unset, ai-notify uses these default locations:

```
~/.config/ai-notify/
├── config.yaml             # User configuration
├── ai-notify.db            # SQLite session database
├── ai-notify.log           # Application logs
└── exports/                # JSON exports before cleanup
```

ai-notify initializes fresh and version-0 session databases at schema version 1. Commands that use session state reject
a newer schema with operational exit code 1 and leave the database unchanged. In that case, move or remove the reported
database file before retrying with this ai-notify version.

### Documentation

- [Claude Code](https://code.claude.com/docs/en/overview)
- [Claude Code hooks](https://code.claude.com/docs/en/hooks)
- [Codex CLI advanced configuration](https://learn.chatgpt.com/docs/config-file/config-advanced)

### Contributing

Follow the development workflow and repository-specific constraints above.

### License

MIT License - see [LICENSE.md](../LICENSE.md)
