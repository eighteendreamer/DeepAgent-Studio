import { useEffect, useMemo, useState } from "react";
import { listSubagentRuns } from "../../api";
import type { ChatMessage, SubagentSummary } from "../../types";

const POLL_MS = 1800;
const EMPTY = new Map<string, SubagentSummary>();

// Detached children can finish after the parent's event channel closes.
// Reconcile just the unresolved children in the visible conversation against
// their existing durable records; a later resume belongs to its own parent.
export function useSettledBackgroundSubagents(sessionId: string | null | undefined, messages: ChatMessage[], busy: boolean) {
  const [snapshot, setSnapshot] = useState<{ sessionId: string; values: Map<string, SubagentSummary> }>();
  const settled = snapshot?.sessionId === sessionId ? snapshot?.values ?? EMPTY : EMPTY;
  const pending = useMemo(() => {
    const result = new Map<string, SubagentSummary[]>();
    if (!sessionId || busy) return result;
    for (const message of messages) {
      const turn = message.turn;
      if (!turn?.subagents || result.has(turn.id)) continue;
      result.set(turn.id, turn.subagents.filter((item) => item.state === "running" && !settled.has(`${turn.id}/${item.id}`)));
    }
    return result;
  }, [sessionId, busy, messages, settled]);

  useEffect(() => {
    const groups = [...pending].filter(([, children]) => children.length > 0);
    if (!sessionId || groups.length === 0) return;
    let stopped = false;
    let timer: number | undefined;
    const load = async () => {
      const results = await Promise.allSettled(groups.map(async ([parent, children]) => {
        const records = await listSubagentRuns(parent);
        return children.flatMap((child): SubagentSummary[] => {
          const record = records.find((item) => item.id === child.id && item.parent_run_id === parent);
          if (!record) return [];
          const state = record.state;
          if (state !== "succeeded" && state !== "failed" && state !== "cancelled") return [];
          return [{ ...child, state, summary: record.summary ?? undefined,
            duration_ms: record.finished_at == null ? undefined : Math.max(0, record.finished_at - record.created_at) }];
        });
      }));
      if (stopped) return;
      const finished = results.flatMap((result) => result.status === "fulfilled" ? result.value : []);
      if (finished.length) {
        setSnapshot((old) => {
          const values = new Map(old?.sessionId === sessionId ? old.values : undefined);
          for (const child of finished) values.set(`${child.parent_run_id}/${child.id}`, child);
          return { sessionId, values };
        });
      } else {
        timer = window.setTimeout(load, POLL_MS);
      }
    };
    timer = window.setTimeout(load, POLL_MS);
    return () => { stopped = true; if (timer !== undefined) window.clearTimeout(timer); };
  }, [pending, sessionId]);
  return settled;
}
