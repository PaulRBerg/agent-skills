import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, test } from "bun:test";
import { fileURLToPath } from "node:url";
import { withCommittedSkillSource } from "./committed-skill-source";

type InstallTarget = "claude-code" | "codex" | "shared";
type Drift = { kind: string; skill: string; target: string };
type RepoClaim = { paths: Array<{ path: string; scope: "file" | "recursive" }>; root: string };
type PlanJson = {
  clean: boolean;
  drifts: Drift[];
  driftSkills: string[];
  filters: string[];
  groups: Record<"claude" | "codex" | "remove" | "shared", string[]>;
  head: string;
  repos: RepoClaim[];
  selectedCount: number;
};
type LockEntry = Record<string, unknown>;
type CliLock = { [key: string]: unknown; skills: Record<string, LockEntry>; version: number };

const repository = "PaulRBerg/agent-skills";
const sourceUrl = "https://github.com/PaulRBerg/agent-skills.git";
const scriptPath = path.join(
  path.resolve(path.dirname(fileURLToPath(import.meta.url)), ".."),
  "scripts",
  "publish-skills.ts",
);

type Fixture = {
  agentsRoot: string;
  claudeRoot: string;
  codexRoot: string;
  commandLog: string;
  env: NodeJS.ProcessEnv;
  fakeBunx: string;
  head: string;
  lockFile: string;
  processLock: string;
  remoteRoot: string;
  root: string;
  sourceRoot: string;
};

const temporaryRoots: string[] = [];

afterEach(() => {
  for (const root of temporaryRoots.splice(0)) fs.rmSync(root, { force: true, recursive: true });
});

test("committed check ignores staged, working-tree, untracked, and deleted source changes", () => {
  const fixture = createFixture();
  const skills = path.join(fixture.sourceRoot, "skills");
  fs.appendFileSync(path.join(skills, "alpha", "SKILL.md"), "staged\n");
  fs.chmodSync(path.join(skills, "alpha", "scripts", "run.sh"), 0o644);
  writeSkill(fixture.sourceRoot, "staged-new", "shared");
  git(fixture.sourceRoot, "add", "skills");
  fs.appendFileSync(path.join(skills, "alpha", "SKILL.md"), "unstaged\n");
  fs.writeFileSync(path.join(skills, "beta", "SKILL.md"), skillMarkdown("beta", "codex"));
  writeSkill(fixture.sourceRoot, "untracked-new", "shared");
  git(fixture.sourceRoot, "rm", "-rq", "skills/gamma");
  const committed = runJson(fixture, "check", "--committed", "--json");
  assert.equal(committed.result.status, 0, committed.result.stderr);
  assert.equal(committed.json.clean, true);
  assert.equal(committed.json.selectedCount, 3);
  assert.equal(committed.json.head, fixture.head);
  const ordinary = runJson(fixture, "check", "--json");
  assert.equal(ordinary.result.status, 1, ordinary.result.stderr);
  for (const name of ["alpha", "beta", "gamma", "staged-new", "untracked-new"]) {
    assert(ordinary.json.driftSkills.includes(name), name);
  }
  fs.rmSync(skills, { recursive: true });
  assert.equal(run(fixture, "check", "--committed").status, 0);
});

test("committed check detects committed unpublished changes, additions, and deletions", () => {
  const fixture = createFixture();
  fs.appendFileSync(path.join(fixture.sourceRoot, "skills", "alpha", "SKILL.md"), "committed\n");
  writeSkill(fixture.sourceRoot, "new-skill", "shared");
  git(fixture.sourceRoot, "rm", "-rq", "skills/gamma");
  git(fixture.sourceRoot, "add", "skills");
  git(fixture.sourceRoot, "commit", "-m", "unpublished skills");
  const { json, result } = runJson(fixture, "check", "--committed", "--json");
  assert.equal(result.status, 1, result.stderr);
  assert(hasDrift(json, "alpha", "content"));
  assert(hasDrift(json, "alpha", "lock-skill-folder-hash"));
  assert(hasDrift(json, "new-skill", "missing"));
  assert(hasDrift(json, "gamma", "deleted-install"));
});

test("committed check preserves installed content, mode, layout, symlink, and lock checks", () => {
  const fixture = createFixture();
  fs.appendFileSync(path.join(fixture.agentsRoot, "skills", "alpha", "SKILL.md"), "drift\n");
  fs.chmodSync(path.join(fixture.agentsRoot, "skills", "gamma", "scripts", "run.sh"), 0o644);
  fs.rmSync(path.join(fixture.claudeRoot, "skills", "alpha"));
  fs.symlinkSync("wrong", path.join(fixture.claudeRoot, "skills", "alpha"));
  fs.mkdirSync(path.join(fixture.codexRoot, "skills", "beta"), { recursive: true });
  const lock = readLock(fixture);
  lock.skills.beta!.sourceUrl = "wrong";
  writeLock(fixture, lock);
  const { json, result } = runJson(fixture, "check", "--committed", "--json");
  assert.equal(result.status, 1, result.stderr);
  for (const [name, kind] of [
    ["alpha", "content"],
    ["alpha", "symlink"],
    ["gamma", "mode"],
    ["beta", "forbidden-copy"],
    ["beta", "lock-source-url"],
  ])
    assert(hasDrift(json, name!, kind!));
});

test("committed snapshots preserve blob bytes and modes, ignore archive attributes, pin HEAD, and clean up", () => {
  const fixture = createFixture();
  const skill = path.join(fixture.sourceRoot, "skills", "alpha");
  fs.symlinkSync("scripts/run.sh", path.join(skill, "run-link"));
  fs.writeFileSync(path.join(skill, "binary"), Buffer.from([0, 10, 255, 1]));
  fs.writeFileSync(path.join(skill, ".gitattributes"), "binary export-ignore\nSKILL.md export-subst\n");
  git(fixture.sourceRoot, "add", "skills");
  git(fixture.sourceRoot, "commit", "-m", "objects");
  const head = git(fixture.sourceRoot, "rev-parse", "HEAD");
  const installed = path.join(fixture.agentsRoot, "skills", "alpha");
  fs.symlinkSync("scripts/run.sh", path.join(installed, "run-link"));
  fs.copyFileSync(path.join(skill, "binary"), path.join(installed, "binary"));
  fs.copyFileSync(path.join(skill, ".gitattributes"), path.join(installed, ".gitattributes"));
  const lock = readLock(fixture);
  lock.skills.alpha = lockEntry(fixture, "alpha");
  writeLock(fixture, lock);
  assert.equal(run(fixture, "check", "--committed").status, 0);
  fs.rmSync(path.join(skill, "run-link"));
  fs.symlinkSync("different", path.join(skill, "run-link"));
  assert.equal(run(fixture, "check", "--committed").status, 0);
  fs.rmSync(path.join(installed, "run-link"));
  fs.symlinkSync("different", path.join(installed, "run-link"));
  assert.equal(run(fixture, "check", "--committed").status, 1);
  let snapshotRoot = "";
  withCommittedSkillSource(fixture.sourceRoot, (snapshot) => {
    snapshotRoot = snapshot.root;
    git(fixture.sourceRoot, "commit", "--allow-empty", "-m", "advance HEAD");
    assert.equal(snapshot.head, head);
    assert(snapshot.files.includes("skills/alpha/binary"));
    const root = path.join(snapshot.root, "skills", "alpha");
    assert.deepEqual(fs.readFileSync(path.join(root, "binary")), Buffer.from([0, 10, 255, 1]));
    assert.equal(fs.readlinkSync(path.join(root, "run-link")), "scripts/run.sh");
    assert.equal(fs.statSync(path.join(root, "scripts", "run.sh")).mode & 0o111, 0o111);
  });
  assert.equal(fs.existsSync(snapshotRoot), false);
  assert.throws(
    () =>
      withCommittedSkillSource(fixture.sourceRoot, (snapshot) => {
        snapshotRoot = snapshot.root;
        throw new Error("inspection failed");
      }),
    /inspection failed/,
  );
  assert.equal(fs.existsSync(snapshotRoot), false);
});

test("committed check accepts the folder hash fallback and rejects use with plan or apply", () => {
  const fixture = createFixture();
  const lock = readLock(fixture);
  lock.skills.alpha!.skillFolderHash = "c9000b024f254c44c09681569da510500d6e5fa3e77b33772fe77e0c721356b9";
  writeLock(fixture, lock);
  assert.equal(run(fixture, "check", "--committed", "--skill", "alpha").status, 0);
  for (const command of ["plan", "apply"]) {
    const result = run(fixture, command, "--committed");
    assert.equal(result.status, 2);
    assert.match(result.stderr, /--committed is available only for check/);
  }
  assert.equal(fs.existsSync(fixture.commandLog), false);
});

test("plan and check cover clean shared and restricted installs, content, modes, and filters", () => {
  const fixture = createFixture();
  const clean = runJson(fixture, "plan", "--json");
  assert.equal(clean.result.status, 0, clean.result.stderr);
  assert.equal(clean.json.clean, true);
  assert.equal(clean.json.selectedCount, 3);
  assert.deepEqual(clean.json.filters, []);
  assert.equal(clean.json.head, fixture.head);
  assert.deepEqual(clean.json.repos, []);
  assert.equal(run(fixture, "check").status, 0);

  fs.appendFileSync(path.join(fixture.agentsRoot, "skills", "alpha", "SKILL.md"), "drift\n");
  fs.chmodSync(path.join(fixture.agentsRoot, "skills", "gamma", "scripts", "run.sh"), 0o644);
  fs.appendFileSync(path.join(fixture.claudeRoot, "skills", "beta", "SKILL.md"), "drift\n");

  const alpha = runJson(fixture, "plan", "--json", "--skill", "alpha");
  assert.equal(alpha.json.selectedCount, 1);
  assert.deepEqual(alpha.json.filters, ["alpha"]);
  assert(alpha.json.drifts.some((drift) => drift.skill === "alpha" && drift.kind === "content"));
  assert(!alpha.json.drifts.some((drift) => drift.skill === "beta"));
  assert.deepEqual(alpha.json.repos, [
    { paths: [{ path: "skills/alpha", scope: "recursive" }], root: fixture.agentsRoot },
  ]);

  const gamma = runJson(fixture, "plan", "--json", "--skill", "gamma");
  assert(gamma.json.drifts.some((drift) => drift.kind === "mode"));
  assert.equal(run(fixture, "check", "--skill", "alpha").status, 1);
});

test("planner detects target layout, symlink, deletion, and stale lock metadata", () => {
  const fixture = createFixture();
  const alphaLink = path.join(fixture.claudeRoot, "skills", "alpha");
  fs.rmSync(alphaLink);
  fs.symlinkSync("../wrong", alphaLink);
  fs.cpSync(path.join(fixture.sourceRoot, "skills", "beta"), path.join(fixture.agentsRoot, "skills", "beta"), {
    recursive: true,
  });

  const lock = readLock(fixture);
  lock.skills.gone = lockEntry(fixture, "alpha", { skillPath: "skills/gone/SKILL.md" });
  lock.skills.gamma = {
    ...lock.skills.gamma,
    skillFolderHash: "0000000000000000000000000000000000000000",
    skillPath: "old/gamma/SKILL.md",
    source: "someone/else",
    sourceUrl: "https://example.com/else.git",
  };
  writeLock(fixture, lock);
  fs.cpSync(path.join(fixture.sourceRoot, "skills", "alpha"), path.join(fixture.agentsRoot, "skills", "gone"), {
    recursive: true,
  });
  fs.symlinkSync(
    path.relative(path.join(fixture.claudeRoot, "skills"), path.join(fixture.agentsRoot, "skills", "gone")),
    path.join(fixture.claudeRoot, "skills", "gone"),
  );

  const { json, result } = runJson(fixture, "plan", "--json");
  assert.equal(result.status, 0, result.stderr);
  assert(hasDrift(json, "alpha", "symlink"));
  assert(hasDrift(json, "beta", "forbidden-copy"));
  assert(hasDrift(json, "gone", "deleted"));
  assert(hasDrift(json, "gone", "deleted-install"));
  assert(hasDrift(json, "gamma", "lock-source"));
  assert(hasDrift(json, "gamma", "lock-source-url"));
  assert(hasDrift(json, "gamma", "lock-skill-path"));
  assert(hasDrift(json, "gamma", "lock-skill-folder-hash"));
  assert(json.groups.remove.includes("beta"));
  assert(json.groups.remove.includes("gone"));

  const agentsClaim = json.repos.find((claim) => claim.root === fixture.agentsRoot);
  const claudeClaim = json.repos.find((claim) => claim.root === fixture.claudeRoot);
  assert(agentsClaim, "expected an agents-root claim");
  assert(claudeClaim, "expected a claude-root claim");
  assert.deepEqual(
    agentsClaim.paths.find((entry) => entry.path === "skills/gone"),
    { path: "skills/gone", scope: "recursive" },
  );
  assert.deepEqual(
    claudeClaim.paths.find((entry) => entry.path === "skills/gone"),
    { path: "skills/gone", scope: "file" },
  );
});

test("planner accepts the skills CLI SHA-256 folder hash fallback", () => {
  const fixture = createFixture();
  const lock = readLock(fixture);
  // skills@1.7.0 computeSkillFolderHash output for the alpha fixture skill.
  lock.skills.alpha = lockEntry(fixture, "alpha", {
    skillFolderHash: "c9000b024f254c44c09681569da510500d6e5fa3e77b33772fe77e0c721356b9",
  });
  lock.skills.beta = lockEntry(fixture, "beta", { skillFolderHash: "0".repeat(64) });
  writeLock(fixture, lock);

  assert.equal(run(fixture, "check", "--skill", "alpha").status, 0);
  const { json, result } = runJson(fixture, "plan", "--json");
  assert.equal(result.status, 0, result.stderr);
  assert(!json.drifts.some((drift) => drift.skill === "alpha"));
  assert(hasDrift(json, "beta", "lock-skill-folder-hash"));
});

test("planner rejects invalid source and CLI lock metadata", () => {
  const invalidTarget = createFixture();
  const skillFile = path.join(invalidTarget.sourceRoot, "skills", "beta", "SKILL.md");
  fs.writeFileSync(skillFile, skillMarkdown("beta", "invalid-target"));
  const targetResult = run(invalidTarget, "plan");
  assert.equal(targetResult.status, 2);
  assert.match(targetResult.stderr, /invalid metadata\.install-targets/);

  const malformed = createFixture();
  fs.writeFileSync(malformed.lockFile, "{not-json\n");
  const malformedResult = run(malformed, "plan");
  assert.equal(malformedResult.status, 2);
  assert.match(malformedResult.stderr, /Malformed skills CLI lock/);

  const wrongVersion = createFixture();
  writeLock(wrongVersion, { skills: {}, version: 2 });
  const versionResult = run(wrongVersion, "plan");
  assert.equal(versionResult.status, 2);
  assert.match(versionResult.stderr, /expected skills CLI lock version 3/);
});

test("planner reads install targets from any valid YAML metadata layout", () => {
  const fixture = createFixture();
  const skillsRoot = path.join(fixture.sourceRoot, "skills");
  fs.writeFileSync(
    path.join(skillsRoot, "beta", "SKILL.md"),
    "---\nmetadata:\n    install-targets: 'claude-code'\nname: beta\ndescription: beta\n---\n",
  );
  fs.writeFileSync(
    path.join(skillsRoot, "gamma", "SKILL.md"),
    "---\nmetadata: { install-targets: codex }\nname: gamma\ndescription: gamma\n---\n",
  );

  const { json, result } = runJson(fixture, "plan", "--json");
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(json.groups.claude, ["beta"]);
  assert.deepEqual(json.groups.codex, ["gamma"]);
  assert.deepEqual(json.groups.remove, []);
});

test("planner rejects frontmatter name that does not match its directory", () => {
  const fixture = createFixture();
  const skillFile = path.join(fixture.sourceRoot, "skills", "beta", "SKILL.md");
  const original = fs.readFileSync(skillFile, "utf8");
  fs.writeFileSync(skillFile, original.replace("name: beta", "name: not-beta"));
  const result = run(fixture, "plan");
  assert.equal(result.status, 2);
  assert.match(result.stderr, /does not match directory/);
});

test("pure-remove plans claim only the installed repository", () => {
  const fixture = createFixture();
  const lock = readLock(fixture);
  lock.skills.gone = lockEntry(fixture, "alpha", { skillPath: "skills/gone/SKILL.md" });
  writeLock(fixture, lock);
  fs.cpSync(path.join(fixture.sourceRoot, "skills", "alpha"), path.join(fixture.agentsRoot, "skills", "gone"), {
    recursive: true,
  });

  const { json, result } = runJson(fixture, "plan", "--json", "--skill", "gone");
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(json.groups.remove, ["gone"]);
  assert.deepEqual(json.repos, [{ paths: [{ path: "skills/gone", scope: "recursive" }], root: fixture.agentsRoot }]);
});

test("apply batches one remove and one add per target group, then verifies clean state", () => {
  const fixture = createFixture();
  driftInstalledSkill(fixture, "alpha", "agents");
  driftInstalledSkill(fixture, "beta", "claude");
  driftInstalledSkill(fixture, "gamma", "agents");
  const lock = readLock(fixture);
  lock.skills.gone = lockEntry(fixture, "alpha", { skillPath: "skills/gone/SKILL.md" });
  writeLock(fixture, lock);

  const result = run(fixture, "apply", "--expected-head", fixture.head);
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /Apply completed and verified/);
  const commands = readCommandLog(fixture);
  assert.equal(commands.length, 4);
  assert(commands.every((args) => args[0] === "skills@1.7.0"));
  assert.deepEqual(commands.map(commandKind), ["remove", "shared", "claude", "codex"]);
  assert.equal(run(fixture, "check").status, 0);
  assert.equal(readLock(fixture).skills.gone, undefined);
});

test("scoped check accepts a completed source deletion but still rejects unknown names", () => {
  const fixture = createFixture();
  const head = deleteFixtureSkill(fixture, "gamma");

  const applied = run(fixture, "apply", "--expected-head", head, "--skill", "gamma");
  assert.equal(applied.status, 0, applied.stderr);
  const checked = run(fixture, "check", "--skill", "gamma");
  assert.equal(checked.status, 0, checked.stderr);
  const unknown = run(fixture, "check", "--skill", "never-existed");
  assert.notEqual(unknown.status, 0);
  assert.match(unknown.stderr, /Unknown source-owned skill: never-existed/);
});

test("apply rejects staged and unstaged source deletions before removing installed skills", () => {
  for (const staged of [false, true]) {
    const fixture = createFixture();
    const installed = path.join(fixture.agentsRoot, "skills", "gamma", "SKILL.md");
    if (staged) git(fixture.sourceRoot, "rm", "-rq", "skills/gamma");
    else fs.rmSync(path.join(fixture.sourceRoot, "skills", "gamma"), { recursive: true });

    const result = run(fixture, "apply", "--expected-head", fixture.head, "--skill", "gamma");
    assert.equal(result.status, 1, result.stderr);
    assert.match(result.stderr, /selected source paths are dirty/);
    assert.deepEqual(readCommandLog(fixture), []);
    assert(fs.existsSync(installed));
    assert.equal(readLock(fixture).skills.gamma?.source, repository);
  }
});

test("a named historical deletion rejects a foreign lock entry and preserves the installation", () => {
  const fixture = createFixture();
  const lock = readLock(fixture);
  lock.skills.gamma!.source = "elsewhere/skills";
  writeLock(fixture, lock);
  const active = runJson(fixture, "check", "--json", "--skill", "gamma");
  assert.equal(active.result.status, 1, active.result.stderr);
  assert(hasDrift(active.json, "gamma", "lock-source"));
  const head = deleteFixtureSkill(fixture, "gamma");

  const unscoped = runJson(fixture, "plan", "--json");
  assert.equal(unscoped.result.status, 0, unscoped.result.stderr);
  assert.deepEqual(unscoped.json.groups.remove, []);
  const plan = run(fixture, "plan", "--skill", "gamma");
  assert.equal(plan.status, 2, plan.stderr);
  assert.match(plan.stderr, /Ambiguous ownership for deleted skill gamma/);
  const apply = run(fixture, "apply", "--expected-head", head, "--skill", "gamma");
  assert.equal(apply.status, 1, apply.stderr);
  assert.match(apply.stderr, /Ambiguous ownership for deleted skill gamma/);
  assert.deepEqual(readCommandLog(fixture), []);
  assert(fs.existsSync(path.join(fixture.agentsRoot, "skills", "gamma", "SKILL.md")));
  assert.deepEqual(readLock(fixture), lock);
});

test("apply verifies stale installs after lock removal and reports exact history-only cleanup paths", () => {
  const fixture = createFixture();
  const head = deleteFixtureSkill(fixture, "alpha");
  const args = ["apply", "--expected-head", head, "--skill", "alpha"];
  fixture.env.FAKE_SKILLS_KEEP_REMOVED_PATHS = "1";

  const incomplete = run(fixture, ...args);
  assert.equal(incomplete.status, 1, incomplete.stderr);
  assert.match(incomplete.stderr, /verification found 2 residual drift findings: alpha/);
  assert.equal(readLock(fixture).skills.alpha, undefined);
  assert.match(incomplete.stdout, /Changed global paths:\n  none\n/);

  delete fixture.env.FAKE_SKILLS_KEEP_REMOVED_PATHS;
  const completed = run(fixture, ...args);
  assert.equal(completed.status, 0, completed.stderr);
  const paths = [fixture.agentsRoot, fixture.claudeRoot].map((root) => path.join(root, "skills", "alpha"));
  assert.deepEqual(completed.stdout.split("\n").slice(2), [
    "Changed global paths:",
    ...paths.map((installed) => `  ${installed}`),
    "CLI lock changed: no",
    "",
  ]);
  assert.equal(run(fixture, "check", "--skill", "alpha").status, 0);
});

test("apply guards reject dirty sources, HEAD and upstream mismatches, malformed locks, and concurrent runs", () => {
  const dirty = createFixture();
  fs.appendFileSync(path.join(dirty.sourceRoot, "skills", "alpha", "SKILL.md"), "dirty\n");
  const dirtyResult = run(dirty, "apply", "--expected-head", dirty.head, "--skill", "alpha");
  assert.equal(dirtyResult.status, 1);
  assert.match(dirtyResult.stderr, /selected source paths are dirty/);

  const headMismatch = createFixture();
  const oldHead = headMismatch.head;
  commitFixtureFile(headMismatch, "README.md", "new head\n", true);
  const headResult = run(headMismatch, "apply", "--expected-head", oldHead, "--skill", "alpha");
  assert.equal(headResult.status, 1);
  assert.match(headResult.stderr, /HEAD is .* expected/);

  const upstreamMismatch = createFixture();
  commitFixtureFile(upstreamMismatch, "README.md", "ahead\n", false);
  const upstreamResult = run(
    upstreamMismatch,
    "apply",
    "--expected-head",
    git(upstreamMismatch.sourceRoot, "rev-parse", "HEAD"),
    "--skill",
    "alpha",
  );
  assert.equal(upstreamResult.status, 1);
  assert.match(upstreamResult.stderr, /does not equal upstream/);

  const malformed = createFixture();
  fs.writeFileSync(malformed.lockFile, "{");
  const malformedResult = run(malformed, "apply", "--expected-head", malformed.head);
  assert.equal(malformedResult.status, 1);
  assert.match(malformedResult.stderr, /Malformed skills CLI lock/);

  const concurrent = createFixture();
  fs.mkdirSync(concurrent.processLock);
  const concurrentResult = run(concurrent, "apply", "--expected-head", concurrent.head);
  assert.equal(concurrentResult.status, 2);
  assert.match(concurrentResult.stderr, /another publish-skills apply holds/);
  assert.equal(readCommandLog(concurrent).length, 0);
});

test("partial apply failures report completed groups and exact changed global paths", () => {
  const fixture = createFixture();
  driftInstalledSkill(fixture, "alpha", "agents");
  driftInstalledSkill(fixture, "beta", "claude");
  fixture.env.FAKE_SKILLS_FAIL_MATCH = "--skill beta";

  const result = run(fixture, "apply", "--expected-head", fixture.head, "--skill", "alpha", "--skill", "beta");
  assert.equal(result.status, 1);
  assert.match(result.stdout, /Apply stopped with partial progress/);
  assert.match(result.stdout, /shared: alpha/);
  assert.match(result.stdout, new RegExp(escapeRegExp(path.join(fixture.agentsRoot, "skills", "alpha"))));
  const plan = runJson(fixture, "plan", "--json", "--skill", "alpha", "--skill", "beta").json;
  assert(!plan.driftSkills.includes("alpha"));
  assert(plan.driftSkills.includes("beta"));
});

function createFixture(): Fixture {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "publish-skills-test-"));
  temporaryRoots.push(root);
  const fixture: Fixture = {
    agentsRoot: path.join(root, ".agents"),
    claudeRoot: path.join(root, ".claude"),
    codexRoot: path.join(root, ".codex"),
    commandLog: path.join(root, "commands.jsonl"),
    env: {},
    fakeBunx: "",
    head: "",
    lockFile: path.join(root, "state", ".skill-lock.json"),
    processLock: path.join(root, "state", "publish.lock"),
    remoteRoot: path.join(root, "remote.git"),
    root,
    sourceRoot: path.join(root, "source"),
  };
  for (const directory of [
    fixture.agentsRoot,
    fixture.claudeRoot,
    fixture.codexRoot,
    path.dirname(fixture.lockFile),
    fixture.sourceRoot,
  ]) {
    fs.mkdirSync(directory, { recursive: true });
  }

  writeSkill(fixture.sourceRoot, "alpha", "shared");
  writeSkill(fixture.sourceRoot, "beta", "claude-code");
  writeSkill(fixture.sourceRoot, "gamma", "codex");
  git(fixture.sourceRoot, "init", "-b", "main");
  git(fixture.sourceRoot, "config", "user.email", "tests@example.com");
  git(fixture.sourceRoot, "config", "user.name", "Tests");
  git(fixture.sourceRoot, "add", "skills");
  git(fixture.sourceRoot, "commit", "-m", "fixture");
  git(root, "init", "--bare", fixture.remoteRoot);
  git(fixture.sourceRoot, "remote", "add", "origin", fixture.remoteRoot);
  git(fixture.sourceRoot, "push", "-u", "origin", "main");
  fixture.head = git(fixture.sourceRoot, "rev-parse", "HEAD");

  installFixtureSkill(fixture, "alpha", "shared");
  installFixtureSkill(fixture, "beta", "claude-code");
  installFixtureSkill(fixture, "gamma", "codex");
  writeLock(fixture, {
    dismissed: {},
    skills: {
      alpha: lockEntry(fixture, "alpha"),
      beta: lockEntry(fixture, "beta"),
      gamma: lockEntry(fixture, "gamma"),
    },
    version: 3,
  });

  fixture.fakeBunx = path.join(root, "fake-bunx.ts");
  fs.writeFileSync(fixture.fakeBunx, fakeBunxSource());
  fs.chmodSync(fixture.fakeBunx, 0o755);
  fixture.env = {
    ...process.env,
    FAKE_SKILLS_LOG: fixture.commandLog,
    PUBLISH_SKILLS_AGENTS_ROOT: fixture.agentsRoot,
    PUBLISH_SKILLS_BUNX: fixture.fakeBunx,
    PUBLISH_SKILLS_CLAUDE_ROOT: fixture.claudeRoot,
    PUBLISH_SKILLS_CODEX_ROOT: fixture.codexRoot,
    PUBLISH_SKILLS_LOCK_FILE: fixture.lockFile,
    PUBLISH_SKILLS_PROCESS_LOCK: fixture.processLock,
    PUBLISH_SKILLS_SOURCE_ROOT: fixture.sourceRoot,
  };
  return fixture;
}

function writeSkill(sourceRoot: string, name: string, target: InstallTarget): void {
  const root = path.join(sourceRoot, "skills", name);
  fs.mkdirSync(path.join(root, "scripts"), { recursive: true });
  fs.writeFileSync(path.join(root, "SKILL.md"), skillMarkdown(name, target));
  const script = path.join(root, "scripts", "run.sh");
  fs.writeFileSync(script, `#!/bin/sh\necho ${name}\n`);
  fs.chmodSync(script, 0o755);
}

function skillMarkdown(name: string, target: InstallTarget | "invalid-target"): string {
  const metadata = target === "shared" ? "" : `metadata:\n  install-targets: ${target}\n`;
  return `---\n${metadata}name: ${name}\ndescription: ${name}\n---\n\n# ${name}\n`;
}

function installFixtureSkill(fixture: Fixture, name: string, target: InstallTarget): void {
  const source = path.join(fixture.sourceRoot, "skills", name);
  const agents = path.join(fixture.agentsRoot, "skills", name);
  const claude = path.join(fixture.claudeRoot, "skills", name);
  fs.mkdirSync(path.dirname(agents), { recursive: true });
  fs.mkdirSync(path.dirname(claude), { recursive: true });
  if (target === "shared" || target === "codex") fs.cpSync(source, agents, { recursive: true });
  if (target === "shared") fs.symlinkSync(path.relative(path.dirname(claude), agents), claude);
  if (target === "claude-code") fs.cpSync(source, claude, { recursive: true });
}

function lockEntry(fixture: Fixture, sourceName: string, overrides: LockEntry = {}): LockEntry {
  return {
    installedAt: "2026-01-01T00:00:00.000Z",
    skillFolderHash: git(fixture.sourceRoot, "rev-parse", `HEAD:skills/${sourceName}`),
    skillPath: `skills/${sourceName}/SKILL.md`,
    source: repository,
    sourceType: "github",
    sourceUrl,
    updatedAt: "2026-01-01T00:00:00.000Z",
    ...overrides,
  };
}

function driftInstalledSkill(fixture: Fixture, name: string, target: "agents" | "claude"): void {
  const root = target === "claude" ? fixture.claudeRoot : fixture.agentsRoot;
  fs.appendFileSync(path.join(root, "skills", name, "SKILL.md"), "drift\n");
}

function commitFixtureFile(fixture: Fixture, relativePath: string, content: string, push: boolean): void {
  fs.writeFileSync(path.join(fixture.sourceRoot, relativePath), content);
  git(fixture.sourceRoot, "add", relativePath);
  git(fixture.sourceRoot, "commit", "-m", relativePath);
  if (push) git(fixture.sourceRoot, "push");
}

function deleteFixtureSkill(fixture: Fixture, name: string): string {
  git(fixture.sourceRoot, "rm", "-rq", `skills/${name}`);
  git(fixture.sourceRoot, "commit", "-m", `delete ${name}`);
  git(fixture.sourceRoot, "push");
  return git(fixture.sourceRoot, "rev-parse", "HEAD");
}

function run(fixture: Fixture, ...args: string[]) {
  return spawnSync(process.execPath, [scriptPath, ...args], {
    encoding: "utf8",
    env: fixture.env,
  });
}

function runJson(fixture: Fixture, ...args: string[]): { json: PlanJson; result: ReturnType<typeof run> } {
  const result = run(fixture, ...args);
  return { json: JSON.parse(result.stdout) as PlanJson, result };
}

function readLock(fixture: Fixture): CliLock {
  return JSON.parse(fs.readFileSync(fixture.lockFile, "utf8")) as CliLock;
}

function writeLock(fixture: Fixture, data: CliLock): void {
  fs.writeFileSync(fixture.lockFile, `${JSON.stringify(data, null, 2)}\n`);
}

function readCommandLog(fixture: Fixture): string[][] {
  if (!fs.existsSync(fixture.commandLog)) return [];
  return fs
    .readFileSync(fixture.commandLog, "utf8")
    .trim()
    .split("\n")
    .filter(Boolean)
    .map((line) => JSON.parse(line) as string[]);
}

function commandKind(args: string[]): string | undefined {
  if (args[1] === "remove") return "remove";
  const agents = args.slice(args.indexOf("--agent") + 1, args.indexOf("--skill"));
  if (agents.length === 2) return "shared";
  return agents[0] === "claude-code" ? "claude" : "codex";
}

function hasDrift(plan: PlanJson, skill: string, kind: string): boolean {
  return plan.drifts.some((drift) => drift.skill === skill && drift.kind === kind);
}

function git(cwd: string, ...args: string[]): string {
  return execFileSync("git", args, { cwd, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
}

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function fakeBunxSource(): string {
  return `#!/usr/bin/env bun
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const args = process.argv.slice(2);
fs.appendFileSync(process.env.FAKE_SKILLS_LOG, JSON.stringify(args) + "\\n");
if (process.env.FAKE_SKILLS_FAIL_MATCH && args.join(" ").includes(process.env.FAKE_SKILLS_FAIL_MATCH)) process.exit(9);
const skillIndex = args.indexOf("--skill");
const end = args.indexOf("--yes", skillIndex);
const names = args.slice(skillIndex + 1, end);
const lockPath = process.env.PUBLISH_SKILLS_LOCK_FILE;
const lock = JSON.parse(fs.readFileSync(lockPath, "utf8"));
const roots = {
  agents: process.env.PUBLISH_SKILLS_AGENTS_ROOT,
  claude: process.env.PUBLISH_SKILLS_CLAUDE_ROOT,
  codex: process.env.PUBLISH_SKILLS_CODEX_ROOT,
};
const sourceRoot = process.env.PUBLISH_SKILLS_SOURCE_ROOT;

if (args[1] === "remove") {
  for (const name of names) {
    if (!process.env.FAKE_SKILLS_KEEP_REMOVED_PATHS) {
      for (const root of Object.values(roots)) fs.rmSync(path.join(root, "skills", name), { force: true, recursive: true });
    }
    delete lock.skills[name];
  }
} else {
  const agentIndex = args.indexOf("--agent");
  const agents = args.slice(agentIndex + 1, skillIndex);
  for (const name of names) {
    const source = path.join(sourceRoot, "skills", name);
    const canonical = path.join(roots.agents, "skills", name);
    const claude = path.join(roots.claude, "skills", name);
    const codex = path.join(roots.codex, "skills", name);
    fs.mkdirSync(path.dirname(canonical), { recursive: true });
    fs.mkdirSync(path.dirname(claude), { recursive: true });
    fs.rmSync(codex, { force: true, recursive: true });
    if (agents.includes("codex")) {
      fs.rmSync(canonical, { force: true, recursive: true });
      fs.cpSync(source, canonical, { recursive: true });
    }
    if (agents.includes("claude-code")) {
      fs.rmSync(claude, { force: true, recursive: true });
      if (agents.includes("codex")) fs.symlinkSync(path.relative(path.dirname(claude), canonical), claude);
      else fs.cpSync(source, claude, { recursive: true });
    }
    lock.skills[name] = {
      installedAt: lock.skills[name]?.installedAt ?? "2026-01-01T00:00:00.000Z",
      skillFolderHash: execFileSync("git", ["rev-parse", "HEAD:skills/" + name], { cwd: sourceRoot, encoding: "utf8" }).trim(),
      skillPath: "skills/" + name + "/SKILL.md",
      source: "${repository}",
      sourceType: "github",
      sourceUrl: "${sourceUrl}",
      updatedAt: "2026-01-02T00:00:00.000Z",
    };
  }
}
fs.writeFileSync(lockPath, JSON.stringify(lock, null, 2) + "\\n");
`;
}
