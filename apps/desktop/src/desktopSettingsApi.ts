import i18n from "./i18n";
import { getInvoke } from "./api";

export interface NotificationSettings {
  completion: "always" | "unfocused" | "never";
  permission: boolean;
  issue: boolean;
}
export interface DictationSettings {
  hold: string | null;
  toggle: string | null;
  dictionary: string[];
}
export interface DictationStatus { phase: string; error: string | null }
export interface DictationRecord { id: string; created_at: number; text: string; inserted: boolean }
export interface DictationSnapshot {
  supported: boolean;
  settings: DictationSettings;
  status: DictationStatus;
  history: DictationRecord[];
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const invoke = getInvoke();
  if (!invoke) throw new Error(i18n.t("desktopHost.required"));
  return invoke<T>(command, args);
}
export const loadNotificationSettings = () => call<NotificationSettings>("desktop_notification_settings");
export const saveNotificationSettings = (settings: NotificationSettings) => call<NotificationSettings>("desktop_notification_save", { settings });
export const loadDictation = () => call<DictationSnapshot>("dictation_snapshot");
export const saveDictation = (settings: DictationSettings) => call<DictationSnapshot>("dictation_save", { settings });
export const clearDictationHistory = () => call<void>("dictation_clear_history");
export const setDictationShortcutCapture = (capturing: boolean) => call<void>("dictation_shortcut_capture", { capturing });
