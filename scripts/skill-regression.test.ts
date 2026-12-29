import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, test } from "bun:test";
import {
  type Diagnostic,
  type Files,
  type RegressionCatalog,
  CatalogError,
  catalogPath,
  checkCatalog,
  loadFiles,
  parseCatalog,
} from "./skill-regression";

const root = path.resolve(import.meta.dir, "..");
const scriptPath = path.join(import.meta.dir, "skill-regression.ts");
const files = loadFiles(root);
const catalog = parseCatalog(fs.readFileSync(path.join(root, catalogPath), "utf8"));
const temporaryRoots: string[] = [];

afterEach(() => {
  for (const directory of temporaryRoots.splice(0)) fs.rmSync(directory, { force: true, recursive: true });
});

/** Check the real catalog after replacing text in one file. The replacement must change the file. */
function checkEdited(file: string, pattern: RegExp | string, replacement: string): Diagnostic[] {
  const text = files.get(file);
  assert(text !== undefined, `${file} is not loaded`);
  const edited = text.replaceAll(pattern, replacement);
  assert.notEqual(edited, text, `the edit does not change ${file}`);
  return checkCatalog(catalog, new Map(files).set(file, edited));
}

function summarize(diagnostics: Diagnostic[]): string[] {
  return diagnostics.map(({ at, id, skill }) => `${id} ${skill} ${at}`);
}

/** Match a normalized claim in Markdown source across line wraps, emphasis, and code marks. */
function claimPattern(claim: string): RegExp {
  const words = claim
    .trim()
    .split(/\s+/)
    .map((word) => [...word.replaceAll("*", "")].map((character) => RegExp.escape(character)).join("[`*]*"));
  return new RegExp(words.join("[`*]*\\s+[`*]*"), "gi");
}

test("the repository catalog passes", () => {
  assert.deepEqual(checkCatalog(catalog, files), []);
});

test("removing any cited claim fails at the contract that cites it", () => {
  const cited = [
    ...Object.entries(catalog.skills).flatMap(([skill, { contract }]) =>
      Object.entries(contract).map(([id, evidence]) => ({
        at: `contract.${id}`,
        base: `skills/${skill}/`,
        evidence,
        skill,
      })),
    ),
    ...Object.entries(catalog.boundaries).map(([pair, evidence]) => ({
      at: `boundaries.${pair}`,
      base: "skills/",
      evidence,
      skill: pair,
    })),
  ];
  for (const { at, base, evidence, skill } of cited) {
    const [location, claims] = evidence.split(" :: ") as [string, string];
    const cite = location.replace(/[#@].*$/, "");
    const file = cite.startsWith("tests/") ? cite : base + cite;
    for (const claim of claims.split("…")) {
      const diagnostics = checkEdited(file, claimPattern(claim), "removed");
      const label = `${skill} ${at}: ${claim.trim()}`;
      assert(
        diagnostics.some((found) => found.skill === skill && found.at === at && found.id === "evidence.claim"),
        label,
      );
      // Other contracts may cite the same text, but no unrelated file may fail.
      for (const found of diagnostics) assert(found.path.startsWith(file), `${label} also failed ${found.path}`);
    }
  }
}, 60_000);

test("realistic skill regressions fail with a localized diagnostic", () => {
  const regressions: [string, RegExp | string, string, string[]][] = [
    // An inverted prohibition.
    ["skills/ai-prune/SKILL.md", "Never use `rm`", "Use `rm`", ["evidence.claim ai-prune contract.trash-only"]],
    // An inserted negation that leaves the cited words intact.
    [
      "skills/pdf/SKILL.md",
      "2. Preserve every original PDF",
      "2. Do not preserve every original PDF",
      ["evidence.claim pdf contract.originals-kept"],
    ],
    // A weakened obligation.
    [
      "skills/repo-fanout/SKILL.md",
      "Require `READY`",
      "Prefer `READY`",
      ["evidence.claim repo-fanout contract.claim-before-edits"],
    ],
    // A removed routing boundary.
    [
      "skills/interview-me/SKILL.md",
      ", without exhaustive grilling",
      "",
      ["evidence.claim grill-me|interview-me boundaries.grill-me|interview-me"],
    ],
    // A skill that can run without the user.
    [
      "skills/project-relocate/SKILL.md",
      "disable-model-invocation: true",
      "disable-model-invocation: false",
      ["evidence.claim project-relocate contract.user-only"],
    ],
    // A rule that moved out of the section that applies it.
    ["skills/wrap-up/SKILL.md", "## Freeze", "## Notes", ["evidence.section wrap-up contract.freeze"]],
    // A deleted helper regression test.
    [
      "tests/project-relocate/test_project_relocate.py",
      "test_dry_run_has_no_mutations",
      "skipped_dry_run",
      ["evidence.claim project-relocate contract.dry-run-writes-nothing"],
    ],
    // A documented helper option that the helper lacks.
    [
      "skills/todo-archive/SKILL.md",
      '--root "$repo_root"',
      '--repo "$repo_root"',
      ["helper.option todo-archive helper"],
    ],
  ];
  for (const [file, pattern, replacement, expected] of regressions) {
    const diagnostics = checkEdited(file, pattern, replacement);
    assert.deepEqual(summarize(diagnostics), expected);
    assert(diagnostics[0]!.path.startsWith(file), diagnostics[0]!.path);
  }
});

test("missing files and catalog drift are reported", () => {
  const without = (file: string): string[] => {
    const remaining = new Map(files);
    assert(remaining.delete(file), file);
    return summarize(checkCatalog(catalog, remaining));
  };
  assert.deepEqual(without("skills/pdf/references/forms.md"), ["evidence.file pdf contract.unsupported-forms"]);
  assert(without("skills/todo-archive/scripts/archive_todo.py").includes("helper.missing todo-archive helper"));
  const removed = without("skills/vitest/SKILL.md");
  assert(removed.includes("coverage.unknown-skill vitest skills"));
  assert(removed.includes("case.unknown-owner effect-ts negative.vitest"));

  const added = new Map(files).set("skills/new-skill/SKILL.md", "---\nname: new-skill\n---\n");
  assert.deepEqual(summarize(checkCatalog(catalog, added)), ["coverage.unlisted-skill new-skill skills"]);
});

test("reflow, emphasis, and unrelated additions do not fail", () => {
  const edited: Files = new Map(files);
  for (const [file, text] of files) {
    if (!/^skills\/[^/]+\/SKILL\.md$/.test(file)) continue;
    const [, frontmatter, body] = /^(---\n[\s\S]*?\n---\n)([\s\S]*)$/.exec(text)!;
    const reflowed = body!
      .split(/(^\s*```[\s\S]*?^\s*```$)/m)
      .map((part) =>
        /^\s*```/.test(part)
          ? part
          : part.replace(/^(?!#).*$/gm, (line) => line.replace(/ (?=(?:not|only)\b)/g, "\n  ")),
      )
      .join("")
      .replace(/\bNever\b/g, "**Never**");
    edited.set(file, `${frontmatter}${reflowed}\n## Unrelated Addition\n\nMore guidance.\n`);
  }
  assert.deepEqual(checkCatalog(catalog, edited), []);
});

test("claims must keep their order, meaning, word boundaries, and a unique section", () => {
  const evidence = "SKILL.md#Steps :: claim the paths … edit the files";
  const check = (body: string): string[] => summarize(checkCatalog(fixtureCatalog(evidence), fixtureFiles(body)));
  const at = "alpha contract.ordered";
  assert.deepEqual(check("## Steps\n\nClaim the paths. Then edit the files."), []);
  assert.deepEqual(check("## Steps\n\nEdit the files. Then claim the paths."), [`evidence.order ${at}`]);
  assert.deepEqual(check("## Steps\n\nReclaim the paths. Then edit the files."), [`evidence.claim ${at}`]);
  assert.deepEqual(check("## Steps\n\nDo not claim the paths. Then edit the files."), [`evidence.claim ${at}`]);
  assert.deepEqual(check("## Steps\n\nClaim the paths.\n\n## Later\n\nEdit the files."), [`evidence.claim ${at}`]);
  assert.deepEqual(check("## Steps\n\nClaim the paths.\n\n## Steps\n\nEdit the files."), [`evidence.section ${at}`]);
  assert.deepEqual(check("```sh\n## Steps\n```\n\nClaim the paths. Edit the files."), [`evidence.section ${at}`]);
});

test("incomplete or inconsistent cases are reported", () => {
  const broken = (change: (copy: RegressionCatalog) => void): string[] => {
    const copy = structuredClone(catalog);
    change(copy);
    return summarize(checkCatalog(copy, files));
  };
  const pdf = (copy: RegressionCatalog) => copy.skills.pdf!;
  const expectations: [(copy: RegressionCatalog) => void, string][] = [
    [(copy) => delete copy.skills.pdf, "coverage.unlisted-skill pdf skills"],
    [(copy) => delete pdf(copy).positive["exact-values"], "coverage.positive pdf positive"],
    [(copy) => (pdf(copy).negative = {}), "coverage.negative pdf negative"],
    [(copy) => delete pdf(copy).contract.completion, "coverage.no-completion pdf contract.completion"],
    [(copy) => (pdf(copy).positive.gone = "Rotate this page."), "case.unknown-contract pdf positive.gone"],
    [(copy) => (pdf(copy).negative.pdf = "Rotate this page."), "case.unknown-owner pdf negative.pdf"],
    [
      (copy) => (pdf(copy).negative["pdf-design"] = pdf(copy).positive["exact-values"]!),
      "case.duplicate pdf negative.pdf-design",
    ],
    [(copy) => delete copy.boundaries["pdf|spreadsheets"], "boundary.missing pdf negative.spreadsheets"],
    [
      (copy) => (copy.boundaries["pdf|vitest"] = "pdf/SKILL.md :: PDF"),
      "boundary.unused pdf|vitest boundaries.pdf|vitest",
    ],
    [
      (copy) => (copy.boundaries["pdf|spreadsheets"] = "vitest/SKILL.md :: Vitest"),
      "boundary.foreign pdf|spreadsheets boundaries.pdf|spreadsheets",
    ],
    [(copy) => (pdf(copy).contract.completion = "SKILL.md validated"), "evidence.syntax pdf contract.completion"],
  ];
  for (const [change, expected] of expectations) assert(broken(change).includes(expected), expected);
});

test("a longer option or an unrelated script cannot satisfy an example", () => {
  const sample = fixtureFiles("## Steps\n\nRead inputs.\n\n```bash\n<skill-dir>/scripts/a.sh --plan\n```");
  sample.set("skills/alpha/scripts/a.sh", "case $1 in --plan-only) echo ok;; esac");
  sample.set("skills/alpha/scripts/b.sh", "case $1 in --plan) echo ok;; esac");
  assert.deepEqual(
    checkCatalog(fixtureCatalog("SKILL.md#Steps :: Read inputs"), sample).map((d) => d.id),
    ["helper.option"],
  );
});

test("a malformed catalog is rejected", () => {
  for (const text of [
    "{",
    "[]",
    '{"version":1,"skills":{},"boundaries":{}}',
    '{"version":2,"skills":{},"boundaries":{}}',
    '{"version":1,"skills":{"pdf":{"positive":{}}},"boundaries":{}}',
    '{"version":1,"skills":{"pdf":{"contract":{"a":1},"negative":{},"positive":{}}},"boundaries":{}}',
  ]) {
    assert.throws(() => parseCatalog(text), CatalogError, text);
  }
});

test("the CLI separates success, regressions, and unusable input by exit code", () => {
  const fixture = fs.mkdtempSync(path.join(os.tmpdir(), "skill-regression-"));
  temporaryRoots.push(fixture);
  const write = (file: string, text: string): void => {
    fs.mkdirSync(path.dirname(path.join(fixture, file)), { recursive: true });
    fs.writeFileSync(path.join(fixture, file), text);
  };
  const run = (...args: string[]) =>
    spawnSync(process.execPath, ["--no-install", path.join(fixture, "scripts/skill-regression.ts"), ...args], {
      cwd: os.tmpdir(),
      encoding: "utf8",
    });
  write("scripts/skill-regression.ts", fs.readFileSync(scriptPath, "utf8"));
  write(catalogPath, JSON.stringify(fixtureCatalog("SKILL.md#Steps :: Never delete data")));
  for (const [file, text] of fixtureFiles("## Steps\n\nNever delete data.")) write(file, text);

  const passed = run();
  assert.equal(passed.status, 0, passed.stderr);
  assert.match(passed.stdout, /^Structural contracts: passed/);
  assert.match(passed.stdout, /Model behavior: not observed/);

  write("skills/alpha/SKILL.md", fixtureFiles("## Steps\n\nDelete data.").get("skills/alpha/SKILL.md")!);
  const failed = run();
  assert.equal(failed.status, 1);
  assert.match(failed.stderr, /^evidence\.claim alpha \[contract\.ordered\] skills\/alpha\/SKILL\.md:5: /);
  assert.equal(run("beta").status, 0, "a scoped run ignores other skills");
  assert.equal(run("absent").status, 2);
  assert.equal(run("constructor").status, 2);
  write(catalogPath, "{");
  assert.equal(run().status, 2);
});

/** Two minimal skills. `evidence` becomes the `ordered` contract of alpha. */
function fixtureCatalog(evidence: string): RegressionCatalog {
  const completion = "SKILL.md@frontmatter :: name:";
  return {
    boundaries: { "alpha|beta": "beta/SKILL.md@frontmatter :: name: beta" },
    skills: {
      alpha: {
        contract: { completion, ordered: evidence },
        negative: { beta: "Do the beta task." },
        positive: { completion: "Finish the alpha task.", ordered: "Do the alpha task." },
      },
      beta: {
        contract: { completion, other: completion },
        negative: { alpha: "Do another alpha task." },
        positive: { completion: "Finish the beta task.", other: "Do another beta task." },
      },
    },
    version: 1,
  };
}

function fixtureFiles(alphaBody: string): Files {
  return new Map([
    ["skills/alpha/SKILL.md", `---\nname: alpha\n---\n\n${alphaBody}\n`],
    ["skills/beta/SKILL.md", "---\nname: beta\n---\n"],
  ]);
}
