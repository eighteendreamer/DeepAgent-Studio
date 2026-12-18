import type { ChatMessage } from "../../types";

// A view over the existing transcript, scoped to one structural React update.
// A navigation, tool event or replay replaces the frame and its subscriptions.
export function createTranscriptFrame(initial: ChatMessage[]) {
  let latest = initial;
  const listeners = new Set<() => void>();
  let timer: ReturnType<typeof setTimeout> | undefined;
  const notify = () => {
    clearTimeout(timer);
    timer = undefined;
    listeners.forEach(listener => listener());
  };
  return {
    initial,
    read: () => latest,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
        if (!listeners.size) {
          clearTimeout(timer);
          timer = undefined;
        }
      };
    },
    publishText(next: ChatMessage[]) {
      const tail = latest[latest.length - 1];
      const updated = next[next.length - 1];
      if (!tail?.turn || tail.turn.phase === "settled" || next.length !== latest.length ||
        updated?.role !== "assistant" || updated.turn?.id !== tail.turn.id || updated.turn.phase === "settled") return false;
      latest = next;
      // Only coalesce continuations of the same thought. A new block, a reset
      // or visible prose must reach subscribers without waiting for this timer.
      const last = tail.parts?.[tail.parts.length - 1];
      const part = updated.parts?.[updated.parts.length - 1];
      if (last?.kind === "reasoning" && part?.kind === "reasoning" &&
        updated.parts?.length === tail.parts?.length && updated.turn.generation === tail.turn.generation &&
        part.text.length > last.text.length) {
        if (listeners.size) timer ??= setTimeout(notify, 120);
      } else {
        notify();
      }
      return true;
    },
  };
}

export type TranscriptFrame = ReturnType<typeof createTranscriptFrame>;
