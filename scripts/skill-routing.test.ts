import { expect, test } from "bun:test";
import { exercise, score } from "./skill-routing";
import type { RegressionCatalog } from "./skill-regression";

const catalog: RegressionCatalog = {
  version: 1,
  boundaries: {},
  skills: {
    ink: { positive: { draw: "Sketch this." }, negative: { pen: "Edit this." }, contract: {} },
    pen: { positive: { edit: "Review this." }, negative: { ink: "Draw this." }, contract: {} },
  },
};
const files = new Map([
  ["skills/ink/SKILL.md", "---\ndescription: >-\n  Draw\n  illustrations.\n---\nPrivate body"],
  ["skills/pen/SKILL.md", "---\ndescription: Copy editing.\n---\n"],
]);
const sample = exercise(catalog, files);
const choices = { 1: "ink", 2: "pen", 3: "pen", 4: "ink" };
const answer = (value: unknown) => JSON.stringify({ version: sample.version, choices: value });

test("exposes descriptions and unlabeled tasks without answers, bodies or owner order", () => {
  expect(sample.prompt).toContain("Draw illustrations.");
  expect(sample.prompt).not.toMatch(/Private body|positive|negative|expected/);
  expect(score(sample, answer(choices))).toEqual([]);
});

test("reports both missed positives and confusable tasks with their owner", () => {
  const errors = score(sample, answer({ ...choices, 2: "ink", 4: "unknown" }));
  expect(errors).toEqual([
    { id: "2", kind: "negative", task: "Edit this.", origin: "ink", expected: "pen", choice: "ink" },
    { id: "4", kind: "positive", task: "Sketch this.", origin: "ink", expected: "ink", choice: "unknown" },
  ]);
});

test("rejects stale answers after a change to the routing surface", () => {
  const changed = new Map(files).set("skills/ink/SKILL.md", "---\ndescription: Print documents.\n---\n");
  expect(() => score(exercise(catalog, changed), answer(choices))).toThrow("current exercise");
  expect(() => exercise(catalog, new Map())).toThrow("description");
});

test("malformed or incomplete responses cannot pass", () => {
  for (const invalid of [
    null,
    [],
    {},
    { ...choices, 4: 5 },
    { ...choices, 5: "ink" },
    { 0: "ink", 1: "ink", 2: "pen", 3: "pen" },
  ]) {
    expect(() => score(sample, answer(invalid))).toThrow();
  }
  expect(() => score(sample, "no JSON")).toThrow();
});
