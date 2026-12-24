type InteractionPreferences = Readonly<{
  reduceMotion: "system" | "on" | "off";
  pointerCursor: boolean;
  streamerMode: boolean;
  spellCheck: boolean;
  diffMarker: "symbols" | "color";
}>;

const STORAGE_KEY = "deepagent.interaction-preferences.v1";
export const INTERACTION_PREFERENCES_CHANGED = "deepagent:interaction-preferences-changed";
export const defaultInteractions: InteractionPreferences = {
  reduceMotion: "system", pointerCursor: false, streamerMode: false, spellCheck: true, diffMarker: "color",
};

function readPreferences(): InteractionPreferences {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return defaultInteractions;
    const stored = JSON.parse(raw);
    return {
      reduceMotion: stored?.reduceMotion === "on" || stored?.reduceMotion === "off" ? stored.reduceMotion : "system",
      pointerCursor: stored?.pointerCursor === true,
      streamerMode: stored?.streamerMode === true,
      spellCheck: stored?.spellCheck !== false,
      diffMarker: stored?.diffMarker === "symbols" ? "symbols" : "color",
    };
  } catch {
    return defaultInteractions;
  }
}

let preferences = readPreferences();
let media: MediaQueryList | undefined;
let initialized = false;

export function getInteractionPreferences() {
  return preferences;
}

export function shouldReduceMotion(): boolean {
  if (preferences.reduceMotion !== "system") return preferences.reduceMotion === "on";
  return media?.matches ?? (typeof window !== "undefined" && !!window.matchMedia?.("(prefers-reduced-motion: reduce)").matches);
}

function applyPreferences() {
  const root = document.documentElement;
  root.dataset.pointerCursor = String(preferences.pointerCursor);
  root.dataset.streamerMode = String(preferences.streamerMode);
  root.dataset.diffMarker = preferences.diffMarker;
  root.dataset.motionPreference = preferences.reduceMotion;
  root.dataset.reduceMotion = String(shouldReduceMotion());
  window.dispatchEvent(new Event(INTERACTION_PREFERENCES_CHANGED));
}

/** Bootstrap before the first frame, including in windows without a settings panel. */
export function initializeInteractionPreferences() {
  if (initialized || typeof window === "undefined" || typeof document === "undefined") return;
  initialized = true;
  media = window.matchMedia?.("(prefers-reduced-motion: reduce)");
  media?.addEventListener("change", () => {
    if (preferences.reduceMotion === "system") applyPreferences();
  });
  window.addEventListener("storage", event => {
    if (event.key !== STORAGE_KEY && event.key !== null) return;
    preferences = readPreferences();
    applyPreferences();
  });
  applyPreferences();
}

export function subscribeInteractionPreferences(listener: () => void) {
  initializeInteractionPreferences();
  window.addEventListener(INTERACTION_PREFERENCES_CHANGED, listener);
  return () => window.removeEventListener(INTERACTION_PREFERENCES_CHANGED, listener);
}

export function setInteractionPreferences(patch: Partial<InteractionPreferences>) {
  preferences = { ...preferences, ...patch };
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(preferences));
  } catch (error) {
    console.warn("Could not persist interaction preferences", error);
  }
  applyPreferences();
}
