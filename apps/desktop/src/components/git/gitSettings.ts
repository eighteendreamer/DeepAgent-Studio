export interface GitUiSettings {
  branchPrefix: string;
  confirmBeforePush: boolean;
  batchStageAll: boolean;
  commitInstructions: string;
}

const STORAGE_KEY = "deepagent.git.settings.v1";
export const GIT_SETTINGS_CHANGED = "deepagent:git-settings-changed";

export function subscribeGitUiSettings(listener: () => void): () => void {
  const onStorage = (event: StorageEvent) => {
    if (event.key === STORAGE_KEY || event.key === null) listener();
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
};

export function getGitUiSettings(): GitUiSettings {
  if (typeof window === "undefined") return DEFAULT_GIT_UI_SETTINGS;
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return DEFAULT_GIT_UI_SETTINGS;
    const parsed: unknown = JSON.parse(raw);
    return normalizeGitUiSettings(parsed);
  } catch {
    return { ...DEFAULT_GIT_UI_SETTINGS };
  }
}

export function normalizeGitUiSettings(value: unknown): GitUiSettings {
    const parsed = value && typeof value === "object" ? value as Record<string, unknown> : {};
    return {
      branchPrefix: normalizeBranchPrefix(typeof parsed.branchPrefix === "string" ? parsed.branchPrefix : undefined),
      confirmBeforePush: typeof parsed.confirmBeforePush === "boolean" ? parsed.confirmBeforePush : DEFAULT_GIT_UI_SETTINGS.confirmBeforePush,
      batchStageAll: typeof parsed.batchStageAll === "boolean" ? parsed.batchStageAll : DEFAULT_GIT_UI_SETTINGS.batchStageAll,
      commitInstructions: typeof parsed.commitInstructions === "string" ? parsed.commitInstructions : "",
    };
}

export function saveGitUiSettings(settings: GitUiSettings): GitUiSettings {
  const next = normalizeGitUiSettings(settings);
  if (next.commitInstructions.length > 4000) throw new Error("提交说明偏好最多 4000 个字符。");
  if (next.branchPrefix && (/[\s~^:?*\[\\]/.test(next.branchPrefix) || next.branchPrefix.includes("..") || next.branchPrefix.includes("@{") || next.branchPrefix.split("/").slice(0, -1).some(part => !part || part.startsWith(".") || part.endsWith(".") || part.endsWith(".lock")))) {
    throw new Error("分支前缀包含 Git 不支持的字符或路径。");
  }
  window.localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
  window.dispatchEvent(new Event(GIT_SETTINGS_CHANGED));
  return next;
}

export function normalizeBranchPrefix(value: string | undefined): string {
  const trimmed = (value ?? DEFAULT_GIT_UI_SETTINGS.branchPrefix).trim();
  if (!trimmed) return "";
  return trimmed.endsWith("/") ? trimmed : `${trimmed}/`;
}
