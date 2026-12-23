//! Attribution of dirt outside every active claim, for read-only reports.

use std::path::Path;

use super::{
    RepoEvidence, benign_dirt_scopes, bundle::settle_seconds, committed_residuals, foreign_residuals, partition_dirty,
    path_text, unattributed_dirty,
};
use crate::{
    domain::Identity,
    error::Result,
    state::{DirtObservationRow, ResidualOwnerRow, Store, WorkRow},
};

/// Dirty paths that no active claim covers, split as arbitration would judge them.
#[derive(Debug)]
pub(crate) struct UnclaimedDirt {
    /// The caller's own residual paths.
    pub(crate) own: Vec<String>,
    pub(crate) foreign: Vec<ResidualOwnerRow>,
    /// Unattributed paths with the whole seconds until each one settles.
    pub(crate) settling: Vec<(String, u64)>,
    pub(crate) stale: Vec<String>,
}

pub(crate) fn unclaimed_dirt(
    store: &Store,
    root: &Path,
    dirty: &[String],
    work: &[WorkRow],
    observations: &[DirtObservationRow],
    identity: &Identity,
    current: f64,
) -> Result<UnclaimedDirt> {
    let evidence = RepoEvidence {
        repo_root: path_text(root)?,
        dirty: dirty.to_vec(),
        hashes: Vec::new(),
        benign: benign_dirt_scopes(root),
        inspection: None,
    };
    // Arbitration releases this attribution. A report only ignores it.
    let committed = committed_residuals(store, std::slice::from_ref(&evidence))?;
    let is_committed = |residual: &ResidualOwnerRow| {
        committed
            .iter()
            .flat_map(|(_, times)| times)
            .any(|(path, committed_at)| *path == residual.path && residual.released_at < *committed_at)
    };
    let mut residuals = store.residual_owners(&evidence.repo_root)?;
    residuals.retain(|residual| !is_committed(residual));

    let unattributed = unattributed_dirty(dirty, work, &evidence.repo_root);
    let (fresh, mut stale) =
        partition_dirty(&unattributed, observations, &residuals, &evidence.benign, identity, current);
    let foreign = foreign_residuals(&unattributed, &residuals, &evidence.benign, identity);
    // Settled residual dirt is advisory too, but its owner still blocks it.
    stale.retain(|path| !foreign.iter().any(|residual| residual.path == *path));
    let own = residuals
        .into_iter()
        .filter(|residual| residual.identity == *identity && unattributed.contains(&residual.path))
        .map(|residual| residual.path)
        .collect();
    let settling = fresh
        .into_iter()
        .map(|path| {
            let seconds = settle_seconds(std::slice::from_ref(&path), observations, current);
            (path, seconds.ceil().max(1.0) as u64)
        })
        .collect();
    Ok(UnclaimedDirt { own, foreign, settling, stale })
}
