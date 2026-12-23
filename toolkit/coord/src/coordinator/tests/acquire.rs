//! `--wait`: what each blocked submission waits for, and what it returns.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, atomic::AtomicUsize},
};

use super::{
    Coordinator, FakeClock, StaticInventory, files, identity,
    performance::{Fixture, fixture},
};
use crate::{
    domain::{ClaimScopes, Deadlock, Identity, Outcome, OutcomeKind, Scope, ScopeKind, WorkState},
    error::{ErrorKind, Result},
    host::path_text,
    state::{PendingExpansion, PublishedExpansion, WorkRow},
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

fn exact(values: &[&str]) -> Vec<Scope> {
    values.iter().map(|path| Scope { path: (*path).to_owned(), kind: ScopeKind::Exact }).collect()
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

    /// The published request of another session's `extend --wait`.
    fn pending(&self, identity: &Identity, since: f64, requested: &[&str]) -> PublishedExpansion {
        let claims = vec![self.claim_scopes(requested)];
        self.store().publish_expansion(&PendingExpansion { identity: identity.clone(), since, claims }).unwrap()
    }

    fn claim_scopes(&self, held: &[&str]) -> ClaimScopes {
        ClaimScopes { repo_root: path_text(&self.roots[0]).unwrap(), scopes: exact(held) }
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
fn only_the_latest_of_two_sessions_that_wait_on_each_other_gives_up() {
    let (owner, peer) = (identity("owner"), identity("peer"));
    let fixture = fixture(1, &[(&owner, 0, 530), (&peer, 0, 531)]);
    fixture.hold(&peer, &["b.rs"]);
    fixture.hold(&owner, &["a.rs", "own.rs"]);
    let before = fixture.work(&owner);

    // The peer waits only since after this command started, so the peer is the one to give up.
    let later = fixture.pending(&peer, 101.0, &["a.rs", "b.rs"]);
    let outcome = fixture.extend_waiting(&owner, &["b.rs"], 30).unwrap();
    assert_eq!((outcome.kind, outcome.deadlock, fixture.now()), (OutcomeKind::Active, None, 130.0));
    drop(later);

    let _earlier = fixture.pending(&peer, 90.0, &["a.rs", "b.rs"]);
    let outcome = fixture.extend_waiting(&owner, &["b.rs"], 30).unwrap();
    assert_eq!((outcome.kind, outcome.code, fixture.now()), (OutcomeKind::Active, 3, 130.0));
    assert!(outcome.detail.starts_with("update-blocked:"), "{}", outcome.detail);
    let deadlock = Deadlock {
        waiters: vec!["codex/peer".to_owned()],
        held: vec![fixture.claim_scopes(&["a.rs"])],
        uncommitted: Vec::new(),
        whole_claim: false,
    };
    assert_eq!(outcome.deadlock.as_deref(), Some(&deadlock));
    assert_eq!(fixture.work(&owner), before);
    assert_eq!(fixture.store().pending_expansions().unwrap().len(), 1, "the ended command left its request");
}

#[test]
fn a_deadlock_that_forms_during_the_wait_ends_it() {
    let (owner, peer, late) = (identity("owner"), identity("peer"), identity("late"));
    let fixture = fixture(1, &[(&owner, 0, 532), (&peer, 0, 533), (&late, 0, 534)]);
    fixture.hold(&peer, &["b.rs"]);
    fixture.hold(&owner, &["a.rs"]);
    // Work that queues for both paths blocks the expansion and is blocked by its holder.
    let (process, root) = (other_process(&fixture, 105.0), fixture.roots[0].clone());
    fixture.clock.at(105.0, move || {
        let outcome = process.start_for(late, "late", &paths(&["a.rs", "b.rs"]), &[], &root).unwrap();
        assert_eq!(outcome.kind, OutcomeKind::Blocked);
    });

    let outcome = fixture.extend_waiting(&owner, &["b.rs"], 30).unwrap();

    assert_eq!((outcome.kind, fixture.now()), (OutcomeKind::Active, 105.0));
    let deadlock = outcome.deadlock.unwrap();
    assert_eq!((deadlock.waiters, deadlock.whole_claim), (vec!["codex/late".to_owned()], true));
}

#[test]
fn a_deadlock_is_found_through_other_sessions_and_through_released_dirt() {
    let (owner, second, third) = (identity("owner"), identity("second"), identity("third"));
    let fixture = fixture(1, &[(&owner, 0, 535), (&second, 0, 536), (&third, 0, 537)]);
    let root = &fixture.roots[0];
    fixture.hold(&owner, &["a.rs", "old.rs"]);
    fixture.hold(&second, &["b.rs"]);
    fixture.hold(&third, &["c.rs"]);
    fs::write(root.join("old.rs"), "uncommitted\n").unwrap();
    fixture.coordinator.release_for(&owner, &paths(&["old.rs"]), root).unwrap();
    let blocked = |timeout| {
        let started = fixture.now();
        let outcome = fixture.extend_waiting(&owner, &["b.rs"], timeout).unwrap();
        assert_eq!(outcome.kind, OutcomeKind::Active);
        (outcome.deadlock.map(|deadlock| *deadlock), fixture.now() - started)
    };

    // `second` waits for `third`, which can still finish on its own.
    let _second = fixture.pending(&second, 90.0, &["b.rs", "c.rs"]);
    assert_eq!(blocked(5), (None, 5.0));

    let expected = |held: &[&str], uncommitted: &[&str], whole_claim| {
        let root = path_text(root).unwrap();
        Some(Deadlock {
            waiters: vec!["codex/third".to_owned()],
            held: if held.is_empty() { Vec::new() } else { vec![fixture.claim_scopes(held)] },
            uncommitted: uncommitted.iter().map(|path| (root.clone(), (*path).to_owned())).collect(),
            whole_claim,
        })
    };
    let third_waits = fixture.pending(&third, 91.0, &["a.rs", "c.rs"]);
    assert_eq!(blocked(5), (expected(&["a.rs"], &[], true), 0.0));
    drop(third_waits);
    let _third = fixture.pending(&third, 91.0, &["c.rs", "old.rs"]);
    assert_eq!(blocked(5), (expected(&[], &["old.rs"], false), 0.0));
}

#[test]
fn a_deadlocked_bundle_names_only_the_scopes_that_the_peer_waits_for() {
    let (owner, peer) = (identity("owner"), identity("peer"));
    let fixture = fixture(2, &[(&owner, 0, 540), (&peer, 1, 541)]);
    let (coordinator, roots) = (&fixture.coordinator, &fixture.roots);
    let held = files(roots, &["a.rs", "a.rs"]);
    coordinator.start_bundle_for(owner.clone(), "bundle", &held, &[], &roots[0]).unwrap();
    coordinator.start_for(peer.clone(), "peer", &paths(&["b.rs"]), &[], &roots[1]).unwrap();
    let wanted = ClaimScopes { repo_root: path_text(&roots[1]).unwrap(), scopes: exact(&["a.rs"]) };
    let request = PendingExpansion { identity: peer, since: 90.0, claims: vec![wanted.clone()] };
    let _pending = fixture.store().publish_expansion(&request).unwrap();

    let mut requested = held;
    requested.push(roots[1].join("b.rs"));
    let outcome = coordinator
        .acquire(&owner, Some(30), |pin| coordinator.submit_bundle(&owner, "bundle", &requested, &[], &roots[0], pin))
        .unwrap();

    assert_eq!((outcome.kind, fixture.now()), (OutcomeKind::Active, 100.0));
    let deadlock = outcome.deadlock.unwrap();
    assert_eq!((deadlock.held, deadlock.whole_claim), (vec![wanted], false));
}

#[test]
fn ready_reports_all_recorded_stale_dirt_after_another_process_promoted_the_row() {
    let (holder, waiter) = (identity("holder"), identity("waiter"));
    for wait in [None, Some(300)] {
        let fixture = fixture(1, &[(&holder, 0, 538), (&waiter, 0, 539)]);
        let (coordinator, root) = (&fixture.coordinator, &fixture.roots[0]);
        for arguments in [
            &["add", "gone.rs"][..],
            &["-c", "user.name=test", "-c", "user.email=test@example.com", "commit", "--quiet", "--message", "add"],
        ] {
            fs::write(root.join("gone.rs"), "committed\n").unwrap();
            assert!(Command::new("git").args(arguments).current_dir(root).status().unwrap().success());
        }
        fs::remove_file(root.join("gone.rs")).unwrap();
        fs::write(root.join("dirty.rs"), "someone else\n").unwrap();
        let requested = paths(&["dirty.rs", "gone.rs"]);
        let start = |wait| {
            coordinator
                .acquire(&waiter, wait, |pin| coordinator.submit_start(&waiter, "work", &requested, &[], root, pin))
                .unwrap()
        };
        assert_eq!(start(None).kind, OutcomeKind::Unknown);
        let waker = other_process(&fixture, 100.0 + DIRT_HOLD_SECONDS);
        assert_eq!(waker.wait_for_repo(&waiter, root, 1, 0.1, true).unwrap().kind, OutcomeKind::Ready);

        let ready = start(wait);

        assert_eq!((ready.kind, ready.detail.as_str()), (OutcomeKind::Ready, "stale-dirt:dirty.rs,gone.rs"));
        // The machine contract of `ai-coord baseline` lists only paths that have a blob.
        let baselines = coordinator.baselines_for(&waiter, root).unwrap();
        assert_eq!(baselines.iter().map(|row| row.path.as_str()).collect::<Vec<_>>(), ["dirty.rs"]);
    }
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
fn a_peer_that_keeps_retrying_does_not_speed_up_a_blocked_expansion() {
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
