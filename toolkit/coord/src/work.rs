//! Atomic work arbitration over provider, process, and Git evidence.

mod bundle;
mod deadlock;
mod dirt;
mod messages;
mod soft;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use crate::{
    domain::{DroppedClaim, DroppedScopes, Identity, Scope, ScopeKind, WorkState},
    error::{AppError, Result},
    host::{
        WorkClaimRequest, any_overlap, git_blob_hashes, git_dirty_paths, git_last_commit_times, normalize_scopes,
        overlaps_outside_coverage, path_text, relevant_dirty, scopes_contain_path, scopes_cover,
    },
    state::{BaselineRow, DirtObservationRow, ResidualOwnerRow, Store, WorkRow},
};

pub(crate) use bundle::{requests_from_work, stale_dirt_detail};
pub(crate) use deadlock::find_deadlock;
pub(crate) use dirt::{UnclaimedDirt, unclaimed_dirt};
pub(crate) use messages::{MAX_MESSAGE_CHARS, ReleaseNotice};
pub(crate) use soft::{is_idle_holder, overlapping_scopes, untouched_overlap};

pub(crate) const DIRT_HOLD_SECONDS: f64 = 90.0;

pub(crate) struct WorkCoordinator<'a> {
    pub(crate) store: &'a mut Store,
}

/// One recorded state of a session's work row.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct WorkPin {
    id: i64,
    revision: i64,
}

impl WorkPin {
    pub(crate) fn of(work: &WorkRow) -> Self {
        Self { id: work.id, revision: work.revision }
    }
}

pub(crate) fn require_ordinary_item(existing: Option<&WorkRow>, root: &Path, command: &str) -> Result<()> {
    let Some(existing) = existing else {
        return Ok(());
    };
    let repo_root = path_text(root)?;
    if existing.claims.len() == 1 && existing.claim(&repo_root).is_some() {
        return Ok(());
    }
    Err(AppError::operational(format!(
        "existing work has {} repository claim(s) and cannot be changed by ai-coord {command}; use ai-coord bundle {command} or ai-coord done",
        existing.claims.len()
    )))
}

#[derive(Clone, Debug)]
struct RepoEvidence {
    repo_root: String,
    dirty: Vec<String>,
    hashes: Vec<(String, String)>,
    benign: Vec<Scope>,
    inspection: Option<String>,
}

fn validate_claim_vector(claims: &[WorkClaimRequest]) -> Result<()> {
    if claims.is_empty() {
        return Err(AppError::usage("at least one repository claim is required"));
    }
    let mut previous: Option<String> = None;
    for claim in claims {
        let repo_root = path_text(&claim.repo_root)?;
        if !claim.repo_root.is_absolute() {
            return Err(AppError::usage(format!("repository root must be absolute: {repo_root}")));
        }
        if claim.scopes.is_empty() {
            return Err(AppError::usage(format!("at least one scope is required for {repo_root}")));
        }
        if previous.as_deref().is_some_and(|root| root >= repo_root.as_str()) {
            return Err(AppError::usage("repository claims must be sorted by distinct root"));
        }
        previous = Some(repo_root);
    }
    Ok(())
}

fn gather_evidence(
    claims: &[WorkClaimRequest],
    existing: Option<&WorkRow>,
    bundle_operation: bool,
) -> Result<Vec<RepoEvidence>> {
    let mut roots = BTreeMap::<String, (PathBuf, Vec<Scope>)>::new();
    for claim in claims {
        let repo_root = path_text(&claim.repo_root)?;
        roots.insert(repo_root, (claim.repo_root.clone(), claim.scopes.clone()));
    }
    if let Some(existing) = existing.filter(|work| work.state == WorkState::Active) {
        for claim in &existing.claims {
            roots
                .entry(claim.repo_root.clone())
                .and_modify(|(_, scopes)| merge_scopes(scopes, &claim.scopes))
                .or_insert_with(|| (PathBuf::from(&claim.repo_root), claim.scopes.clone()));
        }
    }

    roots
        .into_iter()
        .map(|(repo_root, (root, scopes))| match git_dirty_paths(&root) {
            Ok(dirty) => {
                let relevant = relevant_dirty(&scopes, &dirty);
                let hashes = git_blob_hashes(&root, &relevant, false);
                Ok(RepoEvidence { repo_root, dirty, hashes, benign: benign_dirt_scopes(&root), inspection: None })
            }
            Err(error) if bundle_operation => Ok(RepoEvidence {
                repo_root,
                dirty: Vec::new(),
                hashes: Vec::new(),
                benign: benign_dirt_scopes(&root),
                inspection: Some(error.to_string()),
            }),
            Err(error) => Err(error),
        })
        .collect()
}

/// Per repository root, the last commit time of each residual-attributed dirty path.
type CommittedResiduals = Vec<(String, Vec<(String, f64)>)>;

/// Last commit time of each dirty path that still carries residual attribution,
/// read outside the work transaction so Git inspection never holds the lock.
fn committed_residuals(store: &Store, evidence: &[RepoEvidence]) -> Result<CommittedResiduals> {
    let mut committed = Vec::new();
    for item in evidence.iter().filter(|item| item.inspection.is_none()) {
        let paths = store
            .residual_owners(&item.repo_root)?
            .into_iter()
            .map(|row| row.path)
            .filter(|path| item.dirty.contains(path))
            .collect::<Vec<_>>();
        let times =
            if paths.is_empty() { Vec::new() } else { git_last_commit_times(Path::new(&item.repo_root), &paths) };
        if !times.is_empty() {
            committed.push((item.repo_root.clone(), times));
        }
    }
    Ok(committed)
}

fn blockers(
    work: &[WorkRow],
    identity: &Identity,
    repo_root: &str,
    scopes: &[Scope],
    state: WorkState,
    before: Option<f64>,
) -> Vec<WorkRow> {
    work.iter()
        .filter(|work| {
            work.state == state &&
                work.identity != *identity &&
                before.is_none_or(|submitted| work.submitted_at.is_some_and(|age| age < submitted)) &&
                work.claim(repo_root).is_some_and(|claim| any_overlap(scopes, &claim.scopes))
        })
        .cloned()
        .collect()
}

fn expansion_blockers(
    work: &[WorkRow],
    identity: &Identity,
    repo_root: &str,
    requested: &[Scope],
    existing: &[Scope],
) -> Vec<WorkRow> {
    work.iter()
        .filter(|work| {
            matches!(work.state, WorkState::Active | WorkState::Queued) &&
                work.identity != *identity &&
                work.claim(repo_root)
                    .is_some_and(|claim| !overlaps_outside_coverage(requested, &claim.scopes, existing).is_empty())
        })
        .cloned()
        .collect()
}

fn work_in_repo(work: &[WorkRow], repo_root: &str) -> Vec<WorkRow> {
    work.iter().filter(|work| work.claim(repo_root).is_some()).cloned().collect()
}

fn unattributed_dirty(dirty: &[String], work: &[WorkRow], repo_root: &str) -> Vec<String> {
    let owned = work
        .iter()
        .filter(|work| work.state == WorkState::Active)
        .filter_map(|work| work.claim(repo_root))
        .flat_map(|claim| claim.scopes.iter().cloned())
        .collect::<Vec<_>>();
    dirty.iter().filter(|path| !scopes_contain_path(&owned, path)).cloned().collect()
}

fn partition_dirty(
    dirty: &[String],
    observations: &[DirtObservationRow],
    residuals: &[ResidualOwnerRow],
    benign: &[Scope],
    identity: &Identity,
    current: f64,
) -> (Vec<String>, Vec<String>) {
    let mut fresh = Vec::new();
    let mut advisory = Vec::new();
    for path in dirty {
        let owner = residuals.iter().find(|row| row.path == *path).map(|row| &row.identity);
        // The requester's own residual dirt is its work, not pre-existing dirt to baseline.
        if owner == Some(identity) {
            continue;
        }
        let benign = scopes_contain_path(benign, path);
        let stale = observations
            .iter()
            .find(|row| row.path == *path)
            .is_some_and(|row| current - row.first_seen >= DIRT_HOLD_SECONDS);
        if benign || stale {
            advisory.push(path.clone());
        } else if owner.is_none() {
            // Foreign residual dirt is attributed; `foreign_residuals` reports its holder.
            fresh.push(path.clone());
        }
    }
    (fresh, advisory)
}

fn foreign_residuals(
    dirty: &[String],
    residuals: &[ResidualOwnerRow],
    benign: &[Scope],
    identity: &Identity,
) -> Vec<ResidualOwnerRow> {
    residuals
        .iter()
        .filter(|row| row.identity != *identity && dirty.contains(&row.path) && !scopes_contain_path(benign, &row.path))
        .cloned()
        .collect()
}

fn benign_dirt_scopes(root: &Path) -> Vec<Scope> {
    let Ok(text) = fs::read_to_string(root.join(".agents/coord.toml")) else {
        return Vec::new();
    };
    let mut in_dirt = false;
    let mut value = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            in_dirt = line == "[dirt]";
            continue;
        }
        if in_dirt && line.starts_with("benign") {
            let Some((key, raw_value)) = line.split_once('=') else {
                return Vec::new();
            };
            if key.trim() != "benign" || value.is_some() {
                return Vec::new();
            }
            value = Some(raw_value.split('#').next().unwrap_or("").trim());
        }
    }
    let Some(value) = value else {
        return Vec::new();
    };
    let Ok(serde_json::Value::Array(values)) = serde_json::from_str::<serde_json::Value>(value) else {
        return Vec::new();
    };
    let Some(paths) = values.iter().map(|value| value.as_str().map(PathBuf::from)).collect::<Option<Vec<_>>>() else {
        return Vec::new();
    };
    normalize_scopes(&paths, root, root)
        .unwrap_or_default()
        .into_iter()
        .map(|path| Scope { path, kind: ScopeKind::Recursive })
        .collect()
}

/// A path without a blob, such as a deleted file, keeps `UNHASHABLE_BLOB_HASH` as its OID, so that
/// the recorded advisory stays complete.
fn write_baselines(root: &Path, paths: &[String]) -> Vec<BaselineRow> {
    git_blob_hashes(root, paths, true).into_iter().map(|(path, oid)| BaselineRow { path, oid }).collect()
}

fn merge_baselines(current: &mut Vec<BaselineRow>, additional: Vec<BaselineRow>) {
    for row in additional {
        if let Some(existing) = current.iter_mut().find(|existing| existing.path == row.path) {
            *existing = row;
        } else {
            current.push(row);
        }
    }
}

fn merge_scopes(current: &mut Vec<Scope>, additional: &[Scope]) {
    for scope in additional {
        if !current.contains(scope) {
            current.push(scope.clone());
        }
    }
}

fn evidence_for<'a>(evidence: &'a [RepoEvidence], repo_root: &str) -> &'a RepoEvidence {
    evidence.iter().find(|item| item.repo_root == repo_root).expect("evidence covers every claim")
}

fn existing_claim_scopes(work: &WorkRow) -> HashMap<String, Vec<Scope>> {
    work.claims.iter().map(|claim| (claim.repo_root.clone(), claim.scopes.clone())).collect()
}

fn work_vector_covers_requests(work: &WorkRow, requested: &[WorkClaimRequest]) -> bool {
    requested.iter().all(|claim| {
        claim
            .repo_root
            .to_str()
            .is_some_and(|root| work.claim(root).is_some_and(|existing| scopes_cover(&existing.scopes, &claim.scopes)))
    })
}

/// The held scopes that `requested` leaves unprotected, or `None` when it covers all of them.
/// `residual_paths` lists the released dirty paths per repository root.
pub(crate) fn dropped_scopes(
    work: &WorkRow,
    label: &str,
    requested: &[WorkClaimRequest],
    residual_paths: &BTreeMap<String, Vec<String>>,
) -> Option<DroppedScopes> {
    let claims = work
        .claims
        .iter()
        .filter_map(|held| {
            let kept = requested.iter().find(|claim| claim.repo_root.to_str() == Some(held.repo_root.as_str()));
            let covering = kept.map(|claim| claim.scopes.as_slice()).unwrap_or_default();
            let scopes = held
                .scopes
                .iter()
                .filter(|scope| !scopes_cover(covering, std::slice::from_ref(scope)))
                .cloned()
                .collect::<Vec<_>>();
            (!scopes.is_empty()).then(|| DroppedClaim {
                repo_root: held.repo_root.clone(),
                scopes,
                residual_paths: residual_paths.get(&held.repo_root).cloned().unwrap_or_default(),
                repository_dropped: kept.is_none(),
            })
        })
        .collect::<Vec<_>>();
    (!claims.is_empty()).then(|| DroppedScopes {
        claims,
        relabeled: work.label != label,
        qualified: work.claims.len() > 1 || requested.len() > 1,
    })
}

fn same_claim_vector(work: &WorkRow, requested: &[WorkClaimRequest]) -> bool {
    work.claims.len() == requested.len() &&
        requested.iter().all(|claim| {
            claim.repo_root.to_str().is_some_and(|root| {
                work.claim(root).is_some_and(|existing| same_scopes(&existing.scopes, &claim.scopes))
            })
        })
}

fn same_work_vectors(left: &WorkRow, right: &WorkRow) -> bool {
    left.claims.len() == right.claims.len() &&
        left.claims.iter().all(|claim| {
            right.claim(&claim.repo_root).is_some_and(|other| same_scopes(&claim.scopes, &other.scopes))
        })
}

fn same_scopes(left: &[Scope], right: &[Scope]) -> bool {
    left.len() == right.len() && left.iter().all(|scope| right.contains(scope))
}

fn work_vectors_overlap(left: &WorkRow, right: &WorkRow) -> bool {
    left.claims
        .iter()
        .any(|claim| right.claim(&claim.repo_root).is_some_and(|other| any_overlap(&claim.scopes, &other.scopes)))
}

fn request_work_overlap(requested: &[WorkClaimRequest], work: &WorkRow) -> bool {
    requested.iter().any(|claim| {
        claim
            .repo_root
            .to_str()
            .is_some_and(|root| work.claim(root).is_some_and(|other| any_overlap(&claim.scopes, &other.scopes)))
    })
}

fn request_paths(claims: &[WorkClaimRequest], qualified: bool) -> Vec<String> {
    claims
        .iter()
        .flat_map(|claim| claim.scopes.iter().map(move |scope| output_path(claim, &scope.path, qualified)))
        .collect()
}

pub(crate) fn work_paths(work: &WorkRow, qualified: bool) -> Vec<String> {
    work.claims
        .iter()
        .flat_map(|claim| {
            claim.scopes.iter().map(move |scope| {
                if qualified { qualify_path(&claim.repo_root, &scope.path) } else { scope.path.clone() }
            })
        })
        .collect()
}

fn output_path(claim: &WorkClaimRequest, path: &str, qualified: bool) -> String {
    if qualified { qualify_path(claim.repo_root.to_str().expect("validated root"), path) } else { path.to_owned() }
}

pub(crate) fn qualify_path(repo_root: &str, path: &str) -> String {
    if path == "." {
        repo_root.to_owned()
    } else {
        Path::new(repo_root).join(path).to_str().expect("validated repository path").to_owned()
    }
}

fn sorted(values: HashSet<String>) -> Vec<String> {
    let mut values = values.into_iter().collect::<Vec<_>>();
    values.sort();
    values
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::host::scopes_overlap;

    fn scope(path: impl Into<String>, recursive: bool) -> Scope {
        Scope { path: path.into(), kind: if recursive { ScopeKind::Recursive } else { ScopeKind::Exact } }
    }

    proptest! {
        #[test]
        fn overlap_is_symmetric_for_exact_and_recursive_scopes(
            left in "[a-z]{1,5}(/[a-z]{1,5}){0,2}",
            right in "[a-z]{1,5}(/[a-z]{1,5}){0,2}",
            left_recursive in any::<bool>(),
            right_recursive in any::<bool>(),
        ) {
            let left = scope(left, left_recursive);
            let right = scope(right, right_recursive);
            prop_assert_eq!(scopes_overlap(&left, &right), scopes_overlap(&right, &left));
        }
    }

    #[test]
    fn exact_parent_does_not_cover_child_but_recursive_parent_does() {
        let child = scope("src/lib.rs", false);
        assert!(!scopes_overlap(&scope("src", false), &child));
        assert!(scopes_overlap(&scope("src", true), &child));
    }
}
