import type { Turn } from "./timelineTypes";

export const TURN_GAP_PX = 32;
export const TIMELINE_JUMP_INSET_PX = 16;
export const TIMELINE_OVERSCAN_PX = 900;

export type TimelineTurn = { turn: Turn; key: string };
export type PositionedTurn = TimelineTurn & { index: number; top: number; height: number };

function estimateTurnHeight(turn: Turn): number {
  let textLength = 0;
  let toolCount = 0;
  for (const block of turn.blocks) {
    if (block.kind === "assistant" || block.kind === "reasoning") textLength += block.text.length;
    if (block.kind === "tool") toolCount++;
  }
  return Math.max(260, 120 + Math.ceil(textLength / 110) * 22 + toolCount * 72);
}

/** Shared geometry for windowing, the conversation rail and jump navigation. */
export function layoutTimeline(turns: TimelineTurn[], measured: ReadonlyMap<string, number>) {
  let cursor = 0;
  const items = turns.map((item, index): PositionedTurn => {
    const height = measured.get(item.key) ?? estimateTurnHeight(item.turn);
    const top = cursor;
    cursor += height + (index === turns.length - 1 ? 0 : TURN_GAP_PX);
    return { ...item, index, top, height };
  });
  return { items, totalHeight: cursor };
}

/** Last turn starting at or before the reading position, in O(log n). */
export function timelineIndexAt(items: readonly { top: number }[], top: number): number {
  let low = 0;
  let high = items.length;
  while (low < high) {
    const middle = (low + high) >>> 1;
    if (items[middle].top <= top) low = middle + 1;
    else high = middle;
  }
  return Math.max(0, low - 1);
}

/** Map the scroll owner's range to a fractional tick, keeping both endpoints reachable. */
export function timelineReadingPosition(items: readonly { top: number }[], scrollTop: number, scrollRange: number, contentTop: number) {
  if (items.length < 2 || scrollRange <= 0) return 0;
  const last = items.length - 1;
  if (scrollTop >= scrollRange - 1) return last; // The browser can round a fractional scroll range.
  const first = Math.max(0, contentTop - TIMELINE_JUMP_INSET_PX);
  const progress = Math.max(0, (scrollTop - first) / Math.max(1, scrollRange - first));
  const readingTop = progress * Math.max(items[last].top, scrollRange - first);
  const index = timelineIndexAt(items, readingTop);
  return index === last ? last : index + (readingTop - items[index].top) / (items[index + 1].top - items[index].top);
}

export function timelineWindow(items: PositionedTurn[], top: number, height: number) {
  if (!items.length) return [];
  const start = timelineIndexAt(items, Math.max(0, top - TIMELINE_OVERSCAN_PX));
  const end = timelineIndexAt(items, top + height + TIMELINE_OVERSCAN_PX) + 1;
  return items.slice(start, end);
}
