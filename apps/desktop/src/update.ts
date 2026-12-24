import { useSyncExternalStore } from "react";
import {
  check,
  type CheckOptions,
  type DownloadEvent,
  type Update,
} from "@tauri-apps/plugin-updater";
import { runtimePrepareForUpdate } from "./api";

export interface UpdateDownloadProgress {
  downloadedBytes: number;
  totalBytes?: number;
  percent?: number;
}

type UpdateDownloadProgressHandler = (progress: UpdateDownloadProgress) => void;

export type UpdateState =
  | { kind: "idle" | "checking" | "current" }
  | { kind: "available" | "downloaded" | "installing"; info: AvailableUpdateInfo }
  | { kind: "downloading"; info: AvailableUpdateInfo; progress: UpdateDownloadProgress }
  | { kind: "error"; operation: "check" | "download" | "install"; message: string };

let update: Update | null = null;
let state: UpdateState = { kind: "idle" };
let checkPromise: Promise<boolean> | null = null;
let downloadPromise: Promise<boolean> | null = null;
let installPromise: Promise<boolean> | null = null;
const listeners = new Set<() => void>();

function publish(next: UpdateState) {
  state = next;
  listeners.forEach((notify) => notify());
}

function subscribe(notify: () => void) {
  listeners.add(notify);
  return () => listeners.delete(notify);
}

export function getUpdateState() {
  return state;
}

export function useUpdateState() {
  const snapshot = useSyncExternalStore(subscribe, getUpdateState);
  const busy = ["checking", "downloading", "installing"].includes(snapshot.kind);
  const downloadable = snapshot.kind === "available" || snapshot.kind === "downloading"
    || (snapshot.kind === "error" && snapshot.operation === "download");
  return { snapshot, busy, downloadable };
}

// Update discovery is best-effort background work. Bound both a single
// endpoint and the complete proxy fallback chain so an unreachable update
// service cannot keep an IPC request pending for minutes.
const UPDATE_CHECK_ATTEMPT_TIMEOUT_MS = 5_000;
const UPDATE_CHECK_TOTAL_TIMEOUT_MS = 12_000;

function inTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function updateProxyCandidates(): Array<string | undefined> {
  const envProxy = (import.meta as unknown as { env?: Record<string, string | undefined> }).env
    ?.VITE_DEEPAGENT_UPDATE_PROXY;
  const userProxy =
    typeof localStorage === "undefined"
      ? undefined
      : localStorage.getItem("deepagent.updateProxy") ?? undefined;
  return [undefined, userProxy, envProxy].filter((value, index, arr) => {
    if (!value) return index === 0;
    return arr.indexOf(value) === index;
  });
}

async function checkWithFallbacks(): Promise<Update | null> {
  let lastError: unknown = null;
  const deadline = Date.now() + UPDATE_CHECK_TOTAL_TIMEOUT_MS;
  for (const proxy of updateProxyCandidates()) {
    const remaining = deadline - Date.now();
    if (remaining <= 0) break;
    const options: CheckOptions = {
      timeout: Math.min(UPDATE_CHECK_ATTEMPT_TIMEOUT_MS, remaining),
      ...(proxy ? { proxy } : {}),
    };
    try {
      return await check(options);
    } catch (error) {
      lastError = error;
    }
  }
  if (lastError) {
    console.warn("update check failed", lastError);
    throw lastError;
  }
  return null;
}

export interface AvailableUpdateInfo {
  currentVersion: string;
  version: string;
  date?: string;
  body?: string;
}

function infoOf(handle: Update): AvailableUpdateInfo {
  const { currentVersion, version, date, body } = handle;
  return { currentVersion, version, date, body };
}

export function hasDownloadedUpdate(): boolean {
  return state.kind === "downloaded" || state.kind === "installing"
    || (state.kind === "error" && state.operation === "install");
}

export async function checkForAvailableUpdateInfo(): Promise<AvailableUpdateInfo | null> {
  await checkForAvailableUpdate();
  return update && infoOf(update);
}

export function checkForAvailableUpdate(): Promise<boolean> {
  if (!inTauri()) return Promise.resolve(false);
  if (update) return Promise.resolve(true);
  if (checkPromise) return checkPromise;
  publish({ kind: "checking" });
  checkPromise = checkWithFallbacks().then((found) => {
    update = found;
    publish(found ? { kind: "available", info: infoOf(found) } : { kind: "current" });
    return !!found;
  }).catch((error) => {
    publish({ kind: "error", operation: "check", message: String(error) });
    throw error;
  }).finally(() => { checkPromise = null; });
  return checkPromise;
}

function toProgressHandler(
  onProgress?: UpdateDownloadProgressHandler,
): (event: DownloadEvent) => void {
  let downloadedBytes = 0;
  let totalBytes: number | undefined;

  return (event) => {
    if (event.event === "Started") {
      downloadedBytes = 0;
      totalBytes = event.data.contentLength;
    } else if (event.event === "Progress") {
      downloadedBytes += event.data.chunkLength;
    } else {
      if (typeof totalBytes === "number") downloadedBytes = totalBytes;
    }

    const percent =
      typeof totalBytes === "number" && totalBytes > 0
        ? Math.min(100, Math.round((downloadedBytes / totalBytes) * 100))
        : undefined;

    onProgress?.({ downloadedBytes, totalBytes, percent });
  };
}

export function downloadUpdateForNextShutdown(
  onProgress?: UpdateDownloadProgressHandler,
): Promise<boolean> {
  if (hasDownloadedUpdate()) return Promise.resolve(true);
  if (downloadPromise) return downloadPromise;
  downloadPromise = checkForAvailableUpdate().then(async () => {
    if (!update) return false;
    const info = infoOf(update);
    publish({ kind: "downloading", info, progress: { downloadedBytes: 0 } });
    try {
      await update.download(toProgressHandler((progress) => {
        publish({ kind: "downloading", info, progress });
        onProgress?.(progress);
      }), { timeout: 120_000 });
      publish({ kind: "downloaded", info });
      return true;
    } catch (error) {
      publish({ kind: "error", operation: "download", message: String(error) });
      return false;
    }
  }, () => false).finally(() => { downloadPromise = null; });
  return downloadPromise;
}

export function installDownloadedUpdate(): Promise<boolean> {
  if (installPromise) return installPromise;
  if (!update || !hasDownloadedUpdate()) return Promise.resolve(false);
  const handle = update;
  publish({ kind: "installing", info: infoOf(handle) });
  installPromise = runtimePrepareForUpdate().then(() => handle.install()).then(() => {
    update = null;
    publish({ kind: "idle" });
    handle.close().catch(() => {});
    return true;
  }).catch((error) => {
    publish({ kind: "error", operation: "install", message: String(error) });
    return false;
  }).finally(() => { installPromise = null; });
  return installPromise;
}
