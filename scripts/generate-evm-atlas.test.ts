import { expect, test } from "bun:test";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";

type FixtureOptions = {
  accountActivityModel?: string;
  blockscout?: Record<string, unknown>;
  categories?: Array<string | undefined>;
  etherscanApiUnsupportedFrom?: string;
  etherscanSupport?: string;
  explorerApiUrl?: string;
  schemaVersion?: number;
};

function createFixture({
  accountActivityModel = "ethereum-eoa",
  blockscout,
  categories = ["mainnet", "zk"],
  etherscanApiUnsupportedFrom,
  etherscanSupport = "unsupported",
  explorerApiUrl,
  schemaVersion = 3,
}: FixtureOptions = {}) {
  const root = mkdtempSync(path.join(tmpdir(), "atlas-generator-"));
  const script = path.join(root, "scripts/generate-evm-atlas.ts");
  const references = path.join(root, "skills/evm-atlas/references");
  const registry = path.join(root, "registry");
  for (const directory of [
    path.dirname(script),
    references,
    path.join(root, "skills/evm-atlas/scripts"),
    path.join(registry, "data"),
  ]) {
    mkdirSync(directory, { recursive: true });
  }
  copyFileSync(path.join(import.meta.dir, "generate-evm-atlas.ts"), script);
  symlinkSync(path.resolve(import.meta.dir, "../node_modules"), path.join(root, "node_modules"));
  writeFileSync(path.join(registry, "package.json"), JSON.stringify({ name: "@prb/crypto-registry" }));

  const chains = [
    { slug: "standard", addressUrl: "https://explorer.example/address/{address}" },
    { slug: "split", addressUrl: "https://portfolio.example/{address}/history?chain=split" },
  ].map(({ slug, addressUrl }, index) => ({
    slug,
    name: slug,
    aliases: [],
    chainId: index + 1,
    ...(categories[index] === undefined ? {} : { category: categories[index] }),
    accountActivityModel,
    ...(slug === "standard" && etherscanApiUnsupportedFrom ? { etherscanApiUnsupportedFrom } : {}),
    nativeCurrency: { symbol: "ETH" },
    explorer: {
      addressUrl,
      txUrl: "https://explorer.example/tx/{tx_hash}",
      ...(slug === "standard" && explorerApiUrl ? { apiUrl: explorerApiUrl } : {}),
    },
    ...(slug === "split" ? { defunct: { finalStateBlock: 7, since: "2026-08-15" } } : {}),
  }));
  writeFileSync(path.join(registry, "data/chains.json"), JSON.stringify({ schemaVersion, chains }));
  writeFileSync(
    path.join(references, "atlas-overlays.json"),
    JSON.stringify({
      chains: Object.fromEntries(
        chains.map(({ slug }) => [
          slug,
          {
            primaryPublicRpc: "https://rpc.example",
            fallbackPublicRpcs: ["https://fallback.example"],
            routeMesh: false,
            etherscan: { support: etherscanSupport },
            blockscout: (slug === "standard" && blockscout) || { status: "absent" },
          },
        ]),
      ),
    }),
  );

  return {
    references,
    root,
    run: (mode = "--write") =>
      Bun.spawnSync([process.execPath, script, mode], {
        cwd: root,
        env: { ...process.env, CRYPTO_REGISTRY_DIR: registry },
      }),
  };
}

function expectResolvedUrls(root: string, instanceUrl: string, apiUrl: string): void {
  const bin = path.join(root, "bin");
  const response = {
    name: "standard",
    native_currency: "ETH",
    explorers: [{ url: "https://chainscout-page.example/" }],
    hostedBy: "self",
    isTestnet: false,
    layer: 1,
  };
  mkdirSync(bin);
  writeFileSync(
    path.join(bin, "curl"),
    `#!/bin/bash
[[ " $* " == *" https://chains.blockscout.com/api/chains/1 "* ]] || exit 1
printf '%s\\n' '${JSON.stringify(response)}'
`,
    { mode: 0o755 },
  );
  const result = Bun.spawnSync([path.join(root, "skills/evm-atlas/scripts/resolve-chain.sh"), "1"], {
    cwd: root,
    env: { ...process.env, PATH: `${bin}${path.delimiter}${process.env.PATH ?? ""}` },
  });
  expect(result.stderr.toString()).toBe("");
  expect(result.exitCode).toBe(0);
  const lines = result.stdout.toString().split("\n");
  expect(lines).toContain(`instance_url=${instanceUrl}`);
  expect(lines).toContain(`api_url=${apiUrl}`);
}

test("generator preserves chain categories, explorer templates, and defunct status", () => {
  const fixture = createFixture();
  try {
    for (const mode of ["--write", "--check"]) {
      const result = fixture.run(mode);
      expect(result.stderr.toString()).toBe("");
      expect(result.exitCode).toBe(0);
    }
    const output = JSON.parse(readFileSync(path.join(fixture.references, "generated/target-mainnets.json"), "utf8"));
    expect(output.chains).toMatchObject([
      {
        slug: "standard",
        category: "mainnet",
        explorerUrl: "https://explorer.example",
        explorerAddressUrl: "https://explorer.example/address/{address}",
        explorerTxUrl: "https://explorer.example/tx/{tx_hash}",
      },
      {
        slug: "split",
        category: "zk",
        explorerUrl: "https://explorer.example",
        explorerAddressUrl: "https://portfolio.example/{address}/history?chain=split",
        explorerTxUrl: "https://explorer.example/tx/{tx_hash}",
        defunct: { finalStateBlock: 7, since: "2026-08-15" },
      },
    ]);
    expect(output.chains[0]).not.toHaveProperty("defunct");
  } finally {
    rmSync(fixture.root, { recursive: true, force: true });
  }
});

test("generator projects canonical Etherscan retirement into targets and dated table notes", () => {
  const fixture = createFixture({
    etherscanApiUnsupportedFrom: "2026-11-30",
    etherscanSupport: "free",
    explorerApiUrl: "https://native-api.example/api",
  });
  try {
    const result = fixture.run();
    expect(result.stderr.toString()).toBe("");
    expect(result.exitCode).toBe(0);
    const output = JSON.parse(readFileSync(path.join(fixture.references, "generated/target-mainnets.json"), "utf8"));
    expect(output.chains[0].etherscanApiUnsupportedFrom).toBe("2026-11-30");
    expect(output.chains[0].explorerApiUrl).toBe("https://native-api.example/api");
    expect(output.chains[1]).not.toHaveProperty("etherscanApiUnsupportedFrom");
    const table = readFileSync(path.join(fixture.references, "generated/etherscan-chains.md"), "utf8");
    expect(table).toContain("Etherscan API unsupported from 2026-11-30 (all plans and actions).");
    expect(table.split("## Target Mainnets (Paid Plan Required)")[0]).toContain("| standard | `1`");
    expect(table).toContain("current UTC execution date, not the historical checkpoint");
  } finally {
    rmSync(fixture.root, { recursive: true, force: true });
  }
});

test("generated resolver uses the registry API override for an observed Blockscout instance", () => {
  const fixture = createFixture({
    blockscout: { status: "observed", hostedBy: "self", instanceUrl: "https://explorer.example/" },
    explorerApiUrl: "https://api-blockscout.example/api",
  });
  try {
    const result = fixture.run();
    expect(result.stderr.toString()).toBe("");
    expect(result.exitCode).toBe(0);
    expectResolvedUrls(fixture.root, "https://explorer.example/", "https://api-blockscout.example/api");
  } finally {
    rmSync(fixture.root, { recursive: true, force: true });
  }
});

test("generated resolver prefers a Blockscout overlay API override to the registry API", () => {
  const fixture = createFixture({
    blockscout: {
      status: "observed",
      hostedBy: "self",
      instanceUrl: "https://blockscout.example/",
      apiUrl: "https://api-blockscout.example/api",
    },
    explorerApiUrl: "https://native-api.example/api",
  });
  try {
    const result = fixture.run();
    expect(result.stderr.toString()).toBe("");
    expect(result.exitCode).toBe(0);
    expectResolvedUrls(fixture.root, "https://blockscout.example/", "https://api-blockscout.example/api");
  } finally {
    rmSync(fixture.root, { recursive: true, force: true });
  }
});

test("generated resolver uses Chainscout URLs when the Blockscout overlay marks the instance absent", () => {
  const fixture = createFixture({ explorerApiUrl: "https://native-api.example/api" });
  try {
    const result = fixture.run();
    expect(result.stderr.toString()).toBe("");
    expect(result.exitCode).toBe(0);
    expectResolvedUrls(fixture.root, "https://chainscout-page.example/", "https://chainscout-page.example/api");
  } finally {
    rmSync(fixture.root, { recursive: true, force: true });
  }
});

test("generator rejects a missing or unknown chain category", () => {
  for (const category of [undefined, "sidechain"]) {
    const fixture = createFixture({ categories: [category, "zk"] });
    try {
      const result = fixture.run();
      expect(result.exitCode).toBe(1);
      expect(result.stderr.toString()).toContain(
        "standard.category must be mainnet, alt-l1, op-stack, nitro, zk, or alt-l2.",
      );
    } finally {
      rmSync(fixture.root, { recursive: true, force: true });
    }
  }
});

test("generator preserves schema membership diagnostics", () => {
  const cases: Array<[FixtureOptions, string]> = [
    [
      { accountActivityModel: "unexpected" },
      "standard.accountActivityModel must be cross-vm, ethereum-eoa, native-account-abstraction, or unknown.",
    ],
    [{ etherscanSupport: "unexpected" }, "standard.etherscan.support must be free, paid, or unsupported."],
    [{ blockscout: { status: "unexpected" } }, "standard.blockscout.status must be observed, absent, or unsafe."],
  ];
  for (const [options, message] of cases) {
    const fixture = createFixture(options);
    try {
      const result = fixture.run();
      expect(result.exitCode).toBe(1);
      expect(result.stderr.toString().trim()).toBe(message);
    } finally {
      rmSync(fixture.root, { recursive: true, force: true });
    }
  }
});

test("generator rejects a null overlay row with the missing-row diagnostic", () => {
  const fixture = createFixture();
  try {
    const overlayPath = path.join(fixture.references, "atlas-overlays.json");
    const overlay = JSON.parse(readFileSync(overlayPath, "utf8"));
    overlay.chains.standard = null;
    writeFileSync(overlayPath, JSON.stringify(overlay));

    const result = fixture.run();
    expect(result.exitCode).toBe(1);
    expect(result.stderr.toString().trim()).toBe("Missing overlay row: standard.");
  } finally {
    rmSync(fixture.root, { recursive: true, force: true });
  }
});

test("generator rejects obsolete chain artifact schemas", () => {
  const fixture = createFixture({ schemaVersion: 2 });
  try {
    const result = fixture.run();
    expect(result.exitCode).toBe(1);
    expect(result.stderr.toString()).toContain("Unsupported crypto-registry chains schema version: 2.");
  } finally {
    rmSync(fixture.root, { recursive: true, force: true });
  }
});
