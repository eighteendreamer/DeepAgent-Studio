import { useSyncExternalStore } from "react";

export const processModes = ["compact", "standard", "detailed"] as const;
export type ProcessMode = typeof processModes[number];
const key = "deepagent:process-view-mode";

function readMode(): ProcessMode {
  try {
    const stored = localStorage.getItem(key);
    if (stored === "compact" || stored === "detailed") return stored;
  } catch { /* Storage is optional in embedded previews. */ }
  return "standard";
}

let mode = readMode();
const listeners = new Set<() => void>();
function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

export function useProcessViewMode() {
  return useSyncExternalStore(subscribe, () => mode);
}

export function setProcessViewMode(next: ProcessMode) {
  mode = next;
  try { localStorage.setItem(key, next); } catch { /* Keep the in-memory preference. */ }
  listeners.forEach(listener => listener());
}

export function reasoningPreview(text: string, streaming: boolean) {
  // Limit scanning to a short tail, even when a model emits one very long line.
  const tail = streaming ? text.slice(-768) : text.slice(0, 768);
  const lines = tail.split(/\r?\n/);
  if (streaming && lines.length > 1) lines.pop();
  const line = (streaming ? lines.reverse() : lines).find(value => value.trim());
  return (line ?? "").trim().replace(/^#+\s*/, "").replace(/(\*\*|__|`)/g, "").slice(0, 120);
}
