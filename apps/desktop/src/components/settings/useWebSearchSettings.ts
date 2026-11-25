import { useEffect, useRef, useState } from "react";
import { getWebSearchSettings, setWebSearchSettings } from "../../api";
import type { WebSearchSettingsView } from "../../types";

type Edit = (current: WebSearchSettingsView) => WebSearchSettingsView;

/** Call-local UI edits only. SQLite/SettingsService remain the authority.
 * Like workflowPersistence, serialize publication, not just response rendering.
 * Rebase pending intents on the last successful receipt after a failed edit.
 */
export function useWebSearchSettings(onFailure: (error: unknown) => void) {
  const [settings, setSettings] = useState<WebSearchSettingsView | null>(null);
  const [loadFailed, setLoadFailed] = useState(false);
  const state = useRef({
    committed: null as WebSearchSettingsView | null,
    pending: [] as Edit[],
    tail: Promise.resolve(),
    mounted: true,
    failures: 0,
  });
  const publish = () => {
    const slot = state.current;
    if (slot.mounted && slot.committed) {
      setSettings(slot.pending.reduce((value, edit) => edit(value), slot.committed));
    }
  };
  const flush = async () => {
    const failures = state.current.failures;
    while (true) {
      const tail = state.current.tail;
      await tail;
      if (tail === state.current.tail) return failures === state.current.failures;
    }
  };
  const refresh = () => {
    const slot = state.current;
    slot.tail = slot.tail.then(async () => {
      try {
        slot.committed = await getWebSearchSettings();
        publish();
        if (slot.mounted) setLoadFailed(false);
      } catch {
        if (slot.mounted) setLoadFailed(true);
      }
    });
    return slot.tail;
  };
  useEffect(() => {
    state.current.mounted = true;
    void refresh();
    return () => { state.current.mounted = false; };
  }, []);

  const update = (edit: Edit) => {
    const slot = state.current;
    if (!slot.committed) return;
    slot.pending.push(edit);
    publish();
    slot.tail = slot.tail.then(async () => {
      try {
        slot.committed = await setWebSearchSettings(edit(slot.committed!));
      } catch (error) {
        // Failed intent is removed, never replayed inside a later snapshot.
        slot.failures++;
        if (slot.mounted) onFailure(error);
      } finally {
        slot.pending.shift();
        publish();
      }
    });
  };
  return { settings, loadFailed, update, flush, refresh, getCommittedSettings: () => state.current.committed };
}
