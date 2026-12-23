//! Refused expansions of a session that itself blocks the sessions that it waits for.

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    path::Path,
};

use super::{
    benign_dirt_scopes, blockers, expansion_blockers, foreign_residuals, soft::overlapping_scopes, unattributed_dirty,
    work_in_repo,
};
use crate::{
    domain::{ClaimScopes, Deadlock, Identity, Scope, WorkState, client_name, short_identity},
    error::Result,
    host::relevant_dirty,
    state::{PendingExpansion, Store, WorkRow},
};

/// What one session asks for in one repository.
type Request<'a> = (&'a str, &'a [Scope]);

/// Follow the sessions that `own` waits for and report those that wait for `own.identity`.
///
/// Queued work and other pending expansions are the only sessions that wait. Of the expansions in
/// a cycle, only the latest one reports it, so exactly one command gives up and the others go on.
pub(crate) fn find_deadlock(
    store: &Store,
    work: &[WorkRow],
    own: &PendingExpansion,
    pending: &[PendingExpansion],
) -> Result<Option<Deadlock>> {
    let Some(own_work) = work.iter().find(|row| row.identity == own.identity) else {
        return Ok(None);
    };
    let earlier = pending.iter().filter(|other| starts_before(other, own)).collect::<Vec<_>>();
    let mut waiters = BTreeSet::new();
    let mut held = BTreeMap::<String, Vec<Scope>>::new();
    let mut uncommitted = BTreeSet::new();
    let mut seen = HashSet::from([own.identity.clone()]);
    let mut unvisited = vec![(own_work, requests(&own.claims))];
    while let Some((waiter, requested)) = unvisited.pop() {
        for (repo_root, scopes) in requested {
            let blocking = blocking_work(work, waiter, repo_root, scopes);
            let dirt = blocking_dirt(store, work, &waiter.identity, repo_root, scopes)?;
            if blocking.iter().any(|row| row.identity == own.identity) {
                waiters.insert(display_name(store, &waiter.identity)?);
                let own_scopes = own_work.claim(repo_root).map(|claim| claim.scopes.as_slice()).unwrap_or_default();
                let kept = held.entry(repo_root.to_owned()).or_default();
                for scope in overlapping_scopes(scopes, own_scopes) {
                    if !kept.contains(&scope) {
                        kept.push(scope);
                    }
                }
            }
            for (owner, path) in &dirt {
                if *owner == own.identity {
                    waiters.insert(display_name(store, &waiter.identity)?);
                    uncommitted.insert((repo_root.to_owned(), path.clone()));
                }
            }
            for identity in blocking.into_iter().map(|row| row.identity).chain(dirt.into_iter().map(|(owner, _)| owner))
            {
                let Some(row) = work.iter().find(|row| row.identity == identity) else { continue };
                if seen.insert(identity) {
                    unvisited.push((row, requests_of(row, &earlier)));
                }
            }
        }
    }
    if waiters.is_empty() {
        return Ok(None);
    }
    let whole_claim = own_work.claims.iter().all(|claim| {
        held.get(&claim.repo_root).is_some_and(|kept| claim.scopes.iter().all(|scope| kept.contains(scope)))
    });
    Ok(Some(Deadlock {
        waiters: waiters.into_iter().collect(),
        held: held.into_iter().map(|(repo_root, scopes)| ClaimScopes { repo_root, scopes }).collect(),
        uncommitted: uncommitted.into_iter().collect(),
        whole_claim,
    }))
}

fn starts_before(left: &PendingExpansion, right: &PendingExpansion) -> bool {
    let key =
        |expansion: &PendingExpansion| (client_name(expansion.identity.client), expansion.identity.session_id.clone());
    left.since.total_cmp(&right.since).then_with(|| key(left).cmp(&key(right))).is_lt()
}

fn requests(claims: &[ClaimScopes]) -> Vec<Request<'_>> {
    claims.iter().map(|claim| (claim.repo_root.as_str(), claim.scopes.as_slice())).collect()
}

/// Active work without a pending expansion asks for nothing, so it can finish on its own.
fn requests_of<'a>(row: &'a WorkRow, pending: &[&'a PendingExpansion]) -> Vec<Request<'a>> {
    match row.state {
        WorkState::Queued => {
            row.claims.iter().map(|claim| (claim.repo_root.as_str(), claim.scopes.as_slice())).collect()
        }
        WorkState::Active => pending
            .iter()
            .filter(|expansion| expansion.identity == row.identity)
            .flat_map(|expansion| requests(&expansion.claims))
            .collect(),
    }
}

/// The work rows that arbitration would report as blockers of this request.
fn blocking_work(work: &[WorkRow], waiter: &WorkRow, repo_root: &str, scopes: &[Scope]) -> Vec<WorkRow> {
    let work = work_in_repo(work, repo_root);
    match waiter.state {
        WorkState::Active => {
            let covered = waiter.claim(repo_root).map(|claim| claim.scopes.as_slice()).unwrap_or_default();
            expansion_blockers(&work, &waiter.identity, repo_root, scopes, covered)
        }
        WorkState::Queued => {
            let mut blocking = blockers(&work, &waiter.identity, repo_root, scopes, WorkState::Active, None);
            blocking.extend(blockers(
                &work,
                &waiter.identity,
                repo_root,
                scopes,
                WorkState::Queued,
                waiter.submitted_at,
            ));
            blocking
        }
    }
}

/// Uncommitted paths of other sessions that block this request, as of the last arbitration.
fn blocking_dirt(
    store: &Store,
    work: &[WorkRow],
    waiter: &Identity,
    repo_root: &str,
    scopes: &[Scope],
) -> Result<Vec<(Identity, String)>> {
    let residuals = store.residual_owners(repo_root)?;
    if residuals.is_empty() {
        return Ok(Vec::new());
    }
    let dirty = residuals.iter().map(|row| row.path.clone()).collect::<Vec<_>>();
    let unclaimed = unattributed_dirty(&relevant_dirty(scopes, &dirty), work, repo_root);
    let benign = benign_dirt_scopes(Path::new(repo_root));
    Ok(foreign_residuals(&unclaimed, &residuals, &benign, waiter)
        .into_iter()
        .map(|row| (row.identity, row.path))
        .collect())
}

fn display_name(store: &Store, identity: &Identity) -> Result<String> {
    let callsign = store.session(identity)?.and_then(|session| session.callsign);
    Ok(callsign.unwrap_or_else(|| short_identity(identity)))
}
