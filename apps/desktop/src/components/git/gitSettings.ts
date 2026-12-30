import i18n from "../../i18n";
import { gitPreferences, gitPreferencesSave, type GitIdentity } from "../../api";

export interface GitUiSettings {
  branchPrefix: string;
  confirmBeforePush: boolean;
  batchStageAll: boolean;
  commitInstructions: string;
  identity: GitIdentity;
}

const STORAGE_KEY = "deepagent.git.settings.v1";
export const GIT_SETTINGS_CHANGED = "deepagent:git-settings-changed";
let persistedSnapshot: GitUiSettings | null = null;
let snapshotCache: string | null | undefined;

function cacheSnapshot(settings: GitUiSettings): void {
  persistedSnapshot = settings;
  try { window.localStorage.setItem(STORAGE_KEY, JSON.stringify(settings)); }
  catch (error) { console.warn("Cache Git preferences failed", error); }
  try { snapshotCache = window.localStorage.getItem(STORAGE_KEY); }
  catch { snapshotCache = undefined; }
  window.dispatchEvent(new Event(GIT_SETTINGS_CHANGED));
}

export function subscribeGitUiSettings(listener: () => void): () => void {
  const onStorage = (event: StorageEvent) => {
    if (event.key === STORAGE_KEY || event.key === null) {
      persistedSnapshot = null;
      listener();
    }
  };
  window.addEventListener(GIT_SETTINGS_CHANGED, listener);
  window.addEventListener("storage", onStorage);
  return () => {
    window.removeEventListener(GIT_SETTINGS_CHANGED, listener);
    window.removeEventListener("storage", onStorage);
  };
}

export const DEFAULT_GIT_UI_SETTINGS: GitUiSettings = {
  branchPrefix: "deepagent/",
  confirmBeforePush: true,
  batchStageAll: false,
  commitInstructions: "",
  identity: { name: "", email: "" },
};

export function getGitUiSettings(): GitUiSettings {
  if (typeof window === "undefined") return DEFAULT_GIT_UI_SETTINGS;
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (persistedSnapshot && raw === snapshotCache) return persistedSnapshot;
    if (!raw) return DEFAULT_GIT_UI_SETTINGS;
    const parsed: unknown = JSON.parse(raw);
    return normalizeGitUiSettings(parsed);
  } catch {
    return persistedSnapshot ?? { ...DEFAULT_GIT_UI_SETTINGS };
  }
}

export function normalizeGitUiSettings(value: unknown): GitUiSettings {
    const parsed = value && typeof value === "object" ? value as Record<string, unknown> : {};
    return {
      branchPrefix: normalizeBranchPrefix(typeof parsed.branchPrefix === "string" ? parsed.branchPrefix : undefined),
      confirmBeforePush: typeof parsed.confirmBeforePush === "boolean" ? parsed.confirmBeforePush : DEFAULT_GIT_UI_SETTINGS.confirmBeforePush,
      batchStageAll: typeof parsed.batchStageAll === "boolean" ? parsed.batchStageAll : DEFAULT_GIT_UI_SETTINGS.batchStageAll,
      commitInstructions: typeof parsed.commitInstructions === "string" ? parsed.commitInstructions : "",
      identity: parsed.identity && typeof parsed.identity === "object" ? {
        name: typeof (parsed.identity as GitIdentity).name === "string" ? (parsed.identity as GitIdentity).name : "",
        email: typeof (parsed.identity as GitIdentity).email === "string" ? (parsed.identity as GitIdentity).email : "",
      } : { name: "", email: "" },
    };
}

export async function saveGitUiSettings(settings: GitUiSettings): Promise<GitUiSettings> {
  const next = normalizeGitUiSettings(settings);
  const limit = 4000;
  if (next.commitInstructions.length > limit) throw new Error(i18n.t("gitSettings.instructionsLimit", { limit }));
  if (next.branchPrefix && (/[\s~^:?*\[\\]/.test(next.branchPrefix) || next.branchPrefix.includes("..") || next.branchPrefix.includes("@{") || next.branchPrefix.split("/").slice(0, -1).some(part => !part || part.startsWith(".") || part.endsWith(".") || part.endsWith(".lock")))) {
    throw new Error(i18n.t("gitSettings.invalidPrefix"));
  }
  const saved = await gitPreferencesSave({ ...next, identity: settings.identity ?? { name: "", email: "" } });
  cacheSnapshot(saved);
  return saved;
}

let loading: Promise<GitUiSettings> | null = null;
export function loadGitUiSettings(): Promise<GitUiSettings> {
  if (!loading) loading = gitPreferences().then(async saved => {
    if (!saved) {
      const cached = getGitUiSettings();
      return window.localStorage.getItem(STORAGE_KEY) ? saveGitUiSettings(cached) : cached;
    }
    cacheSnapshot(saved);
    return saved;
  }).finally(() => { loading = null; });
  return loading;
}

export function normalizeBranchPrefix(value: string | undefined): string {
  const trimmed = (value ?? DEFAULT_GIT_UI_SETTINGS.branchPrefix).trim();
  if (!trimmed) return "";
  return trimmed.endsWith("/") ? trimmed : `${trimmed}/`;
}
