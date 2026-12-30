import i18n from "../i18n";
import type { Preferences } from "./api";

export type PetPreferenceEdit = Partial<Preferences> | ((current: Preferences) => Partial<Preferences>);
type Job = { patch: Partial<Preferences>; settled: ((saved: boolean) => void)[] };

/** One in-flight native write and one coalesced pending intent. Native receipts
 * remain authoritative; pending UI choices are projected over them until saved.
 * Mirrors the existing web-search settings publication boundary, without locking UI.
 */
export function createPetPreferenceQueue(options: {
  write: (patch: Partial<Preferences>) => Promise<Preferences>;
  read: () => Promise<Preferences>;
  publish: (preferences: Preferences) => void;
  onError: (error: unknown) => void;
}) {
  let confirmed: Preferences | undefined;
  let active: Job | undefined;
  let pending: Job | undefined;
  let draining = false;

  const current = () => confirmed && { ...confirmed, ...active?.patch, ...pending?.patch };
  const publish = () => { const value = current(); if (value) options.publish(value); };
  const receive = (value: Preferences) => { confirmed = value; publish(); };

  const drain = async () => {
    if (draining) return;
    draining = true;
    try {
      while (pending) {
        const job = pending;
        pending = undefined;
        active = job;
        let saved = false;
        try {
          confirmed = await options.write(job.patch);
          saved = true;
        } catch (error) {
          // A native window error can happen after persistence. Reconcile the
          // receipt before projecting later edits; never replay the failed patch.
          let problem = error;
          try { confirmed = await options.read(); }
          catch (readError) { problem = new Error(i18n.t("desktopHost.petSync", { write: String(error), read: String(readError) })); }
          options.onError(problem);
        } finally {
          active = undefined;
          publish();
          job.settled.forEach(resolve => resolve(saved));
        }
      }
    } finally { draining = false; }
  };

  const update = (edit: PetPreferenceEdit): Promise<boolean> => {
    const value = current();
    if (!value) return Promise.resolve(false);
    const patch = typeof edit === "function" ? edit(value) : edit;
    const normalized = { ...patch, ...(patch.enabled === true && patch.sleeping === undefined ? { sleeping: false } : {}) };
    if (Object.entries(normalized).every(([key, next]) => value[key as keyof Preferences] === next)) return Promise.resolve(true);
    const promise = new Promise<boolean>(resolve => {
      if (pending) {
        pending.patch = { ...pending.patch, ...normalized };
        pending.settled.push(resolve);
      } else pending = { patch: normalized, settled: [resolve] };
    });
    publish();
    void drain();
    return promise;
  };

  return { current, receive, update };
}
