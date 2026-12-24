import { useSyncExternalStore } from "react";
import { getInteractionPreferences, subscribeInteractionPreferences } from "./interactionPreferences";

export function useInteractionPreferences() {
  return useSyncExternalStore(subscribeInteractionPreferences, getInteractionPreferences, getInteractionPreferences);
}

// Only the display copy is masked. Never rewrite messages, saved drafts or outgoing requests.
export function maskThreadText(text: string): string {
  const mask = "••••••";
  return text
    .replace(/((?:password|passwd|api[_ -]?key|access[_ -]?token|secret|密码|密钥|口令)["']?\s*[:=：]\s*|bearer\s+)(?:"[^"\n]*"?|'[^'\n]*'?|[^\s,;}\]]+)/gi, "$1" + mask)
    .replace(/\b(?:sk-|gh[pousr]_|github_pat_)[\w-]{4,}/g, mask)
    .replace(/[\w.+%-]{1,128}@[\w.-]+\.[a-z]{2,}/gi, mask)
    .replace(/\b(?:\d{1,3}\.){3}\d{1,3}\b/g, mask)
    .replace(/(?<![\w:])(?:[a-f\d]{0,4}:){2,7}[a-f\d]{0,4}(?![\w:])/gi,
      value => (value.length > 2 && value.includes("::")) || value.split(":").length === 8 ? mask : value)
    .replace(/(?<![\w.])(?:\+?\d[ ().-]?){9,14}\d(?!\w)/g, mask);
}

const streamerEnabled = () => getInteractionPreferences().streamerMode;
export function useThreadText(text: string): string {
  const enabled = useSyncExternalStore(subscribeInteractionPreferences, streamerEnabled, streamerEnabled);
  return enabled ? maskThreadText(text) : text;
}
