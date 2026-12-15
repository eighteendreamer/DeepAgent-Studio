import type { ChatMessage } from "../../types";
import { chatMessagesToBlocks } from "./chatMessageMapper";
import { groupTurns, stableTurnKey } from "./groupTurns";
import type { TimelineTurn } from "./timelineLayout";

// Only a complete, unchanged prefix ending before a user turn is reusable.
// A prepend, rewind or correction invalidates that prefix by identity.
export function createTimelineProjection() {
  let previous: ChatMessage[] = [];
  let turns: TimelineTurn[] = [];
  let tail = 0;
  return (messages: ChatMessage[]) => {
    if (previous === messages) return turns;
    let start = tail;
    if (start >= messages.length || messages[start].role !== "user") start = 0;
    for (let i = 0; i < start; i++) {
      if (previous[i] !== messages[i]) { start = 0; break; }
    }
    const next = start ? turns.slice(0, -1) : [];
    const blocks = chatMessagesToBlocks(start ? messages.slice(start) : messages, start);
    for (const turn of groupTurns(blocks)) {
      next.push({ turn, key: stableTurnKey(turn, next.length) });
    }
    tail = messages.length - 1;
    while (tail > 0 && messages[tail].role !== "user") tail--;
    tail = Math.max(0, tail);
    previous = messages;
    turns = next;
    return turns;
  };
}
