import { getInvoke } from "./api";

const views = new Set(["start", "chat", "skills", "knowledge", "plugins", "automation", "remote", "settings", "database", "operations"]);
const targets = [
  ["[data-feedback-open]", "feedback"],
  ["[data-feedback-scope],[data-feedback-apply],[data-feedback-picker]", "scope"],
  ["[data-feedback-preview]", "preview"],
  ["[data-feedback-consent]", "consent"],
  ["[data-feedback-submit]", "submit"],
  ["[data-session-id]", "session"],
  ["[data-actions-visible]", "project"],
  ["[data-nav],[data-sidebar-toggle]", "sidebar"],
  ["[role=menuitem],[aria-haspopup=menu]", "menu"],
  ["[role=tab]", "tab"],
  ["[role=switch],[role=checkbox],input[type=checkbox]", "toggle"],
  ["select,[role=combobox]", "select"],
  [".composer-frame", "composer"],
  ["[role=dialog]", "dialog"],
  ["button,[role=button]", "button"],
] as const;
type Action = typeof targets[number][1] | "open_view" | "follow_up" | "stop" | "ui_error" | "unhandled_rejection" | "select_skill";
const controls = [
  ["[data-nav=new-chat]", "new_chat"], ["[data-nav=skills]", "open_skills"],
  ["[data-nav=settings]", "open_settings"], ["[data-session-id]", "open_session"],
  ["[data-feedback-picker] tbody tr", "select_turn"], ["[data-feedback-apply]", "apply_scope"],
  ["[data-feedback-submit]", "submit_feedback"], ["[data-feedback-preview]", "preview_report"],
  [".composer-send-btn--stop", "stop_run"], [".composer-send-btn", "send_message"],
] as const;
function frames(error: unknown) {
  if (!(error instanceof Error) || !error.stack) return [];
  return Array.from(error.stack.matchAll(/:(\d{1,8}):(\d{1,8})\)?$/gm), m => [+m[1], +m[2]]).slice(0,32);
}

// Only fixed categories cross IPC. Never read labels, values, DOM attributes or exception text.
export function recordAction(view: string, action: Action, runId?: string | null,
  details: { target?: typeof controls[number][1]; frames?: number[][]; skill?: string } = {}) {
  const invoke = getInvoke();
  if (!invoke) return;
  void invoke("record_ui_action", {
    interaction: { view: views.has(view) ? view : "plugin", action, ...details },
    runId: runId ?? null,
  }).catch(() => console.warn("Unable to record desktop action"));
}

export function observeActions(view: string, getRun: () => string | null | undefined) {
  const click = (event: MouseEvent) => {
    const element = event.target;
    if (!event.isTrusted || !(element instanceof Element)) return;
    const target = targets.find(([selector]) => element.closest(selector));
    const control = controls.find(([selector]) => element.closest(selector));
    if (target) recordAction(view, target[1], getRun(), control ? {target:control[1]} : {});
  };
  const error = (e: ErrorEvent) => recordAction(view, "ui_error", getRun(), {frames:frames(e.error)});
  const rejection = (e: PromiseRejectionEvent) => recordAction(view, "unhandled_rejection", getRun(), {frames:frames(e.reason)});
  recordAction(view, "open_view", getRun());
  document.addEventListener("click", click, true);
  window.addEventListener("error", error);
  window.addEventListener("unhandledrejection", rejection);
  return () => {
    document.removeEventListener("click", click, true);
    window.removeEventListener("error", error);
    window.removeEventListener("unhandledrejection", rejection);
  };
}
