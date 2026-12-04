import { workspaceChangeTurns } from "../../api";
import type { WorkspaceChangeDiff, WorkspaceChangeTurn } from "../../types";
import { useCallback, useSyncExternalStore } from "react";

const turns = new Map<string, { revision: string; data: WorkspaceChangeTurn[] }>();
const pending = new Map<string, Promise<WorkspaceChangeTurn[]>>();
const requested = new Map<string, string>();
const diffs = new Map<string, WorkspaceChangeDiff>();
const pendingDiffs = new Map<string, Promise<WorkspaceChangeDiff>>();
const listeners = new Map<string, Set<() => void>>();
const EMPTY: WorkspaceChangeTurn[] = [];
/** Subscribe only; opening a chat must not query its history or scan Git. */
export function useChangeTurnsSnapshot(session: string | null | undefined, revision: string) {
  const subscribe = useCallback((notify: () => void) => {
    if (!session) return () => {};
    let group = listeners.get(session);
    if (!group) { group = new Set(); listeners.set(session, group); }
    group.add(notify);
    return () => { group.delete(notify); if (!group.size) listeners.delete(session); };
  }, [session]);
  const snapshot = useCallback(() => {
    const saved = session ? turns.get(session) : undefined;
    return saved?.revision.startsWith(`${revision}:`) ? saved.data : EMPTY;
  }, [session, revision]);
  return useSyncExternalStore(subscribe, snapshot, snapshot);
}
function trim<T>(map: Map<string, T>, limit: number) {
  while (map.size > limit) map.delete(map.keys().next().value!);
}
export function cachedTurns(session: string) { return turns.get(session)?.data ?? []; }
export function loadChangeTurns(session: string, revision: string): Promise<WorkspaceChangeTurn[]> {
  requested.set(session, revision); trim(requested, 48);
  const saved = turns.get(session);
  if (saved?.revision === revision) return Promise.resolve(saved.data);
  const key = JSON.stringify([session, revision]);
  const existing = pending.get(key);
  if (existing) return existing;
  const request = workspaceChangeTurns(session).then(data => {
    if (requested.get(session) === revision) {
      turns.set(session, { revision, data }); trim(turns, 24);
      listeners.get(session)?.forEach(notify => notify());
    }
    return data;
  }).finally(() => pending.delete(key));
  pending.set(key, request);
  return request;
}
export function cachedDiff(key: string) { return diffs.get(key); }
export function loadChangeDiff(key: string, load: () => Promise<WorkspaceChangeDiff>): Promise<WorkspaceChangeDiff> {
  const cached = diffs.get(key);
  if (cached) return Promise.resolve(cached);
  const existing = pendingDiffs.get(key);
  if (existing) return existing;
  const request = load().then(data => { diffs.set(key, data); trim(diffs, 48); return data; })
    .finally(() => pendingDiffs.delete(key));
  pendingDiffs.set(key, request);
  return request;
}
