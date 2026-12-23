//! Contender-facing message composition for queued, blocked, and soft-yielded work.

use std::collections::HashSet;

use super::{
    RepoEvidence,
    bundle::{ClaimEvaluation, MAX_BUNDLE_CONFLICT_PATHS},
    evidence_for, output_path, soft, sorted,
};
use crate::{
    domain::{Identity, Scope, sanitize, short_identity},
    error::Result,
    host::{WorkClaimRequest, overlapping_paths},
    state::{WorkClaimRow, WorkRow, WorkTransaction, WorkUpdate},
};

pub(crate) const MAX_MESSAGE_CHARS: usize = 240;

/// Notices that ai-coord itself sends to queued sessions when overlapping scopes become free.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ReleaseNotice {
    Released,
    Narrowed,
    SessionEnded,
}

impl ReleaseNotice {
    const ALL: [Self; 3] = [Self::Released, Self::Narrowed, Self::SessionEnded];
    const SUFFIX: &'static str = "'; your queued work may now be ready.";

    const fn prefix(self) -> &'static str {
        match self {
            Self::Released => "Released work '",
            Self::Narrowed => "Narrowed work '",
            Self::SessionEnded => "Session ended; released work '",
        }
    }

    pub(crate) fn text(self, label: &str) -> String {
        sanitize(&format!("{}{label}{}", self.prefix(), Self::SUFFIX), MAX_MESSAGE_CHARS)
    }

    /// Whether `text` is one of these notices. The stored message has no kind, so match its whole
    /// frame: a peer that only quotes the opening words still gets through.
    pub(crate) fn matches(text: &str) -> bool {
        text.ends_with(Self::SUFFIX) && Self::ALL.iter().any(|notice| text.starts_with(notice.prefix()))
    }
}

pub(crate) fn identity_display(identity: &Identity, transaction: &WorkTransaction<'_>) -> Result<String> {
    if let Some(callsign) = transaction.callsign(identity)? {
        return Ok(callsign);
    }
    Ok(short_identity(identity))
}

pub(crate) fn conflict_detail(
    claims: &[WorkClaimRequest],
    evaluations: &[ClaimEvaluation],
    transaction: &WorkTransaction<'_>,
    qualified: bool,
) -> Result<(Vec<String>, Vec<String>, Vec<String>)> {
    let mut identities = Vec::<Identity>::new();
    let mut paths = Vec::new();
    let mut broad = HashSet::new();
    for (claim, evaluation) in claims.iter().zip(evaluations) {
        for residual in &evaluation.residuals {
            if !identities.contains(&residual.identity) {
                identities.push(residual.identity.clone());
            }
            paths.push(output_path(claim, &residual.path, qualified));
        }
        let repo_root = claim.repo_root.to_str().expect("validated root");
        for contender in &evaluation.contenders {
            if !identities.contains(&contender.identity) {
                identities.push(contender.identity.clone());
            }
            let contender_claim = contender.claim(repo_root).expect("repository contender");
            paths.extend(
                overlapping_paths(&claim.scopes, &contender_claim.scopes)
                    .iter()
                    .map(|path| output_path(claim, path, qualified)),
            );
            for requested in &claim.scopes {
                if requested.is_recursive() &&
                    contender_claim.scopes.iter().any(|owned| {
                        requested.path == "." || owned.path.starts_with(&format!("{}/", requested.path))
                    })
                {
                    broad.insert(output_path(claim, &requested.path, qualified));
                }
            }
        }
    }
    paths.sort();
    paths.dedup();
    let holders =
        identities.iter().map(|identity| identity_display(identity, transaction)).collect::<Result<Vec<_>>>()?;
    let mut broad = sorted(broad);
    if qualified {
        broad.truncate(MAX_BUNDLE_CONFLICT_PATHS);
    }
    Ok((holders, paths, broad))
}

/// `untouched` lists this blocker's own overlapping scopes that carry no evidence
/// (soft), even though the request stayed blocked (the blocker was not idle enough,
/// or another overlapping scope was hard).
pub(crate) fn blocked_message(
    label: &str,
    requested: &[Scope],
    blocker: &WorkClaimRow,
    untouched: &[String],
) -> String {
    let overlaps = overlapping_paths(requested, &blocker.scopes);
    let broad = blocker
        .scopes
        .iter()
        .filter(|owned| {
            requested.iter().any(|requested| {
                owned.is_recursive() && (owned.path == "." || requested.path.starts_with(&format!("{}/", owned.path)))
            })
        })
        .map(|scope| scope.path.clone())
        .collect::<Vec<_>>();
    let mut message = if broad.is_empty() {
        format!("Queued behind your work: {label}; overlaps: {}.", overlaps.join(", "))
    } else {
        format!(
            "Narrow broad work {} with ai-coord start if unrelated; queued work '{label}' overlaps: {}.",
            broad.join(", "),
            overlaps.join(", ")
        )
    };
    if !untouched.is_empty() {
        message.push_str(&format!(" untouched: {}.", untouched.join(", ")));
    }
    sanitize(&message, MAX_MESSAGE_CHARS)
}

pub(crate) fn bundle_blocked_message(
    label: &str,
    claims: &[WorkClaimRequest],
    evaluations: &[ClaimEvaluation],
    blocker: &WorkRow,
    transaction: &WorkTransaction<'_>,
    evidence: &[RepoEvidence],
) -> Result<String> {
    let mut overlaps = Vec::new();
    let mut untouched = Vec::new();
    for (claim, evaluation) in claims.iter().zip(evaluations) {
        if !evaluation.contenders.iter().any(|candidate| candidate.identity == blocker.identity) {
            continue;
        }
        let repo_root = claim.repo_root.to_str().expect("validated root");
        if let Some(owned) = blocker.claim(repo_root) {
            overlaps.extend(
                overlapping_paths(&claim.scopes, &owned.scopes).iter().map(|path| output_path(claim, path, true)),
            );
            let dirty = &evidence_for(evidence, repo_root).dirty;
            let soft_paths =
                soft::untouched_overlap(transaction, blocker, repo_root, &claim.scopes, &owned.scopes, dirty)?;
            untouched.extend(soft_paths.iter().map(|path| output_path(claim, path, true)));
        }
    }
    overlaps.sort();
    overlaps.dedup();
    overlaps.truncate(MAX_BUNDLE_CONFLICT_PATHS);
    untouched.sort();
    untouched.dedup();
    untouched.truncate(MAX_BUNDLE_CONFLICT_PATHS);
    let mut message = format!("Queued behind your work: {label}; overlaps: {}.", overlaps.join(", "));
    if !untouched.is_empty() {
        message.push_str(&format!(" untouched: {}.", untouched.join(", ")));
    }
    Ok(sanitize(&message, MAX_MESSAGE_CHARS))
}

/// Message each overlap contender of the claims selected by `notify` once.
pub(crate) fn notify_contenders(
    transaction: &WorkTransaction<'_>,
    update: &WorkUpdate,
    claims: &[WorkClaimRequest],
    evaluations: &[ClaimEvaluation],
    notify: &[bool],
    evidence: &[RepoEvidence],
) -> Result<()> {
    let qualified = claims.len() > 1;
    let mut notified = Vec::<Identity>::new();
    for ((claim, evaluation), notify) in claims.iter().zip(evaluations).zip(notify) {
        if !notify || evaluation.reason.as_deref() != Some("overlap") {
            continue;
        }
        let repo_root = claim.repo_root.to_str().expect("validated root");
        let dirty = &evidence_for(evidence, repo_root).dirty;
        for contender in &evaluation.contenders {
            if notified.contains(&contender.identity) {
                continue;
            }
            let contender_claim = contender.claim(repo_root).expect("repository contender");
            let message = if qualified {
                bundle_blocked_message(&update.label, claims, evaluations, contender, transaction, evidence)?
            } else {
                let untouched = soft::untouched_overlap(
                    transaction,
                    contender,
                    repo_root,
                    &claim.scopes,
                    &contender_claim.scopes,
                    dirty,
                )?;
                blocked_message(&update.label, &claim.scopes, contender_claim, &untouched)
            };
            transaction.send_message(
                &update.identity,
                &contender.identity,
                &message,
                (!qualified).then_some(repo_root),
                update.updated_at,
            )?;
            notified.push(contender.identity.clone());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_release_text_is_recognized_and_other_messages_are_not() {
        // The longest label that a submission can store, and one that contains the frame's quote.
        for label in ["é".repeat(80), "the holder's 'work'".to_owned()] {
            for notice in ReleaseNotice::ALL {
                let text = notice.text(&label);
                assert!(ReleaseNotice::matches(&text), "{text}");
                assert!(text.contains(&label), "{text}");
            }
        }
        let owned = WorkClaimRow {
            id: 1,
            repo_root: "/repo".to_owned(),
            blocked_reason: None,
            scopes: vec![Scope { path: "src".to_owned(), kind: crate::domain::ScopeKind::Recursive }],
        };
        let requested = [Scope { path: "src/a.rs".to_owned(), kind: crate::domain::ScopeKind::Exact }];
        for text in [
            blocked_message("work", &requested, &owned, &[]),
            blocked_message("work", &owned.scopes, &owned, &[]),
            "Yielded untouched scopes src to peer after idle 5m; re-run ai-coord start to re-acquire.".to_owned(),
            "Released work 'importer'; please rebase before you edit it.".to_owned(),
        ] {
            assert!(!ReleaseNotice::matches(&text), "{text}");
        }
    }
}
