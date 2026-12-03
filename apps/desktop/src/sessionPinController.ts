import type { SessionSummary } from "./types";

/** Optimistic projection plus per-session persistence queue. A failed old write
 * cannot roll back a newer click; a failed final write restores confirmed state. */
export function createSessionPinController({ read, update, persist }: {
  read: () => SessionSummary[];
  update: (change: (sessions: SessionSummary[]) => SessionSummary[]) => void;
  persist: (id: string, pinned: boolean) => Promise<boolean>;
}) {
  const queues = new Map<string, { tail: Promise<unknown>; confirmed: boolean; version: number }>();
  const project = (id: string, pinned: boolean) => update(sessions => sessions.map(session =>
    session.id === id ? { ...session, pinned } : session));
  return (id: string, pinned: boolean): Promise<void> => {
    const state = queues.get(id) ?? { tail: Promise.resolve(), confirmed: read().find(session => session.id === id)?.pinned ?? false, version: 0 };
    queues.set(id, state);
    const version = ++state.version;
    project(id, pinned);
    const request = state.tail.catch(() => {}).then(() => persist(id, pinned)).then(confirmed => {
      state.confirmed = confirmed;
    }).catch(error => {
      if (state.version === version) project(id, state.confirmed);
      throw error;
    }).finally(() => { if (state.version === version) queues.delete(id); });
    state.tail = request;
    return request;
  };
}
