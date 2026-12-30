import { create } from "zustand";
import i18n from "./i18n";
import { getInvoke } from "./api";
import type { ComposerAttachment, RunAttachment } from "./types";
import type { FollowUpBehavior } from "./components/composerSendPolicy";
import { composerPreferenceError, loadComposerPreferences, useComposerPreferences } from "./components/composerPreferences";

export const FOLLOW_UP_STARTED = "deepagent:follow-up-started";
export interface FollowUpRequest {
  id: string; prompt: string; behavior: FollowUpBehavior; target_run_id?: string;
  env_mode?: string | null; connection_id?: string | null; attachments: RunAttachment[];
  initial_plan_mode: boolean; goal_input?: unknown; overrides: Record<string, unknown>;
  editor?: { prefix: string; text: string; suffix: string } | null;
  display: { text: string; attachments?: Partial<ComposerAttachment>[] };
}
export interface FollowUpEntry { request: FollowUpRequest; state: "queued" | "editing" | "dispatching" | "running" | "failed" | "uncertain"; error: string | null }
export interface FollowUpQueue { revision: number; paused: boolean; items: FollowUpEntry[] }
export const useFollowUps = create<{ queues: Record<string, FollowUpQueue> }>(() => ({ queues: {} }));
let listener: Promise<unknown> | undefined;
const loads = new Map<string, Promise<void>>();
function apply(session: string, queue: FollowUpQueue) {
  const previous = useFollowUps.getState().queues[session];
  if (previous && previous.revision > queue.revision) return;
  useFollowUps.setState(state => ({ queues: { ...state.queues, [session]: queue } }));
}
async function listen() {
  if (!getInvoke()) return;
  if (!listener) listener = import("@tauri-apps/api/event").then(async mod => {
    const subscriptions = await Promise.allSettled([
      mod.listen<{ session_id: string; queue: FollowUpQueue }>("composer://follow-ups", event => apply(event.payload.session_id, event.payload.queue)),
      mod.listen<{ session_id: string; run_id: string }>("composer://run-started", event => {
        window.dispatchEvent(new CustomEvent(FOLLOW_UP_STARTED, { detail: { sessionId: event.payload.session_id, runId: event.payload.run_id } }));
      }),
    ]);
    const failure = subscriptions.find(result => result.status === "rejected");
    if (failure?.status === "rejected") {
      for (const result of subscriptions) if (result.status === "fulfilled") result.value();
      throw failure.reason;
    }
  })
    .catch(error => { listener = undefined; throw error; });
  await listener;
}
export function loadFollowUps(session: string): Promise<void> {
  let task = loads.get(session);
  if (!task) {
    task = (async () => {
      await loadComposerPreferences();
      if (useComposerPreferences.getState().status !== "ready") return;
      await listen();
      const invoke = getInvoke();
      apply(session, invoke ? await invoke<FollowUpQueue>("follow_up_list", { sessionId: session }) : { revision: 0, paused: false, items: [] });
    })().finally(() => { loads.delete(session); });
    loads.set(session, task);
  }
  return task;
}
export async function submitFollowUp(session: string, request: FollowUpRequest) {
  await requireRuntime();
  await listen();
  const invoke = getInvoke();
  if (!invoke) throw new Error(i18n.t("composer.preferences.desktopOnly"));
  apply(session, await invoke<FollowUpQueue>("follow_up_submit", { sessionId: session, request }));
}
export async function controlFollowUps(session: string, action: { type: "pause" | "resume" | "remove" | "begin_edit" | "cancel_edit" | "edit" | "guide" | "retry"; id?: string; prompt?: string }) {
  await requireRuntime();
  await listen();
  const invoke = getInvoke();
  if (!invoke) throw new Error(i18n.t("composer.preferences.desktopOnly"));
  apply(session, await invoke<FollowUpQueue>("follow_up_control", { sessionId: session, action }));
}

async function requireRuntime() {
  await loadComposerPreferences();
  if (useComposerPreferences.getState().status !== "ready") throw new Error(composerPreferenceError(useComposerPreferences.getState()));
}
