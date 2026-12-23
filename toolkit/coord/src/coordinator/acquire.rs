//! The blocking `--wait` option of `start`, `bundle start`, and `extend`.
//!
//! A queued submission waits on its recorded row and is never submitted again: a repeated direct
//! submission rewrites the row and wakes every other waiter. A refused expansion of active work
//! records nothing, so only that submission is repeated, pinned to the unchanged work row.

use std::{collections::HashSet, path::Path, time::Duration};

use crate::{
    domain::{Identity, Outcome, OutcomeKind, WorkState},
    error::{AppError, ErrorKind, Result},
    state::{PendingExpansion, Store, WorkRow},
    work::{WorkCoordinator, WorkPin, find_deadlock, stale_dirt_detail, work_paths},
};

use super::{
    Coordinator, FULL_REFRESH_SECONDS,
    work_lifecycle::{WaitWindow, WakeOn},
};

const POLL_SECONDS: f64 = 1.0;

/// The caller's work row and pending notices before its first submission.
struct Before {
    work: Option<WorkPin>,
    notices: HashSet<String>,
    peers: Vec<WorkPin>,
}

impl Coordinator {
    /// Submit once and, with `wait`, block for at most that many seconds until the scopes are
    /// granted. `submit` receives the work row that a repeated submission must still find.
    pub(super) fn acquire(
        &self,
        identity: &Identity,
        wait: Option<u64>,
        submit: impl Fn(Option<WorkPin>) -> Result<Outcome>,
    ) -> Result<Outcome> {
        let outcome = match wait {
            Some(timeout_seconds) => self.submit_and_wait(identity, timeout_seconds, submit)?,
            None => submit(None)?,
        };
        self.with_recorded_advisory(identity, outcome)
    }

    fn submit_and_wait(
        &self,
        identity: &Identity,
        timeout_seconds: u64,
        submit: impl Fn(Option<WorkPin>) -> Result<Outcome>,
    ) -> Result<Outcome> {
        let started = self.clock.monotonic();
        let before = self.before_submission(identity)?;
        let outcome = submit(None)?;
        if is_queued(&outcome) {
            let window = WaitWindow { started, timeout_seconds, poll_seconds: POLL_SECONDS };
            self.await_grant(identity, window, &before.notices)
        } else if is_refused_expansion(&outcome) {
            self.await_expansion(identity, before, started + timeout_seconds as f64, outcome, submit)
        } else {
            Ok(outcome)
        }
    }

    fn before_submission(&self, identity: &Identity) -> Result<Before> {
        let store = self.store()?;
        let messages = store.inbox(identity, true)?.into_iter().map(|message| message.id);
        let recommendations = store.pending_recommendations(identity, None, false)?.into_iter().map(|row| row.id);
        Ok(Before {
            work: store.work(identity)?.as_ref().map(WorkPin::of),
            notices: messages.chain(recommendations).collect(),
            peers: peer_pins(&store.works()?, identity),
        })
    }

    /// Wait on the recorded row of queued work.
    fn await_grant(&self, identity: &Identity, window: WaitWindow, earlier: &HashSet<String>) -> Result<Outcome> {
        let Some(work) = self.store()?.work(identity)? else {
            return Ok(released());
        };
        let root = Path::new(&work.claims[0].repo_root);
        let outcome = self.wait_in(identity, root, window, true, WakeOn::NewNotice(earlier))?;
        if outcome.kind != OutcomeKind::Message {
            return Ok(outcome);
        }
        // The message can arrive together with the change that grants the work.
        let deadline = window.started + window.timeout_seconds as f64;
        Ok(self.recheck_queued(identity, deadline)?.unwrap_or(outcome))
    }

    /// Arbitrate the recorded row once more, or return `None` when it stays queued.
    fn recheck_queued(&self, identity: &Identity, deadline: f64) -> Result<Option<Outcome>> {
        loop {
            let mut store = self.store()?;
            let Some(work) = store.work(identity)? else {
                return Ok(Some(released()));
            };
            if work.state == WorkState::Active {
                let paths = work_paths(&work, work.claims.len() > 1);
                return Ok(Some(Outcome::new(OutcomeKind::Ready, 0, "").with_paths(paths)));
            }
            let inventory = self.refresh_inventory(&mut store, false)?;
            let recheck =
                WorkCoordinator { store: &mut store }.wait_recheck(identity, &work, &inventory, self.clock.wall());
            match recheck {
                Ok(outcome) => {
                    store.refresh_recommendations(self.clock.wall())?;
                    return Ok((outcome.kind == OutcomeKind::Ready).then_some(outcome));
                }
                // Another process of this session changed the row, for example by promoting it.
                Err(error) if error.kind == ErrorKind::WaitArbitrationRetry => {
                    let remaining = deadline - self.clock.monotonic();
                    if remaining <= 0.0 {
                        return Ok(None);
                    }
                    self.clock.sleep(Duration::from_secs_f64(POLL_SECONDS.min(remaining)));
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// Repeat a refused expansion when its blocker can have changed. Give up when its blocker waits
    /// for this session in turn.
    fn await_expansion(
        &self,
        identity: &Identity,
        before: Before,
        deadline: f64,
        mut refused: Outcome,
        submit: impl Fn(Option<WorkPin>) -> Result<Outcome>,
    ) -> Result<Outcome> {
        let Before { work: pin, notices: earlier, mut peers } = before;
        let pin = pin.ok_or_else(work_changed)?;
        let mut retry_at = self.clock.monotonic() + retry_seconds(&refused);
        let expansion = PendingExpansion {
            identity: identity.clone(),
            since: self.clock.wall(),
            claims: std::mem::take(&mut refused.requested),
        };
        // Publish before the first check, so that of two concurrent waits at least one sees the other.
        let _published = self.store()?.publish_expansion(&expansion)?;
        loop {
            let mut store = self.store()?;
            let work = pinned_work(&store, identity, pin)?;
            let all_work = store.works()?;
            if let Some(deadlock) = find_deadlock(&store, &all_work, &expansion, &store.pending_expansions()?)? {
                refused.deadlock = Some(Box::new(deadlock));
                return Ok(refused);
            }
            store.refresh_recommendations(self.clock.wall())?;
            let wake = WakeOn::NewNotice(&earlier);
            let notices = match wake.recommendations(&store, identity)? {
                0 => wake.messages(&store, identity, &work)?.waking,
                recommendations => recommendations,
            };
            // The ledger generation also changes for activity that frees no scope, such as the retry
            // of another blocked session. Only peer work rows count.
            let current_peers = peer_pins(&all_work, identity);
            drop(store);
            let unblocked = refused.settles_in.is_none() && current_peers != peers;
            if notices > 0 || unblocked || self.clock.monotonic() >= retry_at {
                peers = current_peers;
                let outcome = submit(Some(pin))?;
                if outcome.kind == OutcomeKind::Ready {
                    return Ok(outcome);
                }
                if notices > 0 {
                    return Ok(Outcome::new(OutcomeKind::Message, 3, notices.to_string()));
                }
                if !is_refused_expansion(&outcome) {
                    return Ok(outcome);
                }
                retry_at = self.clock.monotonic() + retry_seconds(&outcome);
                refused = outcome;
            }
            let now = self.clock.monotonic();
            if now >= deadline {
                // The settle time was measured at the last attempt.
                refused.settles_in = refused.settles_in.map(|_| (retry_at - now).ceil().max(1.0) as u64);
                return Ok(refused);
            }
            let pause = POLL_SECONDS.min(deadline - now).min((retry_at - now).max(0.001));
            self.clock.sleep(Duration::from_secs_f64(pause));
        }
    }

    /// Another process of this session, such as the Claude waker, can promote the row before or
    /// during this command, and then this submission finds nothing left to arbitrate. The recorded
    /// baselines list the stale dirt of the whole claim in every case.
    fn with_recorded_advisory(&self, identity: &Identity, mut outcome: Outcome) -> Result<Outcome> {
        if outcome.kind != OutcomeKind::Ready {
            return Ok(outcome);
        }
        let store = self.store()?;
        if let Some(work) = store.work(identity)?.filter(|work| work.state == WorkState::Active) {
            let qualified = work.claims.len() > 1;
            let mut advisory = Vec::new();
            for claim in &work.claims {
                let baselines = store.baselines_in_repo(identity, &claim.repo_root)?;
                advisory.extend(baselines.into_iter().map(|row| (claim.repo_root.clone(), row.path)));
            }
            outcome.detail = stale_dirt_detail(advisory, qualified);
        }
        Ok(outcome)
    }
}

/// The caller's work row when it still is the pinned one. Never recreate or adopt another row.
pub(super) fn pinned_work(store: &Store, identity: &Identity, pin: WorkPin) -> Result<WorkRow> {
    store.work(identity)?.filter(|work| WorkPin::of(work) == pin).ok_or_else(work_changed)
}

fn work_changed() -> AppError {
    AppError::retry("active work changed while its expansion waited")
}

fn released() -> Outcome {
    Outcome::new(OutcomeKind::Released, 3, "")
}

fn is_queued(outcome: &Outcome) -> bool {
    outcome.kind == OutcomeKind::Blocked ||
        (outcome.kind == OutcomeKind::Unknown && outcome.detail.starts_with("dirty-settling:"))
}

fn is_refused_expansion(outcome: &Outcome) -> bool {
    outcome.kind == OutcomeKind::Active &&
        ["update-unknown:dirty-settling:", "update-blocked:"].iter().any(|prefix| outcome.detail.starts_with(prefix))
}

/// Settling dirt has a known end. A blocked expansion falls back to the full refresh interval.
fn retry_seconds(refused: &Outcome) -> f64 {
    refused.settles_in.map_or(FULL_REFRESH_SECONDS, |seconds| seconds as f64)
}

fn peer_pins(work: &[WorkRow], identity: &Identity) -> Vec<WorkPin> {
    work.iter().filter(|work| work.identity != *identity).map(WorkPin::of).collect()
}
