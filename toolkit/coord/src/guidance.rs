//! Stderr guidance and hints for lifecycle outcomes. Nothing here reaches the stdout TSV contract.

use std::path::Path;

use crate::{
    coordinator::Coordinator,
    domain::{Client, DroppedClaim, Outcome, OutcomeKind},
    scope_command, shell_quote,
    work::qualify_path,
};

const NO_GRANT: &str = "ai-coord: This wake did not grant an edit scope; inspect with `ai-coord status` and `ai-coord inbox`, then re-run the matching `ai-coord start` or `ai-coord bundle start` command and require READY.";

/// How a caller whose submission stayed queued asks for the same scopes again.
#[derive(Clone, Copy, Debug)]
pub(crate) enum NextAttempt {
    Rerun,
    /// Queueing a draft consumes it, but a refused expansion of active work keeps it.
    Draft,
    /// The command has no `--wait` option.
    Wait,
}

impl NextAttempt {
    pub(crate) fn after_start(from_draft: bool) -> Self {
        if from_draft { Self::Draft } else { Self::Rerun }
    }

    fn instruction(self) -> &'static str {
        match self {
            Self::Rerun => "re-run the same command with `--wait`",
            Self::Draft => {
                "re-run with `--wait` and, if queueing consumed the draft, pass its label and scopes instead of `--draft`"
            }
            Self::Wait => "run `ai-coord wait` in the foreground",
        }
    }
}

pub(crate) fn outcome_guidance(outcome: &Outcome, client: Option<Client>, next: NextAttempt) -> String {
    let next = next.instruction();
    match outcome.kind {
        OutcomeKind::Ready if outcome.detail.starts_with("stale-dirt:") =>
            "ai-coord: Editing is authorized; preserve stale-dirt hunks byte-for-byte, add paths with `ai-coord extend`, and use `ai-coord baseline` as the commit exclusion fallback before `ai-coord done`.".to_owned(),
        OutcomeKind::Ready =>
            "ai-coord: Editing is authorized for the listed scopes; add paths with `ai-coord extend`, and run `ai-coord done` when the work is complete.".to_owned(),
        OutcomeKind::Blocked if client == Some(Client::Claude) =>
            "ai-coord: No edit scope is owned; keep reading or planning only, use `ai-coord recommend send` when your planned replacement makes a holder's effort obsolete, and let the Claude waker wake this session when ownership may be available.".to_owned(),
        OutcomeKind::Blocked =>
            format!(
                "ai-coord: No edit scope is owned; keep reading or planning only, use `ai-coord recommend send` when your planned replacement makes a holder's effort obsolete, then {next}."
            ),
        OutcomeKind::Unknown if outcome.detail == "coverage" =>
            "ai-coord: Ownership cannot be established; do not edit, and after coverage recovers re-run the matching `ai-coord start` or `ai-coord bundle start` command and require READY.".to_owned(),
        OutcomeKind::Unknown if outcome.detail.starts_with("dirty-settling:") =>
            match client {
                Some(Client::Claude) =>
                    "ai-coord: Unattributed dirt is settling for at most about 90 seconds; do not edit or escalate it, and let the Claude waker re-arbitrate.".to_owned(),
                _ =>
                    format!(
                        "ai-coord: Unattributed dirt is settling for at most about 90 seconds; do not edit or escalate it, and {next}."
                    ),
            },
        OutcomeKind::Active if outcome.detail.starts_with("update-unknown:dirty-settling:") => {
            let window = outcome.settles_in.map_or_else(
                || "for at most about 90 seconds".to_owned(),
                |seconds| format!("in about {seconds} seconds (90 seconds after ai-coord first observed it)"),
            );
            format!(
                "ai-coord: The old edit scope remains active; unattributed dirt in the requested expansion settles {window}, so edit only the listed scopes and re-run the same command with `--wait`; `ai-coord wait` does not recheck a pending expansion."
            )
        }
        OutcomeKind::Active if outcome.detail.starts_with("update-blocked:") =>
            "ai-coord: The old edit scope remains active and the blocked expansion is not queued; edit only the listed scopes, and re-run the same command with `--wait`, or join the queue with `ai-coord done` and then `ai-coord start` with the full scope (uncommitted edits keep residual ownership).".to_owned(),
        OutcomeKind::Active =>
            "ai-coord: The old edit scope remains active because the requested update failed; inspect the result before retrying.".to_owned(),
        OutcomeKind::Message =>
            format!(
                "ai-coord: A message ended this wait without granting the requested scopes; inspect and acknowledge `ai-coord inbox`, answer `ai-coord recommend list` in each claimed repository, then {next}."
            ),
        OutcomeKind::Timeout =>
            format!("ai-coord: No edit scope is owned, but the work keeps its place in the queue; to wait longer, {next}."),
        OutcomeKind::Released =>
            NO_GRANT.to_owned(),
        OutcomeKind::Done if !outcome.holders.is_empty() =>
            "ai-coord: Coordination was released, but uncommitted dirt retains residual ownership until it is resolved.".to_owned(),
        OutcomeKind::Done => "ai-coord: Coordination work is released.".to_owned(),
        _ => "ai-coord: Inspect this outcome before continuing.".to_owned(),
    }
}

/// Guidance for the commands that can wait with `--wait`. Paths are relative only when they resolve
/// against `cwd`.
pub(crate) fn acquire_guidance(outcome: &Outcome, cwd: &Path, client: Option<Client>, next: NextAttempt) -> String {
    let Some(deadlock) = &outcome.deadlock else {
        return outcome_guidance(outcome, client, next);
    };
    let display = |repo_root: &str, path: &str| {
        if Path::new(repo_root) == cwd { path.to_owned() } else { qualify_path(repo_root, path) }
    };
    let held = deadlock
        .held
        .iter()
        .flat_map(|claim| claim.scopes.iter().map(|scope| display(&claim.repo_root, &scope.path)))
        .collect::<Vec<_>>();
    let uncommitted = deadlock.uncommitted.iter().map(|(repo_root, path)| display(repo_root, path));
    let kept = held.iter().cloned().chain(uncommitted).collect::<Vec<_>>();
    let retry = next.instruction();
    let step = if held.is_empty() {
        format!(", then {retry}")
    } else if deadlock.whole_claim {
        let start = if deadlock.held.len() > 1 { "bundle start" } else { "start" };
        format!(", then join the queue with `ai-coord done` and `ai-coord {start}` with the full scope")
    } else {
        format!(", run `{}`, then {retry}", scope_command("release", None, &[], None, &held))
    };
    format!(
        "ai-coord: The old edit scope remains active, but waiting cannot grant this expansion while {} in turn {} for {}; commit your changes there{step}.",
        deadlock.waiters.join(", "),
        if deadlock.waiters.len() == 1 { "waits" } else { "wait" },
        kept.join(", ")
    )
}

/// Resolve the client used only to pick guidance wording. A resolution error
/// (for example a transient ledger error) must never turn a printed outcome's
/// exit code into a generic error exit, so it falls back to the non-Claude
/// wording rather than propagating.
pub(crate) fn guidance_client(coordinator: &Coordinator) -> Option<Client> {
    coordinator.identity(false).ok().flatten().map(|value| value.client)
}

/// Guidance for `ai-coord wait`, which never authorizes edits itself.
pub(crate) fn wait_guidance(outcome: &Outcome, client: Option<Client>) -> String {
    match outcome.kind {
        OutcomeKind::Ready =>
            "ai-coord: This wait recheck found the work ready but did not grant an edit scope; re-run the matching `ai-coord start` or `ai-coord bundle start` command and require READY.".to_owned(),
        OutcomeKind::Message =>
            "ai-coord: A message woke this wait; inspect `ai-coord inbox` and `ai-coord recommend list` in each claimed repository, then re-run the matching `ai-coord start` or `ai-coord bundle start` command and require READY to recheck ownership.".to_owned(),
        OutcomeKind::Timeout => NO_GRANT.to_owned(),
        _ => outcome_guidance(outcome, client, NextAttempt::Wait),
    }
}

/// The `release` sentence: what was released, then the ordinary guidance for the work that remains.
pub(crate) fn release_guidance(outcome: &Outcome) -> String {
    let guidance = outcome_guidance(outcome, None, NextAttempt::Wait);
    let Some(dropped) = &outcome.dropped else {
        return guidance;
    };
    let display = |claim: &DroppedClaim, path: &str| {
        if dropped.qualified { qualify_path(&claim.repo_root, path) } else { path.to_owned() }
    };
    let released = dropped
        .claims
        .iter()
        .flat_map(|claim| claim.scopes.iter().map(move |scope| display(claim, &scope.path)))
        .collect::<Vec<_>>();
    let residual = dropped
        .claims
        .iter()
        .flat_map(|claim| claim.residual_paths.iter().map(move |path| display(claim, path)))
        .collect::<Vec<_>>();
    let mut sentence = format!("ai-coord: Released {}; ", released.join(", "));
    if !residual.is_empty() {
        sentence.push_str(&format!(
            "you keep residual ownership of the still-dirty {}, which blocks peers until committed; ",
            residual.join(", ")
        ));
    }
    let remaining = guidance.trim_start_matches("ai-coord: ");
    let (first, rest) = remaining.split_at(1);
    sentence + &first.to_lowercase() + rest
}

/// The hint for a `start` or `bundle start` that left held scopes of active work unprotected.
/// Paths are relative only when they resolve against `cwd`.
pub(crate) fn drop_hint(outcome: &Outcome, cwd: &Path) -> Option<String> {
    let dropped = outcome.dropped.as_ref()?;
    let count = dropped.claims.iter().map(|claim| claim.scopes.len()).sum::<usize>();
    if dropped.relabeled {
        return Some(format!(
            "hint: this start released {count} held scope(s); `ai-coord extend` adds paths without releasing any."
        ));
    }
    let mut recursive = Vec::new();
    let mut files = Vec::new();
    for claim in &dropped.claims {
        for scope in &claim.scopes {
            let path = if !dropped.qualified && Path::new(&claim.repo_root) == cwd {
                scope.path.clone()
            } else {
                qualify_path(&claim.repo_root, &scope.path)
            };
            if scope.is_recursive() { recursive.push(path) } else { files.push(path) }
        }
    }
    let replaced = format!("hint: this start replaced the claim and released {count} held scope(s)");
    // `extend` never adds a repository, so it cannot restore a claim that was dropped whole.
    if dropped.claims.iter().any(|claim| claim.repository_dropped) {
        let recursive = recursive.iter().map(|path| format!("--recursive {}", shell_quote(path)));
        let scopes = recursive.chain(files.iter().map(|path| shell_quote(path))).collect::<Vec<_>>();
        return Some(format!(
            "{replaced}, including a whole repository; to restore them, re-run `ai-coord bundle start` with the current scopes and these:\n  {}",
            scopes.join(" ")
        ));
    }
    Some(format!("{replaced}; restore them with:\n  {}", scope_command("extend", None, &recursive, None, &files)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{ClaimScopes, Deadlock, Scope, ScopeKind};

    #[test]
    fn wait_ready_still_requires_a_fresh_matching_start() {
        let guidance = wait_guidance(&Outcome::new(OutcomeKind::Ready, 0, ""), Some(Client::Codex));
        assert!(guidance.contains("did not grant an edit scope"));
        assert!(guidance.contains("matching `ai-coord start` or `ai-coord bundle start`"));
        assert!(guidance.contains("require READY"));
    }

    #[test]
    fn message_and_coverage_guidance_require_the_matching_start_form() {
        for outcome in [Outcome::new(OutcomeKind::Message, 3, "1"), Outcome::new(OutcomeKind::Unknown, 2, "coverage")] {
            let guidance = wait_guidance(&outcome, Some(Client::Codex));
            assert!(guidance.contains("matching `ai-coord start` or `ai-coord bundle start`"), "{guidance}");
            assert!(guidance.contains("require READY"), "{guidance}");
        }
        let message = wait_guidance(&Outcome::new(OutcomeKind::Message, 3, "1"), Some(Client::Codex));
        assert!(message.contains("ai-coord recommend list"), "{message}");
    }

    #[test]
    fn lifecycle_outcomes_have_single_line_protocol_guidance() {
        let cases = [
            (Outcome::new(OutcomeKind::Ready, 0, ""), Some(Client::Codex)),
            (Outcome::new(OutcomeKind::Ready, 0, "stale-dirt:README.md"), Some(Client::Claude)),
            (Outcome::new(OutcomeKind::Blocked, 3, "conflict"), Some(Client::Codex)),
            (Outcome::new(OutcomeKind::Blocked, 3, "conflict"), Some(Client::Claude)),
            (Outcome::new(OutcomeKind::Unknown, 2, "coverage"), None),
            (Outcome::new(OutcomeKind::Unknown, 2, "dirty-settling:README.md"), None),
            (Outcome::new(OutcomeKind::Active, 3, "update-blocked:holder"), None),
            (Outcome::new(OutcomeKind::Active, 3, "update-unknown:coverage"), None),
            (Outcome::new(OutcomeKind::Message, 3, "1"), None),
            (Outcome::new(OutcomeKind::Released, 3, ""), None),
            (Outcome::new(OutcomeKind::Timeout, 3, "300"), None),
            (Outcome::new(OutcomeKind::Done, 0, "released"), None),
        ];
        for (outcome, client) in cases {
            let guidance = outcome_guidance(&outcome, client, NextAttempt::Rerun);
            assert!(guidance.starts_with("ai-coord: "), "{guidance}");
            assert!(!guidance.contains('\n'), "{guidance}");
        }
    }

    #[test]
    fn queued_guidance_names_a_command_that_can_grant_the_scopes() {
        for (kind, detail) in [
            (OutcomeKind::Blocked, "holder"),
            (OutcomeKind::Unknown, "dirty-settling:README.md"),
            (OutcomeKind::Timeout, "300"),
        ] {
            let guidance = |next| outcome_guidance(&Outcome::new(kind, 3, detail), Some(Client::Codex), next);
            assert!(guidance(NextAttempt::Rerun).contains("re-run the same command with `--wait`"), "{detail}");
            // A queued draft no longer exists, and `release` has no `--wait`.
            assert!(guidance(NextAttempt::after_start(true)).contains("if queueing consumed the draft"), "{detail}");
            assert!(guidance(NextAttempt::Wait).contains("run `ai-coord wait` in the foreground"), "{detail}");
        }
        let claude = Outcome::new(OutcomeKind::Unknown, 2, "dirty-settling:README.md");
        assert!(outcome_guidance(&claude, Some(Client::Claude), NextAttempt::Rerun).contains("Claude waker"));
    }

    #[test]
    fn settling_expansion_guidance_keeps_the_old_scope_and_retries_start() {
        let mut outcome = Outcome::new(OutcomeKind::Active, 3, "update-unknown:dirty-settling:README.md");
        outcome.settles_in = Some(42);
        let guidance = outcome_guidance(&outcome, Some(Client::Claude), NextAttempt::Rerun);
        assert!(guidance.contains("settles in about 42 seconds"), "{guidance}");
        assert!(
            guidance.contains("edit only the listed scopes and re-run the same command with `--wait`"),
            "{guidance}"
        );
        assert!(guidance.contains("`ai-coord wait` does not recheck a pending expansion"), "{guidance}");
    }

    #[test]
    fn deadlock_guidance_names_the_command_that_frees_the_waiting_session() {
        let guidance = |held: &[&str], uncommitted: &[&str], whole_claim| {
            let scope = |path: &&str| Scope { path: (*path).to_owned(), kind: ScopeKind::Exact };
            let mut refused = Outcome::new(OutcomeKind::Active, 3, "update-blocked:peer");
            refused.deadlock = Some(Box::new(Deadlock {
                waiters: vec!["peer".to_owned()],
                held: vec![ClaimScopes { repo_root: "/repo".to_owned(), scopes: held.iter().map(scope).collect() }],
                uncommitted: uncommitted.iter().map(|path| ("/repo".to_owned(), (*path).to_owned())).collect(),
                whole_claim,
            }));
            ["/repo", "/repo/src"].map(|cwd| acquire_guidance(&refused, Path::new(cwd), None, NextAttempt::Rerun))
        };
        let retry = "then re-run the same command with `--wait`.";

        let [at_root, beneath] = guidance(&["a.rs", "it's.rs"], &[], false);
        assert!(at_root.contains("while peer in turn waits for a.rs, it's.rs; commit your changes there"), "{at_root}");
        assert!(at_root.ends_with(&format!("run `ai-coord release 'a.rs' 'it'\"'\"'s.rs'`, {retry}")), "{at_root}");
        assert!(beneath.contains("run `ai-coord release '/repo/a.rs'"), "{beneath}");

        // `release` refuses to give back a whole claim, and there is nothing to release for old dirt.
        let [whole, _] = guidance(&["a.rs"], &[], true);
        assert!(
            whole.ends_with("join the queue with `ai-coord done` and `ai-coord start` with the full scope."),
            "{whole}"
        );
        let [dirt, _] = guidance(&[], &["old.rs"], false);
        assert!(dirt.ends_with(&format!("waits for old.rs; commit your changes there, {retry}")), "{dirt}");
        for sentence in [at_root, beneath, whole, dirt] {
            assert!(sentence.starts_with("ai-coord: ") && !sentence.contains('\n'), "{sentence}");
        }
    }

    #[test]
    fn blocked_expansion_guidance_offers_a_wait_or_the_queue() {
        // A refused draft promotion keeps the draft, so the same command still works.
        let next = NextAttempt::after_start(true);
        let blocked = Outcome::new(OutcomeKind::Active, 3, "update-blocked:holder");
        let guidance = outcome_guidance(&blocked, Some(Client::Claude), next);
        assert!(guidance.contains("blocked expansion is not queued"), "{guidance}");
        assert!(guidance.contains("re-run the same command with `--wait`"), "{guidance}");
        assert!(guidance.contains("`ai-coord done` and then `ai-coord start` with the full scope"), "{guidance}");
    }
}
