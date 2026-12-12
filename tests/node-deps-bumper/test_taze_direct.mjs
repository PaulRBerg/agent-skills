import assert from "node:assert/strict";
import { mkdtemp, mkdir, writeFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import {
  directOptions,
  checkConfiguration,
  writeDirect,
} from "../../skills/node-deps-bumper/scripts/write-taze-direct.mjs";

test("direct writer preserves selection, recursion, maturity and fixed/peer defaults", async () => {
  const options = directOptions(
    [
      "major",
      "--force",
      "--no-github-actions",
      "--no-node-version",
      "-r",
      "--include",
      "react,effect",
      "--concurrency",
      "4",
      "--maturity-period",
      "7",
      "--maturity-period-exclude",
      "effect",
      "--write",
    ],
    "/fixture",
  );
  assert.deepEqual(options.include, ["react", "effect"]);
  assert.deepEqual(options.maturityPeriodExclude, ["effect"]);
  assert.equal(options.maturityPeriod, 7);
  assert.equal(options.concurrency, 4);
  assert.equal(options.recursive, true);
  assert.equal(options.peer, false);
  assert.equal(options.depFields.peerDependencies, false);
  assert.equal(options.includeLocked, false);
  assert.equal(options.ignoreOtherWorkspaces, true);
  assert.equal(options.githubActions, false);
  assert.equal(options.nodeVersion, false);
  await writeDirect(
    {
      async CheckPackages(received, hooks) {
        assert.equal(received, options);
        assert.equal(hooks.beforePackageWrite({ type: "bun-workspace" }), false);
        assert.equal(hooks.beforePackageWrite({ type: "package.json" }), true);
        return { packages: [] };
      },
    },
    options,
  );
});

test("refuses unknown options, missing selection and resolution failures", async () => {
  for (const args of [[], ["--include", "react", "--peer"], ["--include", "react", "--concurrency", "-1"]])
    assert.throws(() => directOptions(args, "/fixture"));
  await assert.rejects(writeDirect({}, {}), /CheckPackages/);
  await assert.rejects(
    writeDirect(
      {
        async CheckPackages() {
          return { packages: [{ resolved: [{ resolveError: "registry unavailable" }] }] };
        },
      },
      {},
    ),
    /resolution errors/,
  );
});

test("accepted plans apply only matching transitions across manifests", async () => {
  const react = {
    name: "react",
    currentVersion: "^19.0.0",
    targetVersion: "^19.1.0",
    source: "dependencies",
    update: true,
  };
  const kept = {
    name: "pnpm",
    currentVersion: "^10.0.0",
    targetVersion: "^11.0.0",
    source: "packageManager",
    update: true,
  };
  const root = { type: "package.json", relative: "package.json", resolved: [react, kept] };
  const workspace = { type: "package.json", resolved: [{ ...react, currentVersion: "^18.0.0" }] };
  const catalog = { type: "bun-workspace", resolved: [{ ...react }] };
  const writes = [];
  const api = {
    async CheckPackages(options) {
      assert.equal(options.write, false);
      return { packages: [root, workspace, catalog] };
    },
    async loadPackage(relative) {
      assert.equal(relative, "package.json");
      return [root];
    },
    async writePackage(pkg, options) {
      writes.push(pkg);
      assert.deepEqual(options.depFields, { peerDependencies: false, dependencies: true, packageManager: false });
      assert.deepEqual(options.addons, []);
    },
  };
  const options = directOptions(["--include", "react", "--accepted-plan", "/tmp/plan with spaces.json"], "/fixture");
  assert.equal(options.acceptedPlan, "/tmp/plan with spaces.json");
  await writeDirect(api, options, { updates: [{ package: "react", current: "^19.0.0", available: "^19.1.0" }] });
  assert.deepEqual(writes, [root]);
  assert.equal(react.update, true);
  assert.equal(kept.update, false);
  assert.equal(workspace.resolved[0].update, false);
});

test("stale accepted targets abort all direct writes after a rescan", async () => {
  const options = directOptions(["--include", "react,effect"], "/fixture");
  await assert.rejects(
    writeDirect(
      {
        async CheckPackages() {
          return {
            packages: [
              {
                type: "package.json",
                resolved: [
                  {
                    name: "effect",
                    currentVersion: "^3.0.0",
                    targetVersion: "^3.1.0",
                    source: "dependencies",
                    update: true,
                  },
                  {
                    name: "react",
                    currentVersion: "^19.0.0",
                    targetVersion: "^19.2.0",
                    source: "dependencies",
                    update: true,
                  },
                ],
              },
            ],
          };
        },
        async writePackage() {
          assert.fail("a partial write occurred before rejecting the stale plan");
        },
        async loadPackage() {
          assert.fail("the stale target should fail before manifest reloads");
        },
      },
      options,
      {
        updates: [
          { package: "effect", current: "^3.0.0", available: "^3.1.0" },
          { package: "react", current: "^19.0.0", available: "^19.1.0" },
        ],
      },
    ),
    /stale or inapplicable accepted update for react/,
  );
});

test("accepted writes refuse a manifest changed during registry resolution", async () => {
  const pkg = {
    type: "package.json",
    relative: "package.json",
    raw: { dependencies: { react: "^19.0.0" } },
    resolved: [
      { name: "react", currentVersion: "^19.0.0", targetVersion: "^19.1.0", source: "dependencies", update: true },
    ],
  };
  await assert.rejects(
    writeDirect(
      {
        async CheckPackages() {
          return { packages: [pkg] };
        },
        async loadPackage() {
          return [{ ...pkg, raw: { dependencies: { react: "^19.0.1" } } }];
        },
        async writePackage() {
          assert.fail("the manifest edit should be preserved");
        },
      },
      directOptions(["--include", "react"], "/fixture"),
      { updates: [{ package: "react", current: "^19.0.0", available: "^19.1.0" }] },
    ),
    /manifest changed during Taze scan: package\.json/,
  );
});

test("fails closed for local and ancestor configuration inputs", async () => {
  const root = await mkdtemp(join(tmpdir(), "taze-direct-config-"));
  const child = join(root, "child");
  await mkdir(child);
  try {
    await checkConfiguration(child);
    for (const name of ["taze.config.ts", ".tazerc.json", "pnpm-workspace.yaml", ".yarnrc.yml"]) {
      await writeFile(join(root, name), "fixture");
      await assert.rejects(checkConfiguration(child), /cannot honor/);
      await rm(join(root, name));
    }
    await writeFile(join(root, "package.json"), JSON.stringify({ packageManager: "pnpm@11.0.0" }));
    await assert.rejects(checkConfiguration(child), /cannot infer/);
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});
