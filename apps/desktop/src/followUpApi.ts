import { create } from "zustand";
import { getInvoke } from "./api";
import type { ComposerAttachment, RunAttachment } from "./types";
import type { FollowUpBehavior } from "./components/composerSendPolicy";

export const FOLLOW_UP_STARTED = "deepagent:follow-up-started";
export interface FollowUpRequest {
  id: string; prompt: string; behavior: FollowUpBehavior; target_run_id?: string;
  env_mode?: string | null; connection_id?: string | null; attachments: RunAttachment[];
  initial_plan_mode: boolean; goal_input?: unknown; overrides: Record<string, unknown>;
  editor?: { prefix: string; text: string; suffix: string } | null;
  display: { text: string; attachments?: Partial<ComposerAttachment>[] };
}
export interface FollowUpEntry { request: FollowUpRequest; state: "queued" | "editing" | "dispatching" | "failed" | "uncertain"; error: string | null }
export interface FollowUpQueue { revision: number; paused: boolean; items: FollowUpEntry[] }
export const useFollowUps = create<{ queues: Record<string, FollowUpQueue> }>(() => ({ queues: {} }));
let listener: Promise<unknown> | undefined;
const loads = new Map<string, Promise<void>>();
function apply(session: string, queue: FollowUpQueue) {
  const previous = useFollowUps.getState().queues[session];
  if (previous && previous.revision > queue.revision) return;
  useFollowUps.setState(state => ({ queues: { ...state.queues, [session]: queue } }));
  for (const item of queue.items.filter(item => item.state === "dispatching")) {
    window.dispatchEvent(new CustomEvent(FOLLOW_UP_STARTED, { detail: { sessionId: session, runId: `followup-${item.request.id}` } }));
  }
}
async function listen() {
  if (!getInvoke()) return;
  if (!listener) listener = import("@tauri-apps/api/event").then(mod => mod.listen<{ session_id: string; queue: FollowUpQueue }>("composer://follow-ups", event => apply(event.payload.session_id, event.payload.queue)))
    .catch(error => { listener = undefined; throw error; });
  await listener;
}
export function loadFollowUps(session: string): Promise<void> {
  let task = loads.get(session);
  if (!task) {
    task = (async () => {
      await listen();
      const invoke = getInvoke();
      apply(session, invoke ? await invoke<FollowUpQueue>("follow_up_list", { sessionId: session }) : { revision: 0, paused: false, items: [] });
    })().catch(error => { loads.delete(session); throw error; });
    loads.set(session, task);
  }
  return task;
}
export async function submitFollowUp(session: string, request: FollowUpRequest) {
  await listen();
  const invoke = getInvoke();
  if (!invoke) throw new Error("跟进任务需要在桌面应用中使用");
  apply(session, await invoke<FollowUpQueue>("follow_up_submit", { sessionId: session, request }));
}
export async function controlFollowUps(session: string, action: { type: "pause" | "resume" | "remove" | "begin_edit" | "cancel_edit" | "edit" | "guide" | "retry"; id?: string; prompt?: string }) {
  await listen();
  const invoke = getInvoke();
  if (!invoke) throw new Error("跟进任务需要在桌面应用中使用");
  apply(session, await invoke<FollowUpQueue>("follow_up_control", { sessionId: session, action }));
}
