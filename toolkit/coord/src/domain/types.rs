use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Client {
    Codex,
    Claude,
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub(crate) struct Identity {
    pub(crate) client: Client,
    pub(crate) session_id: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct ProcessFingerprint {
    pub(crate) pid: u32,
    pub(crate) start_token: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ProcessLiveness {
    Alive,
    Dead,
    Unknown,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SessionState {
    Idle,
    InFlight,
    Waiting,
    Working,
    Unknown,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WorkState {
    Active,
    Queued,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ScopeKind {
    Exact,
    Recursive,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Scope {
    pub(crate) path: String,
    pub(crate) kind: ScopeKind,
}

impl Scope {
    pub(crate) const fn is_recursive(&self) -> bool {
        matches!(self.kind, ScopeKind::Recursive)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OutcomeKind {
    Active,
    Blocked,
    Done,
    Draft,
    Message,
    Ready,
    Released,
    Timeout,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Outcome {
    pub(crate) kind: OutcomeKind,
    pub(crate) code: u8,
    pub(crate) detail: String,
    pub(crate) paths: Vec<String>,
    pub(crate) holders: Vec<String>,
    pub(crate) broad_paths: Vec<String>,
    /// Whole seconds until relevant unattributed dirt settles; guidance only, never printed to stdout.
    pub(crate) settles_in: Option<u64>,
    /// Held scopes that this submission stopped protecting; guidance only, never printed to stdout.
    pub(crate) dropped: Option<DroppedScopes>,
    /// The claim vector of a refused expansion of active work, for `--wait`; never printed to stdout.
    pub(crate) requested: Vec<ClaimScopes>,
    /// Why waiting cannot grant a refused expansion; guidance only, never printed to stdout.
    pub(crate) deadlock: Option<Box<Deadlock>>,
}

/// The scopes of one repository in a claim vector.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct ClaimScopes {
    pub(crate) repo_root: String,
    pub(crate) scopes: Vec<Scope>,
}

/// What this session keeps from sessions that its own refused expansion waits for.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Deadlock {
    /// Display names of those sessions.
    pub(crate) waiters: Vec<String>,
    pub(crate) held: Vec<ClaimScopes>,
    /// `(repository root, path)` of this session's residual dirt.
    pub(crate) uncommitted: Vec<(String, String)>,
    /// `held` is everything that this session holds.
    pub(crate) whole_claim: bool,
}

/// Held scopes that a new claim vector no longer covers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DroppedScopes {
    pub(crate) claims: Vec<DroppedClaim>,
    pub(crate) relabeled: bool,
    /// Whether the work spans repositories, so that its paths are reported as absolute.
    pub(crate) qualified: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DroppedClaim {
    pub(crate) repo_root: String,
    pub(crate) scopes: Vec<Scope>,
    /// Dirty released paths that keep residual ownership.
    pub(crate) residual_paths: Vec<String>,
    /// The new claim vector no longer claims this repository at all.
    pub(crate) repository_dropped: bool,
}

impl Outcome {
    pub(crate) fn new(kind: OutcomeKind, code: u8, detail: impl Into<String>) -> Self {
        Self {
            kind,
            code,
            detail: detail.into(),
            paths: Vec::new(),
            holders: Vec::new(),
            broad_paths: Vec::new(),
            settles_in: None,
            dropped: None,
            requested: Vec::new(),
            deadlock: None,
        }
    }

    pub(crate) fn with_paths(mut self, paths: Vec<String>) -> Self {
        self.paths = paths;
        self
    }

    pub(crate) fn line(&self) -> String {
        let mut fields = vec![self.kind.name().to_owned()];
        if !self.detail.is_empty() {
            fields.push(self.detail.clone());
        }
        fields.extend(self.paths.iter().cloned());
        fields.join("\t")
    }
}

impl OutcomeKind {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Active => "ACTIVE",
            Self::Blocked => "BLOCKED",
            Self::Done => "DONE",
            Self::Draft => "DRAFT",
            Self::Message => "MESSAGE",
            Self::Ready => "READY",
            Self::Released => "RELEASED",
            Self::Timeout => "TIMEOUT",
            Self::Unknown => "UNKNOWN",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum FindingKind {
    Bug,
    Docs,
    Improvement,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum FindingState {
    Pending,
    HandedOff,
    Fixed,
    Stale,
    Rejected,
    Duplicate,
}

impl FindingState {
    pub(crate) const fn is_terminal(self) -> bool {
        matches!(self, Self::Fixed | Self::Stale | Self::Rejected | Self::Duplicate)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct FindingSummary {
    pub(crate) id: String,
    pub(crate) repo_root: String,
    pub(crate) summary: String,
    pub(crate) kind: Option<FindingKind>,
    pub(crate) state: FindingState,
    pub(crate) paths: Vec<String>,
    pub(crate) created_at: f64,
    pub(crate) updated_at: f64,
    pub(crate) terminal_at: Option<f64>,
    pub(crate) handoff_path: Option<String>,
    pub(crate) commit_oid: Option<String>,
    pub(crate) canonical_id: Option<String>,
    pub(crate) sighting_count: usize,
    pub(crate) triaging: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct ProviderReport {
    pub(crate) client: Client,
    pub(crate) ok: bool,
    pub(crate) source: String,
    pub(crate) enabled: bool,
    pub(crate) dropped: usize,
    pub(crate) error: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct InventoryResult {
    pub(crate) complete: bool,
    pub(crate) providers: Vec<ProviderReport>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SnapshotScopeKindV2 {
    Cwd,
    Machine,
    Repo,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct SnapshotScopeV2 {
    pub(crate) kind: SnapshotScopeKindV2,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) repo_root: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct SnapshotSessionV2 {
    #[serde(flatten)]
    pub(crate) identity: Identity,
    pub(crate) cwd: String,
    pub(crate) repo_root: Option<String>,
    pub(crate) state: SessionState,
    pub(crate) callsign: Option<String>,
    pub(crate) name: Option<String>,
    pub(crate) waiting_for: Option<String>,
    pub(crate) permission_mode: Option<String>,
    pub(crate) coordination_waived: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) delegate_count: Option<usize>,
    pub(crate) pid: Option<u32>,
    pub(crate) source: String,
    pub(crate) started_at: f64,
    pub(crate) last_seen: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct SnapshotWorkClaimV2 {
    pub(crate) repo_root: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) blocked_reason: Option<String>,
    pub(crate) scope_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) scopes: Option<Vec<Scope>>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct SnapshotWorkV2 {
    pub(crate) id: i64,
    #[serde(flatten)]
    pub(crate) identity: Identity,
    pub(crate) label: String,
    pub(crate) state: WorkState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) blocked_reason: Option<String>,
    pub(crate) scope_count: usize,
    pub(crate) claims: Vec<SnapshotWorkClaimV2>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) submitted_at: Option<f64>,
    pub(crate) updated_at: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct SnapshotDraftClaimV2 {
    pub(crate) repo_root: String,
    pub(crate) scope_count: usize,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct SnapshotDraftV2 {
    pub(crate) id: String,
    pub(crate) name: Option<String>,
    pub(crate) owner: Option<Identity>,
    pub(crate) label: String,
    pub(crate) created_at: f64,
    pub(crate) updated_at: f64,
    pub(crate) claims: Vec<SnapshotDraftClaimV2>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct SnapshotDelegateV2 {
    pub(crate) parent_client: Client,
    pub(crate) parent_session_id: String,
    pub(crate) agent_id: String,
    pub(crate) agent_type: Option<String>,
    pub(crate) state: String,
    pub(crate) last_seen: f64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct SnapshotHandoffV4 {
    pub(crate) repo_root: String,
    pub(crate) count: usize,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct OutsideScopeV2 {
    pub(crate) sessions: usize,
    pub(crate) directories: usize,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct SnapshotV2 {
    pub(crate) schema_version: u32,
    pub(crate) complete: bool,
    pub(crate) scope: SnapshotScopeV2,
    #[serde(rename = "self")]
    pub(crate) self_identity: Option<Identity>,
    pub(crate) providers: Vec<ProviderReport>,
    pub(crate) sessions: Vec<SnapshotSessionV2>,
    pub(crate) work: Vec<SnapshotWorkV2>,
    pub(crate) drafts: Vec<SnapshotDraftV2>,
    pub(crate) findings: Vec<FindingSummary>,
    pub(crate) handoffs: Vec<SnapshotHandoffV4>,
    pub(crate) delegates: Vec<SnapshotDelegateV2>,
    pub(crate) outside_scope: OutsideScopeV2,
}
