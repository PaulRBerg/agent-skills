//! `extend` and `release`: amended claim vectors, refusals, and the pinned read-modify-write.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, atomic::AtomicUsize},
};

use super::{
    Coordinator, FakeClock, FakeProbe, InventoryMutation, MutatingInventory, add_session, coordinator_with_coverage,
    files, fixture, identity, repos,
};
use crate::{
    domain::{Identity, OutcomeKind, ProcessLiveness, WorkState},
    error::ErrorKind,
    host::git_blob_hashes,
    state::{Store, WorkRow},
};

fn paths(values: &[&str]) -> Vec<PathBuf> {
    values.iter().map(PathBuf::from).collect()
}

fn work(coordinator: &Coordinator, identity: &Identity) -> WorkRow {
    coordinator.store().unwrap().work(identity).unwrap().unwrap()
}

/// Held scopes of one claim, with a trailing `/` on each recursive scope.
fn held(work: &WorkRow, root: &Path) -> Vec<String> {
    let claim = work.claim(root.to_str().unwrap()).unwrap();
    claim
        .scopes
        .iter()
        .map(|scope| if scope.is_recursive() { format!("{}/", scope.path) } else { scope.path.clone() })
        .collect()
}

#[test]
fn extend_adds_one_path_and_keeps_the_label_baselines_and_submission_age() {
    let owner = identity("owner");
    let (_temp, roots, coordinator) = fixture(1, &[(&owner, 0, 10)]);
    let root = &roots[0];
    let repo_root = root.to_str().unwrap();
    fs::write(root.join("a.rs"), "pre-existing\n").unwrap();
    let hashes = git_blob_hashes(root, &["a.rs".to_owned()], false);
    coordinator.store().unwrap().observe_dirt(repo_root, &hashes, 0.0).unwrap();
    coordinator.start_for(owner.clone(), "label", &paths(&["a.rs"]), &[], root).unwrap();
    let before = work(&coordinator, &owner);
    let baselines = coordinator.baselines_for(&owner, root).unwrap();
    assert_eq!(baselines.len(), 1);

    fs::create_dir(root.join("src")).unwrap();
    let outcome = coordinator.extend_for(&owner, &paths(&["b.rs"]), &[], &root.join("src")).unwrap();

    assert_eq!((outcome.kind, outcome.code), (OutcomeKind::Ready, 0));
    assert_eq!(outcome.paths, ["a.rs", "src/b.rs"]);
    assert_eq!(outcome.dropped, None);
    let after = work(&coordinator, &owner);
    assert_eq!(held(&after, root), ["a.rs", "src/b.rs"]);
    assert_eq!((after.id, &after.label, after.submitted_at), (before.id, &before.label, before.submitted_at));
    assert_eq!(coordinator.baselines_for(&owner, root).unwrap(), baselines);
}

#[test]
fn extend_skips_covered_paths_and_collapses_under_a_new_recursive_scope() {
    let owner = identity("owner");
    let (_temp, roots, coordinator) = fixture(1, &[(&owner, 0, 11)]);
    let root = &roots[0];
    coordinator.start_for(owner.clone(), "work", &paths(&["src/a.rs", "z.rs"]), &paths(&["docs"]), root).unwrap();
    let before = work(&coordinator, &owner);

    let unchanged = coordinator.extend_for(&owner, &paths(&["docs/guide.md", "z.rs"]), &[], root).unwrap();
    assert_eq!(unchanged.kind, OutcomeKind::Ready);
    assert_eq!(work(&coordinator, &owner), before);

    coordinator.extend_for(&owner, &paths(&["src/new.rs"]), &paths(&["src"]), root).unwrap();
    assert_eq!(held(&work(&coordinator, &owner), root), ["docs/", "src/", "z.rs"]);
}

#[test]
fn extend_blocked_by_a_peer_leaves_the_old_claim_intact() {
    let owner = identity("owner");
    let peer = identity("peer");
    let (_temp, roots, coordinator) = fixture(1, &[(&owner, 0, 12), (&peer, 0, 13)]);
    coordinator.start_for(owner.clone(), "work", &paths(&["a.rs"]), &[], &roots[0]).unwrap();
    coordinator.start_for(peer, "peer", &paths(&["b.rs"]), &[], &roots[0]).unwrap();
    let before = work(&coordinator, &owner);

    let outcome = coordinator.extend_for(&owner, &paths(&["b.rs"]), &[], &roots[0]).unwrap();

    assert_eq!((outcome.kind, outcome.code), (OutcomeKind::Active, 3));
    assert!(outcome.detail.starts_with("update-blocked:"), "{}", outcome.detail);
    assert_eq!(outcome.paths, ["a.rs"]);
    assert_eq!(work(&coordinator, &owner), before);
}

#[test]
fn extend_selects_a_claimed_bundle_root_and_refuses_an_unclaimed_repository() {
    let owner = identity("owner");
    let (_temp, roots, coordinator) = fixture(3, &[(&owner, 0, 14)]);
    let bundle = files(&roots[..2], &["a.rs", "b.rs"]);
    coordinator.start_bundle_for(owner.clone(), "bundle", &bundle, &[], &roots[0]).unwrap();

    coordinator.extend_for(&owner, &[PathBuf::from("near.rs"), roots[1].join("far/x.rs")], &[], &roots[0]).unwrap();
    let extended = work(&coordinator, &owner);
    assert_eq!(held(&extended, &roots[0]), ["a.rs", "near.rs"]);
    assert_eq!(held(&extended, &roots[1]), ["b.rs", "far/x.rs"]);

    let outside = roots[2].join("c.rs");
    let error = coordinator.extend_for(&owner, std::slice::from_ref(&outside), &[], &roots[0]).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Usage);
    for expected in [outside.to_str().unwrap(), roots[2].to_str().unwrap(), "ai-coord bundle start"] {
        assert!(error.message.contains(expected), "{error}");
    }
    assert_eq!(work(&coordinator, &owner), extended);
}

#[test]
fn amendments_without_submitted_work_point_at_start() {
    let owner = identity("owner");
    let (_temp, roots, coordinator) = fixture(1, &[(&owner, 0, 15)]);
    for error in [
        coordinator.extend_for(&owner, &paths(&["a.rs"]), &[], &roots[0]).unwrap_err(),
        coordinator.release_for(&owner, &paths(&["a.rs"]), &roots[0]).unwrap_err(),
    ] {
        assert_eq!(error.kind, ErrorKind::Operational);
        assert!(error.message.contains("no active or queued work"), "{error}");
        assert!(error.message.contains("ai-coord start LABEL PATH..."), "{error}");
    }
}

#[test]
fn an_amendment_fails_with_a_retry_error_when_the_work_row_changed() {
    let owner = identity("owner");
    let (temp, roots) = repos(1);
    let mut store = Store::open(temp.path().join("state.db")).unwrap();
    let probe = Arc::new(FakeProbe::default());
    add_session(&mut store, &owner, &roots[0], 16, 1.0);
    probe.set(16, ProcessLiveness::Alive);
    let steady = coordinator_with_coverage(store, probe.clone(), Arc::new(AtomicUsize::new(0)), true);
    steady.start_for(owner.clone(), "work", &paths(&["a.rs", "b.rs"]), &[], &roots[0]).unwrap();
    let racing = Coordinator::with_components(
        steady.store().unwrap(),
        Box::new(MutatingInventory {
            identity: owner.clone(),
            mutation: InventoryMutation::ReviseEveryTime,
            refreshes: 0,
        }),
        probe,
        Arc::new(FakeClock::new(100.0)),
    );

    let extended = racing.extend_for(&owner, &paths(&["c.rs"]), &[], &roots[0]).unwrap_err();
    let released = racing.release_for(&owner, &paths(&["a.rs"]), &roots[0]).unwrap_err();

    assert_eq!((extended.kind, released.kind), (ErrorKind::Retry, ErrorKind::Retry));
    assert_eq!(held(&work(&racing, &owner), &roots[0]), ["a.rs", "b.rs"]);
}

#[test]
fn queued_work_gets_a_new_age_from_extend_and_keeps_its_age_through_release() {
    let holder = identity("holder");
    let waiter = identity("waiter");
    let (_temp, roots, coordinator) = fixture(1, &[(&holder, 0, 17), (&waiter, 0, 18)]);
    coordinator.start_for(holder, "holder", &paths(&["shared.rs"]), &[], &roots[0]).unwrap();
    coordinator.start_for(waiter.clone(), "waiter", &paths(&["shared.rs"]), &[], &roots[0]).unwrap();
    let submitted = work(&coordinator, &waiter).submitted_at;

    let extended = coordinator.extend_for(&waiter, &paths(&["b.rs", "c.rs"]), &[], &roots[0]).unwrap();
    assert_eq!(extended.kind, OutcomeKind::Blocked);
    let expanded = work(&coordinator, &waiter);
    assert!(expanded.submitted_at > submitted);

    let released = coordinator.release_for(&waiter, &paths(&["b.rs"]), &roots[0]).unwrap();
    assert_eq!(released.kind, OutcomeKind::Blocked);
    assert_eq!(released.dropped.unwrap().claims[0].scopes[0].path, "b.rs");
    let narrowed = work(&coordinator, &waiter);
    assert_eq!(held(&narrowed, &roots[0]), ["c.rs", "shared.rs"]);
    assert_eq!((narrowed.state, narrowed.submitted_at), (WorkState::Queued, expanded.submitted_at));
}

#[test]
fn release_gives_back_an_exact_path_and_everything_beneath_a_directory() {
    let owner = identity("owner");
    let (_temp, roots, coordinator) = fixture(1, &[(&owner, 0, 19)]);
    let root = &roots[0];
    let exact = paths(&["gone.rs", "keep.rs", "src/a.rs", "srcs.rs"]);
    coordinator.start_for(owner.clone(), "work", &exact, &paths(&["src/deep"]), root).unwrap();

    let outcome = coordinator.release_for(&owner, &paths(&["gone.rs"]), root).unwrap();
    assert_eq!(outcome.kind, OutcomeKind::Ready);
    assert_eq!(outcome.paths, ["keep.rs", "src/a.rs", "src/deep", "srcs.rs"]);

    coordinator.release_for(&owner, &paths(&["src"]), root).unwrap();
    assert_eq!(held(&work(&coordinator, &owner), root), ["keep.rs", "srcs.rs"]);
}

#[test]
fn refused_releases_give_nothing_back() {
    let owner = identity("owner");
    let (_temp, roots, coordinator) = fixture(1, &[(&owner, 0, 20)]);
    let exact = paths(&["a.rs", "docs/index.md"]);
    coordinator.start_for(owner.clone(), "work", &exact, &paths(&["docs"]), &roots[0]).unwrap();
    let before = work(&coordinator, &owner);

    for (requested, expected) in [
        (&["a.rs", "other.rs"][..], "other.rs matches no held scope; list the held scopes with ai-coord scope"),
        (&["a.rs", "docs/guide.md"], "docs/guide.md is inside the held recursive scope docs"),
        // Held redundantly: the recursive scope would keep protecting it.
        (&["docs/index.md"], "a recursive scope is never split, so re-run ai-coord start with narrower scopes"),
        (&["."], "finish the work with ai-coord done"),
    ] {
        let error = coordinator.release_for(&owner, &paths(requested), &roots[0]).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Usage, "{error}");
        assert!(error.message.contains(expected), "{error}");
        assert_eq!(work(&coordinator, &owner), before);
    }
}

#[test]
fn release_wakes_an_overlapping_waiter() {
    let owner = identity("owner");
    let waiter = identity("waiter");
    let (_temp, roots, coordinator) = fixture(1, &[(&owner, 0, 21), (&waiter, 0, 22)]);
    coordinator.start_for(owner.clone(), "work", &paths(&["a.rs", "b.rs"]), &[], &roots[0]).unwrap();
    coordinator.start_for(waiter.clone(), "waiter", &paths(&["b.rs"]), &[], &roots[0]).unwrap();

    coordinator.release_for(&owner, &paths(&["b.rs"]), &roots[0]).unwrap();

    let inbox = coordinator.store().unwrap().inbox(&waiter, true).unwrap();
    assert_eq!(inbox.len(), 1);
    assert!(inbox[0].text.contains("your queued work may now be ready"), "{}", inbox[0].text);
}

#[test]
fn release_drops_a_bundle_to_one_claim_that_done_still_finishes() {
    let owner = identity("owner");
    let (_temp, roots, coordinator) = fixture(2, &[(&owner, 0, 23)]);
    coordinator.start_bundle_for(owner.clone(), "bundle", &files(&roots, &["a.rs", "b.rs"]), &[], &roots[0]).unwrap();

    let outcome = coordinator.release_for(&owner, std::slice::from_ref(&roots[1]), &roots[0]).unwrap();

    assert_eq!(outcome.kind, OutcomeKind::Ready);
    assert_eq!(outcome.paths, ["a.rs"]);
    let remaining = work(&coordinator, &owner);
    assert_eq!(remaining.claims.len(), 1);
    assert_eq!(held(&remaining, &roots[0]), ["a.rs"]);
    assert_eq!(coordinator.done_for(&owner, &roots[0]).unwrap().detail, "released");
    assert!(coordinator.store().unwrap().work(&owner).unwrap().is_none());
}

#[test]
fn one_claim_work_amends_a_path_inside_a_nested_repository_from_the_claimed_root() {
    let owner = identity("owner");
    let (_temp, roots, coordinator) = fixture(1, &[(&owner, 0, 24)]);
    let root = &roots[0];
    let nested = root.join("nested");
    fs::create_dir(&nested).unwrap();
    assert!(Command::new("git").args(["init", "-q"]).current_dir(&nested).status().unwrap().success());
    coordinator.start_for(owner.clone(), "work", &paths(&["a.rs", "nested/x.rs"]), &[], root).unwrap();

    coordinator.extend_for(&owner, &paths(&["nested/y.rs"]), &[], root).unwrap();
    coordinator.release_for(&owner, &paths(&["nested/x.rs"]), root).unwrap();
    let amended = work(&coordinator, &owner);
    assert_eq!(held(&amended, root), ["a.rs", "nested/y.rs"]);

    // The nested repository itself is unclaimed, so its own paths stay out of reach from there.
    let extended = coordinator.extend_for(&owner, &paths(&["z.rs"]), &[], &nested).unwrap_err();
    let released = coordinator.release_for(&owner, &paths(&["y.rs"]), &nested).unwrap_err();
    assert_eq!((extended.kind, released.kind), (ErrorKind::Usage, ErrorKind::Usage));
    assert_eq!(work(&coordinator, &owner), amended);
}
