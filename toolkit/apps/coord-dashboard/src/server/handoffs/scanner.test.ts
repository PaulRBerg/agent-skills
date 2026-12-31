import { mkdir, mkdtemp, rm, symlink, utimes, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import nodePath from "node:path";

import { afterEach, describe, expect, it } from "vitest";

import { scanHandoffs } from "./scanner.js";

const temporaryDirectories: string[] = [];

async function writeHandoff(path: string, title: string, modifiedAt: Date): Promise<void> {
  await mkdir(nodePath.join(path, ".."), { recursive: true });
  await writeFile(path, `# ${title}\n`, "utf-8");
  await utimes(path, modifiedAt, modifiedAt);
}

afterEach(async () => {
  await Promise.all(
    temporaryDirectories.splice(0).map((path) => rm(path, { recursive: true, force: true }))
  );
});

describe("scanHandoffs", () => {
  it("scans only the bounded live and archive layouts with stable grouping and newest-first order", async () => {
    const home = await mkdtemp(nodePath.join(tmpdir(), "ai-handoffs-scanner-"));
    temporaryDirectories.push(home);
    const older = new Date("2026-08-09T08:00:00Z");
    const newer = new Date("2026-08-10T08:00:00Z");

    await writeHandoff(
      nodePath.join(home, "projects", "alpha", ".ai", "task-handoffs", "OLD.md"),
      "Old",
      older
    );
    await writeHandoff(
      nodePath.join(home, "projects", "alpha", ".ai", "task-handoffs", "NEW.md"),
      "New",
      newer
    );
    await writeHandoff(
      nodePath.join(home, "work", "beta", ".ai", "task-handoffs", "WORK.md"),
      "Work",
      newer
    );
    await writeHandoff(
      nodePath.join(home, "Desktop", ".ai", "task-handoffs", "DESKTOP.md"),
      "Desktop",
      newer
    );
    await writeHandoff(
      nodePath.join(home, ".local", "share", "task-handoffs", "archive", "alpha", "ARCHIVED.md"),
      "Archived",
      newer
    );
    await writeHandoff(
      nodePath.join(home, "projects", "alpha", ".ai", "task-handoffs", "nested", "IGNORED.md"),
      "Ignored",
      newer
    );
    await writeHandoff(nodePath.join(home, "outside", "ESCAPE.md"), "Escape", newer);
    await symlink(
      nodePath.join(home, "outside"),
      nodePath.join(home, "projects", "linked-repository")
    );
    await mkdir(nodePath.join(home, "projects", "gamma", ".ai"), { recursive: true });
    await symlink(
      nodePath.join(home, "outside"),
      nodePath.join(home, "projects", "gamma", ".ai", "task-handoffs")
    );
    await symlink(
      nodePath.join(home, "outside", "ESCAPE.md"),
      nodePath.join(home, "projects", "alpha", ".ai", "task-handoffs", "LINKED.md")
    );
    await writeFile(
      nodePath.join(home, "projects", "alpha", ".ai", "task-handoffs", "IGNORED.txt"),
      "ignored",
      "utf-8"
    );

    const records = await scanHandoffs({ homeDir: home });

    expect(
      records.map((record) => `${record.state}:${record.repository}:${record.filename}`)
    ).toEqual([
      "live:Desktop:DESKTOP.md",
      "live:alpha:NEW.md",
      "live:alpha:OLD.md",
      "live:beta:WORK.md",
      "archived:alpha:ARCHIVED.md",
    ]);
    expect(
      records.every((record) => record.id === record.path && record.path.startsWith(home))
    ).toBe(true);
    expect(records.find((record) => record.filename === "NEW.md")).toMatchObject({
      root: nodePath.join(home, "projects"),
      repository: "alpha",
      title: "New",
      format: "legacy",
    });
    expect(records.find((record) => record.filename === "ARCHIVED.md")?.root).toBe(
      nodePath.join(home, ".local", "share", "task-handoffs", "archive")
    );
  });

  it("scans both skill repositories directly without traversing other home directories", async () => {
    const home = await mkdtemp(nodePath.join(tmpdir(), "ai-handoffs-scanner-"));
    temporaryDirectories.push(home);
    await Promise.all(
      ["skills", "skills-private", "other", "skills/nested"].map((repository) =>
        writeHandoff(
          nodePath.join(home, repository, ".ai", "task-handoffs", "TASK.md"),
          repository,
          new Date()
        )
      )
    );

    expect(await scanHandoffs({ homeDir: home })).toMatchObject([
      { state: "live", repository: "skills", root: nodePath.join(home, "skills") },
      { state: "live", repository: "skills-private", root: nodePath.join(home, "skills-private") },
    ]);
  });

  it("skips symlinked skill repositories", async () => {
    const home = await mkdtemp(nodePath.join(tmpdir(), "ai-handoffs-scanner-"));
    temporaryDirectories.push(home);
    const outside = nodePath.join(home, "outside");
    await writeHandoff(
      nodePath.join(outside, ".ai", "task-handoffs", "TASK.md"),
      "Escape",
      new Date()
    );
    await symlink(outside, nodePath.join(home, "skills"));

    expect(await scanHandoffs({ homeDir: home })).toEqual([]);
  });

  it("treats entirely missing roots as an empty scan without logging errors", async () => {
    const home = await mkdtemp(nodePath.join(tmpdir(), "ai-handoffs-scanner-"));
    temporaryDirectories.push(home);
    const errors: unknown[] = [];

    expect(await scanHandoffs({ homeDir: home, logError: (...args) => errors.push(args) })).toEqual(
      []
    );
    expect(errors).toEqual([]);
  });
});
