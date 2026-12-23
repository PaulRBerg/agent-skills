use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    time::Duration,
};

use crate::{
    domain::{Client, Identity, Outcome, OutcomeKind, ProcessLiveness, Scope, ScopeKind, WorkState, sanitize},
    error::{AppError, ErrorKind, Result},
    host::{
        UNHASHABLE_BLOB_HASH, WorkClaimRequest, any_overlap, git_blob_hashes, git_dirty_paths, git_root,
        normalize_work_claim_bundle, normalize_work_scopes, probe_confirms_self, process_sweep, relevant_dirty,
    },
    state::{
        BaselineRow, DraftClaimRow, DraftClaimUpdate, DraftOwner, DraftRow, EndedObservation, Store, TouchedPaths,
        WorkRow, WorkTransaction,
    },
    work::{ReleaseNotice, WorkCoordinator, WorkPin, qualify_path, require_ordinary_item, work_paths},
};

use super::{Coordinator, FULL_REFRESH_SECONDS, MAX_LABEL_CHARS, path_text, resolved};

struct ReleaseClaimPlan {
    repo_root: String,
    hashes: Vec<(String, String)>,
    residual_paths: Vec<String>,
    inspected: bool,
}

struct ReleasePlan {
    work: WorkRow,
    claims: Vec<ReleaseClaimPlan>,
}

impl Coordinator {
    pub(crate) fn start(
        &self,
        label: &str,
        files: &[PathBuf],
        recursive: &[PathBuf],
        cwd: &Path,
        wait: Option<u64>,
    ) -> Result<Outcome> {
        let identity = self.lifecycle_identity()?;
        self.acquire(&identity, wait, |pin| self.submit_start(&identity, label, files, recursive, cwd, pin))
    }

    pub(crate) fn start_for(
        &self,
        identity: Identity,
        label: &str,
        files: &[PathBuf],
        recursive: &[PathBuf],
        cwd: &Path,
    ) -> Result<Outcome> {
        self.submit_start(&identity, label, files, recursive, cwd, None)
    }

    pub(super) fn submit_start(
        &self,
        identity: &Identity,
        label: &str,
        files: &[PathBuf],
        recursive: &[PathBuf],
        cwd: &Path,
        pin: Option<WorkPin>,
    ) -> Result<Outcome> {
        let cwd = resolved(cwd);
        let root = git_root(&cwd).ok_or_else(|| AppError::operational("start requires a Git worktree"))?;
        let label = normalized_label(label)?;
        let scopes = normalize_work_scopes(files, recursive, &cwd, &root)?;
        if scopes.is_empty() {
            return Err(AppError::usage("at least one scope is required"));
        }
        let mut store = self.store()?;
        require_ordinary_item(store.work(identity)?.as_ref(), &root, "start")?;
        self.ensure_session(&mut store, identity, &cwd, Some(&root))?;
        store.set_coordination_waived(identity, false)?;
        let inventory = self.refresh_inventory(&mut store, false)?;
        let outcome = WorkCoordinator { store: &mut store }.start_claims(
            identity,
            &label,
            vec![WorkClaimRequest { repo_root: root, scopes }],
            &inventory,
            self.clock.wall(),
            pin,
        )?;
        store.refresh_recommendations(self.clock.wall())?;
        Ok(outcome)
    }

    pub(crate) fn start_bundle(
        &self,
        label: &str,
        files: &[PathBuf],
        recursive: &[PathBuf],
        cwd: &Path,
        wait: Option<u64>,
    ) -> Result<Outcome> {
        let identity = self.lifecycle_identity()?;
        self.acquire(&identity, wait, |pin| self.submit_bundle(&identity, label, files, recursive, cwd, pin))
    }

    pub(super) fn submit_bundle(
        &self,
        identity: &Identity,
        label: &str,
        files: &[PathBuf],
        recursive: &[PathBuf],
        cwd: &Path,
        pin: Option<WorkPin>,
    ) -> Result<Outcome> {
        let cwd = resolved(cwd);
        let label = normalized_label(label)?;
        let claims = normalize_work_claim_bundle(files, recursive)?;
        let mut store = self.store()?;
        let session_root = git_root(&cwd);
        self.ensure_session(&mut store, identity, &cwd, session_root.as_deref())?;
        store.set_coordination_waived(identity, false)?;
        let inventory = self.refresh_inventory(&mut store, false)?;
        let outcome = WorkCoordinator { store: &mut store }.start_claims(
            identity,
            &label,
            claims,
            &inventory,
            self.clock.wall(),
            pin,
        )?;
        store.refresh_recommendations(self.clock.wall())?;
        Ok(outcome)
    }

    pub(crate) fn draft(
        &self,
        name: Option<&str>,
        label: &str,
        files: &[PathBuf],
        recursive: &[PathBuf],
        cwd: &Path,
    ) -> Result<Outcome> {
        let identity = self.lifecycle_identity()?;
        self.draft_for(identity, name, label, files, recursive, cwd)
    }

    pub(crate) fn draft_for(
        &self,
        identity: Identity,
        name: Option<&str>,
        label: &str,
        files: &[PathBuf],
        recursive: &[PathBuf],
        cwd: &Path,
    ) -> Result<Outcome> {
        let cwd = resolved(cwd);
        let root = git_root(&cwd).ok_or_else(|| AppError::operational("draft requires a Git worktree"))?;
        let label = normalized_label(label)?;
        let scopes = normalize_work_scopes(files, recursive, &cwd, &root)?;
        if scopes.is_empty() {
            return Err(AppError::usage("at least one scope is required"));
        }
        let mut store = self.store()?;
        store.prune(self.clock.wall())?;
        let owner = match name {
            Some(name) => DraftOwner::Name(normalized_draft_name(name)?),
            None => {
                let existing = store.work(&identity)?;
                require_ordinary_item(existing.as_ref(), &root, "draft")?;
                if existing.is_some() {
                    return Err(AppError::operational(
                        "queued or active work exists; run ai-coord done before drafting",
                    ));
                }
                DraftOwner::Session(identity.clone())
            }
        };
        self.ensure_session(&mut store, &identity, &cwd, Some(&root))?;
        store.set_coordination_waived(&identity, false)?;
        store.save_draft(
            owner,
            &label,
            &[DraftClaimUpdate { repo_root: path_text(&root)?, scopes: scopes.clone() }],
            self.clock.wall(),
        )?;
        Ok(Outcome::new(OutcomeKind::Draft, 0, scopes.len().to_string()))
    }

    pub(crate) fn draft_bundle(
        &self,
        name: Option<&str>,
        label: &str,
        files: &[PathBuf],
        recursive: &[PathBuf],
    ) -> Result<Outcome> {
        let identity = self.lifecycle_identity()?;
        self.draft_bundle_for(identity, name, label, files, recursive, &std::env::current_dir()?)
    }

    pub(crate) fn draft_bundle_for(
        &self,
        identity: Identity,
        name: Option<&str>,
        label: &str,
        files: &[PathBuf],
        recursive: &[PathBuf],
        cwd: &Path,
    ) -> Result<Outcome> {
        let cwd = resolved(cwd);
        let label = normalized_label(label)?;
        let claims = normalize_work_claim_bundle(files, recursive)?;
        let updates = claims
            .iter()
            .map(|claim| Ok(DraftClaimUpdate { repo_root: path_text(&claim.repo_root)?, scopes: claim.scopes.clone() }))
            .collect::<Result<Vec<_>>>()?;
        let scope_count = updates.iter().map(|claim| claim.scopes.len()).sum::<usize>();
        let mut store = self.store()?;
        store.prune(self.clock.wall())?;
        let owner = match name {
            Some(name) => DraftOwner::Name(normalized_draft_name(name)?),
            None => {
                if store.work(&identity)?.is_some() {
                    return Err(AppError::operational(
                        "queued or active work exists; run ai-coord done before drafting",
                    ));
                }
                DraftOwner::Session(identity.clone())
            }
        };
        let session_root = git_root(&cwd);
        self.ensure_session(&mut store, &identity, &cwd, session_root.as_deref())?;
        store.set_coordination_waived(&identity, false)?;
        store.save_draft(owner, &label, &updates, self.clock.wall())?;
        Ok(Outcome::new(OutcomeKind::Draft, 0, scope_count.to_string()))
    }

    pub(crate) fn promote_draft(&self, name: Option<&str>, cwd: &Path, wait: Option<u64>) -> Result<Outcome> {
        let identity = self.lifecycle_identity()?;
        self.acquire(&identity, wait, |pin| self.submit_draft(&identity, name, cwd, pin))
    }

    pub(super) fn submit_draft(
        &self,
        identity: &Identity,
        name: Option<&str>,
        cwd: &Path,
        pin: Option<WorkPin>,
    ) -> Result<Outcome> {
        let cwd = resolved(cwd);
        let root = git_root(&cwd).ok_or_else(|| AppError::operational("start --draft requires a Git worktree"))?;
        let mut store = self.store()?;
        store.prune(self.clock.wall())?;
        let (draft, extra_delete) = resolve_promoted_draft(&mut store, identity, name)?;
        if draft.claims.len() != 1 {
            return Err(AppError::operational(
                "draft is a repository bundle; submit it with ai-coord bundle start --draft",
            ));
        }
        let repo_root = path_text(&root)?;
        if draft.claim(&repo_root).is_none() {
            let remediation = match name {
                Some(name) => format!("run ai-coord start --draft {name} there"),
                None => "run ai-coord start --draft there or clear it with ai-coord done".to_owned(),
            };
            return Err(AppError::operational(format!(
                "draft belongs to {}; {remediation}",
                draft.claims[0].repo_root,
            )));
        }
        require_ordinary_item(store.work(identity)?.as_ref(), &root, "start")?;
        revalidate_draft(&draft.claims)?;
        self.ensure_session(&mut store, identity, &cwd, Some(&root))?;
        store.set_coordination_waived(identity, false)?;
        let inventory = self.refresh_inventory(&mut store, false)?;
        let outcome = WorkCoordinator { store: &mut store }.promote_draft(
            identity,
            draft,
            extra_delete,
            &inventory,
            self.clock.wall(),
            pin,
        )?;
        store.refresh_recommendations(self.clock.wall())?;
        Ok(outcome)
    }

    pub(crate) fn promote_bundle_draft(&self, name: Option<&str>, cwd: &Path, wait: Option<u64>) -> Result<Outcome> {
        let identity = self.lifecycle_identity()?;
        self.acquire(&identity, wait, |pin| self.submit_bundle_draft(&identity, name, cwd, pin))
    }

    pub(super) fn submit_bundle_draft(
        &self,
        identity: &Identity,
        name: Option<&str>,
        cwd: &Path,
        pin: Option<WorkPin>,
    ) -> Result<Outcome> {
        let cwd = resolved(cwd);
        let mut store = self.store()?;
        store.prune(self.clock.wall())?;
        let (draft, extra_delete) = resolve_promoted_draft(&mut store, identity, name)?;
        if draft.claims.len() < 2 {
            return Err(AppError::operational("draft has one repository claim; submit it with ai-coord start --draft"));
        }
        revalidate_draft(&draft.claims)?;
        let session_root = git_root(&cwd);
        self.ensure_session(&mut store, identity, &cwd, session_root.as_deref())?;
        store.set_coordination_waived(identity, false)?;
        let inventory = self.refresh_inventory(&mut store, false)?;
        let outcome = WorkCoordinator { store: &mut store }.promote_draft(
            identity,
            draft,
            extra_delete,
            &inventory,
            self.clock.wall(),
            pin,
        )?;
        store.refresh_recommendations(self.clock.wall())?;
        Ok(outcome)
    }

    pub(crate) fn wait(&self, timeout_seconds: u64, poll_seconds: f64) -> Result<Outcome> {
        let identity = self.lifecycle_identity()?;
        let cwd = std::env::current_dir()?;
        let root = git_root(&resolved(&cwd)).ok_or_else(|| AppError::operational("wait requires a Git worktree"))?;
        self.wait_for_repo(&identity, &root, timeout_seconds, poll_seconds, false)
    }

    pub(crate) fn wait_for_repo(
        &self,
        identity: &Identity,
        root: &Path,
        timeout_seconds: u64,
        poll_seconds: f64,
        released_if_missing: bool,
    ) -> Result<Outcome> {
        if !(1..=3600).contains(&timeout_seconds) {
            return Err(AppError::usage("timeout must be between 1 and 3600 seconds"));
        }
        let window = WaitWindow { started: self.clock.monotonic(), timeout_seconds, poll_seconds };
        self.wait_in(identity, root, window, released_if_missing, WakeOn::AnyNotice)
    }

    pub(super) fn wait_in(
        &self,
        identity: &Identity,
        root: &Path,
        window: WaitWindow,
        released_if_missing: bool,
        wake: WakeOn<'_>,
    ) -> Result<Outcome> {
        let WaitWindow { started, timeout_seconds, poll_seconds } = window;
        let repo_root = path_text(root)?;
        let mut last_generation = None;
        let mut last_releases = 0;
        let mut last_full_check = None;
        // Unchanged dirt settles by time, so the next full refresh waits for
        // the reported settle time (clamped to the fallback interval) instead of
        // rebuilding provider inventory every second. Ledger generation changes
        // still trigger an immediate refresh.
        let mut refresh_seconds = FULL_REFRESH_SECONDS;
        let mut observed_valid_work = false;
        loop {
            let mut store = self.store()?;
            let process_complete = self.reconcile_processes(&mut store)?.is_empty();
            let Some(work) = store.work(identity)? else {
                return if released_if_missing || observed_valid_work {
                    Ok(Outcome::new(OutcomeKind::Released, 3, ""))
                } else {
                    Err(AppError::operational("no active or queued work for this session"))
                };
            };
            if work.claim(&repo_root).is_none() {
                if observed_valid_work {
                    return Ok(Outcome::new(OutcomeKind::Released, 3, ""));
                }
                return Err(AppError::operational(format!(
                    "current repository is not claimed by work '{}'; use ai-coord done from a claimed repository",
                    work.label
                )));
            }
            observed_valid_work = true;
            let qualified = work.claims.len() > 1;
            store.refresh_recommendations(self.clock.wall())?;
            let recommendations = wake.recommendations(&store, identity)?;
            if recommendations > 0 {
                return Ok(Outcome::new(OutcomeKind::Message, 3, recommendations.to_string()));
            }
            if work.state == WorkState::Active {
                return Ok(Outcome::new(OutcomeKind::Ready, 0, "").with_paths(work_paths(&work, qualified)));
            }
            let messages = wake.messages(&store, identity, &work)?;
            if messages.waking > 0 {
                return Ok(Outcome::new(OutcomeKind::Message, 3, messages.waking.to_string()));
            }

            let elapsed = self.clock.monotonic() - started;
            if elapsed >= timeout_seconds as f64 {
                return Ok(Outcome::new(OutcomeKind::Timeout, 3, timeout_seconds.to_string()));
            }

            let generation = store.generation()?;
            let now = self.clock.monotonic();
            // A release that lands between a recheck and its generation read below leaves the
            // generation unchanged here. Its ignored notice still shows it.
            let due = last_full_check.is_none_or(|last| now - last >= refresh_seconds) ||
                last_generation != Some(generation) ||
                last_releases != messages.releases;
            last_releases = messages.releases;
            if due {
                let mut inventory = self.refresh_inventory(&mut store, false)?;
                inventory.complete &= process_complete;
                let outcome =
                    WorkCoordinator { store: &mut store }.wait_recheck(identity, &work, &inventory, self.clock.wall());
                let outcome = match outcome {
                    Ok(outcome) => outcome,
                    Err(error) if error.kind == ErrorKind::WaitArbitrationRetry => {
                        let elapsed = self.clock.monotonic() - started;
                        if elapsed < timeout_seconds as f64 {
                            self.clock.sleep(Duration::from_secs_f64(
                                poll_seconds.max(0.001).min(timeout_seconds as f64 - elapsed),
                            ));
                        }
                        continue;
                    }
                    Err(error) => return Err(error),
                };
                store.refresh_recommendations(self.clock.wall())?;
                last_full_check = Some(self.clock.monotonic());
                last_generation = Some(store.generation()?);
                if outcome.code == 0 || (outcome.code == 2 && !outcome.detail.starts_with("dirty-settling:")) {
                    return Ok(outcome);
                }
                refresh_seconds = match outcome.settles_in {
                    Some(seconds) if outcome.detail.starts_with("dirty-settling:") => {
                        (seconds as f64).clamp(1.0, FULL_REFRESH_SECONDS)
                    }
                    _ => FULL_REFRESH_SECONDS,
                };
            }
            let elapsed = self.clock.monotonic() - started;
            if elapsed >= timeout_seconds as f64 {
                return Ok(Outcome::new(OutcomeKind::Timeout, 3, timeout_seconds.to_string()));
            }
            self.clock.sleep(Duration::from_secs_f64(poll_seconds.max(0.001).min(timeout_seconds as f64 - elapsed)));
        }
    }

    pub(crate) fn done(&self) -> Result<Outcome> {
        let identity = self.lifecycle_identity()?;
        let cwd = std::env::current_dir()?;
        let outcome = self.done_for(&identity, &cwd)?;
        if let Ok(cwd) = std::env::current_dir() {
            let _ = self.schedule_findings_triage(&cwd);
        }
        Ok(outcome)
    }

    pub(crate) fn done_for(&self, identity: &Identity, cwd: &Path) -> Result<Outcome> {
        let root = git_root(&resolved(cwd)).ok_or_else(|| AppError::operational("done requires a Git worktree"))?;
        let repo_root = path_text(&root)?;
        let mut store = self.store()?;
        let draft_removed = match store.draft_for_session(identity)?.filter(|draft| draft.claim(&repo_root).is_some()) {
            Some(draft) => store.delete_draft(draft.id)?,
            None => false,
        };
        let Some(work) = store.work(identity)? else {
            return Ok(Outcome::new(OutcomeKind::Done, 0, if draft_removed { "released" } else { "already clear" }));
        };
        if work.claim(&repo_root).is_none() {
            if work.claims.len() == 1 {
                return Ok(Outcome::new(
                    OutcomeKind::Done,
                    0,
                    if draft_removed { "released" } else { "already clear" },
                ));
            }
            return Err(AppError::operational(format!(
                "repository bundle does not claim {repo_root}; run ai-coord done from a claimed repository to release the whole bundle:\n  cd {} && ai-coord done",
                crate::shell_quote(&work.claims[0].repo_root)
            )));
        }
        self.release_work(&mut store, identity, work)
    }

    fn release_work(&self, store: &mut Store, identity: &Identity, work: WorkRow) -> Result<Outcome> {
        let bundle = work.claims.len() > 1;
        let mut claims = Vec::with_capacity(work.claims.len());
        for claim in &work.claims {
            if work.state != WorkState::Active {
                claims.push(ReleaseClaimPlan {
                    repo_root: claim.repo_root.clone(),
                    hashes: Vec::new(),
                    residual_paths: Vec::new(),
                    inspected: false,
                });
                continue;
            }
            let inspection = git_dirty_paths(Path::new(&claim.repo_root));
            let (hashes, residual_paths, inspected) = match inspection {
                Ok(dirty) => (
                    git_blob_hashes(Path::new(&claim.repo_root), &dirty, false),
                    relevant_dirty(&claim.scopes, &dirty),
                    true,
                ),
                Err(_) if bundle => (Vec::new(), Vec::new(), false),
                Err(error) => return Err(error),
            };
            claims.push(ReleaseClaimPlan { repo_root: claim.repo_root.clone(), hashes, residual_paths, inspected });
        }
        let plan = ReleasePlan { work, claims };

        let removed = store.with_work_transaction(|transaction| {
            let current = transaction.work(identity)?;
            if !current
                .as_ref()
                .is_some_and(|current| current.id == plan.work.id && current.revision == plan.work.revision)
            {
                return Err(AppError::retry("work changed during release; retry ai-coord done"));
            }
            let waiters = overlapping_waiters(&transaction.works()?, &plan.work, identity);
            if plan.work.state == WorkState::Active {
                for claim in &plan.claims {
                    if claim.inspected {
                        transaction.observe_dirt(&claim.repo_root, &claim.hashes, self.clock.wall())?;
                        transaction.record_residual_owners(
                            &claim.repo_root,
                            &claim.residual_paths,
                            identity,
                            self.clock.wall(),
                        )?;
                    }
                }
            }
            let removed = transaction.delete_work(identity)?;
            if removed {
                let text = ReleaseNotice::Released.text(&plan.work.label);
                for (waiter, repo_root) in waiters {
                    transaction.send_message(identity, &waiter, &text, Some(&repo_root), self.clock.wall())?;
                }
            }
            transaction.refresh_recommendations(self.clock.wall())?;
            Ok(removed)
        })?;
        let mut outcome = Outcome::new(OutcomeKind::Done, 0, if removed { "released" } else { "already clear" });
        outcome.holders = plan
            .claims
            .iter()
            .flat_map(|claim| {
                claim
                    .residual_paths
                    .iter()
                    .map(|path| if bundle { qualify_path(&claim.repo_root, path) } else { path.clone() })
            })
            .collect();
        Ok(outcome)
    }

    /// End an identity authoritatively and wake each overlapping queued item once.
    pub(crate) fn end_session_for(&self, identity: &Identity) -> Result<()> {
        let Some(session) = self.store()?.session(identity)? else {
            return Ok(());
        };
        self.end_session_generation_for(identity, session.revision).map(|_| ())
    }

    /// End only the exact session generation observed by a correlated hook.
    pub(crate) fn end_session_generation_for(&self, identity: &Identity, expected_revision: i64) -> Result<bool> {
        let mut store = self.store()?;
        store.with_work_transaction(|transaction| {
            let released = transaction.work(identity)?;
            let all_work = transaction.works()?;
            let wakeups =
                released.as_ref().map(|work| overlapping_waiters(&all_work, work, identity)).unwrap_or_default();
            if !transaction.end_session_if_revision(identity, expected_revision)? {
                return Ok(false);
            }
            notify_session_release_transaction(transaction, identity, released.as_ref(), wakeups, self.clock.wall())?;
            transaction.refresh_recommendations(self.clock.wall())?;
            Ok(true)
        })
    }

    pub(crate) fn baselines(&self) -> Result<Vec<BaselineRow>> {
        let identity = self.required_identity()?;
        let cwd = std::env::current_dir()?;
        self.baselines_for(&identity, &cwd)
    }

    pub(crate) fn baselines_for(&self, identity: &Identity, cwd: &Path) -> Result<Vec<BaselineRow>> {
        let root = git_root(&resolved(cwd)).ok_or_else(|| AppError::operational("baseline requires a Git worktree"))?;
        let repo_root = path_text(&root)?;
        let store = self.store()?;
        let Some(work) = store.work(identity)?.filter(|work| work.state == WorkState::Active) else {
            return Ok(Vec::new());
        };
        if work.claim(&repo_root).is_some() {
            // A path without a blob has no baseline that a commit could exclude.
            let mut baselines = store.baselines_in_repo(identity, &repo_root)?;
            baselines.retain(|row| row.oid != UNHASHABLE_BLOB_HASH);
            return Ok(baselines);
        }
        if work.claims.len() > 1 {
            return Err(AppError::operational(format!(
                "active repository bundle does not claim {repo_root}; run baseline from a claimed repository"
            )));
        }
        Ok(Vec::new())
    }

    /// Sorted scopes of this session's active claim in the current worktree, or empty when none is
    /// active. Mirrors `baselines`: a bundle that does not claim this root is an error.
    pub(crate) fn scopes(&self) -> Result<Vec<Scope>> {
        let identity = self.required_identity()?;
        let root = git_root(&resolved(&std::env::current_dir()?))
            .ok_or_else(|| AppError::operational("scope requires a Git worktree"))?;
        let repo_root = path_text(&root)?;
        let Some(work) = self.store()?.work(&identity)?.filter(|work| work.state == WorkState::Active) else {
            return Ok(Vec::new());
        };
        if let Some(claim) = work.claim(&repo_root) {
            let mut scopes = claim.scopes.clone();
            scopes.sort_by(|left, right| left.path.cmp(&right.path));
            return Ok(scopes);
        }
        if work.claims.len() > 1 {
            return Err(AppError::operational(format!(
                "active repository bundle does not claim {repo_root}; run scope from a claimed repository"
            )));
        }
        Ok(Vec::new())
    }

    pub(crate) fn touched(&self, cwd: &Path) -> Result<TouchedPaths> {
        let identity = self.required_identity()?;
        let root = git_root(cwd).ok_or_else(|| AppError::operational("touched requires a Git worktree"))?;
        self.store()?.touched(&identity, &path_text(&root)?)
    }

    pub(super) fn reconcile_processes(&self, store: &mut Store) -> Result<HashSet<Client>> {
        let sessions = store.sessions()?;
        let observations = process_sweep(
            self.probe.as_ref(),
            sessions.iter().map(|row| (row.identity.clone(), row.fingerprint.clone())),
        );
        let revisions = sessions.iter().map(|row| (row.identity.clone(), row.revision)).collect::<HashMap<_, _>>();
        let dead = observations
            .iter()
            .filter(|observation| observation.liveness == ProcessLiveness::Dead)
            .map(|observation| EndedObservation {
                identity: observation.identity.clone(),
                expected_fingerprint: observation.expected_fingerprint.clone(),
                expected_revision: revisions[&observation.identity],
            })
            .collect::<Vec<_>>();
        store.with_work_transaction(|transaction| {
            let released_work = dead
                .iter()
                .map(|observation| Ok((observation.identity.clone(), transaction.work(&observation.identity)?)))
                .collect::<Result<Vec<_>>>()?;
            let removed = transaction.reconcile_ended(&dead)?;
            let remaining_work = transaction.works()?;
            for (identity, released) in released_work {
                if !removed.contains(&identity) {
                    continue;
                }
                let wakeups = released
                    .as_ref()
                    .map(|work| overlapping_waiters(&remaining_work, work, &identity))
                    .unwrap_or_default();
                notify_session_release_transaction(
                    transaction,
                    &identity,
                    released.as_ref(),
                    wakeups,
                    self.clock.wall(),
                )?;
            }
            transaction.refresh_recommendations(self.clock.wall())?;
            Ok(())
        })?;
        // A session whose own liveness is indeterminate stays live: it keeps
        // blocking its scopes and is never reaped. Only a probe that cannot
        // confirm this process makes coverage unknown.
        let unknown = observations
            .iter()
            .filter(|observation| observation.liveness == ProcessLiveness::Unknown)
            .map(|observation| observation.identity.client)
            .collect::<HashSet<_>>();
        if unknown.is_empty() || probe_confirms_self(self.probe.as_ref()) {
            return Ok(HashSet::new());
        }
        Ok(unknown)
    }
}

/// The timeout of a wait, measured from the monotonic time `started`.
#[derive(Clone, Copy)]
pub(super) struct WaitWindow {
    pub(super) started: f64,
    pub(super) timeout_seconds: u64,
    pub(super) poll_seconds: f64,
}

/// Which pending notices end a wait.
#[derive(Clone, Copy)]
pub(super) enum WakeOn<'a> {
    /// `ai-coord wait` and the Claude waker.
    AnyNotice,
    /// `--wait`: notices outside this set of earlier IDs, except release notices. The waiter
    /// arbitrates a release itself, and only one of several notified waiters can win it.
    NewNotice(&'a HashSet<String>),
}

pub(super) struct PendingMessages {
    pub(super) waking: usize,
    /// Ignored release notices.
    releases: usize,
}

impl WakeOn<'_> {
    pub(super) fn recommendations(self, store: &Store, identity: &Identity) -> Result<usize> {
        let pending = store.pending_recommendations(identity, None, false)?;
        Ok(pending.iter().filter(|row| self.is_new(&row.id)).count())
    }

    /// Count unacknowledged messages that name no repository or one that `work` claims.
    pub(super) fn messages(self, store: &Store, identity: &Identity, work: &WorkRow) -> Result<PendingMessages> {
        let mut pending = store.inbox(identity, true)?;
        pending.retain(|message| {
            message.repo_root.as_deref().is_none_or(|root| work.claim(root).is_some()) && self.is_new(&message.id)
        });
        let releases = match self {
            Self::AnyNotice => 0,
            Self::NewNotice(_) => pending.iter().filter(|message| ReleaseNotice::matches(&message.text)).count(),
        };
        Ok(PendingMessages { waking: pending.len() - releases, releases })
    }

    fn is_new(self, id: &str) -> bool {
        match self {
            Self::AnyNotice => true,
            Self::NewNotice(earlier) => !earlier.contains(id),
        }
    }
}

fn normalized_label(label: &str) -> Result<String> {
    let label = sanitize(label, MAX_LABEL_CHARS);
    if label.is_empty() {
        return Err(AppError::usage("label must contain printable text"));
    }
    Ok(label)
}

const MAX_DRAFT_NAME_CHARS: usize = 40;

fn normalized_draft_name(name: &str) -> Result<String> {
    let count = name.chars().count();
    let valid = (1..=MAX_DRAFT_NAME_CHARS).contains(&count) &&
        name.chars().all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-'));
    if !valid {
        return Err(AppError::usage("draft name must be 1-40 characters of letters, digits, '.', '_' or '-'"));
    }
    Ok(name.to_owned())
}

fn resolve_promoted_draft(
    store: &mut Store,
    identity: &Identity,
    name: Option<&str>,
) -> Result<(DraftRow, Option<i64>)> {
    match name {
        Some(name) => {
            let draft =
                store.draft_named(name)?.ok_or_else(|| AppError::operational(format!("no draft named {name}")))?;
            let extra_delete = store.draft_for_session(identity)?.map(|draft| draft.id);
            Ok((draft, extra_delete))
        }
        None => {
            let draft = store
                .draft_for_session(identity)?
                .ok_or_else(|| AppError::operational("no unnamed draft for this session"))?;
            Ok((draft, None))
        }
    }
}

fn revalidate_draft(claims: &[DraftClaimRow]) -> Result<()> {
    for claim in claims {
        let root = Path::new(&claim.repo_root);
        if git_root(root).as_deref() != Some(root) {
            return Err(AppError::usage(format!(
                "stored draft repository no longer resolves to the same physical Git root: {}",
                claim.repo_root
            )));
        }
        let files = claim
            .scopes
            .iter()
            .filter(|scope| scope.kind == ScopeKind::Exact)
            .map(|scope| PathBuf::from(&scope.path))
            .collect::<Vec<_>>();
        let recursive = claim
            .scopes
            .iter()
            .filter(|scope| scope.kind == ScopeKind::Recursive)
            .map(|scope| PathBuf::from(&scope.path))
            .collect::<Vec<_>>();
        let normalized = normalize_work_scopes(&files, &recursive, root, root)?;
        if normalized.len() != claim.scopes.len() || normalized.iter().any(|scope| !claim.scopes.contains(scope)) {
            return Err(AppError::usage(format!(
                "stored draft scopes for {} no longer normalize to the same paths",
                claim.repo_root
            )));
        }
    }
    Ok(())
}

fn overlapping_waiters(work: &[WorkRow], released: &WorkRow, identity: &Identity) -> Vec<(Identity, String)> {
    let mut waiters = work
        .iter()
        .filter(|candidate| candidate.identity != *identity && candidate.state == WorkState::Queued)
        .filter_map(|candidate| {
            released
                .claims
                .iter()
                .find(|claim| {
                    candidate.claim(&claim.repo_root).is_some_and(|other| any_overlap(&claim.scopes, &other.scopes))
                })
                .map(|claim| (candidate.identity.clone(), claim.repo_root.clone()))
        })
        .collect::<Vec<_>>();
    waiters.sort_by(|left, right| {
        crate::domain::client_name(left.0.client)
            .cmp(crate::domain::client_name(right.0.client))
            .then_with(|| left.0.session_id.cmp(&right.0.session_id))
            .then_with(|| left.1.cmp(&right.1))
    });
    waiters.dedup_by(|left, right| left.0 == right.0);
    waiters
}

fn notify_session_release_transaction(
    transaction: &WorkTransaction<'_>,
    identity: &Identity,
    released: Option<&WorkRow>,
    wakeups: Vec<(Identity, String)>,
    current: f64,
) -> Result<()> {
    let Some(released) = released else {
        return Ok(());
    };
    let text = ReleaseNotice::SessionEnded.text(&released.label);
    for (waiter, repo_root) in wakeups {
        transaction.send_message(identity, &waiter, &text, Some(&repo_root), current)?;
    }
    Ok(())
}
