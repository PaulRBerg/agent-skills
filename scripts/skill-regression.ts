#!/usr/bin/env bun
/**
 * Offline regression check for the skill catalog.
 *
 * tests/skill-regression/catalog.json records, for each skill, realistic tasks and the contracts that decide them:
 *
 * - `positive`: contract ID -> task that the skill must handle under that contract.
 * - `negative`: owning skill -> confusable task that belongs to that other skill.
 * - `contract`: ID -> evidence for a critical workflow rule. `completion` is required and cites how the work is verified.
 * - `boundaries`: "skill-a|skill-b" -> evidence that separates a confusable pair.
 *
 * Evidence has the form `<file>#<heading> :: <claim> … <claim>`. Claims must occur in that section in the given order.
 * `<file>@frontmatter` cites frontmatter, and a bare `<file>` cites the whole file. Paths are relative to the skill, to
 * `skills/` for boundaries, or to the repository root when they start with `tests/`.
 *
 * The check reads files only. It proves that cited contracts exist, not that a model selects or follows a skill.
 * `ai-skillet doctor` owns metadata, dependency, and README validation.
 */
import fs from "node:fs";
import path from "node:path";

type Cases = Record<string, string>;
export type SkillEntry = { contract: Cases; negative: Cases; positive: Cases };
export type RegressionCatalog = { boundaries: Cases; skills: Record<string, SkillEntry>; version: 1 };
/** Repository-relative path -> text. */
export type Files = Map<string, string>;
export type Diagnostic = { at: string; id: string; message: string; path: string; skill: string };
type Section = { end: number; line: number; start: number };

export const catalogPath = "tests/skill-regression/catalog.json";
const sourceGlob = "{skills,tests}/**/*.{bats,js,md,mjs,py,sh,ts}";
const minimumPositive = 2;

export class CatalogError extends Error {}

export function loadFiles(root: string): Files {
  const files: Files = new Map();
  for (const file of new Bun.Glob(sourceGlob).scanSync({ cwd: root })) {
    if (/\/(?:TODO|PROMPT)\.md$/i.test(file)) continue;
    files.set(file, fs.readFileSync(path.join(root, file), "utf8"));
  }
  return files;
}

export function parseCatalog(text: string): RegressionCatalog {
  const isRecord = (value: unknown): value is Record<string, unknown> =>
    typeof value === "object" && value !== null && !Array.isArray(value);
  const requireKeys = (value: unknown, keys: string[], at: string): Record<string, unknown> => {
    if (
      !isRecord(value) ||
      Object.keys(value).length !== keys.length ||
      keys.some((key) => !Object.hasOwn(value, key))
    ) {
      throw new CatalogError(`${at}: expected an object with exactly these keys: ${keys.join(", ")}`);
    }
    return value;
  };
  const requireCases = (value: unknown, at: string): void => {
    if (!isRecord(value)) throw new CatalogError(`${at}: expected an object`);
    for (const [key, item] of Object.entries(value)) {
      if (typeof item !== "string" || !item.trim()) throw new CatalogError(`${at}.${key}: expected nonempty text`);
    }
  };
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch (error) {
    throw new CatalogError(`invalid JSON: ${(error as Error).message}`);
  }
  const catalog = requireKeys(parsed, ["boundaries", "skills", "version"], "catalog");
  if (catalog.version !== 1) throw new CatalogError("catalog.version: expected 1");
  requireCases(catalog.boundaries, "boundaries");
  if (!isRecord(catalog.skills) || !Object.keys(catalog.skills).length)
    throw new CatalogError("skills: expected a nonempty object");
  for (const [skill, entry] of Object.entries(catalog.skills)) {
    const fields = ["contract", "negative", "positive"];
    const cases = requireKeys(entry, fields, `skills.${skill}`);
    for (const field of fields) requireCases(cases[field], `skills.${skill}.${field}`);
  }
  return parsed as RegressionCatalog;
}

/** Ignore reflow, emphasis, code marks, link targets, and case, so that only wording changes affect a claim. */
export function normalize(text: string): string {
  return text
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/[`*]/g, "")
    .replace(/\s+/g, " ")
    .trim()
    .toLowerCase();
}

export function pairKey(first: string, second: string): string {
  return [first, second].sort().join("|");
}

export function checkCatalog(catalog: RegressionCatalog, files: Files): Diagnostic[] {
  const diagnostics: Diagnostic[] = [];
  const report = (id: string, skill: string, at: string, file: string, message: string): void => {
    diagnostics.push({ at, id, message, path: file, skill });
  };
  const installed = [...files.keys()].flatMap((file) => /^skills\/([^/]+)\/SKILL\.md$/.exec(file)?.[1] ?? []).sort();
  const known = new Set(installed);
  const tasks = new Map<string, string>();
  const usedPairs = new Set<string>();

  for (const skill of installed) {
    if (!Object.hasOwn(catalog.skills, skill)) {
      report("coverage.unlisted-skill", skill, "skills", catalogPath, "add cases and contracts for this skill");
    }
    for (const problem of helperProblems(skill, files))
      report(problem.id, skill, "helper", problem.path, problem.message);
  }

  for (const [skill, entry] of Object.entries(catalog.skills)) {
    if (!known.has(skill)) {
      report("coverage.unknown-skill", skill, "skills", catalogPath, `skills/${skill}/SKILL.md does not exist`);
      continue;
    }
    if (!entry.contract.completion) {
      report(
        "coverage.no-completion",
        skill,
        "contract.completion",
        catalogPath,
        "cite how the skill proves completion",
      );
    }
    if (Object.keys(entry.positive).length < minimumPositive) {
      report("coverage.positive", skill, "positive", catalogPath, `needs at least ${minimumPositive} tasks`);
    }
    if (Object.keys(entry.negative).length === 0) {
      report("coverage.negative", skill, "negative", catalogPath, "needs at least one confusable task");
    }
    for (const kind of ["positive", "negative"] as const) {
      for (const [key, task] of Object.entries(entry[kind])) {
        const at = `${kind}.${key}`;
        const first = tasks.get(normalize(task));
        if (first) report("case.duplicate", skill, at, catalogPath, `repeats the task at ${first}`);
        else tasks.set(normalize(task), `${skill} ${at}`);
        if (kind === "positive") {
          if (!Object.hasOwn(entry.contract, key))
            report("case.unknown-contract", skill, at, catalogPath, `no contract "${key}"`);
        } else if (key === skill || !known.has(key)) {
          report("case.unknown-owner", skill, at, catalogPath, `"${key}" is not another catalog skill`);
        } else {
          const pair = pairKey(skill, key);
          usedPairs.add(pair);
          if (!catalog.boundaries[pair]) {
            report("boundary.missing", skill, at, catalogPath, `cite what separates "${pair}"`);
          }
        }
      }
    }
    for (const [id, evidence] of Object.entries(entry.contract)) {
      checkEvidence(files, evidence, `skills/${skill}/`, (code, file, message) =>
        report(code, skill, `contract.${id}`, file, message),
      );
    }
  }

  for (const [pair, evidence] of Object.entries(catalog.boundaries)) {
    const at = `boundaries.${pair}`;
    if (!usedPairs.has(pair)) report("boundary.unused", pair, at, catalogPath, "no negative case uses this pair");
    if (!pair.split("|").some((skill) => evidence.startsWith(`${skill}/`))) {
      report("boundary.foreign", pair, at, catalogPath, "cite a file of one of the two skills");
    }
    checkEvidence(files, evidence, "skills/", (code, file, message) => report(code, pair, at, file, message));
  }
  return diagnostics;
}

function checkEvidence(
  files: Files,
  evidence: string,
  base: string,
  report: (id: string, file: string, message: string) => void,
): void {
  const match = /^([^\s#@]+)(?:#(.+?)|@(frontmatter))? :: (.+)$/.exec(evidence);
  const claims = match?.[4]!.split("…").map(normalize) ?? [];
  if (!match || claims.some((claim) => !claim)) {
    report("evidence.syntax", catalogPath, "expected `<file>[#<heading>|@frontmatter] :: <claim> … <claim>`");
    return;
  }
  const file = match[1]!.startsWith("tests/") ? match[1]! : base + match[1]!;
  const text = files.get(file);
  if (text === undefined) {
    report("evidence.file", file, "cited file does not exist");
    return;
  }
  const section = match[3] ? findFrontmatter(text) : match[2] ? findSection(text, match[2]) : wholeFile(text);
  if (!section) {
    report("evidence.section", file, `expected exactly one section "${match[3] ?? match[2]}"`);
    return;
  }
  const lines = text.split("\n").slice(section.start, section.end);
  const body = normalize(lines.join("\n"));
  const location = `${file}:${section.line}`;
  let from = 0;
  for (const claim of claims) {
    const found = findClaim(body, claim, from);
    if (found >= 0) from = found + claim.length;
    else if (findClaim(body, claim, 0) >= 0) {
      report("evidence.order", location, `"${claim}" no longer follows the preceding claim`);
      return;
    } else {
      report("evidence.claim", location, `section no longer states "${claim}"`);
      return;
    }
  }
}

/** Reject partial words and a claim that a preceding negation inverts, such as "do not" before "preserve originals". */
function findClaim(body: string, claim: string, from: number): number {
  const wordCharacter = /[\p{L}\p{N}_]/u;
  const negation = /(?:\b(?:not|never|cannot|without)|n't) $/;
  for (let index = body.indexOf(claim, from); index >= 0; index = body.indexOf(claim, index + 1)) {
    const joinsBefore = wordCharacter.test(claim[0]!) && wordCharacter.test(body[index - 1] ?? "");
    const joinsAfter = wordCharacter.test(claim.at(-1)!) && wordCharacter.test(body[index + claim.length] ?? "");
    const inverted = negation.test(body.slice(Math.max(0, index - 10), index));
    if (!joinsBefore && !joinsAfter && !inverted) return index;
  }
  return -1;
}

function wholeFile(text: string): Section {
  return { end: text.split("\n").length, line: 1, start: 0 };
}

function findFrontmatter(text: string): Section | undefined {
  const end = text.split("\n").indexOf("---", 1);
  return text.startsWith("---\n") && end > 0 ? { end, line: 1, start: 1 } : undefined;
}

/** Return the section below a unique heading, up to the next heading of the same or a higher level. */
function findSection(text: string, heading: string): Section | undefined {
  const lines = text.split("\n");
  const headings: { index: number; level: number; title: string }[] = [];
  let fence = "";
  for (const [index, line] of lines.entries()) {
    const marker = /^\s*(`{3,}|~{3,})/.exec(line)?.[1];
    if (marker && !fence) fence = marker;
    else if (marker && marker.startsWith(fence)) fence = "";
    const match = fence ? null : /^(#{1,6}) (.+)$/.exec(line);
    if (match) headings.push({ index, level: match[1]!.length, title: normalize(match[2]!) });
  }
  const matches = headings.filter(({ title }) => title === normalize(heading));
  if (matches.length !== 1) return undefined;
  const { index, level } = matches[0]!;
  const next = headings.find((candidate) => candidate.index > index && candidate.level <= level);
  return { end: next?.index ?? lines.length, line: index + 1, start: index + 1 };
}

/** Compare helper commands in fenced shell blocks with the skill's bundled scripts. */
function helperProblems(skill: string, files: Files): { id: string; message: string; path: string }[] {
  const problems: { id: string; message: string; path: string }[] = [];
  const directory = `skills/${skill}/`;
  const owned = [...files].filter(([file]) => file.startsWith(directory));
  for (const [file, text] of owned) {
    if (!file.endsWith(".md")) continue;
    for (const block of text.matchAll(/^\s*```(?:bash|sh)\n([\s\S]*?)^\s*```/gm)) {
      for (const command of block[1]!.replace(/\\\n/g, " ").split("\n")) {
        const helper = /(?:<skill-(?:dir|root)>|SKILL_DIR)\/scripts\/([\w.-]+)(.*)$/.exec(command);
        if (!helper) continue;
        const name = helper[1]!;
        const script = files.get(`${directory}scripts/${name}`);
        // A shell launcher may forward all arguments to a sibling, as in watch-codex-wave.sh.
        const target = script?.match(/^exec "\$\(dirname "\$0"\)\/([\w.-]+)" "\$@"$/m)?.[1];
        const source = target ? files.get(`${directory}scripts/${target}`) : script;
        if (source === undefined) {
          problems.push({ id: "helper.missing", message: `missing scripts/${target ?? name}`, path: file });
          continue;
        }
        for (const [, option] of helper[2]!.matchAll(/(?<![\w-])--([a-z][\w-]*)/g)) {
          // Accept a literal flag or a parseArgs-style option key.
          if (new RegExp(`--${option}(?![\\w-])|(?<![\\w-])${option}["']?\\s*:`).test(source)) continue;
          problems.push({ id: "helper.option", message: `scripts/${name} has no --${option}`, path: file });
        }
      }
    }
  }
  return problems;
}

function main(args: string[]): number {
  const root = path.resolve(import.meta.dir, "..");
  let catalog: RegressionCatalog;
  try {
    catalog = parseCatalog(fs.readFileSync(path.join(root, catalogPath), "utf8"));
  } catch (error) {
    console.error(`catalog.invalid ${catalogPath}: ${(error as Error).message}`);
    return 2;
  }
  const files = loadFiles(root);
  const unknown = args.filter((name) => !Object.hasOwn(catalog.skills, name) && !files.has(`skills/${name}/SKILL.md`));
  if (unknown.length > 0) {
    console.error(`usage: skill-regression.ts [skill...]\nunknown skill: ${unknown.join(", ")}`);
    return 2;
  }
  const selected = (skill: string): boolean =>
    args.length === 0 || skill.split("|").some((name) => args.includes(name));
  const diagnostics = checkCatalog(catalog, files).filter(({ skill }) => selected(skill));
  for (const { at, id, message, path: file, skill } of diagnostics) {
    console.error(`${id} ${skill} [${at}] ${file}: ${message}`);
  }
  const entries = Object.entries(catalog.skills).filter(([skill]) => selected(skill));
  const count = (field: keyof SkillEntry): number =>
    entries.reduce((total, [, entry]) => total + Object.keys(entry[field]).length, 0);
  console.log(
    `Structural contracts: ${diagnostics.length === 0 ? "passed" : `${diagnostics.length} problem(s)`} — ` +
      `${entries.length} ${entries.length === 1 ? "skill" : "skills"}, ${count("positive")} positive and ${count("negative")} negative cases, ` +
      `${count("contract")} contracts, ${Object.keys(catalog.boundaries).filter(selected).length} boundaries`,
  );
  console.log("Model behavior: not observed. This check reads files only.");
  return diagnostics.length === 0 ? 0 : 1;
}

if (import.meta.main) process.exitCode = main(process.argv.slice(2));
