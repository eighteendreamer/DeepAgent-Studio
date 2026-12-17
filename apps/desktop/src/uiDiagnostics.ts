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
type Action = typeof targets[number][1] | "open_view" | "follow_up" | "stop" | "ui_error" | "unhandled_rejection";

// Only fixed categories cross IPC. Never read labels, values, DOM attributes or exception text.
export function recordAction(view: string, action: Action, runId?: string | null) {
  const invoke = getInvoke();
  if (!invoke) return;
  void invoke("record_ui_action", {
    interaction: { view: views.has(view) ? view : "plugin", action },
    runId: runId ?? null,
  }).catch(() => console.warn("Unable to record desktop action"));
}

export function observeActions(view: string, getRun: () => string | null | undefined) {
  const click = (event: MouseEvent) => {
    const element = event.target;
    if (!event.isTrusted || !(element instanceof Element)) return;
    const target = targets.find(([selector]) => element.closest(selector));
    if (target) recordAction(view, target[1], getRun());
  };
  const error = () => recordAction(view, "ui_error", getRun());
  const rejection = () => recordAction(view, "unhandled_rejection", getRun());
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
