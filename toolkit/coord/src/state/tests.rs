use std::{
    collections::HashSet,
    sync::{Arc, Barrier},
    thread,
};

use rusqlite::Connection;
use tempfile::tempdir;

use crate::domain::{
    Client, FindingKind, FindingState, Identity, ProcessFingerprint, Scope, ScopeKind, SessionState, WorkState,
};

use super::{
    BaselineRow, DraftClaimUpdate, DraftOwner, EndedObservation, FindingAdd, FindingCounts, FindingPathObservation,
    FindingResolution, MAX_INBOX_MESSAGES, ProviderCacheRow, SCHEMA_VERSION, SessionUpdate, Store, WorkClaimUpdate,
    WorkUpdate,
};

fn identity(client: Client, session_id: &str) -> Identity {
    Identity { client, session_id: session_id.to_owned() }
}

fn session_update(identity: &Identity, current: f64) -> SessionUpdate {
    SessionUpdate {
        identity: identity.clone(),
        cwd: "/repo".to_owned(),
        repo_root: Some("/repo".to_owned()),
        state: SessionState::Working,
        source: "test".to_owned(),
        name: None,
        waiting_for: None,
        permission_mode: None,
        update_permission_mode: false,
        coordination_waived: None,
        fingerprint: Some(ProcessFingerprint { pid: 42, start_token: Some("boot:42".to_owned()) }),
        transcript_path: None,
        started_at: None,
        current,
    }
}

fn work_update(identity: &Identity) -> WorkUpdate {
    WorkUpdate {
        identity: identity.clone(),
        label: "state work".to_owned(),
        state: WorkState::Active,
        blocked_reason: None,
        claims: vec![WorkClaimUpdate {
            repo_root: "/repo".to_owned(),
            blocked_reason: None,
            scopes: vec![Scope { path: "src/state".to_owned(), kind: ScopeKind::Recursive }],
            baselines: Some(vec![BaselineRow { path: "src/state/mod.rs".to_owned(), oid: "old-oid".to_owned() }]),
        }],
        submitted_at: Some(1.0),
        updated_at: 1.0,
        expected_revision: None,
    }
}

fn work_claim(repo_root: &str, path: &str, oid: &str) -> WorkClaimUpdate {
    WorkClaimUpdate {
        repo_root: repo_root.to_owned(),
        blocked_reason: None,
        scopes: vec![Scope { path: path.to_owned(), kind: ScopeKind::Exact }],
        baselines: Some(vec![BaselineRow { path: path.to_owned(), oid: oid.to_owned() }]),
    }
}

fn save_work(store: &mut Store, update: &WorkUpdate) -> crate::error::Result<i64> {
    store.with_work_transaction(|transaction| transaction.save_work(update))
}

#[test]
fn new_store_has_exact_v19_schema_and_runtime_pragmas() {
    let temporary = tempdir().unwrap();
    let path = temporary.path().join("private/state.db");
    let store = Store::open(&path).unwrap();

    let version: i64 = store.connection.pragma_query_value(None, "user_version", |row| row.get(0)).unwrap();
    let foreign_keys: i64 = store.connection.pragma_query_value(None, "foreign_keys", |row| row.get(0)).unwrap();
    let journal_mode: String = store.connection.pragma_query_value(None, "journal_mode", |row| row.get(0)).unwrap();
    let synchronous: i64 = store.connection.pragma_query_value(None, "synchronous", |row| row.get(0)).unwrap();
    let session_columns = table_columns(&store.connection, "sessions");
    let work_columns = table_columns(&store.connection, "work_items");
    let claim_columns = table_columns(&store.connection, "work_claims");
    let scope_columns = table_columns(&store.connection, "work_scopes");
    let baseline_columns = table_columns(&store.connection, "work_baselines");
    let draft_columns = table_columns(&store.connection, "drafts");
    let draft_claim_columns = table_columns(&store.connection, "draft_claims");
    let draft_scope_columns = table_columns(&store.connection, "draft_scopes");
    let tables = table_names(&store.connection);

    assert_eq!(version, SCHEMA_VERSION);
    assert_eq!(foreign_keys, 1);
    assert_eq!(journal_mode, "wal");
    assert_eq!(synchronous, 1);
    assert!(session_columns.is_superset(&HashSet::from([
        "callsign_key".to_owned(),
        "process_start_token".to_owned(),
        "coordination_waived".to_owned(),
        "transcript_path".to_owned(),
        "revision".to_owned(),
    ])));
    assert_eq!(
        work_columns,
        HashSet::from([
            "id".to_owned(),
            "client".to_owned(),
            "session_id".to_owned(),
            "label".to_owned(),
            "state".to_owned(),
            "blocked_reason".to_owned(),
            "submitted_at".to_owned(),
            "updated_at".to_owned(),
            "revision".to_owned(),
        ])
    );
    assert_eq!(
        claim_columns,
        HashSet::from(["id".to_owned(), "work_id".to_owned(), "repo_root".to_owned(), "blocked_reason".to_owned(),])
    );
    assert_eq!(scope_columns, HashSet::from(["claim_id".to_owned(), "path".to_owned(), "kind".to_owned()]));
    assert_eq!(baseline_columns, HashSet::from(["claim_id".to_owned(), "path".to_owned(), "oid".to_owned()]));
    assert_eq!(
        draft_columns,
        HashSet::from([
            "id".to_owned(),
            "name".to_owned(),
            "owner_client".to_owned(),
            "owner_session_id".to_owned(),
            "label".to_owned(),
            "created_at".to_owned(),
            "updated_at".to_owned(),
        ])
    );
    assert_eq!(draft_claim_columns, HashSet::from(["id".to_owned(), "draft_id".to_owned(), "repo_root".to_owned()]));
    assert_eq!(draft_scope_columns, HashSet::from(["claim_id".to_owned(), "path".to_owned(), "kind".to_owned()]));
    assert_eq!(
        foreign_key_targets(&store.connection, "drafts"),
        HashSet::from([
            ("owner_client".to_owned(), "sessions".to_owned(), "client".to_owned(), "CASCADE".to_owned()),
            ("owner_session_id".to_owned(), "sessions".to_owned(), "session_id".to_owned(), "CASCADE".to_owned()),
        ])
    );
    assert_eq!(
        foreign_key_targets(&store.connection, "draft_claims"),
        HashSet::from([("draft_id".to_owned(), "drafts".to_owned(), "id".to_owned(), "CASCADE".to_owned())])
    );
    assert_eq!(
        foreign_key_targets(&store.connection, "draft_scopes"),
        HashSet::from([("claim_id".to_owned(), "draft_claims".to_owned(), "id".to_owned(), "CASCADE".to_owned())])
    );
    assert_eq!(
        foreign_key_targets(&store.connection, "work_items"),
        HashSet::from([
            ("client".to_owned(), "sessions".to_owned(), "client".to_owned(), "CASCADE".to_owned()),
            ("session_id".to_owned(), "sessions".to_owned(), "session_id".to_owned(), "CASCADE".to_owned(),),
        ])
    );
    assert_eq!(
        foreign_key_targets(&store.connection, "work_claims"),
        HashSet::from([("work_id".to_owned(), "work_items".to_owned(), "id".to_owned(), "CASCADE".to_owned())])
    );
    assert_eq!(
        foreign_key_targets(&store.connection, "work_scopes"),
        HashSet::from([("claim_id".to_owned(), "work_claims".to_owned(), "id".to_owned(), "CASCADE".to_owned())])
    );
    assert_eq!(
        foreign_key_targets(&store.connection, "work_baselines"),
        HashSet::from([("claim_id".to_owned(), "work_claims".to_owned(), "id".to_owned(), "CASCADE".to_owned())])
    );
    assert!(tables.contains("work_items"));
    assert!(tables.contains("work_claims"));
    assert!(tables.contains("work_scopes"));
    assert!(tables.contains("work_baselines"));
    assert!(tables.contains("drafts"));
    assert!(tables.contains("draft_claims"));
    assert!(tables.contains("draft_scopes"));
    assert!(tables.contains("current_turns"));
    assert!(tables.contains("findings"));
    assert!(tables.contains("recommendations"));
    assert!(foreign_key_targets(&store.connection, "recommendations").is_empty());
    assert_eq!(table_columns(&store.connection, "recommendations").len(), 22);
    assert!(tables.contains("finding_paths"));
    assert!(tables.contains("finding_observations"));
    assert!(tables.contains("finding_sightings"));
    assert!(tables.contains("finding_events"));
    assert!(tables.contains("triage_runs"));
    assert!(tables.contains("finding_claims"));
    assert!(!tables.contains("notes"));
    assert!(!tables.contains("claims"));
    assert!(!tables.contains("claim_paths"));
    assert!(!tables.contains("claim_baselines"));

    let sighting_columns = store
        .connection
        .prepare("PRAGMA table_info(finding_sightings)")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(1))
        .unwrap()
        .collect::<rusqlite::Result<HashSet<_>>>()
        .unwrap();
    assert!(sighting_columns.contains("surfaced_at"));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(path.parent().unwrap().metadata().unwrap().permissions().mode() & 0o777, 0o700);
    }
}

#[cfg(unix)]
#[test]
fn opening_store_does_not_change_an_existing_shared_directory() {
    use std::{fs, os::unix::fs::PermissionsExt};

    let temporary = tempdir().unwrap();
    let shared = temporary.path().join("shared");
    fs::create_dir(&shared).unwrap();
    fs::set_permissions(&shared, fs::Permissions::from_mode(0o755)).unwrap();
    let database = shared.join("state.db");

    Store::open(&database).unwrap();

    assert_eq!(shared.metadata().unwrap().permissions().mode() & 0o777, 0o755);
    assert_eq!(database.metadata().unwrap().permissions().mode() & 0o777, 0o600);
}

#[cfg(unix)]
#[test]
fn freshly_opened_store_sidecar_wal_and_shm_files_are_private() {
    use std::{fs, os::unix::fs::PermissionsExt};

    let temporary = tempdir().unwrap();
    let path = temporary.path().join("state.db");
    let store = Store::open(&path).unwrap();
    // A read query is enough to force SQLite to attach the WAL shared-memory
    // file alongside the already-created -wal file.
    store
        .connection
        .query_row("SELECT value FROM metadata WHERE key = 'generation'", [], |row| row.get::<_, i64>(0))
        .unwrap();

    for suffix in ["", "-wal", "-shm"] {
        let sidecar = temporary.path().join(format!("state.db{suffix}"));
        let Ok(metadata) = fs::metadata(&sidecar) else {
            continue;
        };
        assert_eq!(
            metadata.permissions().mode() & 0o777,
            0o600,
            "{} is not private (mode {:04o})",
            sidecar.display(),
            metadata.permissions().mode() & 0o777
        );
    }
}

#[test]
fn incompatible_schema_is_rejected_without_schema_or_journal_mutation() {
    let temporary = tempdir().unwrap();
    let path = temporary.path().join("state.db");
    let connection = Connection::open(&path).unwrap();
    connection.execute("CREATE TABLE sentinel(value TEXT NOT NULL)", []).unwrap();
    connection.execute("INSERT INTO sentinel VALUES ('preserved')", []).unwrap();
    connection.pragma_update(None, "user_version", 17).unwrap();
    drop(connection);

    let error = Store::open(&path).err().unwrap();
    assert_eq!(
        error.to_string(),
        format!(
            "state schema 17 is incompatible with required schema 19 at {}; \
             close all agents and explicitly replace the ledger before retrying",
            path.display()
        )
    );

    let connection = Connection::open(path).unwrap();
    assert_eq!(connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0)).unwrap(), 17);
    assert_eq!(
        connection.query_row("SELECT value FROM sentinel", [], |row| row.get::<_, String>(0)).unwrap(),
        "preserved"
    );
    assert_eq!(connection.pragma_query_value(None, "journal_mode", |row| row.get::<_, String>(0)).unwrap(), "delete");
}

#[test]
fn initialization_is_concurrency_safe() {
    let temporary = tempdir().unwrap();
    let path = temporary.path().join("state.db");
    let barrier = Arc::new(Barrier::new(8));
    let handles = (0..8)
        .map(|_| {
            let barrier = Arc::clone(&barrier);
            let path = path.clone();
            thread::spawn(move || {
                barrier.wait();
                Store::open(path).unwrap();
            })
        })
        .collect::<Vec<_>>();
    for handle in handles {
        handle.join().unwrap();
    }
    assert_eq!(Store::open(path).unwrap().generation().unwrap(), 0);
}

#[test]
fn prompt_waiver_updates_bump_generation_and_observers_preserve_them() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let owner = identity(Client::Codex, "owner");
    let mut prompt = session_update(&owner, 1.0);
    prompt.coordination_waived = Some(true);
    store.upsert_session(&prompt).unwrap();
    assert!(store.session(&owner).unwrap().unwrap().coordination_waived);

    let generation = store.generation().unwrap();
    let observer = session_update(&owner, 2.0);
    store.upsert_session(&observer).unwrap();
    assert!(store.session(&owner).unwrap().unwrap().coordination_waived);
    assert_eq!(store.generation().unwrap(), generation);

    let mut untagged = session_update(&owner, 3.0);
    untagged.coordination_waived = Some(false);
    store.upsert_session(&untagged).unwrap();
    assert!(!store.session(&owner).unwrap().unwrap().coordination_waived);
    assert_eq!(store.generation().unwrap(), generation + 1);
}

#[test]
fn callsign_reservations_are_machine_unique_and_idempotent() {
    let temporary = tempdir().unwrap();
    let path = temporary.path().join("state.db");
    Store::open(&path).unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let handles = [Client::Codex, Client::Claude]
        .into_iter()
        .enumerate()
        .map(|(index, client)| {
            let barrier = Arc::clone(&barrier);
            let path = path.clone();
            thread::spawn(move || {
                let mut store = Store::open(path).unwrap();
                let identity = identity(client, &format!("session-{index}"));
                store.upsert_session(&session_update(&identity, index as f64)).unwrap();
                barrier.wait();
                store.set_session_callsign(&identity, "✈️ Night Owl").is_ok()
            })
        })
        .collect::<Vec<_>>();
    let outcomes = handles.into_iter().map(|handle| handle.join().unwrap()).collect::<Vec<_>>();
    assert_eq!(outcomes.iter().filter(|outcome| **outcome).count(), 1);

    let mut store = Store::open(path).unwrap();
    let owner = store.sessions().unwrap().into_iter().find(|session| session.callsign.is_some()).unwrap();
    let generation = store.generation().unwrap();
    store.set_session_callsign(&owner.identity, "✈️ Night Owl").unwrap();
    assert_eq!(store.generation().unwrap(), generation);
}

#[test]
fn callsign_keys_use_nfc_and_full_unicode_casefold() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let first = identity(Client::Codex, "first");
    let second = identity(Client::Claude, "second");
    store.upsert_session(&session_update(&first, 1.0)).unwrap();
    store.upsert_session(&session_update(&second, 1.0)).unwrap();

    store.set_session_callsign(&first, "🚀 Café Straße").unwrap();
    let error = store.set_session_callsign(&second, "🚀 Cafe\u{301} STRASSE").unwrap_err();

    assert_eq!(error.to_string(), "callsign is already in use");
}

#[test]
fn stale_ended_observation_cannot_remove_a_refreshed_session() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let owner = identity(Client::Codex, "owner");
    let first = store.upsert_session(&session_update(&owner, 1.0)).unwrap();
    save_work(&mut store, &work_update(&owner)).unwrap();
    store.update_delegate(&owner, "child", Some("explorer"), "active", 1.0).unwrap();
    let generation = store.generation().unwrap();

    let second = store.upsert_session(&session_update(&owner, 2.0)).unwrap();
    assert_eq!(second.revision, first.revision + 1);
    let stale = EndedObservation {
        identity: owner.clone(),
        expected_fingerprint: first.fingerprint,
        expected_revision: first.revision,
    };
    assert!(store.with_work_transaction(|transaction| transaction.reconcile_ended(&[stale])).unwrap().is_empty());
    assert!(store.session(&owner).unwrap().is_some());
    assert!(store.work(&owner).unwrap().is_some());

    let current = EndedObservation {
        identity: owner.clone(),
        expected_fingerprint: second.fingerprint,
        expected_revision: second.revision,
    };
    assert_eq!(
        store.with_work_transaction(|transaction| transaction.reconcile_ended(&[current])).unwrap(),
        std::slice::from_ref(&owner)
    );
    assert!(store.session(&owner).unwrap().is_none());
    assert!(store.work(&owner).unwrap().is_none());
    assert!(store.delegates().unwrap().is_empty());
    assert_eq!(store.generation().unwrap(), generation + 1);
}

#[test]
fn missing_transcript_observation_preserves_the_known_opaque_identity() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let owner = identity(Client::Codex, "owner");
    let mut initial = session_update(&owner, 1.0);
    initial.transcript_path = Some("opaque:first".to_owned());
    let first = store.upsert_session(&initial).unwrap();

    let second = store.upsert_session(&session_update(&owner, 2.0)).unwrap();

    assert_eq!(second.transcript_path.as_deref(), Some("opaque:first"));
    assert_eq!(second.revision, first.revision + 1);
}

#[test]
fn codex_transcript_observations_preserve_work_and_reject_a_stale_end_revision() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let owner = identity(Client::Codex, "owner");
    let peer = identity(Client::Claude, "peer");
    let mut initial = session_update(&owner, 1.0);
    initial.name = Some("old name".to_owned());
    initial.waiting_for = Some("old wait".to_owned());
    initial.coordination_waived = Some(true);
    initial.transcript_path = Some("opaque:first".to_owned());
    let first = store.upsert_session(&initial).unwrap();
    store.upsert_session(&session_update(&peer, 1.0)).unwrap();
    store.set_session_callsign(&owner, "🦀 Old Callsign").unwrap();
    save_work(&mut store, &work_update(&owner)).unwrap();
    store.record_touched(&owner, "/repo", &["src/state/mod.rs".to_owned()], 1.0).unwrap();
    store.update_delegate(&owner, "child", Some("explorer"), "active", 1.0).unwrap();
    store.begin_turn(&owner, Some("turn-old"), 1.0).unwrap();
    store.send_message(&owner, std::slice::from_ref(&peer), "durable message", Some("/repo"), 1.0).unwrap();
    let finding = store
        .add_finding(&FindingAdd {
            repo_root: "/repo".to_owned(),
            summary: "durable finding".to_owned(),
            kind: None,
            paths: Vec::new(),
            head_oid: None,
            observations: Vec::new(),
            author: owner.clone(),
            turn_id: Some("turn-old".to_owned()),
            current: 1.0,
        })
        .unwrap()
        .finding;

    let work = store.work(&owner).unwrap();
    let baselines = store.baselines_in_repo(&owner, "/repo").unwrap();
    let touched = store.touched(&owner, "/repo").unwrap();
    let delegates = store.delegates().unwrap();
    let findings = store.current_turn_findings(&owner).unwrap();
    assert_eq!(findings.len(), 1);
    let mut observation = session_update(&owner, 2.0);
    observation.transcript_path = Some("opaque:fork".to_owned());
    let refreshed = store.upsert_session(&observation).unwrap();

    assert_eq!(refreshed.revision, first.revision + 1);
    assert_eq!(refreshed.transcript_path.as_deref(), Some("opaque:first"));
    assert_eq!(refreshed.started_at, 1.0);
    assert_eq!(refreshed.callsign.as_deref(), Some("🦀 Old Callsign"));
    assert_eq!(refreshed.name.as_deref(), Some("old name"));
    assert!(refreshed.coordination_waived);
    assert_eq!(store.work(&owner).unwrap(), work);
    assert_eq!(store.baselines_in_repo(&owner, "/repo").unwrap(), baselines);
    assert_eq!(store.touched(&owner, "/repo").unwrap(), touched);
    assert_eq!(store.delegates().unwrap(), delegates);
    assert_eq!(store.current_turn_findings(&owner).unwrap(), findings);
    assert_eq!(store.inbox(&peer, false).unwrap()[0].text, "durable message");
    assert!(store.finding("/repo", &finding.id, 2.0).unwrap().is_some());

    assert!(
        !store
            .with_work_transaction(|transaction| transaction.end_session_if_revision(&owner, first.revision))
            .unwrap()
    );
    assert_eq!(store.session(&owner).unwrap().unwrap(), refreshed);
    assert!(
        store
            .with_work_transaction(|transaction| transaction.end_session_if_revision(&owner, refreshed.revision))
            .unwrap()
    );
    assert!(store.work(&owner).unwrap().is_none());
    assert!(store.delegates().unwrap().is_empty());
    assert!(store.current_turn_findings(&owner).unwrap().is_empty());
}

#[test]
fn codex_registration_cannot_promote_an_unknown_or_concurrently_recorded_anchor() {
    let temporary = tempdir().unwrap();
    let database = temporary.path().join("state.db");
    let mut store = Store::open(&database).unwrap();
    let mut concurrent = Store::open(&database).unwrap();
    for anchor in [None, Some("opaque:root")] {
        let owner = identity(Client::Codex, anchor.unwrap_or("unknown"));
        assert!(store.session(&owner).unwrap().is_none());
        let mut root = session_update(&owner, 1.0);
        root.transcript_path = anchor.map(str::to_owned);
        let first = concurrent.upsert_session(&root).unwrap();
        let mut branch = session_update(&owner, 2.0);
        branch.transcript_path = Some("opaque:branch".to_owned());
        let later = store.upsert_session_superseding(&branch).unwrap();
        assert_eq!(later.transcript_path.as_deref(), anchor);
        assert_eq!(later.revision, first.revision + 1);
        assert!(
            !concurrent
                .with_work_transaction(|transaction| transaction.end_session_if_revision(&owner, first.revision))
                .unwrap()
        );
    }
}

#[test]
fn delegate_activity_preserves_all_parent_metadata_and_invalidates_a_stale_end() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let owner = identity(Client::Codex, "root");
    let mut update = session_update(&owner, 1.0);
    update.state = SessionState::Waiting;
    update.name = Some("parent".to_owned());
    update.waiting_for = Some("approval".to_owned());
    update.permission_mode = Some("plan".to_owned());
    update.update_permission_mode = true;
    update.coordination_waived = Some(true);
    update.transcript_path = Some("opaque:root".to_owned());
    store.upsert_session(&update).unwrap();
    store.set_session_callsign(&owner, "🦀 Parent").unwrap();
    let mut expected = store.session(&owner).unwrap().unwrap();
    let revision = expected.revision;
    expected.state = SessionState::Working;
    expected.last_seen = 2.0;
    expected.revision += 1;

    let child_host = ProcessFingerprint { pid: 7, start_token: Some("boot:7".to_owned()) };

    let observed = store.observe_delegate_parent(&owner, "/child", Some("/child"), Some(&child_host), 2.0).unwrap();

    assert_eq!(observed, expected);
    assert!(!store.with_work_transaction(|transaction| transaction.end_session_if_revision(&owner, revision)).unwrap());
    let unknown = identity(Client::Codex, "unknown");
    let observed = store.observe_delegate_parent(&unknown, "/child", Some("/child"), None, 3.0).unwrap();
    assert_eq!(observed.transcript_path, None);
    assert_eq!(observed.fingerprint, None);
    // A later child hook that can see the host makes the inserted parent reapable.
    let observed = store.observe_delegate_parent(&unknown, "/child", Some("/child"), Some(&child_host), 4.0).unwrap();
    assert_eq!(observed.fingerprint, Some(child_host.clone()));
    let late = identity(Client::Codex, "late");
    let observed = store.observe_delegate_parent(&late, "/child", Some("/child"), Some(&child_host), 5.0).unwrap();
    assert_eq!(observed.fingerprint, Some(child_host));
}

#[test]
fn reconcile_requires_the_exact_fingerprint_even_at_the_same_revision() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let owner = identity(Client::Codex, "owner");
    let row = store.upsert_session(&session_update(&owner, 1.0)).unwrap();
    let mismatched = EndedObservation {
        identity: owner.clone(),
        expected_fingerprint: Some(ProcessFingerprint { pid: 42, start_token: Some("reused-pid".to_owned()) }),
        expected_revision: row.revision,
    };
    assert!(store.with_work_transaction(|transaction| transaction.reconcile_ended(&[mismatched])).unwrap().is_empty());
    assert!(store.session(&owner).unwrap().is_some());
}

#[test]
fn reconcile_releases_residual_ownership_whose_session_row_is_gone() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let ended = identity(Client::Codex, "ended");
    let live = identity(Client::Codex, "live");
    let orphan = identity(Client::Codex, "orphan");
    let row = store.upsert_session(&session_update(&ended, 1.0)).unwrap();
    let mut live_update = session_update(&live, 1.0);
    live_update.fingerprint = Some(ProcessFingerprint { pid: 43, start_token: Some("boot:43".to_owned()) });
    store.upsert_session(&live_update).unwrap();
    let dirt = ["ended.rs", "live.rs", "orphan.rs"].map(|path| (path.to_owned(), format!("{path}-blob")));
    store.observe_dirt("/repo", &dirt, 1.0).unwrap();
    store
        .with_work_transaction(|transaction| {
            transaction.record_residual_owners("/repo", &["ended.rs".to_owned()], &ended, 1.5)?;
            transaction.record_residual_owners("/repo", &["live.rs".to_owned()], &live, 1.5)?;
            transaction.record_residual_owners("/repo", &["orphan.rs".to_owned()], &orphan, 1.5)
        })
        .unwrap();
    let owners = |store: &Store| {
        store.residual_owners("/repo").unwrap().into_iter().map(|row| row.identity.session_id).collect::<Vec<_>>()
    };
    let generation = store.generation().unwrap();

    let stale = EndedObservation {
        identity: ended.clone(),
        expected_fingerprint: row.fingerprint.clone(),
        expected_revision: row.revision + 1,
    };
    assert!(store.with_work_transaction(|transaction| transaction.reconcile_ended(&[stale])).unwrap().is_empty());
    assert!(store.session(&ended).unwrap().is_some());
    assert_eq!(owners(&store), ["ended", "live"]);
    assert_eq!(store.generation().unwrap(), generation + 1);

    let current = EndedObservation {
        identity: ended.clone(),
        expected_fingerprint: row.fingerprint,
        expected_revision: row.revision,
    };
    assert_eq!(
        store.with_work_transaction(|transaction| transaction.reconcile_ended(&[current])).unwrap(),
        std::slice::from_ref(&ended)
    );
    assert!(store.session(&ended).unwrap().is_none());
    assert_eq!(owners(&store), ["live"]);
    assert_eq!(store.observe_dirt("/repo", &dirt, 2.0).unwrap().len(), 3);

    let quiet = store.generation().unwrap();
    assert!(store.with_work_transaction(|transaction| transaction.reconcile_ended(&[])).unwrap().is_empty());
    assert_eq!(store.generation().unwrap(), quiet);
}

#[test]
fn new_claude_identity_on_the_same_strong_process_supersedes_stale_top_level_state() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let stale = identity(Client::Claude, "stale");
    let fresh = identity(Client::Claude, "fresh");
    store.upsert_session(&session_update(&stale, 1.0)).unwrap();
    save_work(&mut store, &work_update(&stale)).unwrap();
    store.update_delegate(&stale, "child", Some("explorer"), "active", 1.0).unwrap();

    let mut replacement = session_update(&fresh, 2.0);
    replacement.fingerprint = Some(ProcessFingerprint { pid: 42, start_token: Some("boot:42".to_owned()) });
    store.upsert_session_superseding(&replacement).unwrap();

    assert!(store.session(&stale).unwrap().is_none());
    assert!(store.work(&stale).unwrap().is_none());
    assert!(store.delegates().unwrap().is_empty());
    assert!(store.session(&fresh).unwrap().is_some());
}

#[test]
fn authoritative_claude_replacement_keeps_retained_rows_unless_a_listed_row_reports_their_process() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let stale = identity(Client::Claude, "stale");
    let retained = identity(Client::Claude, "retained");
    let unverifiable = identity(Client::Claude, "unverifiable");
    let fresh = identity(Client::Claude, "fresh");
    store.upsert_session(&session_update(&stale, 1.0)).unwrap();
    save_work(&mut store, &work_update(&stale)).unwrap();
    let mut other_process = session_update(&retained, 1.0);
    other_process.fingerprint = Some(ProcessFingerprint { pid: 43, start_token: Some("boot:43".to_owned()) });
    store.upsert_session(&other_process).unwrap();
    let mut no_process = session_update(&unverifiable, 1.0);
    no_process.fingerprint = None;
    store.upsert_session(&no_process).unwrap();

    // The listing reports the stale row's exact process under a new session ID.
    let keep = HashSet::from([stale.session_id.clone(), retained.session_id.clone()]);
    store.replace_claude_sessions(&[session_update(&fresh, 2.0)], &keep).unwrap();

    assert!(store.session(&stale).unwrap().is_none());
    assert!(store.work(&stale).unwrap().is_none());
    assert!(store.session(&retained).unwrap().is_some());
    assert!(store.session(&unverifiable).unwrap().is_none());
    assert!(store.session(&fresh).unwrap().is_some());
}

#[test]
fn codex_roots_sharing_an_app_server_preserve_existing_work_and_delegates() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let first = identity(Client::Codex, "first");
    let second = identity(Client::Codex, "second");
    store.upsert_session(&session_update(&first, 1.0)).unwrap();
    save_work(&mut store, &work_update(&first)).unwrap();
    store.update_delegate(&first, "child", Some("explorer"), "active", 1.0).unwrap();
    let session = store.session(&first).unwrap();
    let work = store.work(&first).unwrap();
    let delegates = store.delegates().unwrap();

    let mut update = session_update(&second, 2.0);
    update.fingerprint = Some(ProcessFingerprint { pid: 42, start_token: Some("boot:42".to_owned()) });
    store.upsert_session_superseding(&update).unwrap();

    assert_eq!(store.session(&first).unwrap(), session);
    assert_eq!(store.work(&first).unwrap(), work);
    assert_eq!(store.delegates().unwrap(), delegates);
    assert!(store.session(&second).unwrap().is_some());
}

#[test]
fn pruning_expires_messages_but_never_findings_or_sessions() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let sender = identity(Client::Codex, "sender");
    let recipient = identity(Client::Claude, "recipient");
    store.upsert_session(&session_update(&sender, 0.0)).unwrap();
    store.send_message(&sender, std::slice::from_ref(&recipient), "old", None, 0.0).unwrap();
    store
        .add_finding(&FindingAdd {
            repo_root: "/repo".into(),
            summary: "old finding".into(),
            kind: None,
            paths: vec![],
            head_oid: None,
            observations: vec![],
            author: sender.clone(),
            turn_id: Some("turn".into()),
            current: 0.0,
        })
        .unwrap();

    store.prune(super::store::MESSAGE_TTL + 1.0).unwrap();

    assert!(store.inbox(&recipient, false).unwrap().is_empty());
    assert_eq!(store.findings("/repo", None, true, f64::MAX).unwrap().len(), 1);
    assert!(store.session(&sender).unwrap().is_some());
}

#[test]
fn findings_deduplicate_exact_open_records_and_preserve_terminal_recurrence() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let author = identity(Client::Codex, "author");
    let mut input = FindingAdd {
        repo_root: "/repo".into(),
        summary: "same finding".into(),
        kind: Some(FindingKind::Bug),
        paths: vec!["docs/a.md".into(), "src/a.rs".into()],
        head_oid: Some("head-one".into()),
        observations: vec![FindingPathObservation {
            path: "src/a.rs".into(),
            content_sha256: Some("content-one".into()),
        }],
        author: author.clone(),
        turn_id: Some("turn-one".into()),
        current: 1.0,
    };
    let first = store.add_finding(&input).unwrap();
    assert!(!first.deduplicated);
    input.kind = Some(FindingKind::Docs);
    input.turn_id = Some("turn-two".into());
    input.current = 2.0;
    let duplicate = store.add_finding(&input).unwrap();
    assert!(duplicate.deduplicated);
    assert_eq!(duplicate.finding.id, first.finding.id);
    assert_eq!(duplicate.finding.kind, Some(FindingKind::Bug));
    assert_eq!(duplicate.finding.sighting_count, 2);

    store
        .resolve_finding(
            "/repo",
            &first.finding.id,
            &FindingResolution {
                state: FindingState::Fixed,
                commit_oid: Some("abcdef0".into()),
                canonical_id: None,
                actor: author.clone(),
                current: 3.0,
            },
        )
        .unwrap();
    input.current = 4.0;
    let recurrence = store.add_finding(&input).unwrap();
    assert!(!recurrence.deduplicated);
    assert_ne!(recurrence.finding.id, first.finding.id);
}

#[test]
fn current_turn_inherits_missing_sighting_ids_and_surfaces_duplicate_sightings_together() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let author = identity(Client::Claude, "author");
    store.upsert_session(&session_update(&author, 1.0)).unwrap();
    let turn_id = store.begin_turn(&author, None, 2.0).unwrap();
    assert!(turn_id.starts_with("local-"));
    let input = FindingAdd {
        repo_root: "/repo".into(),
        summary: "same finding".into(),
        kind: Some(FindingKind::Bug),
        paths: vec!["src/lib.rs".into()],
        head_oid: None,
        observations: vec![],
        author: author.clone(),
        turn_id: None,
        current: 3.0,
    };
    let first = store.add_finding(&input).unwrap();
    let duplicate = store.add_finding(&input).unwrap();
    assert!(duplicate.deduplicated);
    assert_eq!(store.current_turn_findings(&author).unwrap().len(), 1);
    assert_eq!(store.current_turn_findings(&author).unwrap()[0].id, first.finding.id);
    assert_eq!(
        store
            .connection
            .query_row(
                "SELECT COUNT(*) FROM finding_sightings WHERE turn_id = ?1 AND surfaced_at IS NULL",
                [&turn_id],
                |row| row.get::<_, i64>(0),
            )
            .unwrap(),
        2
    );
    assert_eq!(store.mark_current_turn_findings_surfaced(&author, 4.0).unwrap(), 2);
    assert!(store.current_turn_findings(&author).unwrap().is_empty());
}

#[test]
fn explicit_sighting_turn_id_overrides_the_persisted_current_turn() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let author = identity(Client::Codex, "author");
    store.upsert_session(&session_update(&author, 1.0)).unwrap();
    store.begin_turn(&author, Some("provider-turn"), 2.0).unwrap();
    store
        .add_finding(&FindingAdd {
            repo_root: "/repo".into(),
            summary: "different turn".into(),
            kind: None,
            paths: vec![],
            head_oid: None,
            observations: vec![],
            author: author.clone(),
            turn_id: Some("explicit-turn".into()),
            current: 3.0,
        })
        .unwrap();
    assert!(store.current_turn_findings(&author).unwrap().is_empty());
}

#[test]
fn finding_creation_does_not_create_a_wait_wake_message() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let author = identity(Client::Codex, "author");
    store
        .add_finding(&FindingAdd {
            repo_root: "/repo".into(),
            summary: "durable only".into(),
            kind: None,
            paths: vec![],
            head_oid: None,
            observations: vec![],
            author,
            turn_id: None,
            current: 1.0,
        })
        .unwrap();
    assert_eq!(store.connection.query_row("SELECT COUNT(*) FROM messages", [], |row| row.get::<_, i64>(0)).unwrap(), 0);
}

#[test]
fn finding_candidates_and_lifecycle_transitions_are_bounded_and_explicit() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let author = identity(Client::Claude, "author");
    for index in 0..7 {
        store
            .add_finding(&FindingAdd {
                repo_root: "/repo".into(),
                summary: format!("candidate {index}"),
                kind: None,
                paths: vec!["src/shared.rs".into()],
                head_oid: None,
                observations: vec![],
                author: author.clone(),
                turn_id: None,
                current: index as f64,
            })
            .unwrap();
    }
    let added = store
        .add_finding(&FindingAdd {
            repo_root: "/repo".into(),
            summary: "new report".into(),
            kind: Some(FindingKind::Improvement),
            paths: vec!["src/shared.rs".into()],
            head_oid: None,
            observations: vec![],
            author: author.clone(),
            turn_id: None,
            current: 10.0,
        })
        .unwrap();
    assert_eq!(added.candidates.len(), 5);
    store
        .connection
        .execute(
            "INSERT INTO triage_runs(
                id, repo_root, origin, started_at
             ) VALUES ('run-one', '/repo', 'author', 10.0)",
            [],
        )
        .unwrap();
    store
        .connection
        .execute(
            "INSERT INTO finding_claims(finding_id, triage_run_id, claimed_at, lease_expires_at)
             VALUES (?1, 'run-one', 10.0, 20.0)",
            [&added.finding.id],
        )
        .unwrap();
    assert!(store.finding("/repo", &added.finding.id, 15.0).unwrap().unwrap().triaging);
    assert!(!store.finding("/repo", &added.finding.id, 20.0).unwrap().unwrap().triaging);
    assert_eq!(store.finding_counts("/repo", 15.0).unwrap(), FindingCounts { pending: 8, triaging: 1, handed_off: 0 });
    let handed_off = store.handoff_finding("/repo", &added.finding.id, "src/shared.rs", &author, 11.0).unwrap();
    assert_eq!(handed_off.state, FindingState::HandedOff);
    assert_eq!(store.finding_counts("/repo", 15.0).unwrap(), FindingCounts { pending: 7, triaging: 1, handed_off: 1 });
    let resolved = store
        .resolve_finding(
            "/repo",
            &added.finding.id,
            &FindingResolution {
                state: FindingState::Rejected,
                commit_oid: None,
                canonical_id: None,
                actor: author.clone(),
                current: 12.0,
            },
        )
        .unwrap();
    assert_eq!(resolved.terminal_at, Some(12.0));
    let reopened = store.reopen_finding("/repo", &added.finding.id, &author, 13.0).unwrap();
    assert_eq!(reopened.state, FindingState::Pending);
    assert_eq!(reopened.handoff_path, None);
    assert_eq!(reopened.terminal_at, None);
}

#[test]
fn resolving_an_already_terminal_finding_with_the_same_state_updates_its_evidence() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let author = identity(Client::Claude, "author");
    let added = store
        .add_finding(&FindingAdd {
            repo_root: "/repo".into(),
            summary: "rebase-prone finding".into(),
            kind: None,
            paths: vec![],
            head_oid: None,
            observations: vec![],
            author: author.clone(),
            turn_id: None,
            current: 1.0,
        })
        .unwrap()
        .finding;
    let first = store
        .resolve_finding(
            "/repo",
            &added.id,
            &FindingResolution {
                state: FindingState::Fixed,
                commit_oid: Some("abcdef0".into()),
                canonical_id: None,
                actor: author.clone(),
                current: 2.0,
            },
        )
        .unwrap();
    assert_eq!(first.commit_oid, Some("abcdef0".into()));
    assert_eq!(first.terminal_at, Some(2.0));

    let updated = store
        .resolve_finding(
            "/repo",
            &added.id,
            &FindingResolution {
                state: FindingState::Fixed,
                commit_oid: Some("1234567".into()),
                canonical_id: None,
                actor: author.clone(),
                current: 3.0,
            },
        )
        .unwrap();
    assert_eq!(updated.state, FindingState::Fixed);
    assert_eq!(updated.commit_oid, Some("1234567".into()));
    assert_eq!(updated.updated_at, 3.0);
    // Rebase evidence updates never move terminal_at; it keeps recording the original resolution time.
    assert_eq!(updated.terminal_at, Some(2.0));

    let event_count: i64 = store
        .connection
        .query_row(
            "SELECT COUNT(*) FROM finding_events WHERE finding_id = ?1 AND event = 'resolved'",
            [&added.id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(event_count, 2);
}

#[test]
fn re_resolving_the_same_state_without_a_commit_keeps_prior_evidence() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let author = identity(Client::Claude, "author");
    let added = store
        .add_finding(&FindingAdd {
            repo_root: "/repo".into(),
            summary: "commit-only rebase".into(),
            kind: None,
            paths: vec![],
            head_oid: None,
            observations: vec![],
            author: author.clone(),
            turn_id: None,
            current: 1.0,
        })
        .unwrap()
        .finding;
    let first = store
        .resolve_finding(
            "/repo",
            &added.id,
            &FindingResolution {
                state: FindingState::Fixed,
                commit_oid: Some("abcdef0".into()),
                canonical_id: None,
                actor: author.clone(),
                current: 2.0,
            },
        )
        .unwrap();
    assert_eq!(first.commit_oid, Some("abcdef0".into()));

    let updated = store
        .resolve_finding(
            "/repo",
            &added.id,
            &FindingResolution {
                state: FindingState::Fixed,
                commit_oid: None,
                canonical_id: None,
                actor: author.clone(),
                current: 3.0,
            },
        )
        .unwrap();
    assert_eq!(updated.state, FindingState::Fixed);
    assert_eq!(updated.commit_oid, Some("abcdef0".into()), "same-state re-resolution must not erase prior evidence");
    assert_eq!(updated.updated_at, 3.0);
}

#[test]
fn reopening_clears_commit_oid_before_a_fresh_resolution() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let author = identity(Client::Claude, "author");
    let added = store
        .add_finding(&FindingAdd {
            repo_root: "/repo".into(),
            summary: "reopen then resolve".into(),
            kind: None,
            paths: vec![],
            head_oid: None,
            observations: vec![],
            author: author.clone(),
            turn_id: None,
            current: 1.0,
        })
        .unwrap()
        .finding;
    store
        .resolve_finding(
            "/repo",
            &added.id,
            &FindingResolution {
                state: FindingState::Fixed,
                commit_oid: Some("abcdef0".into()),
                canonical_id: None,
                actor: author.clone(),
                current: 2.0,
            },
        )
        .unwrap();

    let reopened = store.reopen_finding("/repo", &added.id, &author, 3.0).unwrap();
    assert_eq!(reopened.commit_oid, None);

    let fresh = store
        .resolve_finding(
            "/repo",
            &added.id,
            &FindingResolution {
                state: FindingState::Fixed,
                commit_oid: None,
                canonical_id: None,
                actor: author.clone(),
                current: 4.0,
            },
        )
        .unwrap();
    assert_eq!(fresh.commit_oid, None, "a fresh resolution after reopen must not leak prior evidence");
}

#[test]
fn resolving_a_terminal_finding_with_a_different_state_requires_reopen_first() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let author = identity(Client::Claude, "author");
    let added = store
        .add_finding(&FindingAdd {
            repo_root: "/repo".into(),
            summary: "needs reopen".into(),
            kind: None,
            paths: vec![],
            head_oid: None,
            observations: vec![],
            author: author.clone(),
            turn_id: None,
            current: 1.0,
        })
        .unwrap()
        .finding;
    store
        .resolve_finding(
            "/repo",
            &added.id,
            &FindingResolution {
                state: FindingState::Fixed,
                commit_oid: None,
                canonical_id: None,
                actor: author.clone(),
                current: 2.0,
            },
        )
        .unwrap();

    let error = store
        .resolve_finding(
            "/repo",
            &added.id,
            &FindingResolution {
                state: FindingState::Rejected,
                commit_oid: None,
                canonical_id: None,
                actor: author.clone(),
                current: 3.0,
            },
        )
        .unwrap_err();
    let message = error.to_string();
    assert!(message.contains("already terminal"), "unexpected message: {message}");
    assert!(message.contains(&format!("ai-coord finding reopen '{}'", added.id)), "unexpected message: {message}");
}

#[test]
fn resolving_a_terminal_duplicate_with_a_new_canonical_updates_it_and_still_rejects_self_reference() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let author = identity(Client::Claude, "author");
    let mut new_finding = |summary: &str, current: f64| {
        store
            .add_finding(&FindingAdd {
                repo_root: "/repo".into(),
                summary: summary.into(),
                kind: None,
                paths: vec![],
                head_oid: None,
                observations: vec![],
                author: author.clone(),
                turn_id: None,
                current,
            })
            .unwrap()
            .finding
    };
    let canonical_one = new_finding("canonical one", 1.0);
    let canonical_two = new_finding("canonical two", 2.0);
    let duplicate = new_finding("duplicate finding", 3.0);

    store
        .resolve_finding(
            "/repo",
            &duplicate.id,
            &FindingResolution {
                state: FindingState::Duplicate,
                commit_oid: None,
                canonical_id: Some(canonical_one.id.clone()),
                actor: author.clone(),
                current: 4.0,
            },
        )
        .unwrap();

    let updated = store
        .resolve_finding(
            "/repo",
            &duplicate.id,
            &FindingResolution {
                state: FindingState::Duplicate,
                commit_oid: None,
                canonical_id: Some(canonical_two.id.clone()),
                actor: author.clone(),
                current: 5.0,
            },
        )
        .unwrap();
    assert_eq!(updated.canonical_id, Some(canonical_two.id.clone()));

    let self_reference = store
        .resolve_finding(
            "/repo",
            &duplicate.id,
            &FindingResolution {
                state: FindingState::Duplicate,
                commit_oid: None,
                canonical_id: Some(duplicate.id.clone()),
                actor: author.clone(),
                current: 6.0,
            },
        )
        .unwrap_err();
    assert!(self_reference.to_string().contains("cannot reference itself"));
}

#[test]
fn inbox_is_capped_and_callsigns_are_snapshotted() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let sender = identity(Client::Codex, "sender");
    let recipient = identity(Client::Claude, "recipient");
    store.upsert_session(&session_update(&sender, 0.0)).unwrap();
    store.upsert_session(&session_update(&recipient, 0.0)).unwrap();
    store.set_session_callsign(&sender, "🦊 Fox One").unwrap();
    store.set_session_callsign(&recipient, "🐙 Octo Two").unwrap();
    for index in 0..MAX_INBOX_MESSAGES + 5 {
        store
            .send_message(
                &sender,
                std::slice::from_ref(&recipient),
                &format!("message {index}"),
                Some("/repo"),
                index as f64,
            )
            .unwrap();
    }
    store.end_session(&sender).unwrap();
    store.end_session(&recipient).unwrap();

    let inbox = store.inbox(&recipient, false).unwrap();
    assert_eq!(inbox.len(), MAX_INBOX_MESSAGES);
    assert_eq!(inbox[0].text, "message 5");
    assert_eq!(inbox[0].sender_callsign.as_deref(), Some("🦊 Fox One"));
    assert_eq!(inbox[0].recipient_callsign.as_deref(), Some("🐙 Octo Two"));
}

#[test]
fn one_work_retains_stable_repository_claims_and_isolates_children() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let owner = identity(Client::Codex, "owner");
    store.upsert_session(&session_update(&owner, 0.0)).unwrap();
    store.observe_dirt("/repo-a", &[("src/a.rs".to_owned(), "dirty-a".to_owned())], 1.0).unwrap();
    store.observe_dirt("/repo-b", &[("src/b.rs".to_owned(), "dirty-b".to_owned())], 1.0).unwrap();

    let mut update = work_update(&owner);
    update.claims = vec![work_claim("/repo-b", "src/b.rs", "b-old"), work_claim("/repo-a", "src/a.rs", "a-old")];
    update.claims[0].blocked_reason = Some("waiting for repo b".to_owned());
    update.claims[1].scopes.push(Scope { path: "README.md".to_owned(), kind: ScopeKind::Exact });
    let work_id = save_work(&mut store, &update).unwrap();
    // Residual ownership is recorded through the production API, independent of `save_work`.
    store
        .with_work_transaction(|transaction| {
            transaction.record_residual_owners("/repo-b", &["src/b.rs".to_owned()], &owner, 1.0)
        })
        .unwrap();
    let original = store.work(&owner).unwrap().unwrap();

    assert_eq!(original.id, work_id);
    assert_eq!(
        original.claims.iter().map(|claim| claim.repo_root.as_str()).collect::<Vec<_>>(),
        ["/repo-a", "/repo-b"]
    );
    assert_eq!(original.claim("/repo-b").unwrap().blocked_reason.as_deref(), Some("waiting for repo b"));
    assert_eq!(original.claim("/repo-a").unwrap().scopes[0].path, "README.md");
    assert_eq!(store.works().unwrap(), vec![original.clone()]);
    assert_eq!(store.works_in_repo("/repo-a").unwrap(), vec![original.clone()]);
    assert!(store.works_in_repo("/missing").unwrap().is_empty());
    assert_eq!(store.baselines_in_repo(&owner, "/repo-a").unwrap()[0].oid, "a-old");
    assert_eq!(store.baselines_in_repo(&owner, "/repo-b").unwrap()[0].oid, "b-old");
    assert_eq!(store.residual_owners("/repo-b").unwrap()[0].repo_root, "/repo-b");

    let a_id = original.claim("/repo-a").unwrap().id;
    let b_id = original.claim("/repo-b").unwrap().id;
    update.label = "replacement".to_owned();
    update.expected_revision = Some(original.revision);
    update.updated_at = 2.0;
    update.claims = vec![work_claim("/repo-c", "src/c.rs", "c-new"), work_claim("/repo-b", "src/b2.rs", "b-new")];
    update.claims[1].baselines = None;
    save_work(&mut store, &update).unwrap();

    let replaced = store.work(&owner).unwrap().unwrap();
    assert_eq!(replaced.id, work_id);
    assert_eq!(replaced.revision, original.revision + 1);
    assert_eq!(replaced.claim("/repo-b").unwrap().id, b_id);
    assert_ne!(replaced.claim("/repo-c").unwrap().id, a_id);
    assert!(replaced.claim("/repo-a").is_none());
    assert_eq!(replaced.claim("/repo-b").unwrap().scopes[0].path, "src/b2.rs");
    assert_eq!(store.baselines_in_repo(&owner, "/repo-b").unwrap()[0].oid, "b-old");
    assert_eq!(store.baselines_in_repo(&owner, "/repo-c").unwrap()[0].oid, "c-new");
    let removed_children: i64 = store
        .connection
        .query_row("SELECT COUNT(*) FROM work_scopes WHERE claim_id = ?1", [a_id], |row| row.get(0))
        .unwrap();
    assert_eq!(removed_children, 0);
}

#[test]
fn work_save_is_atomic_and_cas_rollback_preserves_all_claims() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let owner = identity(Client::Codex, "owner");
    store.upsert_session(&session_update(&owner, 0.0)).unwrap();
    let initial_generation = store.generation().unwrap();
    let mut empty = work_update(&owner);
    empty.claims.clear();
    assert_eq!(save_work(&mut store, &empty).unwrap_err().to_string(), "at least one repository claim is required");
    assert!(store.work(&owner).unwrap().is_none());
    assert_eq!(store.generation().unwrap(), initial_generation);
    let mut original = work_update(&owner);
    original.claims.push(work_claim("/repo-b", "src/b.rs", "b-old"));
    save_work(&mut store, &original).unwrap();
    let before = store.work(&owner).unwrap().unwrap();
    let baselines_before = store.baselines_in_repo(&owner, "/repo").unwrap();
    let generation = store.generation().unwrap();

    let mut invalid = original.clone();
    invalid.label = "must roll back".to_owned();
    invalid.expected_revision = Some(before.revision);
    invalid.claims[0].scopes = vec![Scope { path: "replacement.rs".to_owned(), kind: ScopeKind::Exact }];
    invalid.claims[0].baselines =
        Some(vec![BaselineRow { path: "replacement.rs".to_owned(), oid: "replacement".to_owned() }]);
    // An unobserved residual path violates residual_owners' FK to dirt_observations in the
    // same transaction, so the otherwise-valid claim update must roll back with it.
    let result = store.with_work_transaction(|transaction| {
        transaction.save_work(&invalid)?;
        transaction.record_residual_owners("/repo", &["not-observed.rs".to_owned()], &owner, 2.0)
    });
    assert!(result.is_err());
    assert_eq!(store.work(&owner).unwrap().unwrap(), before);
    assert_eq!(store.baselines_in_repo(&owner, "/repo").unwrap(), baselines_before);
    assert_eq!(store.generation().unwrap(), generation);

    let mut winner = original.clone();
    winner.label = "winner".to_owned();
    winner.expected_revision = Some(before.revision);
    winner.updated_at = 2.0;
    save_work(&mut store, &winner).unwrap();
    let after_winner = store.work(&owner).unwrap().unwrap();
    let mut stale = original;
    stale.label = "stale loser".to_owned();
    stale.expected_revision = Some(before.revision);
    stale.claims = vec![work_claim("/replacement", "new.rs", "new")];
    assert_eq!(save_work(&mut store, &stale).unwrap_err().to_string(), "work item changed during update");
    assert_eq!(store.work(&owner).unwrap().unwrap(), after_winner);
    assert_eq!(store.generation().unwrap(), generation + 1);
}

fn draft_claim(repo_root: &str, path: &str) -> DraftClaimUpdate {
    DraftClaimUpdate {
        repo_root: repo_root.to_owned(),
        scopes: vec![Scope { path: path.to_owned(), kind: ScopeKind::Exact }],
    }
}

#[test]
fn session_owned_draft_replacement_is_unconstrained_by_prior_roots() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let owner = identity(Client::Codex, "owner");
    store.upsert_session(&session_update(&owner, 0.0)).unwrap();
    let first_claims = [draft_claim("/repo-b", "b.rs"), draft_claim("/repo-a", "a.rs")];
    let first = store.save_draft(DraftOwner::Session(owner.clone()), "first", &first_claims, 1.0).unwrap();
    assert!(first.name.is_none());
    assert_eq!(first.owner.as_ref(), Some(&owner));
    assert_eq!(first.claims.iter().map(|claim| claim.repo_root.as_str()).collect::<Vec<_>>(), ["/repo-a", "/repo-b"]);

    let second_claims = [draft_claim("/repo-c", "c.rs")];
    let second = store.save_draft(DraftOwner::Session(owner.clone()), "second", &second_claims, 2.0).unwrap();
    assert_eq!(second.id, first.id);
    assert_eq!(second.claims.iter().map(|claim| claim.repo_root.as_str()).collect::<Vec<_>>(), ["/repo-c"]);
    assert_eq!(store.draft_for_session(&owner).unwrap().unwrap(), second);
}

#[test]
fn named_draft_replacement_requires_the_same_repository_roots() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let claims = [draft_claim("/repo-a", "a.rs")];
    let first = store.save_draft(DraftOwner::Name("plan1".to_owned()), "first", &claims, 1.0).unwrap();
    assert_eq!(first.name.as_deref(), Some("plan1"));
    assert!(first.owner.is_none());

    let same_root = [draft_claim("/repo-a", "a2.rs")];
    let replaced = store.save_draft(DraftOwner::Name("plan1".to_owned()), "second", &same_root, 2.0).unwrap();
    assert_eq!(replaced.id, first.id);

    let other_root = [draft_claim("/repo-b", "b.rs")];
    let error = store.save_draft(DraftOwner::Name("plan1".to_owned()), "third", &other_root, 3.0).unwrap_err();
    assert_eq!(error.to_string(), "draft plan1 belongs to /repo-a; choose another name");
    assert_eq!(store.draft_named("plan1").unwrap().unwrap(), replaced);
}

#[test]
fn drafts_table_check_constraints_require_exactly_one_owner_kind() {
    let temporary = tempdir().unwrap();
    let store = Store::open(temporary.path().join("state.db")).unwrap();
    assert!(
        store
            .connection
            .execute(
                "INSERT INTO drafts(name, owner_client, owner_session_id, label, created_at, updated_at)
                 VALUES (NULL, NULL, NULL, 'orphan', 1.0, 1.0)",
                [],
            )
            .is_err(),
        "neither a name nor an owner must be rejected"
    );
    assert!(
        store
            .connection
            .execute(
                "INSERT INTO drafts(name, owner_client, owner_session_id, label, created_at, updated_at)
                 VALUES ('both', 'codex', 'owner', 'ambiguous', 1.0, 1.0)",
                [],
            )
            .is_err(),
        "both a name and an owner must be rejected"
    );
}

#[test]
fn named_draft_survives_owner_session_removal_but_unnamed_draft_cascades() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let owner = identity(Client::Codex, "owner");
    let session = store.upsert_session(&session_update(&owner, 1.0)).unwrap();
    store.save_draft(DraftOwner::Session(owner.clone()), "unnamed", &[draft_claim("/repo", "a.rs")], 1.0).unwrap();
    store.save_draft(DraftOwner::Name("survivor".to_owned()), "named", &[draft_claim("/repo-b", "b.rs")], 1.0).unwrap();

    let observation = EndedObservation {
        identity: owner.clone(),
        expected_fingerprint: session.fingerprint,
        expected_revision: session.revision,
    };
    assert_eq!(
        store.with_work_transaction(|transaction| transaction.reconcile_ended(&[observation])).unwrap(),
        std::slice::from_ref(&owner)
    );
    assert!(store.session(&owner).unwrap().is_none());
    assert!(store.draft_for_session(&owner).unwrap().is_none());
    assert!(store.draft_named("survivor").unwrap().is_some());
}

#[test]
fn pruning_removes_stale_named_drafts_but_keeps_fresh_ones() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    store.save_draft(DraftOwner::Name("stale".to_owned()), "old", &[draft_claim("/repo", "a.rs")], 0.0).unwrap();
    store.save_draft(DraftOwner::Name("fresh".to_owned()), "new", &[draft_claim("/repo-b", "b.rs")], 100.0).unwrap();

    let seven_days = 7.0 * 24.0 * 60.0 * 60.0;
    store.prune(seven_days + 50.0).unwrap();

    assert!(store.draft_named("stale").unwrap().is_none());
    assert!(store.draft_named("fresh").unwrap().is_some());
}

#[test]
fn work_generation_advances_once_per_save_or_delete() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let owner = identity(Client::Codex, "owner");
    store.upsert_session(&session_update(&owner, 0.0)).unwrap();
    let initial = store.generation().unwrap();
    save_work(&mut store, &work_update(&owner)).unwrap();
    assert_eq!(store.generation().unwrap(), initial + 1);
    let revision = store.work(&owner).unwrap().unwrap().revision;
    let mut replacement = work_update(&owner);
    replacement.expected_revision = Some(revision);
    save_work(&mut store, &replacement).unwrap();
    assert_eq!(store.generation().unwrap(), initial + 2);
    assert!(store.with_work_transaction(|transaction| transaction.delete_work(&owner)).unwrap());
    assert_eq!(store.generation().unwrap(), initial + 3);
    assert!(!store.with_work_transaction(|transaction| transaction.delete_work(&owner)).unwrap());
    assert_eq!(store.generation().unwrap(), initial + 3);
}

#[test]
fn fifo_clock_advances_only_when_submitted_and_breaks_timestamp_ties() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let owner = identity(Client::Codex, "owner");
    store.upsert_session(&session_update(&owner, 0.0)).unwrap();
    store.save_draft(DraftOwner::Session(owner.clone()), "draft", &[draft_claim("/repo", "src/lib.rs")], 42.0).unwrap();
    let untouched: i64 = store
        .connection
        .query_row("SELECT value FROM metadata WHERE key = 'submission_clock_micros'", [], |row| row.get(0))
        .unwrap();
    assert_eq!(untouched, 0);

    let first = store.with_work_transaction(|transaction| transaction.next_submission_time(42.0)).unwrap();
    let second = store.with_work_transaction(|transaction| transaction.next_submission_time(42.0)).unwrap();
    assert_eq!(first, 42.0);
    assert!(second > first);
}

#[test]
fn work_schema_constraints_and_cascades_are_enforced() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let owner = identity(Client::Codex, "owner");
    store.upsert_session(&session_update(&owner, 0.0)).unwrap();

    // No matching row in `sessions` for `codex/missing`: FOREIGN KEY.
    let missing_session = store
        .connection
        .execute(
            "INSERT INTO work_items(
                client, session_id, label, state, blocked_reason,
                submitted_at, updated_at, revision
             ) VALUES ('codex', 'missing', 'bad', 'active', NULL, 1, 1, 1)",
            [],
        )
        .unwrap_err();
    assert!(missing_session.to_string().contains("FOREIGN KEY constraint failed"), "{missing_session}");

    // 'draft' is not a valid work state: CHECK.
    let invalid_state = store
        .connection
        .execute(
            "INSERT INTO work_items(
                client, session_id, label, state, blocked_reason,
                submitted_at, updated_at, revision
             ) VALUES ('codex', 'owner', 'bad', 'draft', NULL, 1, 1, 1)",
            [],
        )
        .unwrap_err();
    assert!(invalid_state.to_string().contains("CHECK constraint failed"), "{invalid_state}");

    save_work(&mut store, &work_update(&owner)).unwrap();
    let work = store.work(&owner).unwrap().unwrap();
    let claim_id = work.claim("/repo").unwrap().id;

    // `codex/owner` already has a work item: UNIQUE(client, session_id).
    let duplicate_owner = store
        .connection
        .execute(
            "INSERT INTO work_items(
                client, session_id, label, state, blocked_reason,
                submitted_at, updated_at, revision
             ) VALUES ('codex', 'owner', 'duplicate', 'active', NULL, 2, 2, 1)",
            [],
        )
        .unwrap_err();
    assert!(duplicate_owner.to_string().contains("UNIQUE constraint failed"), "{duplicate_owner}");
    assert!(
        store
            .connection
            .execute("INSERT INTO work_scopes(claim_id, path, kind) VALUES (?1, 'bad', 'prefix')", [claim_id])
            .is_err()
    );
    assert!(
        store
            .connection
            .execute("INSERT INTO work_claims(work_id, repo_root) VALUES (?1, '/repo')", [work.id])
            .is_err()
    );
    store.update_delegate(&owner, "child", Some("test"), "active", 1.0).unwrap();
    store.end_session(&owner).unwrap();

    for table in ["work_items", "work_claims", "work_scopes", "work_baselines", "delegates"] {
        let count: i64 =
            store.connection.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0)).unwrap();
        assert_eq!(count, 0, "{table} did not cascade");
    }
}

#[test]
fn provider_cache_hook_health_and_dirt_observations_round_trip() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let cache = ProviderCacheRow {
        context_key: "ignored input context".to_owned(),
        client: Client::Codex,
        refreshed_at: 0.0,
        ok: true,
        source: "app-server".to_owned(),
        enabled: true,
        dropped: 2,
    };
    store.replace_provider_cache("cwd:/repo", std::slice::from_ref(&cache), 3.0).unwrap();
    let cached = store.provider_cache("cwd:/repo").unwrap();
    assert_eq!(cached[0].context_key, "cwd:/repo");
    assert_eq!(cached[0].refreshed_at, 3.0);
    assert_eq!(cached[0].dropped, 2);

    store.hook_error(Client::Codex, "SessionStart", &"x".repeat(100), 4.0).unwrap();
    let health = store.hook_health().unwrap();
    assert_eq!(health[0].last_error_code.as_ref().unwrap().chars().count(), 80);
    store.hook_success(Client::Codex, "SessionStart", 5.0).unwrap();
    let health = store.hook_health().unwrap();
    assert_eq!(health[0].last_error_code, None);
    assert_eq!(health[0].last_success_at, Some(5.0));

    let first = store.observe_dirt("/repo", &[("a".to_owned(), "one".to_owned())], 1.0).unwrap();
    let stable = store.observe_dirt("/repo", &[("a".to_owned(), "one".to_owned())], 2.0).unwrap();
    let changed = store.observe_dirt("/repo", &[("a".to_owned(), "two".to_owned())], 3.0).unwrap();
    assert_eq!(first[0].first_seen, 1.0);
    assert_eq!(stable[0].first_seen, 1.0);
    assert_eq!(changed[0].first_seen, 3.0);
}

#[test]
fn partial_dirt_observation_retains_omitted_dirty_paths_and_residual_owners() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let owner = identity(Client::Codex, "owner");
    let initial = [("relevant.rs".to_owned(), "one".to_owned()), ("omitted.rs".to_owned(), "two".to_owned())];
    store.observe_dirt("/repo", &initial, 1.0).unwrap();
    store
        .with_work_transaction(|transaction| {
            transaction.record_residual_owners("/repo", &["omitted.rs".to_owned()], &owner, 1.5)
        })
        .unwrap();

    let still_dirty = ["relevant.rs".to_owned(), "omitted.rs".to_owned()];
    let observations = store
        .observe_dirt_subset("/repo", &still_dirty, &[("relevant.rs".to_owned(), "updated".to_owned())], 2.0)
        .unwrap();
    let omitted = observations.iter().find(|observation| observation.path == "omitted.rs").unwrap();
    assert_eq!(omitted.first_seen, 1.0);
    assert_eq!(store.residual_owners("/repo").unwrap()[0].identity, owner);

    let pruned = store
        .observe_dirt_subset(
            "/repo",
            &["relevant.rs".to_owned()],
            &[("relevant.rs".to_owned(), "updated".to_owned())],
            3.0,
        )
        .unwrap();
    assert_eq!(pruned.iter().map(|observation| observation.path.as_str()).collect::<Vec<_>>(), ["relevant.rs"]);
    assert!(store.residual_owners("/repo").unwrap().is_empty());
}

#[test]
fn touched_paths_are_bounded_sorted_and_report_eviction() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let owner = identity(Client::Codex, "owner");
    store.upsert_session(&session_update(&owner, 0.0)).unwrap();
    let paths = (0..1_005).rev().map(|index| format!("src/{index:04}.rs")).collect::<Vec<_>>();

    store.record_touched(&owner, "/repo", &paths, 1.0).unwrap();

    let touched = store.touched(&owner, "/repo").unwrap();
    assert!(touched.truncated);
    assert_eq!(touched.paths.len(), 1_000);
    assert!(touched.paths.is_sorted());
    assert_eq!(touched.paths.first().map(String::as_str), Some("src/0005.rs"));
    assert_eq!(touched.paths.last().map(String::as_str), Some("src/1004.rs"));
}

#[test]
fn work_transaction_touched_in_repo_and_session_expose_soft_claim_evidence() {
    let temporary = tempdir().unwrap();
    let mut store = Store::open(temporary.path().join("state.db")).unwrap();
    let owner = identity(Client::Codex, "owner");
    let mut update = session_update(&owner, 5.0);
    update.state = SessionState::Idle;
    store.upsert_session(&update).unwrap();
    store.record_touched(&owner, "/repo", &["src/a.rs".to_owned(), "src/b.rs".to_owned()], 6.0).unwrap();

    store
        .with_work_transaction(|transaction| {
            let paths = transaction.touched_in_repo(&owner, "/repo", 0.0).unwrap();
            assert_eq!(paths, ["src/a.rs", "src/b.rs"]);
            assert!(transaction.touched_in_repo(&owner, "/other", 0.0).unwrap().is_empty());
            assert!(transaction.touched_in_repo(&owner, "/repo", 6.5).unwrap().is_empty());

            let session = transaction.session(&owner).unwrap().unwrap();
            assert_eq!(session.state, SessionState::Idle);
            assert_eq!(session.last_seen, 5.0);

            let stranger = identity(Client::Codex, "stranger");
            assert!(transaction.session(&stranger).unwrap().is_none());
            Ok(())
        })
        .unwrap();
}

#[test]
fn generated_ids_have_enough_entropy_for_durable_primary_keys() {
    let id = super::store::new_id();

    assert_eq!(id.len(), 16);
    assert!(id.bytes().all(|byte| byte.is_ascii_hexdigit()));
}

fn table_columns(connection: &Connection, table: &str) -> HashSet<String> {
    let mut statement = connection.prepare(&format!("PRAGMA table_info({table})")).unwrap();
    statement.query_map([], |row| row.get::<_, String>(1)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
}

fn table_names(connection: &Connection) -> HashSet<String> {
    let mut statement =
        connection.prepare("SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%'").unwrap();
    statement.query_map([], |row| row.get::<_, String>(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
}

fn foreign_key_targets(connection: &Connection, table: &str) -> HashSet<(String, String, String, String)> {
    let mut statement = connection.prepare(&format!("PRAGMA foreign_key_list({table})")).unwrap();
    statement
        .query_map([], |row| Ok((row.get(3)?, row.get(2)?, row.get(4)?, row.get(6)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}
