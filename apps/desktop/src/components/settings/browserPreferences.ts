import type { WorkspaceBrowserSettings } from "../../api";

type Policy = WorkspaceBrowserSettings["policy"];
export const portableKeys = ["web_links", "local_links", "show_full_url", "ask_destination", "selection_only"] as const;
export type PortableKey = typeof portableKeys[number];
export type Portable = Partial<Pick<Policy, PortableKey>>;

export function exportPreferences(policy: Policy) {
  const preferences = Object.fromEntries(portableKeys.map(key => [key, policy[key]]));
  return JSON.stringify({ version: 1, preferences }, null, 2);
}

export function parsePreferences(text: string): Portable {
  const data = JSON.parse(text);
  const prefs = data?.preferences;
  if (data?.version !== 1 || Object.keys(data).length !== 2 || !prefs || typeof prefs !== "object" ||
      Array.isArray(prefs) || !Object.keys(prefs).length) throw Error("Invalid preferences");
  for (const [key, value] of Object.entries(prefs)) {
    if (!portableKeys.includes(key as PortableKey)) throw Error("Unsupported preference");
    if (key === "web_links" || key === "local_links") {
      if (value !== "builtin" && value !== "system") throw Error("Invalid destination");
    } else if (typeof value !== "boolean") throw Error("Invalid preference");
  }
  return prefs;
}
