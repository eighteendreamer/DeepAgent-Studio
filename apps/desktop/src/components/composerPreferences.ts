import { create } from "zustand";
import { getInvoke } from "../api";
import type { FollowUpBehavior } from "./composerSendPolicy";

export interface ComposerPreferences {
  revision: number;
  long_text_protection: boolean;
  follow_up_behavior: FollowUpBehavior;
}
export type ComposerPreferencesPatch = Partial<Omit<ComposerPreferences, "revision">>;
export const useComposerPreferences = create<{
  preferences: ComposerPreferences; ready: boolean; saving: boolean; error: string | null;
}>(() => ({ preferences: { revision: 0, long_text_protection: false, follow_up_behavior: "queue" }, ready: false, saving: false, error: null }));

let initialization: Promise<void> | undefined;
let writes = Promise.resolve();
let pendingWrites = 0;
let listening: Promise<unknown> | undefined;
function apply(preferences: ComposerPreferences) {
  if (preferences.revision >= useComposerPreferences.getState().preferences.revision) {
    useComposerPreferences.setState({ preferences, ready: true, error: null });
  }
}
export function loadComposerPreferences(): Promise<void> {
  if (initialization) return initialization;
  initialization = (async () => {
    const invoke = getInvoke();
    if (!invoke) { useComposerPreferences.setState({ ready: true }); return; }
    if (!listening) {
      listening = import("@tauri-apps/api/event").then(mod => mod.listen<ComposerPreferences>("composer://settings", event => apply(event.payload)))
        .catch(error => { listening = undefined; throw error; });
    }
    await listening;
    apply(await invoke<ComposerPreferences>("get_composer_settings"));
  })().catch(error => {
    initialization = undefined;
    useComposerPreferences.setState({ error: String(error) });
    throw error;
  });
  return initialization;
}

/** A patch commits before publication; failed writes retain the confirmed value. */
export function changeComposerPreferences(patch: ComposerPreferencesPatch): Promise<void> {
  pendingWrites++;
  useComposerPreferences.setState({ saving: true });
  const task = writes.then(async () => {
    await loadComposerPreferences();
    const invoke = getInvoke();
    if (invoke) apply(await invoke<ComposerPreferences>("update_composer_settings", { patch }));
    else apply({ ...useComposerPreferences.getState().preferences, ...patch, revision: useComposerPreferences.getState().preferences.revision + 1 });
  }).finally(() => {
    pendingWrites--;
    useComposerPreferences.setState({ saving: pendingWrites > 0 });
  });
  writes = task.catch(() => {});
  return task;
}
