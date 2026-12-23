//! `who`: which session holds, queues for, or left dirt on a path. Read-only, and never a grant.

use std::path::{Path, PathBuf};

use crate::{
    domain::{Identity, Scope, ScopeKind, WorkState, short_identity, terminal_field},
    error::{AppError, Result},
    host::{
        git_blob_hashes, git_dirty_paths, git_root, normalize_scopes, path_text, relevant_dirty, scope_covers,
        scopes_contain_path, scopes_cover,
    },
    state::{SessionRow, Store, WorkRow},
    status::age_label,
    work::{UnclaimedDirt, is_idle_holder, overlapping_scopes, unclaimed_dirt, untouched_overlap},
};

use super::{Coordinator, resolved};

/// Rows of one path are printed in this order.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum WhoState {
    Mine,
    Held,
    Queued,
    Residual,
    Settling,
    StaleDirt,
    Free,
}

impl WhoState {
    const fn name(self) -> &'static str {
        match self {
            Self::Mine => "mine",
            Self::Held => "held",
            Self::Queued => "queued",
            Self::Residual => "residual",
            Self::Settling => "settling",
            Self::StaleDirt => "stale-dirt",
            Self::Free => "free",
        }
    }
}

#[derive(Debug)]
pub(crate) struct WhoRow {
    path: String,
    pub(crate) state: WhoState,
    /// Whether another session, or unattributed dirt, stands between the caller and this path.
    blocks: bool,
    holder: String,
    label: String,
    detail: Vec<String>,
}

impl WhoRow {
    fn unclaimed(path: &str, state: WhoState) -> Self {
        Self {
            path: path.to_owned(),
            state,
            blocks: false,
            holder: String::new(),
            label: String::new(),
            detail: Vec::new(),
        }
    }

    fn line(&self) -> String {
        [&self.path, self.state.name(), &self.holder, &self.label, &self.detail.join(" ")]
            .map(terminal_field)
            .join("\t")
    }
}

#[derive(Debug)]
pub(crate) struct WhoReport {
    pub(crate) rows: Vec<WhoRow>,
    complete: bool,
    /// Whether the caller named paths, so that a blocker changes the exit code.
    named: bool,
}

impl WhoReport {
    pub(crate) fn render(&self) -> String {
        let header = "PATH\tSTATE\tHOLDER\tLABEL\tDETAIL".to_owned();
        std::iter::once(header).chain(self.rows.iter().map(WhoRow::line)).collect::<Vec<_>>().join("\n")
    }

    pub(crate) fn code(&self) -> u8 {
        if !self.complete {
            2
        } else if self.named && self.rows.iter().any(|row| row.blocks) {
            3
        } else {
            0
        }
    }
}

/// The evidence of one repository that every row is derived from.
struct Evidence<'a> {
    identity: &'a Identity,
    repo_root: &'a str,
    work: Vec<WorkRow>,
    sessions: Vec<SessionRow>,
    dirty: Vec<String>,
    unclaimed: UnclaimedDirt,
    current: f64,
}

impl Coordinator {
    pub(crate) fn who(&self, paths: &[PathBuf], cwd: &Path) -> Result<WhoReport> {
        let identity = self.required_identity()?;
        self.who_for(&identity, paths, cwd)
    }

    pub(crate) fn who_for(&self, identity: &Identity, paths: &[PathBuf], cwd: &Path) -> Result<WhoReport> {
        let cwd = resolved(cwd);
        let root = git_root(&cwd).ok_or_else(|| AppError::operational("who requires a Git worktree"))?;
        let repo_root = path_text(&root)?;
        let targets = normalize_scopes(paths, &cwd, &root)?
            .into_iter()
            .map(|path| {
                let directory =
                    std::fs::symlink_metadata(root.join(&path)).is_ok_and(|metadata| metadata.file_type().is_dir());
                Scope { path, kind: if directory { ScopeKind::Recursive } else { ScopeKind::Exact } }
            })
            .collect::<Vec<_>>();
        let mut store = self.store()?;
        let complete = self.refresh_inventory(&mut store, true)?.complete;
        // Unlike `status`, fail without Git evidence: missing dirt would make a path look free.
        let dirty = git_dirty_paths(&root)?;
        let hashes = git_blob_hashes(&root, &dirty, false);
        let current = self.clock.wall();
        let observations = store.observe_dirt(&repo_root, &hashes, current)?;
        let work = store.works_in_repo(&repo_root)?;
        let evidence = Evidence {
            identity,
            repo_root: &repo_root,
            sessions: store.sessions()?,
            unclaimed: unclaimed_dirt(&store, &root, &dirty, &work, &observations, identity, current)?,
            work,
            dirty,
            current,
        };
        let rows = if targets.is_empty() {
            evidence.claimed_rows(&mut store)?
        } else {
            let mut rows = Vec::new();
            for target in &targets {
                rows.extend(evidence.target_rows(&mut store, target)?);
            }
            rows
        };
        Ok(WhoReport { rows, complete, named: !targets.is_empty() })
    }
}

impl Evidence<'_> {
    /// Every claimed scope and residual path of the repository.
    fn claimed_rows(&self, store: &mut Store) -> Result<Vec<WhoRow>> {
        let mut rows = Vec::new();
        for work in &self.work {
            for scope in self.scopes(work) {
                rows.push(self.claim_row(store, work, scope, scope)?);
            }
        }
        let everything = Scope { path: ".".to_owned(), kind: ScopeKind::Recursive };
        let dirt = self.dirt_rows(&everything);
        rows.extend(dirt.into_iter().filter(|row| matches!(row.state, WhoState::Mine | WhoState::Residual)));
        rows.sort_by(|left, right| (&left.path, left.state).cmp(&(&right.path, right.state)));
        Ok(rows)
    }

    /// Every claimant of `target` and of the paths beneath it, or one `free` row.
    fn target_rows(&self, store: &mut Store, target: &Scope) -> Result<Vec<WhoRow>> {
        let mut rows = Vec::new();
        for work in &self.work {
            let scopes = self.scopes(work);
            // One row per claimant: the closest covering scope stands for the whole target.
            let covering = scopes.iter().filter(|scope| scope_covers(scope, target));
            if let Some(scope) = covering.max_by_key(|scope| scope.path.len()) {
                rows.push(self.claim_row(store, work, target, scope)?);
                continue;
            }
            for scope in overlapping_scopes(std::slice::from_ref(target), scopes) {
                rows.push(self.claim_row(store, work, &scope, &scope)?);
            }
        }
        rows.extend(self.dirt_rows(target));
        if rows.is_empty() {
            rows.push(WhoRow::unclaimed(&target.path, WhoState::Free));
        }
        rows.sort_by(|left, right| (&left.path, left.state).cmp(&(&right.path, right.state)));
        Ok(rows)
    }

    fn scopes<'work>(&self, work: &'work WorkRow) -> &'work [Scope] {
        work.claim(self.repo_root).map(|claim| claim.scopes.as_slice()).unwrap_or_default()
    }

    /// One row for `path`, which `scope` of `work` covers.
    fn claim_row(&self, store: &mut Store, work: &WorkRow, path: &Scope, scope: &Scope) -> Result<WhoRow> {
        let own = work.identity == *self.identity;
        let state = match work.state {
            WorkState::Queued => WhoState::Queued,
            WorkState::Active if own => WhoState::Mine,
            WorkState::Active => WhoState::Held,
        };
        let mut detail = Vec::new();
        if scope.path != path.path {
            detail.push(format!("scope={}", scope.path));
        }
        if scope.is_recursive() {
            detail.push("recursive".to_owned());
        }
        if !relevant_dirty(std::slice::from_ref(path), &self.dirty).is_empty() {
            detail.push("dirty".to_owned());
        }
        if state == WhoState::Held {
            let requested = std::slice::from_ref(path);
            let untouched = store.with_work_transaction(|transaction| {
                untouched_overlap(transaction, work, self.repo_root, requested, self.scopes(work), &self.dirty)
            })?;
            if untouched.len() == overlapping_scopes(requested, self.scopes(work)).len() {
                detail.push("untouched".to_owned());
            }
            detail.extend(self.idle_detail(&work.identity));
        }
        if state == WhoState::Queued && work.claims.len() > 1 {
            detail.push("bundle".to_owned());
        }
        // A waiter behind this session's own claim does not stand in its way.
        let own_claim = self.work.iter().any(|work| {
            work.identity == *self.identity &&
                work.state == WorkState::Active &&
                scopes_cover(self.scopes(work), std::slice::from_ref(path))
        });
        Ok(WhoRow {
            path: path.path.clone(),
            state,
            blocks: !own && !own_claim,
            holder: self.display(&work.identity),
            label: work.label.clone(),
            detail,
        })
    }

    /// Rows for the dirty paths beneath `target` that no active claim covers.
    fn dirt_rows(&self, target: &Scope) -> Vec<WhoRow> {
        let own = self.unclaimed.own.iter().map(|path| WhoRow {
            holder: self.display(self.identity),
            detail: vec!["dirty".to_owned()],
            ..WhoRow::unclaimed(path, WhoState::Mine)
        });
        let foreign = self.unclaimed.foreign.iter().map(|residual| WhoRow {
            blocks: true,
            holder: self.display(&residual.identity),
            detail: self.idle_detail(&residual.identity).into_iter().collect(),
            ..WhoRow::unclaimed(&residual.path, WhoState::Residual)
        });
        let settling = self.unclaimed.settling.iter().map(|(path, seconds)| WhoRow {
            blocks: true,
            detail: vec![format!("settles-in={seconds}s")],
            ..WhoRow::unclaimed(path, WhoState::Settling)
        });
        let stale = self.unclaimed.stale.iter().map(|path| WhoRow::unclaimed(path, WhoState::StaleDirt));
        own.chain(foreign)
            .chain(settling)
            .chain(stale)
            .filter(|row| scopes_contain_path(std::slice::from_ref(target), &row.path))
            .collect()
    }

    fn session(&self, identity: &Identity) -> Option<&SessionRow> {
        self.sessions.iter().find(|session| session.identity == *identity)
    }

    fn display(&self, identity: &Identity) -> String {
        self.session(identity).and_then(|session| session.callsign.clone()).unwrap_or_else(|| short_identity(identity))
    }

    fn idle_detail(&self, identity: &Identity) -> Option<String> {
        let session = self.session(identity);
        is_idle_holder(session, self.current)
            .then(|| format!("idle={}", age_label(session.map_or(0.0, |session| session.last_seen), self.current)))
    }
}
