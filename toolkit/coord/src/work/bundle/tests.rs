use super::*;
use crate::domain::{Client, ScopeKind};
fn scope(path: impl Into<String>, recursive: bool) -> Scope {
    Scope { path: path.into(), kind: if recursive { ScopeKind::Recursive } else { ScopeKind::Exact } }
}
fn claim(root: &str, scopes: Vec<Scope>) -> WorkClaimRequest {
    WorkClaimRequest { repo_root: PathBuf::from(root), scopes }
}
fn work(identity: &str, state: WorkState, claims: Vec<WorkClaimRequest>, submitted_at: f64) -> WorkRow {
    WorkRow {
        id: 1,
        identity: Identity { client: Client::Codex, session_id: identity.to_owned() },
        label: identity.to_owned(),
        state,
        blocked_reason: None,
        claims: claims
            .into_iter()
            .enumerate()
            .map(|(id, claim)| WorkClaimRow {
                id: id as i64,
                repo_root: claim.repo_root.to_string_lossy().into_owned(),
                blocked_reason: None,
                scopes: claim.scopes,
            })
            .collect(),
        submitted_at: Some(submitted_at),
        updated_at: submitted_at,
        revision: 1,
    }
}
#[test]
fn claim_vector_coverage_is_repository_local() {
    let old = work(
        "owner",
        WorkState::Queued,
        vec![claim("/a", vec![scope("src", true)]), claim("/b", vec![scope("tests", true)])],
        1.0,
    );
    assert!(work_vector_covers_requests(&old, &[claim("/a", vec![scope("src/lib.rs", false)])]));
    assert!(!work_vector_covers_requests(&old, &[claim("/a", vec![scope("tests/unit.rs", false)])]));
    assert!(!work_vector_covers_requests(&old, &[claim("/c", vec![scope("src/lib.rs", false)])]));
}

#[test]
fn overlap_and_fifo_use_the_contenders_matching_repository_claim() {
    let owner = Identity { client: Client::Codex, session_id: "owner".to_owned() };
    let contender = work(
        "other",
        WorkState::Queued,
        vec![claim("/a", vec![scope("unrelated.rs", false)]), claim("/b", vec![scope("src/lib.rs", false)])],
        1.0,
    );
    assert!(
        blockers(
            std::slice::from_ref(&contender),
            &owner,
            "/a",
            &[scope("src/lib.rs", false)],
            WorkState::Queued,
            Some(2.0),
        )
        .is_empty()
    );
    assert_eq!(
        blockers(
            std::slice::from_ref(&contender),
            &owner,
            "/b",
            &[scope("src/lib.rs", false)],
            WorkState::Queued,
            Some(2.0),
        )
        .len(),
        1
    );
    assert!(
        blockers(&[contender], &owner, "/b", &[scope("src/lib.rs", false)], WorkState::Queued, Some(0.5),).is_empty()
    );
}

#[test]
fn draft_submission_rejects_a_changed_work_revision() {
    let expected = work("owner", WorkState::Active, vec![claim("/a", vec![scope("a.rs", false)])], 1.0);
    let current = WorkRow { revision: 2, ..expected.clone() };
    let submission = Submission::Draft { id: 1, updated_at: 1.0, extra_delete: None, pin: None };
    assert!(verify_submission(Some(&expected), Some(&expected), submission, false).is_ok());
    let error = verify_submission(Some(&current), Some(&expected), submission, false).unwrap_err();
    assert_eq!(error.to_string(), "work item changed during arbitration");
}

#[test]
fn bundle_paths_are_absolute_and_deterministic() {
    let claims =
        vec![claim("/a", vec![scope("z.rs", false), scope("a.rs", false)]), claim("/b", vec![scope("src", true)])];
    assert_eq!(request_paths(&claims, true), ["/a/z.rs", "/a/a.rs", "/b/src"]);
    assert_eq!(super::super::qualify_path("/a", "."), "/a");
}
