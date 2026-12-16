import type { SessionDetail } from "./types";

/** Four recent history pages, revision/age checked. No durable second store. */
export function createSessionPrefetch(load: (id: string) => Promise<SessionDetail>) {
  type Entry = { revision: number; at: number; promise: Promise<SessionDetail>; detail?: SessionDetail };
  const entries = new Map<string, Entry>();
  const current = (id: string, revision: number) => {
    const entry = entries.get(id);
    return entry?.revision === revision && Date.now() - entry.at < 30_000 ? entry : undefined;
  };
  const read = (id: string, revision: number) => {
    const old = current(id, revision);
    if (old) {
      entries.delete(id); entries.set(id, old);
      return old.promise;
    }
    const pending: Entry = { revision, at: Date.now(), promise: load(id) };
    entries.delete(id);
    if (entries.size >= 4) entries.delete(entries.keys().next().value!);
    entries.set(id, pending);
    void pending.promise.then(detail => {
      if (detail.summary?.id === id) pending.detail = detail;
    }, () => { if (entries.get(id) === pending) entries.delete(id); });
    return pending.promise;
  };
  return {
    peek(id: string, revision: number) { return current(id, revision)?.detail; },
    warm(id: string, revision: number) {
      void read(id, revision).catch(() => {});
    },
    take(id: string, revision: number) {
      return read(id, revision);
    },
    invalidate(id: string) { entries.delete(id); },
  };
}
