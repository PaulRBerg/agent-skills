use std::{
    env,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command as ProcessCommand, ExitCode},
    sync::Arc,
    time::{Duration, Instant},
};

use clap::{Parser, Subcommand};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

use crate::{
    config::{self, AppConfig, ConfigLoader, ConfigSource},
    error::{AppError, Result},
    events::{self, JobInfo, SessionState},
    integrations::{
        CODEX_NOTIFY_COMMAND, IntegrationStatus, ensure_claude_hooks, ensure_codex_hooks, inspect_claude_hooks,
        inspect_codex_integration, set_codex_notify,
    },
    logging,
    model::{Client, Notification},
    notifier::{MacNotifier, NotificationSink, completion_notification},
    origin,
    state::SessionStore,
};

#[derive(Debug, Parser)]
#[command(name = "ai-notify", version, about = "Notification hook for Claude Code and Codex CLI")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Manage ai-notify configuration.
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Test the notification system.
    Test,
    /// Handle a Codex CLI notification callback.
    Codex {
        /// Read the JSON payload from stdin.
        #[arg(long)]
        stdin: bool,
        /// JSON callback payload (normally supplied by Codex as the final argument).
        payload: Option<String>,
    },
    /// Link ai-notify to a supported CLI.
    Link {
        #[command(subcommand)]
        command: LinkCommand,
    },
    /// Check Claude Code and Codex CLI integrations.
    Check {
        /// Inspect a Codex profile overlay.
        #[arg(long)]
        profile: Option<String>,
    },
    /// Clean up old session data.
    Cleanup {
        /// Days of data to retain (defaults to the configured value).
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
        days: Option<u32>,
        /// Report what would be removed without deleting anything.
        #[arg(long)]
        dry_run: bool,
        /// Skip the configured pre-cleanup export.
        #[arg(long)]
        no_export: bool,
    },
    /// Handle an agent hook event.
    Event {
        #[command(subcommand)]
        event: EventCommand,
    },
}

#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    /// Show the effective configuration.
    Show {
        /// Read an existing custom configuration file.
        #[arg(long)]
        path: Option<PathBuf>,
    },
    /// Edit the configuration file with $EDITOR.
    Edit {
        /// Edit a custom configuration file.
        #[arg(long)]
        path: Option<PathBuf>,
    },
    /// Reset the configuration to defaults.
    Reset {
        /// Reset a custom configuration file.
        #[arg(long)]
        path: Option<PathBuf>,
    },
}

#[derive(Debug, Subcommand)]
pub enum LinkCommand {
    /// Install ai-notify hooks in Claude Code settings.
    Claude {
        /// Claude Code settings.json path (defaults to ~/.claude/settings.json; generated files are refused).
        #[arg(long)]
        path: Option<PathBuf>,
        /// Replace a conflicting non-list hook entry.
        #[arg(long)]
        force: bool,
        /// Show the update without writing it.
        #[arg(long)]
        dry_run: bool,
    },
    /// Merge passive native Codex hooks; review and trust them separately through /hooks.
    CodexHooks {
        /// hooks.json path (defaults to $CODEX_HOME/hooks.json or ~/.codex/hooks.json).
        #[arg(long)]
        path: Option<PathBuf>,
        /// Show the update without writing it.
        #[arg(long)]
        dry_run: bool,
    },
    /// Configure Codex CLI's notify callback.
    Codex {
        /// Codex config.toml path (defaults to ~/.codex/config.toml).
        #[arg(long)]
        path: Option<PathBuf>,
        /// Codex profile name.
        #[arg(long)]
        profile: Option<String>,
        /// Replace a different existing notify command.
        #[arg(long)]
        force: bool,
    },
}

#[derive(Clone, Copy, Debug, Subcommand)]
pub enum EventCommand {
    /// Handle native Codex UserPromptSubmit, Stop, PermissionRequest, PreToolUse, and Interrupt hooks from stdin.
    Codex,
    UserPromptSubmit,
    Stop,
    StopFailure,
    Notification,
    Elicitation,
    PermissionRequest,
    AskUserQuestion,
}

/// Parse process arguments, run one command, and map errors to the public exit contract.
pub fn entrypoint() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            let code = u8::try_from(error.exit_code()).unwrap_or(2);
            let _ = error.print();
            return ExitCode::from(code);
        }
    };

    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {error}");
            ExitCode::from(error.kind.code())
        }
    }
}

/// Returns whether `argv` is an `ai-notify` invocation that will actually receive Codex's JSON
/// payload when Codex appends it as the final argument, by parsing `argv` plus a placeholder
/// payload through the real CLI definition and applying the same runtime rule as [`run_codex`]:
/// `--stdin` ignores an appended argument, so only `Command::Codex { stdin: false, .. }` works.
pub fn codex_notify_argv_runs(argv: &[&str]) -> bool {
    parse_ai_notify_argv(argv, Some("{}"))
        .is_some_and(|cli| matches!(cli.command, Command::Codex { stdin: false, payload: Some(_) }))
}

/// Returns whether `argv` is an `ai-notify` invocation of the native Codex hook handler,
/// `ai-notify event codex`, which reads the hook payload from stdin.
pub fn codex_hook_argv_runs(argv: &[&str]) -> bool {
    parse_ai_notify_argv(argv, None)
        .is_some_and(|cli| matches!(cli.command, Command::Event { event: EventCommand::Codex }))
}

/// Parse `argv` through the real CLI definition when its program has the basename `ai-notify`,
/// optionally appending a trailing argument the caller supplies at runtime.
fn parse_ai_notify_argv(argv: &[&str], trailing: Option<&str>) -> Option<Cli> {
    let (program, rest) = argv.split_first()?;
    if Path::new(program).file_name().and_then(|name| name.to_str()) != Some("ai-notify") {
        return None;
    }
    let mut full = Vec::with_capacity(rest.len() + 2);
    full.push("ai-notify");
    full.extend_from_slice(rest);
    full.extend(trailing);
    Cli::try_parse_from(full).ok()
}

/// Execute a parsed command. Keeping parsing separate makes the Clap surface reusable in tests.
pub fn run(cli: Cli) -> Result<()> {
    let loader = loader_for(&cli.command)?;
    let loaded = loader.load_report();
    let _logging_guard = logging::init_loaded(&loaded)?;
    execute(cli.command, &loader, Arc::clone(&loaded.config))
}

fn loader_for(command: &Command) -> Result<ConfigLoader> {
    let path = match command {
        Command::Config { command: ConfigCommand::Show { path: Some(path) } } => {
            if !path.exists() {
                return Err(AppError::usage(format!("configuration file does not exist: {}", path.display())));
            }
            path.clone()
        }
        Command::Config { command: ConfigCommand::Edit { path: Some(path) } } |
        Command::Config { command: ConfigCommand::Reset { path: Some(path) } } => path.clone(),
        _ => config::config_path(),
    };
    Ok(ConfigLoader::new(path))
}

fn execute(command: Command, loader: &ConfigLoader, config: Arc<AppConfig>) -> Result<()> {
    match command {
        Command::Config { command } => run_config(command, loader, &config),
        Command::Test => test_notification(&config),
        Command::Codex { stdin, payload } => run_codex(stdin, payload, &config),
        Command::Link { command } => run_link(command),
        Command::Check { profile } => check_integrations(profile.as_deref()),
        Command::Cleanup { days, dry_run, no_export } => cleanup(days, dry_run, no_export, &config),
        Command::Event { event } => run_event(event, &config),
    }
}

fn run_config(command: ConfigCommand, loader: &ConfigLoader, config: &AppConfig) -> Result<()> {
    match command {
        ConfigCommand::Show { .. } => {
            println!("Current Configuration:");
            println!("  App Bundle: {}", config.notification.app_bundle);
            println!(
                "  Exclude Patterns: {}",
                if config.notification.exclude_patterns.is_empty() {
                    "None".to_owned()
                } else {
                    config.notification.exclude_patterns.join(", ")
                }
            );
            println!("  Notification Mode: {}", config.notification.mode);
            println!("  Notification Sound: {}", config.notification.sound);
            println!("  Notification Threshold: {}s", config.notification.threshold_seconds);
            println!("  Database Path: {}", display_path(&config.database.path));
            println!("  Retention Days: {} days", config.cleanup.retention_days);
            println!("  Auto-cleanup Enabled: {}", if config.cleanup.auto_cleanup_enabled { "Yes" } else { "No" });
            println!("  Export Before Cleanup: {}", if config.cleanup.export_before_cleanup { "Yes" } else { "No" });
            println!("  Log Level: {}", config.logging.level);
            println!("  Log Path: {}", display_path(&config.logging.path));
            println!("\nConfig file: {}", display_path(loader.path()));
            if loader.load_report().source == ConfigSource::Defaults && !loader.path().exists() {
                println!("\nNote: Using default configuration (no config file found)");
            }
            Ok(())
        }
        ConfigCommand::Edit { .. } => {
            if !loader.path().exists() {
                println!("Creating new config file at {}...", display_path(loader.path()));
                loader.save(config)?;
            }
            let editor = env::var_os("EDITOR").filter(|value| !value.is_empty()).unwrap_or_else(|| "vi".into());
            println!("Opening {} in {}...", display_path(loader.path()), editor.to_string_lossy());
            // EDITOR may embed arguments (e.g. "code -w"), so run it through a shell the way git
            // does instead of treating it as a single program name.
            let script = format!("{} \"$@\"", editor.to_string_lossy());
            let result =
                ProcessCommand::new("/bin/sh").arg("-c").arg(&script).arg("sh").arg(loader.path()).status().map_err(
                    |error| {
                        AppError::operational(format!("failed to start editor {}: {error}", editor.to_string_lossy()))
                    },
                )?;
            if !result.success() {
                return Err(AppError::operational(format!("editor exited with status {result}")));
            }
            let report = ConfigLoader::new(loader.path()).load_report();
            if let Some(warning) = report.warning {
                println!("Warning: Configuration validation failed: {warning}");
            } else {
                println!("Configuration is valid");
            }
            Ok(())
        }
        ConfigCommand::Reset { .. } => {
            if !confirm("Are you sure you want to reset configuration to defaults?")? {
                return Err(AppError::operational("Aborted"));
            }
            loader.reset_to_defaults()?;
            println!("Configuration reset to defaults: {}", display_path(loader.path()));
            Ok(())
        }
    }
}

fn test_notification(config: &AppConfig) -> Result<()> {
    println!("Sending test notification...");
    let mut notifier = MacNotifier::new(config.clone());
    let notification = completion_notification(
        Client::Claude,
        "ai-notify-test",
        "Improve notification messages",
        "Notification content is clearer and more useful.",
        Some("1m23s"),
    );
    if notifier.deliver(&notification) {
        println!("Test notification sent successfully");
    } else {
        println!("Test notification could not be delivered; terminal-notifier is unavailable on this system");
    }
    Ok(())
}

fn run_codex(use_stdin: bool, payload: Option<String>, config: &AppConfig) -> Result<()> {
    let payload = if use_stdin {
        read_stdin()?
    } else {
        payload.ok_or_else(|| AppError::usage("Missing JSON payload (use --stdin or pass as argument)"))?
    };
    if payload.trim().is_empty() {
        return Err(AppError::usage("Missing JSON payload (use --stdin or pass as argument)"));
    }
    let payload = events::parse_payload(&payload)?;
    let mut notifier = HookNotifier::new(config, origin::codex_callback_is_interactive(&payload));
    events::handle_codex_notify(&payload, config, &mut notifier)
}

struct HookNotifier(Option<MacNotifier>);

impl HookNotifier {
    fn new(config: &AppConfig, interactive: bool) -> Self {
        Self(interactive.then(|| MacNotifier::new(config.clone())))
    }
}

impl NotificationSink for HookNotifier {
    fn deliver(&mut self, notification: &Notification) -> bool {
        self.0.as_mut().is_some_and(|notifier| notifier.deliver(notification))
    }
}

fn run_link(command: LinkCommand) -> Result<()> {
    match command {
        LinkCommand::Claude { path, force, dry_run } => {
            let path = path.map_or_else(|| home_path(".claude/settings.json"), Ok)?;
            let update = ensure_claude_hooks(&path, force, dry_run)?;
            if update.changed {
                if dry_run {
                    println!("Would update hooks in {}", display_path(&update.path));
                } else {
                    println!("Updated hooks in {}", display_path(&update.path));
                }
            } else {
                println!("Hooks already set in {}", display_path(&update.path));
            }
            if !update.added.is_empty() {
                println!("Added events: {}", update.added.join(", "));
            }
            if !update.updated.is_empty() {
                println!("Updated events: {}", update.updated.join(", "));
            }
            if !update.skipped.is_empty() {
                println!("Skipped existing hooks:");
                for (event, hook) in update.skipped {
                    println!("  - {event}: {hook}");
                }
            }
            let legacy = home_path(".claude/hooks/hooks.json")?;
            if legacy.exists() {
                println!(
                    "Note: {} is no longer read by Claude Code; hooks now live in settings.json",
                    display_path(&legacy)
                );
            }
            Ok(())
        }
        LinkCommand::CodexHooks { path, dry_run } => {
            let path = path.map_or_else(|| codex_root().map(|root| root.join("hooks.json")), Ok)?;
            let update = ensure_codex_hooks(&path, dry_run)?;
            if dry_run {
                println!("DRY RUN - {}", update.path.display());
            }
            if update.added.is_empty() && update.consolidated.is_empty() {
                println!("Hooks already set in {}", update.path.display());
            } else {
                println!("{} hooks in {}", if dry_run { "Would update" } else { "Updated" }, update.path.display());
            }
            if !update.added.is_empty() {
                println!("Added events: {}", update.added.join(", "));
            }
            if !update.consolidated.is_empty() {
                println!("Consolidated events: {}", update.consolidated.join(", "));
            }
            println!(
                "Review and trust new or changed definitions through Codex /hooks; static definitions do not prove hooks are enabled or trusted."
            );
            println!("Native hooks track turns silently. Use the legacy notify callback for interactive Codex alerts.");
            Ok(())
        }
        LinkCommand::Codex { path, profile, force } => {
            let path = path.map_or_else(|| home_path(".codex/config.toml"), Ok)?;
            let update = set_codex_notify(&path, CODEX_NOTIFY_COMMAND, profile.as_deref(), force)?;
            let target = profile.as_ref().map_or_else(|| "root config".to_owned(), |name| format!("profile '{name}'"));
            if update.conflict && !force {
                println!("Refusing to replace a different {target} notify command.");
                if let Some(previous) = update.previous_notify {
                    println!("Existing notify: {previous}");
                }
                println!("Re-run with --force to replace it.");
                return Err(AppError::operational("Codex notify conflict"));
            }
            if update.changed {
                println!("Updated {target} notify in {}", display_path(&update.path));
                if let Some(previous) = update.previous_notify {
                    println!("Replaced previous notify: {previous}");
                }
            } else {
                println!("{target} notify already set in {}", display_path(&update.path));
            }
            Ok(())
        }
    }
}

fn check_integrations(profile: Option<&str>) -> Result<()> {
    let claude_root = home_path(".claude")?;
    let codex_root = codex_root()?;
    let project_root = env::current_dir()?;
    let claude = inspect_claude_hooks(&claude_root, &project_root);
    let codex = inspect_codex_integration(&codex_root, profile);

    println!("Integration status:");
    println!("Claude Code hooks: {}", status_label(claude.status));
    if !claude.paths.is_empty() {
        println!("  Contributing configs:");
        for path in &claude.paths {
            println!("    - {}", display_path(path));
        }
    }
    if !claude.missing_events.is_empty() {
        println!("  Missing events: {}", claude.missing_events.join(", "));
    }
    if !claude.errors.is_empty() {
        println!("  Errors:");
        for (path, error) in &claude.errors {
            println!("    - {}: {error}", display_path(path));
        }
    }
    if !claude.ignored_paths.is_empty() {
        println!("  Ignored stale configs:");
        for path in &claude.ignored_paths {
            println!("    - {}", display_path(path));
        }
    }

    let label =
        profile.map_or_else(|| "Codex CLI notify".to_owned(), |name| format!("Codex CLI notify (profile '{name}')"));
    println!("{label}: {}", status_label(codex.status));
    let hooks = &codex.hooks;
    let notify = &codex.notify;
    let hooks_contribute = !hooks.installed_events.is_empty() || !hooks.optional_installed_events.is_empty();
    let notify_contributes = notify.status == IntegrationStatus::Ok;
    if hooks_contribute || notify_contributes {
        println!("  Contributing sources:");
        if hooks_contribute {
            let events =
                hooks.installed_events.iter().chain(&hooks.optional_installed_events).cloned().collect::<Vec<_>>();
            println!("    - {} (native hooks: {})", display_path(&hooks.path), events.join(", "));
        }
        if let Some(path) = notify.path.as_ref().filter(|_| notify_contributes) {
            println!("    - {} (legacy notify)", display_path(path));
        }
    }
    println!(
        "  Native optional attention/lifecycle coverage: {}",
        if hooks.error.is_some() {
            "UNKNOWN"
        } else if hooks.optional_missing_events.is_empty() {
            "COMPLETE"
        } else {
            "INCOMPLETE"
        }
    );
    if !hooks.optional_installed_events.is_empty() {
        println!("  Present optional native hook events: {}", hooks.optional_installed_events.join(", "));
    }
    if !hooks.optional_missing_events.is_empty() {
        println!("  Missing optional native hook events: {}", hooks.optional_missing_events.join(", "));
    }
    println!(
        "  Native inspection checks only user hooks.json definitions; enabled state and trust are unverified. Inline and project hooks are not inspected. Review /hooks in Codex."
    );
    if hooks_contribute {
        println!("  Native hooks track turns silently.");
        if !notify_contributes {
            println!("  Configure the legacy notify callback for interactive Codex alerts.");
        }
    }
    if hooks_contribute && !hooks.missing_events.is_empty() {
        println!("  Missing native hook events: {}", hooks.missing_events.join(", "));
    }
    if let Some(error) = &hooks.error {
        println!("  Native hooks error: {error}");
    }
    if !notify.paths.is_empty() {
        println!("  Active configs:");
        for path in &notify.paths {
            println!("    - {}", display_path(path));
        }
    }
    if let Some(path) = &notify.path {
        println!("  Effective notify source: {}", display_path(path));
    }
    if let Some(value) = &notify.notify {
        println!("  notify: {value}");
    }
    if let Some(error) = &notify.error {
        println!("  Error: {error}");
    }

    if claude.has_errors() {
        return Err(AppError::operational("Claude Code settings contain parse or schema errors"));
    }
    if codex.has_error() {
        return Err(AppError::operational("Codex configuration inspection failed"));
    }
    Ok(())
}

fn cleanup(days: Option<u32>, dry_run: bool, no_export: bool, config: &AppConfig) -> Result<()> {
    let retention_days = days.unwrap_or(config.cleanup.retention_days);
    let export_before = !no_export && config.cleanup.export_before_cleanup;

    if dry_run {
        let count = expired_session_count(&config.database.path, retention_days)?;
        println!("DRY RUN MODE - No data will be deleted");
        println!("Retention period: {retention_days} days");
        println!("Sessions to delete: {count}");
        println!("Export before cleanup: {}", if export_before { "Yes" } else { "No" });
        return Ok(());
    }

    println!("Retention period: {retention_days} days");
    println!("Export before cleanup: {}", if export_before { "Yes" } else { "No" });
    if !confirm("Proceed with cleanup?")? {
        println!("Cleanup cancelled");
        return Ok(());
    }
    let store = SessionStore::new(config)?;
    println!("Running cleanup...");
    let stats = store.cleanup_old_data(retention_days, export_before);
    println!("Cleanup complete:");
    println!("  Sessions deleted: {}", stats.rows_deleted);
    println!("  Space freed: {} KB", stats.space_freed_kb);
    if export_before {
        println!("  Sessions exported: {}", stats.rows_exported);
        if stats.rows_exported > 0 {
            println!("  Exported data saved to: {}", display_path(&config::export_dir()));
        }
    }
    Ok(())
}

fn run_event(event: EventCommand, config: &AppConfig) -> Result<()> {
    let started = Instant::now();
    let payload = events::parse_payload(&read_stdin()?)?;
    if origin::has_agent_id(&payload) {
        // Validate the event without changing the parent session or sending an alert.
        return handle_event(event, &payload, &UntrackedSession, config, &mut HookNotifier(None));
    }
    // Interrupt has a one-second budget, and each event can open several connections.
    let state = SessionStore::with_busy_timeout(config, Duration::from_millis(100))?;
    // Native Codex hooks currently lack a per-turn interactive owner signal.
    let interactive = !matches!(event, EventCommand::Codex | EventCommand::UserPromptSubmit) &&
        origin::claude_hook_is_interactive(&payload);
    let mut notifier = HookNotifier::new(config, interactive);
    let result = handle_event(event, &payload, &state, config, &mut notifier);
    if matches!(event, EventCommand::Codex) && payload["hook_event_name"] == "Stop" && result.is_ok() {
        tracing::info!(elapsed_ms = started.elapsed().as_millis(), "Codex Stop handler finished");
    }
    result
}

fn handle_event(
    event: EventCommand,
    payload: &Value,
    state: &impl SessionState,
    config: &AppConfig,
    notifier: &mut HookNotifier,
) -> Result<()> {
    match event {
        EventCommand::Codex => events::handle_codex_hook(payload, state, config, notifier),
        EventCommand::UserPromptSubmit => events::handle_user_prompt(payload, state),
        EventCommand::Stop => events::handle_stop(payload, state, config, notifier),
        EventCommand::StopFailure => events::handle_stop_failure(payload, state, config, notifier),
        EventCommand::Notification => events::handle_notification(payload, state, config, notifier),
        EventCommand::Elicitation => events::handle_elicitation(payload, state, config, notifier),
        EventCommand::PermissionRequest => events::handle_permission(payload, state, config, notifier),
        EventCommand::AskUserQuestion => events::handle_ask_user_question(payload, state, config, notifier),
    }
}

struct UntrackedSession;

impl SessionState for UntrackedSession {
    fn track_prompt(&self, _: &str, _: &str, _: &str) {}
    fn mark_stopped(&self, _: &str) {}
    fn mark_waiting(&self, _: &str) {}
    fn active_prompt(&self, _: &str) -> Option<String> {
        None
    }
    fn job_info(&self, _: &str) -> JobInfo {
        JobInfo::default()
    }
    fn cleanup_if_due(&self) {}
}

fn read_stdin() -> Result<String> {
    let mut payload = String::new();
    io::stdin().read_to_string(&mut payload)?;
    Ok(payload)
}

fn confirm(prompt: &str) -> Result<bool> {
    print!("{prompt} [y/N]: ");
    io::stdout().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    Ok(matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes"))
}

fn expired_session_count(path: &Path, retention_days: u32) -> Result<i64> {
    if !path.exists() {
        return Ok(0);
    }
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|error| AppError::operational(format!("cannot open session database {}: {error}", path.display())))?;
    let modifier = format!("-{retention_days} days");
    connection
        .query_row("SELECT COUNT(*) FROM sessions WHERE created_at < datetime('now', ?1)", [&modifier], |row| {
            row.get(0)
        })
        .map_err(Into::into)
}

fn status_label(status: IntegrationStatus) -> &'static str {
    match status {
        IntegrationStatus::Missing => "MISSING",
        IntegrationStatus::Partial => "PARTIAL",
        IntegrationStatus::Ok => "OK",
        IntegrationStatus::Error => "ERROR",
    }
}

fn display_path(path: &Path) -> String {
    env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .and_then(|home| path.strip_prefix(Path::new(&home)).ok())
        .map_or_else(
            || path.display().to_string(),
            |relative| {
                if relative.as_os_str().is_empty() { "~".to_owned() } else { format!("~/{}", relative.display()) }
            },
        )
}

fn codex_root() -> Result<PathBuf> {
    env::var_os("CODEX_HOME")
        .filter(|value| !value.is_empty())
        .map_or_else(|| home_path(".codex"), |value| Ok(PathBuf::from(value)))
}

fn home_path(relative: &str) -> Result<PathBuf> {
    env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(|home| PathBuf::from(home).join(relative))
        .ok_or_else(|| AppError::operational("HOME is not set"))
}
