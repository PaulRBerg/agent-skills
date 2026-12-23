//! `who`: one state per claimant, the detail words, and the exit codes.

use std::{fs, path::PathBuf, sync::atomic::Ordering};

use super::{
    files, identity, idle_since,
    performance::{Fixture, fixture},
};
use crate::{
    domain::Identity,
    host::{git_blob_hashes, path_text},
};

fn paths(values: &[&str]) -> Vec<PathBuf> {
    values.iter().map(PathBuf::from).collect()
}

impl Fixture {
    fn claim(&self, identity: &Identity, files: &[&str], recursive: &[&str]) {
        let label = format!("{} work", identity.session_id);
        self.coordinator.start_for(identity.clone(), &label, &paths(files), &paths(recursive), &self.roots[0]).unwrap();
    }

    fn write(&self, path: &str) {
        let path = self.roots[0].join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "content\n").unwrap();
    }

    /// The rows without the header, and the exit code.
    fn who(&self, identity: &Identity, targets: &[&str]) -> (Vec<String>, u8) {
        let report = self.coordinator.who_for(identity, &paths(targets), &self.roots[0]).unwrap();
        let text = report.render();
        let mut lines = text.lines().map(str::to_owned);
        assert_eq!(lines.next().as_deref(), Some("PATH\tSTATE\tHOLDER\tLABEL\tDETAIL"));
        (lines.collect(), report.code())
    }
}

#[test]
fn own_claims_and_own_residual_dirt_are_mine() {
    let own = identity("own");
    let fixture = fixture(1, &[(&own, 0, 600)]);
    fixture.store().set_session_callsign(&own, "🦊 Own").unwrap();
    fixture.claim(&own, &["left.rs"], &["src"]);
    fixture.write("left.rs");
    fixture.write("src/a.rs");
    fixture.coordinator.release_for(&own, &paths(&["left.rs"]), &fixture.roots[0]).unwrap();

    assert_eq!(
        fixture.who(&own, &["src/b.rs", "src/a.rs", "left.rs"]),
        (
            vec![
                "src/b.rs\tmine\t🦊 Own\town work\tscope=src recursive".to_owned(),
                "src/a.rs\tmine\t🦊 Own\town work\tscope=src recursive dirty".to_owned(),
                "left.rs\tmine\t🦊 Own\t\tdirty".to_owned(),
            ],
            0
        )
    );
}

#[test]
fn a_peer_claim_is_held_and_reports_the_yield_evidence() {
    let (own, peer) = (identity("own"), identity("peer"));
    let fixture = fixture(1, &[(&own, 0, 601), (&peer, 0, 602)]);
    fixture.claim(&peer, &["clean.rs", "dirty.rs"], &[]);
    fixture.write("dirty.rs");

    assert_eq!(
        fixture.who(&own, &["clean.rs", "dirty.rs"]),
        (
            vec![
                "clean.rs\theld\tcodex/peer\tpeer work\tuntouched".to_owned(),
                "dirty.rs\theld\tcodex/peer\tpeer work\tdirty".to_owned(),
            ],
            3
        )
    );

    fixture.clock.set(1_000.0);
    idle_since(&mut fixture.store(), &peer, &fixture.roots[0], 602, 1_000.0 - 420.0);
    assert_eq!(fixture.who(&own, &["clean.rs"]).0, ["clean.rs\theld\tcodex/peer\tpeer work\tuntouched idle=7m"]);
}

#[test]
fn a_queued_claim_blocks_only_other_sessions() {
    let (own, peer, holder) = (identity("own"), identity("peer"), identity("holder"));
    let fixture = fixture(2, &[(&own, 0, 603), (&peer, 0, 604), (&holder, 1, 605)]);
    let bundle = files(&fixture.roots, &["a.rs", "held.rs"]);
    fixture.coordinator.start_for(holder, "holder", &paths(&["held.rs"]), &[], &fixture.roots[1]).unwrap();
    fixture.coordinator.start_bundle_for(peer.clone(), "both", &bundle, &[], &fixture.roots[0]).unwrap();
    let row = "a.rs\tqueued\tcodex/peer\tboth\tbundle".to_owned();

    assert_eq!(fixture.who(&own, &["a.rs"]), (vec![row.clone()], 3));
    assert_eq!(fixture.who(&peer, &["a.rs"]), (vec![row], 0));
}

#[test]
fn a_waiter_behind_an_own_claim_does_not_block() {
    let (own, peer) = (identity("own"), identity("peer"));
    let fixture = fixture(1, &[(&own, 0, 617), (&peer, 0, 618)]);
    fixture.claim(&own, &["src/a.rs"], &[]);
    fixture.claim(&peer, &["src/a.rs"], &[]);
    fixture.write("src/a.rs");
    let rows = vec![
        "src/a.rs\tmine\tcodex/own\town work\tdirty".to_owned(),
        "src/a.rs\tqueued\tcodex/peer\tpeer work\tdirty".to_owned(),
    ];

    assert_eq!(fixture.who(&own, &["src/a.rs"]), (rows.clone(), 0));
    assert_eq!(fixture.who(&own, &["src"]), (rows, 0));

    // The waiter also wants a path beneath the directory that the own claim does not cover.
    fixture.coordinator.extend_for(&peer, &paths(&["src/b.rs"]), &[], &fixture.roots[0]).unwrap();
    assert_eq!(fixture.who(&own, &["src/a.rs"]).1, 0);
    assert_eq!(fixture.who(&own, &["src"]).1, 3);
}

#[test]
fn residual_dirt_names_its_owner_until_a_later_commit_supersedes_it() {
    let (own, peer) = (identity("own"), identity("peer"));
    let fixture = fixture(1, &[(&own, 0, 606), (&peer, 0, 607)]);
    fixture.claim(&peer, &["left.rs"], &[]);
    fixture.write("left.rs");
    fixture.coordinator.done_for(&peer, &fixture.roots[0]).unwrap();
    // Settled residual dirt still blocks, so it is not reported as stale.
    fixture.clock.set(300.0);

    assert_eq!(fixture.who(&own, &["left.rs"]), (vec!["left.rs\tresidual\tcodex/peer\t\t".to_owned()], 3));

    super::commit_index_only(&fixture.roots[0], "left.rs", "committed\n", 200_000_000);
    assert_eq!(fixture.who(&own, &["left.rs"]), (vec!["left.rs\tstale-dirt\t\t\t".to_owned()], 0));
}

#[test]
fn unattributed_dirt_settles_into_stale_dirt_and_benign_dirt_never_holds() {
    let own = identity("own");
    let fixture = fixture(1, &[(&own, 0, 608)]);
    fixture.write("dirty.rs");
    fixture.write("churn.toml");
    fs::create_dir(fixture.roots[0].join(".agents")).unwrap();
    fs::write(fixture.roots[0].join(".agents/coord.toml"), "[dirt]\nbenign = [\"churn.toml\"]\n").unwrap();

    let settling = |seconds: u64| (vec![format!("dirty.rs\tsettling\t\t\tsettles-in={seconds}s")], 3);
    assert_eq!(fixture.who(&own, &["dirty.rs"]), settling(90));
    assert_eq!(fixture.who(&own, &["churn.toml"]), (vec!["churn.toml\tstale-dirt\t\t\t".to_owned()], 0));
    // The first `who` recorded the observation that starts the hold.
    fixture.clock.set(140.0);
    assert_eq!(fixture.who(&own, &["dirty.rs"]), settling(50));
    fixture.clock.set(190.0);
    assert_eq!(fixture.who(&own, &["dirty.rs"]), (vec!["dirty.rs\tstale-dirt\t\t\t".to_owned()], 0));
}

#[test]
fn an_unclaimed_clean_path_is_free_and_who_claims_nothing() {
    let own = identity("own");
    let fixture = fixture(1, &[(&own, 0, 609)]);

    assert_eq!(fixture.who(&own, &["new/missing.rs"]), (vec!["new/missing.rs\tfree\t\t\t".to_owned()], 0));
    assert!(fixture.store().works().unwrap().is_empty());
    assert!(fixture.store().drafts().unwrap().is_empty());
}

#[test]
fn a_directory_lists_every_claim_and_unclaimed_dirty_path_beneath_it() {
    let (own, peer) = (identity("own"), identity("peer"));
    let fixture = fixture(1, &[(&own, 0, 610), (&peer, 0, 611)]);
    fixture.claim(&peer, &["src/b.rs", "other.rs"], &["src/deep"]);
    fixture.claim(&own, &["src/a.rs"], &[]);
    for path in ["src/b.rs", "src/c.rs", "other.rs", "outside.rs"] {
        fixture.write(path);
    }

    assert_eq!(
        fixture.who(&own, &["src"]),
        (
            vec![
                "src/a.rs\tmine\tcodex/own\town work\t".to_owned(),
                "src/b.rs\theld\tcodex/peer\tpeer work\tdirty".to_owned(),
                "src/c.rs\tsettling\t\t\tsettles-in=90s".to_owned(),
                "src/deep\theld\tcodex/peer\tpeer work\trecursive untouched".to_owned(),
            ],
            3
        )
    );
    fs::create_dir(fixture.roots[0].join("src/deep")).unwrap();
    assert_eq!(fixture.who(&own, &["src/deep"]).0, ["src/deep\theld\tcodex/peer\tpeer work\trecursive untouched"]);
}

#[test]
fn without_paths_who_lists_claims_and_residual_paths_and_never_exits_3() {
    let (own, peer, waiter) = (identity("own"), identity("peer"), identity("waiter"));
    let fixture = fixture(1, &[(&own, 0, 612), (&peer, 0, 613), (&waiter, 0, 614)]);
    fixture.write("unattributed.rs");
    assert_eq!(fixture.who(&own, &[]), (Vec::new(), 0));

    let root = &fixture.roots[0];
    fixture.write("left.rs");
    let hashes = git_blob_hashes(root, &["left.rs".to_owned()], false);
    fixture.store().record_unclaimed_writes(&waiter, &path_text(root).unwrap(), &hashes, 100.0).unwrap();
    fixture.claim(&peer, &["z.rs"], &["docs"]);
    fixture.claim(&waiter, &["z.rs"], &[]);

    assert_eq!(
        fixture.who(&own, &[]),
        (
            vec![
                "docs\theld\tcodex/peer\tpeer work\trecursive untouched".to_owned(),
                "left.rs\tresidual\tcodex/waiter\t\t".to_owned(),
                "z.rs\theld\tcodex/peer\tpeer work\tuntouched".to_owned(),
                "z.rs\tqueued\tcodex/waiter\twaiter work\t".to_owned(),
            ],
            0
        )
    );
}

#[test]
fn incomplete_coverage_exits_2_before_any_blocker() {
    let (own, peer) = (identity("own"), identity("peer"));
    let fixture = fixture(1, &[(&own, 0, 615), (&peer, 0, 616)]);
    fixture.claim(&peer, &["a.rs"], &[]);
    fixture.store().clear_provider_cache().unwrap();
    fixture.complete.store(false, Ordering::SeqCst);

    let (rows, code) = fixture.who(&own, &["a.rs"]);

    assert_eq!((rows.len(), code), (1, 2));
}
