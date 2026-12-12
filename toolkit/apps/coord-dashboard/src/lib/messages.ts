import { messageEndpointName } from "@/lib/format.js";
import type { Message } from "@/lib/types.js";

export const MESSAGE_PAGE_SIZE = 25;

export type MessageStatusFilter = "all" | "unread" | "acknowledged";

export type MessageFilters = {
  query: string;
  repoRoot: string | null;
  status: MessageStatusFilter;
};

export type MessagePage = {
  items: Message[];
  page: number;
  pageCount: number;
  start: number;
  end: number;
  total: number;
};

export function orderMessages(messages: readonly Message[]): Message[] {
  return messages.toSorted(
    (left, right) => right.created_at - left.created_at || left.id.localeCompare(right.id)
  );
}

export function messageRepositories(messages: readonly Message[]): string[] {
  return [...new Set(messages.flatMap((message) => message.repo_root ?? []))]
    .filter((repoRoot) => repoRoot.length > 0)
    .toSorted((left, right) => left.localeCompare(right));
}

export function filterMessages(messages: readonly Message[], filters: MessageFilters): Message[] {
  const query = filters.query.trim().toLowerCase();

  return messages.filter((message) => {
    const acknowledged = message.acknowledged_at !== null;
    if (filters.status === "unread" && acknowledged) {
      return false;
    }
    if (filters.status === "acknowledged" && !acknowledged) {
      return false;
    }
    if (filters.repoRoot !== null && message.repo_root !== filters.repoRoot) {
      return false;
    }
    if (query.length === 0) {
      return true;
    }

    const senderLabel = messageEndpointName(message.sender_callsign, message.sender_session_id);
    const recipientLabel = messageEndpointName(
      message.recipient_callsign,
      message.recipient_session_id
    );
    const searchable = [
      message.text,
      message.repo_root ?? "",
      message.sender_client,
      message.sender_session_id,
      senderLabel,
      message.recipient_client,
      message.recipient_session_id,
      recipientLabel,
    ]
      .join("\n")
      .toLowerCase();

    return searchable.includes(query);
  });
}

export function paginateMessages(
  messages: readonly Message[],
  requestedPage: number,
  pageSize = MESSAGE_PAGE_SIZE
): MessagePage {
  const pageCount = Math.max(1, Math.ceil(messages.length / pageSize));
  const page = Math.min(Math.max(1, requestedPage), pageCount);
  const offset = (page - 1) * pageSize;
  const items = messages.slice(offset, offset + pageSize);

  return {
    items,
    page,
    pageCount,
    start: items.length === 0 ? 0 : offset + 1,
    end: offset + items.length,
    total: messages.length,
  };
}
