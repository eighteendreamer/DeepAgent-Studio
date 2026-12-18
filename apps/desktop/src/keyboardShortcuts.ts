import { useLayoutEffect, useMemo, useSyncExternalStore } from "react";
import { APP_SHORTCUT_IDS, SHORTCUT_DEFINITIONS, TOOL_SHORTCUT_IDS, isAppShortcut, type AppShortcutId } from "./keyboardShortcutDefaults";
import { formatShortcut, shortcutFromEvent, normalizeShortcut, usePlatform, type Platform } from "./components/shadcn/arc/shortcut-recorder";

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

function slotsFor(id: AppShortcutId, overrides: Overrides): Slots {
  if (overrides[id]) return overrides[id]!;
  const keys = defaults.get(id) ?? [];
  return keys.length ? [...keys] : [null];
}

function subscribe(onChange: () => void) {
  const storage = (event: StorageEvent) => { if (!event.key || event.key === SHORTCUT_STORAGE_KEY) onChange(); };
  window.addEventListener("storage", storage);
  window.addEventListener(CHANGED, onChange);
  return () => { window.removeEventListener("storage", storage); window.removeEventListener(CHANGED, onChange); };
}

// Explicit v1 bindings win over defaults introduced by a later release.
function resolveBindings(raw: string | null, platform: Platform) {
  const overrides = read(raw);
  const commands = new Map<string, AppShortcutId>();
  const slots = new Map<AppShortcutId, Slots>();
  const ordered = [...APP_SHORTCUT_IDS].sort((a, b) => Number(!!overrides[b]) - Number(!!overrides[a]));
  for (const id of ordered) {
    slots.set(id, slotsFor(id, overrides).map(key => {
      if (!key) return null;
      const normalized = normalizeShortcut(key, platform);
      if (commands.has(normalized)) return null;
      commands.set(normalized, id);
      return normalized;
    }));
  }
  const label = (id?: AppShortcutId) => {
    const key = id && slots.get(id)?.find(Boolean);
    return key ? formatShortcut(key, platform).text : "";
  };
  return {
    commands, platform, label,
    slotsFor: (id: AppShortcutId) => slots.get(id)!,
    toolLabel: (type: string) => label(TOOL_SHORTCUT_IDS.get(type)),
    hint: (title: string, id?: AppShortcutId) => [title, label(id)].filter(Boolean).join("  "),
  };
}

export function useKeyboardBindings() {
  const raw = useSyncExternalStore(subscribe, snapshot, () => null);
  const platform = usePlatform();
  return useMemo(() => resolveBindings(raw, platform), [raw, platform]);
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

type Actions = Partial<Record<AppShortcutId, () => void>>;
const priority = { app: 0, workspace: 1, tool: 2, modal: 3 };
type Scope = keyof typeof priority;
type Registration = { actions: Actions; scope: Scope; bindings: ReturnType<typeof useKeyboardBindings> };
const registrations = new Set<Registration>();

function dispatch(event: KeyboardEvent) {
  if (event.defaultPrevented || event.isComposing || event.keyCode === 229 || event.getModifierState("AltGraph")) return;
  const target = event.target instanceof Element ? event.target : null;
  if (target?.closest('[inert], [data-shortcut-recorder], [role="menu"], [role="listbox"], .xterm, .monaco-editor, .cm-editor')) return;
  const bindings = registrations.values().next().value?.bindings;
  if (!bindings) return;
  const key = shortcutFromEvent(event, bindings.platform);
  const id = key && bindings.commands.get(key);
  if (!id) return;
  if (target?.closest('input, textarea, select, [contenteditable]:not([contenteditable="false"])')) {
    if (/^(mod|ctrl|meta)\+(shift\+)?[acvxyz]$/.test(key) || !key.includes("+")) return;
    if (target.closest("[data-shortcut-settings]")) return;
  }
  const modal = target?.closest('[role="dialog"], [role="alertdialog"]')
    || document.querySelector('[aria-modal="true"]:not([hidden]), [data-app-surface="dialog"], [role="menu"][data-state="open"]');
  let winner: Registration | undefined;
  for (const entry of registrations) {
    if (!entry.actions[id] || (modal && entry.scope !== "modal")) continue;
    if (!winner || priority[entry.scope] >= priority[winner.scope]) winner = entry;
  }
  if (!winner) return;
  event.preventDefault();
  if (!event.repeat) winner.actions[id]!();
}

export function useAppKeyboardShortcuts(actions: Actions, enabled = true, scope: Scope = "app") {
  const bindings = useKeyboardBindings();
  const entry = useMemo(() => ({ actions, scope, bindings }), []);
  useLayoutEffect(() => { Object.assign(entry, { actions, scope, bindings }); });
  useLayoutEffect(() => {
    if (!enabled) return;
    if (!registrations.size) window.addEventListener("keydown", dispatch);
    registrations.add(entry);
    return () => {
      registrations.delete(entry);
      if (!registrations.size) window.removeEventListener("keydown", dispatch);
    };
  }, [enabled, entry]);
}
