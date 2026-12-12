import type { SnapshotSchema } from "./snapshot-schema.js";

export type Snapshot = typeof SnapshotSchema.Type;
export type SnapshotScope = Snapshot["scope"];
export type ProviderCoverage = Snapshot["providers"][number];
export type SessionIdentity = NonNullable<Snapshot["self"]>;
export type Client = SessionIdentity["client"];
export type Session = Snapshot["sessions"][number];
export type SessionState = Session["state"];
export type Work = Snapshot["work"][number];
export type WorkState = Work["state"];
export type WorkClaim = Work["claims"][number];
export type WorkScope = WorkClaim["scopes"][number];
export type WorkScopeKind = WorkScope["kind"];
export type SnapshotDraft = Snapshot["drafts"][number];
export type SnapshotDraftClaim = SnapshotDraft["claims"][number];
export type Finding = Snapshot["findings"][number];
export type FindingKind = NonNullable<Finding["kind"]>;
export type FindingState = Finding["state"];
export type Delegate = Snapshot["delegates"][number];
export type Message = Snapshot["messages"][number];

export type WorkWithQueuePosition = Omit<Work, "claims"> & {
  claims: WorkClaimWithQueuePosition[];
};

export type WorkClaimWithQueuePosition = WorkClaim & {
  queuePosition?: number;
};

export type LaneSession = {
  session: Session;
  work?: WorkWithQueuePosition;
  delegates: Delegate[];
};

export type RepoLaneDraft = {
  draft: SnapshotDraft;
  who: string;
  scopeCount: number;
};

export type RepoLaneModel = {
  repoRoot: string;
  sessions: LaneSession[];
  unmatchedWork: WorkWithQueuePosition[];
  drafts: RepoLaneDraft[];
  lastActivity: number | null;
  handoffCount: number;
};
