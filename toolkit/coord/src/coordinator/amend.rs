//! Amendments to this session's submitted claim: `extend` adds scopes and `release` gives scopes back.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use crate::{
    domain::{Identity, Outcome, OutcomeKind, Scope, ScopeKind},
    error::{AppError, Result},
    host::{
        WorkClaimRequest, git_root, group_by_root, nearest_git_root, normalize_repo_path, normalize_scopes,
        normalize_work_scopes, path_text, reject_recursive_root, scope_covers,
    },
    state::{Store, WorkRow},
    work::{WorkCoordinator, WorkPin, dropped_scopes, requests_from_work},
};

use super::{Coordinator, acquire::pinned_work, resolved};

impl Coordinator {
    pub(crate) fn extend(
        &self,
        files: &[PathBuf],
        recursive: &[PathBuf],
        cwd: &Path,
        wait: Option<u64>,
    ) -> Result<Outcome> {
        let identity = self.lifecycle_identity()?;
        self.acquire(&identity, wait, |pin| self.submit_extend(&identity, files, recursive, cwd, pin))
    }

    pub(super) fn submit_extend(
        &self,
        identity: &Identity,
        files: &[PathBuf],
        recursive: &[PathBuf],
        cwd: &Path,
        pin: Option<WorkPin>,
    ) -> Result<Outcome> {
        if files.is_empty() && recursive.is_empty() {
            return Err(AppError::usage("at least one scope is required"));
        }
        let cwd = resolved(cwd);
        let mut store = self.store()?;
        let work = match pin {
            Some(pin) => pinned_work(&store, identity, pin)?,
            None => submitted_work(&store, identity, "extend")?,
        };
        let claims = extended_claims(&work, files, recursive, &cwd)?;
        let outcome = self.amend(&mut store, identity, &work, claims, &cwd)?;
        // Like `start`, `extend` is a write escalation that ends a prompt's `#noc` waiver.
        store.set_coordination_waived(identity, false)?;
        Ok(outcome)
    }

    pub(crate) fn release(&self, paths: &[PathBuf], cwd: &Path) -> Result<Outcome> {
        let identity = self.lifecycle_identity()?;
        self.release_for(&identity, paths, cwd)
    }

    pub(crate) fn release_for(&self, identity: &Identity, paths: &[PathBuf], cwd: &Path) -> Result<Outcome> {
        let cwd = resolved(cwd);
        let mut store = self.store()?;
        let work = submitted_work(&store, identity, "release")?;
        let claims = remaining_claims(&work, paths, &cwd)?;
        let mut outcome = self.amend(&mut store, identity, &work, claims.clone(), &cwd)?;
        // Arbitration reports dropped scopes only for active work. Released queued work held no
        // edit scope, so it leaves no residual ownership.
        if outcome.kind != OutcomeKind::Active && outcome.dropped.is_none() {
            outcome.dropped = dropped_scopes(&work, &work.label, &claims, &BTreeMap::new());
        }
        Ok(outcome)
    }

    fn amend(
        &self,
        store: &mut Store,
        identity: &Identity,
        work: &WorkRow,
        claims: Vec<WorkClaimRequest>,
        cwd: &Path,
    ) -> Result<Outcome> {
        self.ensure_session(store, identity, cwd, git_root(cwd).as_deref())?;
        let inventory = self.refresh_inventory(store, false)?;
        let outcome = WorkCoordinator { store }.amend(identity, work, claims, &inventory, self.clock.wall())?;
        store.refresh_recommendations(self.clock.wall())?;
        Ok(outcome)
    }
}

fn submitted_work(store: &Store, identity: &Identity, command: &str) -> Result<WorkRow> {
    store.work(identity)?.ok_or_else(|| {
        AppError::operational(format!(
            "no active or queued work to {command}; claim scopes with ai-coord start LABEL PATH..."
        ))
    })
}

/// Resolves raw scope literals to the physical Git root that claimed them.
struct ScopeRoots<'a> {
    cwd: &'a Path,
    /// The root of one-claim work when `cwd` belongs to it. `start` resolves every scope against
    /// that root, even a path inside a nested repository.
    ordinary: Option<PathBuf>,
}

impl<'a> ScopeRoots<'a> {
    fn new(work: &WorkRow, cwd: &'a Path) -> Self {
        let ordinary = match work.claims.as_slice() {
            [claim] => git_root(cwd).filter(|root| *root == Path::new(&claim.repo_root)),
            _ => None,
        };
        Self { cwd, ordinary }
    }

    fn resolve(&self, raw: &Path) -> Result<PathBuf> {
        match &self.ordinary {
            Some(root) if normalize_repo_path(raw, self.cwd, root).is_ok() => Ok(root.clone()),
            _ => nearest_git_root(&self.cwd.join(crate::expand_tilde(raw))),
        }
    }
}

/// The held scopes plus the requested ones, without scopes that another one covers.
fn extended_claims(
    work: &WorkRow,
    files: &[PathBuf],
    recursive: &[PathBuf],
    cwd: &Path,
) -> Result<Vec<WorkClaimRequest>> {
    let mut claims = requests_from_work(work);
    let roots = ScopeRoots::new(work, cwd);
    let grouped = group_by_root(files, recursive, |raw, _| {
        let root = roots.resolve(raw)?;
        if work.claim(&path_text(&root)?).is_none() {
            return Err(AppError::usage(format!(
                "{} is in repository {}, which this work does not claim; ai-coord extend never adds a repository, so claim every repository with ai-coord bundle start",
                raw.display(),
                root.display()
            )));
        }
        Ok(root)
    })?;
    for (root, (files, recursive)) in grouped {
        let requested = normalize_work_scopes(&files, &recursive, cwd, &root)?;
        if work.claims.len() > 1 {
            reject_recursive_root(&requested, &root)?;
        }
        let claim = claims.iter_mut().find(|claim| claim.repo_root == root).expect("grouped roots are claimed");
        // Recursive scopes come first so that they absorb the exact scopes beneath them.
        let (recursive, exact) = requested.into_iter().partition::<Vec<_>, _>(Scope::is_recursive);
        for scope in recursive.into_iter().chain(exact) {
            if !claim.scopes.iter().any(|held| scope_covers(held, &scope)) {
                claim.scopes.retain(|held| !scope_covers(&scope, held));
                claim.scopes.push(scope);
            }
        }
    }
    Ok(claims)
}

/// The held scopes without those equal to or beneath each path. Every path must release something.
fn remaining_claims(work: &WorkRow, paths: &[PathBuf], cwd: &Path) -> Result<Vec<WorkClaimRequest>> {
    let roots = ScopeRoots::new(work, cwd);
    let targets = paths
        .iter()
        .map(|raw| {
            let root = roots.resolve(raw)?;
            let path = normalize_scopes(std::slice::from_ref(raw), cwd, &root)?.remove(0);
            Ok((raw, root, Scope { path, kind: ScopeKind::Recursive }))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut remaining = requests_from_work(work);
    for claim in &mut remaining {
        claim.scopes.retain(|held| {
            !targets.iter().any(|(_, root, target)| *root == claim.repo_root && scope_covers(target, held))
        });
    }
    for (raw, root, target) in &targets {
        let held = work.claim(&path_text(root)?).map(|claim| claim.scopes.as_slice()).unwrap_or_default();
        let matched = held.iter().any(|scope| scope_covers(target, scope));
        // A matched scope can also lie inside a recursive scope that stays held and keeps protecting it.
        let kept = remaining.iter().find(|claim| claim.repo_root == *root).map(|claim| claim.scopes.as_slice());
        let enclosing = if matched { kept.unwrap_or_default() } else { held };
        if let Some(scope) = enclosing.iter().find(|scope| scope_covers(scope, target)) {
            let command = if work.claims.len() > 1 { "bundle start" } else { "start" };
            return Err(AppError::usage(format!(
                "{} is inside the held recursive scope {}; a recursive scope is never split, so re-run ai-coord {command} with narrower scopes",
                raw.display(),
                scope.path
            )));
        }
        if !matched {
            return Err(AppError::usage(format!(
                "{} matches no held scope; list the held scopes with ai-coord scope",
                raw.display()
            )));
        }
    }
    remaining.retain(|claim| !claim.scopes.is_empty());
    if remaining.is_empty() {
        return Err(AppError::usage("this would release every held scope; finish the work with ai-coord done"));
    }
    Ok(remaining)
}
