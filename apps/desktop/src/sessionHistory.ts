import i18n from "./i18n";
import type { ChatMessage, SessionDetail } from "./types";

/** Authority coordinates, rather than timestamps or message text, prove adjacency. */
export function mergeSessionHistory(current: SessionDetail, older: SessionDetail): SessionDetail {
  const a = current.history_page, b = older.history_page;
  if (!a || !b || current.summary.id !== older.summary.id
    || a.generation !== b.generation || a.through_bytes !== b.through_bytes
    || b.last_sequence + 1 !== a.first_sequence) {
    throw new Error(i18n.t("desktopHost.historyChanged"));
  }
  return {
    ...current,
    conversation: [...(older.conversation ?? []), ...(current.conversation ?? [])],
    timeline: [...older.timeline, ...current.timeline],
    history_page: { ...a, first_sequence: b.first_sequence, older_cursor: b.older_cursor },
  };
}

export function canApplyHistoryPage(
  requested: SessionDetail, current: SessionDetail | null, activeId: string | null, busy: boolean,
): boolean {
  return requested === current && requested.summary.id === activeId && !busy;
}

/** A settled live buffer may already include older turns from an earlier visit. */
export function prependHistoryMessages(older: ChatMessage[], current: ChatMessage[]): ChatMessage[] {
  const ids = new Set(current.flatMap(message => message.id ? [message.id] : []));
  const turns = new Set(current.flatMap(message => message.turn ? [message.turn.id] : []));
  return [...older.filter(message => !(message.id && ids.has(message.id))
    && !(message.turn && turns.has(message.turn.id))), ...current];
}
