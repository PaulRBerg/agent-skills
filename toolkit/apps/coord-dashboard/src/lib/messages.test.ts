import { describe, expect, test } from "vitest";

import {
  filterMessages,
  messageRepositories,
  paginateMessages,
  orderMessages,
} from "@/lib/messages.js";
import type { Message } from "@/lib/types.js";

function message(id: string, createdAt: number, overrides: Partial<Message> = {}): Message {
  return {
    id,
    sender_client: "codex",
    sender_session_id: "sender-session",
    recipient_client: "claude",
    recipient_session_id: "recipient-session",
    repo_root: "/repo/alpha",
    text: `message ${id}`,
    created_at: createdAt,
    acknowledged_at: null,
    ...overrides,
  };
}

describe("orderMessages", () => {
  test("sorts newest first with an ascending ID tie-break and preserves the snapshot order", () => {
    const messages = [message("older", 1), message("b", 2), message("a", 2), message("latest", 3)];

    expect(orderMessages(messages).map(({ id }) => id)).toEqual(["latest", "a", "b", "older"]);
    expect(messages.map(({ id }) => id)).toEqual(["older", "b", "a", "latest"]);
  });
});

describe("filterMessages", () => {
  test("preserves input order while filtering", () => {
    const messages = [
      message("older", 1),
      message("acknowledged", 2, { acknowledged_at: 4 }),
      message("newer", 3),
    ];

    expect(
      filterMessages(messages, { query: "", repoRoot: null, status: "unread" }).map(({ id }) => id)
    ).toEqual(["older", "newer"]);
  });

  test("combines text, repository, and acknowledgement filters", () => {
    const messages = [
      message("unread-alpha", 3, { text: "Deploy dashboard motion" }),
      message("read-alpha", 2, {
        text: "Dashboard checks passed",
        acknowledged_at: 4,
      }),
      message("unread-beta", 1, {
        repo_root: "/repo/beta",
        text: "Deploy API",
      }),
    ];

    expect(
      filterMessages(messages, {
        query: "deploy",
        repoRoot: "/repo/alpha",
        status: "unread",
      }).map(({ id }) => id)
    ).toEqual(["unread-alpha"]);
  });

  test("matches immutable callsign snapshots and full session identifiers", () => {
    const messages = [message("target", 1, { sender_callsign: "🦊 Historical Fox" })];

    expect(
      filterMessages(messages, {
        query: "historical fox",
        repoRoot: null,
        status: "all",
      })
    ).toHaveLength(1);
    expect(
      filterMessages(messages, {
        query: "recipient-session",
        repoRoot: null,
        status: "all",
      })
    ).toHaveLength(1);
  });
});

describe("messageRepositories", () => {
  test("returns sorted, unique non-null repositories", () => {
    expect(
      messageRepositories([
        message("beta", 1, { repo_root: "/repo/beta" }),
        message("global", 2, { repo_root: null }),
        message("alpha", 3),
        message("alpha-again", 4),
      ])
    ).toEqual(["/repo/alpha", "/repo/beta"]);
  });
});

describe("paginateMessages", () => {
  test("uses 25-item pages with a partial final page", () => {
    const messages = Array.from({ length: 56 }, (_, index) => message(String(index), index));

    expect(paginateMessages(messages, 2)).toEqual({
      items: messages.slice(25, 50),
      page: 2,
      pageCount: 3,
      start: 26,
      end: 50,
      total: 56,
    });
    expect(paginateMessages(messages, 3)).toEqual({
      items: messages.slice(50),
      page: 3,
      pageCount: 3,
      start: 51,
      end: 56,
      total: 56,
    });
  });

  test("clamps a page invalidated by live updates and handles an empty ledger", () => {
    const messages = Array.from({ length: 3 }, (_, index) => message(String(index), index));

    expect(paginateMessages(messages, 3)).toMatchObject({
      page: 1,
      pageCount: 1,
      start: 1,
      end: 3,
      total: 3,
    });
    expect(paginateMessages([], 1)).toMatchObject({ start: 0, end: 0 });
  });
});
