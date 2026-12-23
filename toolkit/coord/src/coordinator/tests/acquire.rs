//! `--wait`: what each blocked submission waits for, and what it returns.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicUsize},
};

use super::{
    Coordinator, FakeClock, StaticInventory, files, identity,
    performance::{Fixture, fixture},
};
use crate::{
    domain::{Identity, Outcome, OutcomeKind, WorkState},
    error::{ErrorKind, Result},
    host::path_text,
    state::WorkRow,
    work::{DIRT_HOLD_SECONDS, WorkPin},
};

/// Single submissions, as the commands send them without `--wait`.
impl Coordinator {
    pub(crate) fn start_bundle_for(
        &self,
        identity: Identity,
        label: &str,
        files: &[PathBuf],
        recursive: &[PathBuf],
        cwd: &Path,
    ) -> Result<Outcome> {
        self.submit_bundle(&identity, label, files, recursive, cwd, None)
    }

    pub(crate) fn promote_draft_for(&self, identity: &Identity, name: Option<&str>, cwd: &Path) -> Result<Outcome> {
        self.submit_draft(identity, name, cwd, None)
    }

    pub(crate) fn promote_bundle_draft_for(
        &self,
        identity: &Identity,
        name: Option<&str>,
        cwd: &Path,
    ) -> Result<Outcome> {
        self.submit_bundle_draft(identity, name, cwd, None)
    }

    pub(crate) fn extend_for(
        &self,
        identity: &Identity,
        files: &[PathBuf],
        recursive: &[PathBuf],
        cwd: &Path,
    ) -> Result<Outcome> {
        self.submit_extend(identity, files, recursive, cwd, None)
    }
}

fn paths(values: &[&str]) -> Vec<PathBuf> {
    values.iter().map(PathBuf::from).collect()
}

/// The same ledger as seen by another process at `now`, for scripted concurrent commands.
fn other_process(fixture: &Fixture, now: f64) -> Coordinator {
    Coordinator::with_components(
        fixture.store(),
        Box::new(StaticInventory { complete: true, refreshes: Arc::new(AtomicUsize::new(0)) }),
        fixture.probe.clone(),
        Arc::new(FakeClock::new(now)),
    )
}

impl Fixture {
    fn hold(&self, identity: &Identity, held: &[&str]) {
        let outcome = self
            .coordinator
            .start_for(identity.clone(), &identity.session_id, &paths(held), &[], &self.roots[0])
            .unwrap();
        assert_eq!(outcome.kind, OutcomeKind::Ready);
        self.refreshed_at.lock().unwrap().clear();
    }

    fn start_waiting(&self, identity: &Identity, requested: &[&str], timeout: u64) -> Result<Outcome> {
        let (files, root) = (paths(requested), &self.roots[0]);
        self.coordinator.acquire(identity, Some(timeout), |pin| {
            self.coordinator.submit_start(identity, &identity.session_id, &files, &[], root, pin)
        })
    }

    fn extend_waiting(&self, identity: &Identity, requested: &[&str], timeout: u64) -> Result<Outcome> {
        let (files, root) = (paths(requested), &self.roots[0]);
        self.coordinator
            .acquire(identity, Some(timeout), |pin| self.coordinator.submit_extend(identity, &files, &[], root, pin))
    }

    fn done_at(&self, time: f64, identity: &Identity) {
        let (process, identity, root) = (other_process(self, time), identity.clone(), self.roots[0].clone());
        self.clock.at(time, move || {
            process.done_for(&identity, &root).unwrap();
        });
    }

    fn message_at(&self, time: f64, sender: &Identity, recipient: &Identity) {
        let (process, sender, recipient) = (other_process(self, time), sender.clone(), recipient.clone());
        let root = path_text(&self.roots[0]).unwrap();
        self.clock.at(time, move || {
            process.store().unwrap().send_message(&sender, &[recipient], "heads up", Some(&root), time).unwrap();
        });
    }

    fn work(&self, identity: &Identity) -> Option<WorkRow> {
        self.store().work(identity).unwrap()
    }

    fn now(&self) -> f64 {
        self.coordinator.now()
    }
}

#[test]
fn ready_returns_at_once() {
    let owner = identity("owner");
    let fixture = fixture(1, &[(&owner, 0, 500)]);

    let outcome = fixture.start_waiting(&owner, &["a.rs"], 300).unwrap();

    assert_eq!((outcome.kind, outcome.paths), (OutcomeKind::Ready, vec!["a.rs".to_owned()]));
    assert_eq!((fixture.now(), fixture.refreshes_after(0)), (100.0, vec![100.0]));
}

#[test]
fn queued_work_becomes_ready_when_the_holder_releases_despite_the_release_message() {
    let (holder, waiter) = (identity("holder"), identity("waiter"));
    let fixture = fixture(1, &[(&holder, 0, 501), (&waiter, 0, 502)]);
    fixture.hold(&holder, &["a.rs"]);
    fixture.done_at(105.0, &holder);

    let outcome = fixture.start_waiting(&waiter, &["a.rs"], 300).unwrap();

    assert_eq!((outcome.kind, outcome.code, outcome.paths), (OutcomeKind::Ready, 0, vec!["a.rs".to_owned()]));
    assert_eq!(fixture.now(), 105.0);
    assert_eq!(fixture.work(&waiter).unwrap().state, WorkState::Active);
    let inbox = fixture.store().inbox(&waiter, true).unwrap();
    assert!(inbox[0].text.starts_with("Released work 'holder'"), "{}", inbox[0].text);
}

#[test]
fn a_peer_message_ends_the_wait_of_work_that_stays_queued() {
    let (holder, waiter) = (identity("holder"), identity("waiter"));
    let fixture = fixture(1, &[(&holder, 0, 503), (&waiter, 0, 504)]);
    fixture.hold(&holder, &["a.rs"]);
    fixture.message_at(105.0, &holder, &waiter);

    let outcome = fixture.start_waiting(&waiter, &["a.rs"], 300).unwrap();

    assert_eq!((outcome.kind, outcome.detail.as_str()), (OutcomeKind::Message, "1"));
    assert_eq!(fixture.now(), 105.0);
    assert_eq!(fixture.work(&waiter).unwrap().state, WorkState::Queued);
}

#[test]
fn queued_work_ignores_a_message_that_was_already_unread() {
    let (holder, waiter) = (identity("holder"), identity("waiter"));
    let fixture = fixture(1, &[(&holder, 0, 521), (&waiter, 0, 522)]);
    fixture.hold(&holder, &["a.rs"]);
    fixture.store().send_message(&holder, std::slice::from_ref(&waiter), "earlier", None, 100.0).unwrap();
    fixture.done_at(105.0, &holder);

    assert_eq!(fixture.start_waiting(&waiter, &["a.rs"], 300).unwrap().kind, OutcomeKind::Ready);
    assert_eq!(fixture.now(), 105.0);
}

#[test]
fn a_waiter_that_loses_a_release_to_an_earlier_one_waits_for_the_next() {
    let (holder, first, second) = (identity("holder"), identity("first"), identity("second"));
    let fixture = fixture(1, &[(&holder, 0, 523), (&first, 0, 524), (&second, 0, 525)]);
    let root = &fixture.roots[0];
    fixture.hold(&holder, &["a.rs"]);
    fixture.coordinator.start_for(first.clone(), "first", &paths(&["a.rs"]), &[], root).unwrap();
    fixture.done_at(105.0, &holder);
    let (process, winner, winner_root) = (other_process(&fixture, 107.0), first.clone(), root.clone());
    fixture.clock.at(107.0, move || {
        let outcome = process.start_for(winner, "first", &paths(&["a.rs"]), &[], &winner_root).unwrap();
        assert_eq!(outcome.kind, OutcomeKind::Ready);
    });
    fixture.done_at(110.0, &first);

    let outcome = fixture.start_waiting(&second, &["a.rs"], 300).unwrap();

    assert_eq!((outcome.kind, fixture.now()), (OutcomeKind::Ready, 110.0));
    let releases = fixture.store().inbox(&second, true).unwrap();
    assert_eq!(releases.len(), 2, "both release notices reached the waiter: {releases:?}");
}

#[test]
fn a_timeout_counts_from_the_start_of_the_command_and_keeps_the_queue_place() {
    let (holder, waiter) = (identity("holder"), identity("waiter"));
    let fixture = fixture(1, &[(&holder, 0, 505), (&waiter, 0, 506)]);
    fixture.hold(&holder, &["a.rs"]);

    let first = fixture.start_waiting(&waiter, &["a.rs"], 30).unwrap();
    let queued = fixture.work(&waiter).unwrap();
    let second = fixture.start_waiting(&waiter, &["a.rs"], 30).unwrap();

    for outcome in [first, second] {
        assert_eq!((outcome.kind, outcome.detail.as_str()), (OutcomeKind::Timeout, "30"));
    }
    assert_eq!(fixture.now(), 160.0);
    let after = fixture.work(&waiter).unwrap();
    assert_eq!((after.id, after.submitted_at), (queued.id, queued.submitted_at));
}

#[test]
fn ready_keeps_the_stale_dirt_advisory_when_another_process_promoted_the_row() {
    let waiter = identity("waiter");
    for bundle in [false, true] {
        let fixture = fixture(2, &[(&waiter, 0, 507)]);
        let (root, last) = (&fixture.roots[0], &fixture.roots[usize::from(bundle)]);
        fs::write(last.join("dirty.rs"), "someone else\n").unwrap();
        // The Claude waker runs in its own process and arbitrates the row before this command does.
        let (waker, waiting, waker_root) = (other_process(&fixture, 200.0), waiter.clone(), root.clone());
        fixture.clock.at(105.0, move || {
            assert_eq!(
                waker.wait_for_repo(&waiting, &waker_root, 1, 0.1, true).unwrap().detail.split(':').next(),
                Some("stale-dirt")
            );
        });

        let (outcome, expected) = if bundle {
            let requested = files(&fixture.roots, &["clean.rs", "dirty.rs"]);
            let outcome = fixture.coordinator.acquire(&waiter, Some(300), |pin| {
                fixture.coordinator.submit_bundle(&waiter, "bundle", &requested, &[], root, pin)
            });
            (outcome.unwrap(), format!("stale-dirt:{}", last.join("dirty.rs").display()))
        } else {
            (fixture.start_waiting(&waiter, &["dirty.rs"], 300).unwrap(), "stale-dirt:dirty.rs".to_owned())
        };

        assert_eq!((outcome.kind, outcome.detail), (OutcomeKind::Ready, expected));
        assert_eq!(fixture.now(), 105.0);
    }
}

#[test]
fn a_settling_expansion_becomes_ready_when_the_hold_ends() {
    let owner = identity("owner");
    let fixture = fixture(1, &[(&owner, 0, 508)]);
    fixture.hold(&owner, &["a.rs"]);
    fs::write(fixture.roots[0].join("dirty.rs"), "dirty\n").unwrap();

    let outcome = fixture.extend_waiting(&owner, &["dirty.rs"], 300).unwrap();

    assert_eq!((outcome.kind, outcome.detail.as_str()), (OutcomeKind::Ready, "stale-dirt:dirty.rs"));
    assert_eq!(outcome.paths, ["a.rs", "dirty.rs"]);
    assert_eq!(fixture.refreshes_after(0), [100.0, 100.0 + DIRT_HOLD_SECONDS]);
}

#[test]
fn a_blocked_expansion_becomes_ready_when_the_holder_releases() {
    let (owner, holder) = (identity("owner"), identity("holder"));
    let fixture = fixture(1, &[(&owner, 0, 509), (&holder, 0, 510)]);
    fixture.hold(&holder, &["b.rs"]);
    fixture.hold(&owner, &["a.rs"]);
    fixture.done_at(105.0, &holder);

    let outcome = fixture.extend_waiting(&owner, &["b.rs"], 300).unwrap();

    assert_eq!((outcome.kind, outcome.paths), (OutcomeKind::Ready, vec!["a.rs".to_owned(), "b.rs".to_owned()]));
    assert_eq!(fixture.refreshes_after(0), [100.0, 105.0]);
}

#[test]
fn a_blocked_expansion_times_out_with_the_refusal_and_the_old_claim() {
    let (owner, holder) = (identity("owner"), identity("holder"));
    let fixture = fixture(1, &[(&owner, 0, 511), (&holder, 0, 512)]);
    fixture.hold(&holder, &["b.rs"]);
    fixture.hold(&owner, &["a.rs"]);
    let before = fixture.work(&owner);

    let outcome = fixture.start_waiting(&owner, &["a.rs", "b.rs"], 30).unwrap();

    assert_eq!((outcome.kind, outcome.code), (OutcomeKind::Active, 3));
    assert!(outcome.detail.starts_with("update-blocked:"), "{}", outcome.detail);
    assert_eq!(outcome.paths, ["a.rs"]);
    assert_eq!(fixture.now(), 130.0);
    assert_eq!(fixture.work(&owner), before);
}

#[test]
fn only_a_message_that_arrives_during_the_wait_ends_a_blocked_expansion() {
    let (owner, holder) = (identity("owner"), identity("holder"));
    let fixture = fixture(1, &[(&owner, 0, 513), (&holder, 0, 514)]);
    fixture.hold(&holder, &["b.rs"]);
    fixture.hold(&owner, &["a.rs"]);
    fixture.store().send_message(&holder, std::slice::from_ref(&owner), "earlier", None, 100.0).unwrap();
    fixture.message_at(105.0, &holder, &owner);

    let outcome = fixture.extend_waiting(&owner, &["b.rs"], 300).unwrap();

    assert_eq!((outcome.kind, outcome.detail.as_str()), (OutcomeKind::Message, "1"));
    assert_eq!(fixture.now(), 105.0);

    // The same arrival together with the release is a grant.
    fixture.message_at(110.0, &holder, &owner);
    fixture.done_at(110.0, &holder);
    assert_eq!(fixture.extend_waiting(&owner, &["b.rs"], 300).unwrap().kind, OutcomeKind::Ready);
    assert_eq!(fixture.now(), 110.0);
}

#[test]
fn sessions_that_wait_on_each_other_arbitrate_only_at_the_fallback_interval() {
    let (first, second) = (identity("first"), identity("second"));
    let fixture = fixture(1, &[(&first, 0, 515), (&second, 0, 516)]);
    fixture.hold(&second, &["b.rs"]);
    fixture.hold(&first, &["a.rs"]);
    let generation = fixture.store().generation().unwrap();
    // The peer retries its own refused expansion on every tick, which is the worst case.
    for tick in 101..160 {
        let time = f64::from(tick);
        let (process, peer, root) = (other_process(&fixture, time), second.clone(), fixture.roots[0].clone());
        fixture.clock.at(time, move || {
            // Unrelated activity of the peer moves the ledger generation without freeing a scope.
            process.store().unwrap().set_session_callsign(&peer, &format!("🦊 Peer {tick}")).unwrap();
            assert_eq!(process.extend_for(&peer, &paths(&["a.rs"]), &[], &root).unwrap().kind, OutcomeKind::Active);
        });
    }

    let outcome = fixture.extend_waiting(&first, &["b.rs"], 59).unwrap();

    assert_eq!(outcome.kind, OutcomeKind::Active);
    assert_eq!(fixture.refreshes_after(0), [100.0, 120.0, 140.0]);
    assert!(fixture.store().generation().unwrap() > generation, "the peer must have moved the generation");
}

#[test]
fn own_work_released_during_the_wait_is_never_recreated() {
    let (owner, holder) = (identity("owner"), identity("holder"));
    let fixture = fixture(1, &[(&owner, 0, 517), (&holder, 0, 518)]);
    fixture.hold(&holder, &["b.rs"]);
    fixture.hold(&owner, &["a.rs"]);
    let pin = WorkPin::of(&fixture.work(&owner).unwrap());
    fixture.done_at(105.0, &owner);

    let error = fixture.start_waiting(&owner, &["a.rs", "b.rs"], 300).unwrap_err();

    assert_eq!((error.kind, fixture.now()), (ErrorKind::Retry, 105.0));
    assert!(fixture.work(&owner).is_none());

    // A release that wins the race against the retry itself is caught by the pin.
    let (coordinator, root) = (&fixture.coordinator, &fixture.roots[0]);
    coordinator.draft_for(owner.clone(), Some("plan"), "work", &paths(&["a.rs"]), &[], root).unwrap();
    for late in [
        coordinator.submit_start(&owner, "work", &paths(&["a.rs"]), &[], root, Some(pin)),
        coordinator.submit_extend(&owner, &paths(&["c.rs"]), &[], root, Some(pin)),
        coordinator.submit_draft(&owner, Some("plan"), root, Some(pin)),
    ] {
        assert_eq!(late.unwrap_err().kind, ErrorKind::Retry);
    }
    assert!(fixture.work(&owner).is_none());
}

#[test]
fn a_waited_draft_is_granted_from_the_queue_and_from_a_refused_expansion() {
    let (owner, holder) = (identity("owner"), identity("holder"));
    for active in [false, true] {
        let fixture = fixture(1, &[(&owner, 0, 519), (&holder, 0, 520)]);
        fixture.hold(&holder, &["b.rs"]);
        if active {
            fixture.hold(&owner, &["a.rs"]);
        }
        let (coordinator, root) = (&fixture.coordinator, &fixture.roots[0]);
        coordinator.draft_for(owner.clone(), Some("plan"), "plan", &paths(&["a.rs", "b.rs"]), &[], root).unwrap();
        // Queueing consumes the draft. A refused expansion keeps it for the retry.
        let (process, draft_kept) = (other_process(&fixture, 104.0), active);
        fixture.clock.at(104.0, move || {
            assert_eq!(process.store().unwrap().draft_named("plan").unwrap().is_some(), draft_kept);
        });
        fixture.done_at(105.0, &holder);

        let outcome = coordinator
            .acquire(&owner, Some(300), |pin| coordinator.submit_draft(&owner, Some("plan"), root, pin))
            .unwrap();

        assert_eq!((outcome.kind, outcome.paths), (OutcomeKind::Ready, vec!["a.rs".to_owned(), "b.rs".to_owned()]));
        assert_eq!(fixture.now(), 105.0);
        assert!(fixture.store().draft_named("plan").unwrap().is_none());
        assert_eq!(fixture.work(&owner).unwrap().label, "plan");
    }
}
