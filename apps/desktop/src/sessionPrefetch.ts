import type { SessionDetail } from "./types";

/** Four recent history pages, revision/age checked. No durable second store. */
export function createSessionPrefetch(load: (id: string) => Promise<SessionDetail>) {
  const entries = new Map<string, { revision: number; at: number; promise: Promise<SessionDetail> }>();
  const read = (id: string, revision: number) => {
    const old = entries.get(id);
    if (old && old.revision === revision && Date.now() - old.at < 30_000) {
      entries.delete(id); entries.set(id, old);
      return old.promise;
    }
    const pending = { revision, at: Date.now(), promise: load(id) };
    entries.delete(id);
    if (entries.size >= 4) entries.delete(entries.keys().next().value!);
    entries.set(id, pending);
    void pending.promise.catch(() => { if (entries.get(id) === pending) entries.delete(id); });
    return pending.promise;
  };
  return {
    warm(id: string, revision: number) {
      void read(id, revision).catch(() => {});
    },
    take(id: string, revision: number) {
      return read(id, revision);
    },
    invalidate(id: string) { entries.delete(id); },
  };
}
