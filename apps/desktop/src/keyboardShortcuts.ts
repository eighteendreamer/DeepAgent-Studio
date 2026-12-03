import { useEffect, useEffectEvent, useMemo, useSyncExternalStore } from "react";
import { APP_SHORTCUT_IDS, SHORTCUT_DEFINITIONS, isAppShortcut, type AppShortcutId } from "./keyboardShortcutDefaults";
import { matchesShortcut, normalizeShortcut, usePlatform, type Platform } from "./components/shadcn/arc/shortcut-recorder";

export const SHORTCUT_STORAGE_KEY = "deepagent.keyboard-shortcuts.v1";
const CHANGED = "deepagent:keyboard-shortcuts-changed";
type Slots = (string | null)[];
type Overrides = Partial<Record<AppShortcutId, Slots>>;
const defaults = new Map<string, readonly string[]>(SHORTCUT_DEFINITIONS.map(item => [item.id, item.keys]));

function snapshot() {
  try { return window.localStorage.getItem(SHORTCUT_STORAGE_KEY); }
  catch { return null; }
}

function read(raw: string | null): Overrides {
  if (!raw) return {};
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return {};
    return Object.fromEntries(Object.entries(parsed).filter(([id, slots]) =>
      isAppShortcut(id) && Array.isArray(slots) && slots.length >= 1 && slots.length <= 2 &&
      slots.every(value => value === null || (typeof value === "string" && value.length <= 80 &&
        /^(?:(?:mod|ctrl|alt|shift|meta)\+)*(?:[a-z0-9,./;'\[\]\\=\-`]|f\d{1,2}|space|enter|escape|backspace|delete|tab|up|down|left|right|home|end|pageup|pagedown)$/.test(value)))
    ));
  } catch { return {}; }
}

function slotsFor(id: string, overrides: Overrides): Slots {
  if (isAppShortcut(id) && overrides[id]) return overrides[id]!;
  const keys = defaults.get(id) ?? [];
  return keys.length ? [...keys] : [null];
}

function subscribe(onChange: () => void) {
  const storage = (event: StorageEvent) => { if (!event.key || event.key === SHORTCUT_STORAGE_KEY) onChange(); };
  window.addEventListener("storage", storage);
  window.addEventListener(CHANGED, onChange);
  return () => { window.removeEventListener("storage", storage); window.removeEventListener(CHANGED, onChange); };
}

export function useKeyboardBindings() {
  const raw = useSyncExternalStore(subscribe, snapshot, () => null);
  const overrides = useMemo(() => read(raw), [raw]);
  return { slotsFor: (id: string) => slotsFor(id, overrides) };
}

/** Local design: one versioned preference feeds both the recorder and dispatcher.
 * Remove conflicting bindings atomically, including alternate bindings of the same command. */
export function saveKeyboardBinding(id: AppShortcutId, slot: number, value: string | null, platform: Platform) {
  const overrides = read(snapshot());
  const normalized = value ? normalizeShortcut(value, platform) : null;
  if (normalized) {
    for (const otherId of APP_SHORTCUT_IDS) {
      const slots = slotsFor(otherId, overrides);
      if (slots.some(key => key && normalizeShortcut(key, platform) === normalized)) {
        overrides[otherId] = slots.map(key => key && normalizeShortcut(key, platform) === normalized ? null : key);
      }
    }
  }
  const slots = [...slotsFor(id, overrides)];
  slots[slot] = normalized;
  overrides[id] = slots;
  for (const key of Object.keys(overrides) as AppShortcutId[]) {
    overrides[key] = overrides[key]!.map(shortcut => shortcut ? normalizeShortcut(shortcut, platform) : null);
  }
  window.localStorage.setItem(SHORTCUT_STORAGE_KEY, JSON.stringify(overrides));
  window.dispatchEvent(new Event(CHANGED));
}

export function useAppKeyboardShortcuts(actions: Partial<Record<AppShortcutId, () => void>>, enabled = true) {
  const { slotsFor } = useKeyboardBindings();
  const platform = usePlatform();
  const onKeyDown = useEffectEvent((event: KeyboardEvent) => {
    if (!enabled || event.defaultPrevented || event.repeat || event.isComposing) return;
    const target = event.target instanceof Element ? event.target : null;
    if (target?.closest('[data-shortcut-recorder], [role="dialog"], [role="menu"]')) return;
    if (target?.closest('input, textarea, select, [contenteditable="true"]') && !(event.ctrlKey || event.metaKey || event.altKey)) return;
    for (const id of APP_SHORTCUT_IDS) {
      const action = actions[id];
      if (!action) continue;
      if (slotsFor(id).some(key => key && matchesShortcut(event, key, platform))) {
        event.preventDefault();
        action();
        return;
      }
    }
  });
  useEffect(() => {
    const listener = (event: KeyboardEvent) => onKeyDown(event);
    window.addEventListener("keydown", listener);
    return () => window.removeEventListener("keydown", listener);
  }, []);
}
