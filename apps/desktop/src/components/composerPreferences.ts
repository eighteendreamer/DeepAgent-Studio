import { create } from "zustand";
import { getInvoke } from "../api";
import i18n from "../i18n";
import type { FollowUpBehavior } from "./composerSendPolicy";

export interface ComposerPreferences {
  revision: number;
  long_text_protection: boolean;
  follow_up_behavior: FollowUpBehavior;
}
export type ComposerPreferencesPatch = Partial<Omit<ComposerPreferences, "revision">>;
export const useComposerPreferences = create<{
  status: "idle" | "loading" | "ready" | "unsupported" | "error";
  preferences: ComposerPreferences; ready: boolean; saving: boolean; error: string | null;
}>(() => ({ status: "idle", preferences: { revision: 0, long_text_protection: false, follow_up_behavior: "queue" }, ready: false, saving: false, error: null }));

// Unsupported hosts keep a message key so changing languages also updates an existing error.
export function composerPreferenceError(state: Pick<ReturnType<typeof useComposerPreferences.getState>, "status" | "error">) {
  if (state.status === "unsupported") return state.error === "protocolMismatch"
    ? i18n.t("composer.preferences.protocolMismatch") : i18n.t("chatView.queueRestartRequired");
  return state.error ?? i18n.t("composer.preferences.unavailable");
}

let initialization: Promise<void> | undefined;
let writes = Promise.resolve();
let pendingWrites = 0;
let listening: Promise<unknown> | undefined;
function apply(preferences: ComposerPreferences, confirmed = false) {
  const current = useComposerPreferences.getState();
  const next = preferences.revision >= current.preferences.revision ? preferences : current.preferences;
  // Settings notifications may race the handshake, but cannot negotiate a capability by themselves.
  useComposerPreferences.setState({ preferences: next, ...(confirmed || current.ready ? { status: "ready" as const, ready: true, error: null } : {}) });
}
export function loadComposerPreferences(retry = false): Promise<void> {
  if (retry && useComposerPreferences.getState().status !== "loading") initialization = undefined;
  if (initialization) return initialization;
  useComposerPreferences.setState({ status: "loading", error: null });
  initialization = (async () => {
    const invoke = getInvoke();
    if (!invoke) { useComposerPreferences.setState({ status: "ready", ready: true }); return; }
    if (!listening) {
      listening = import("@tauri-apps/api/event").then(mod => mod.listen<ComposerPreferences>("composer://settings", event => apply(event.payload)))
        .catch(error => { listening = undefined; throw error; });
    }
    await listening;
    // One negotiated boundary for the entire input feature, before reading or mutating queues.
    let baseline: { protocol_version: number; preferences: ComposerPreferences };
    try { baseline = await invoke("composer_initialize"); }
    catch (error) {
      if (/Command composer_initialize not found/i.test(String(error))) {
        useComposerPreferences.setState({ status: "unsupported", ready: false, error: "oldHost" });
        return;
      }
      throw error;
    }
    if (baseline.protocol_version !== 1) {
      useComposerPreferences.setState({ status: "unsupported", ready: false, error: "protocolMismatch" });
      return;
    }
    apply(baseline.preferences, true);
  })().catch(error => {
    useComposerPreferences.setState({ status: "error", ready: false, error: String(error) });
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
    if (!useComposerPreferences.getState().ready) throw new Error(composerPreferenceError(useComposerPreferences.getState()));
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
