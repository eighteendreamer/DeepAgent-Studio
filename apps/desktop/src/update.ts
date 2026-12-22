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

let downloadedUpdate: Update | null = null;
let availableUpdate: Update | null = null;
let checkPromise: Promise<boolean> | null = null;
let downloadPromise: Promise<boolean> | null = null;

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

export function getAvailableUpdateInfo(): AvailableUpdateInfo | null {
  if (!availableUpdate) return null;
  return { currentVersion: availableUpdate.currentVersion, version: availableUpdate.version, date: availableUpdate.date ?? undefined, body: availableUpdate.body ?? undefined };
}

export function hasDownloadedUpdate(): boolean {
  return downloadedUpdate !== null;
}

export async function checkForAvailableUpdateInfo(): Promise<AvailableUpdateInfo | null> {
  await checkForAvailableUpdate();
  return getAvailableUpdateInfo();
}

export function checkForAvailableUpdate(): Promise<boolean> {
  if (!inTauri()) return Promise.resolve(false);
  if (downloadedUpdate || availableUpdate) return Promise.resolve(availableUpdate !== null);
  if (checkPromise) return checkPromise;

  checkPromise = (async () => {
    try {
      availableUpdate = await checkWithFallbacks();
      return availableUpdate !== null;
    } finally {
      checkPromise = null;
    }
  })();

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
  if (!inTauri()) return Promise.resolve(false);
  if (downloadedUpdate) return Promise.resolve(true);
  if (downloadPromise) return downloadPromise;

  downloadPromise = (async () => {
    try {
      const update = availableUpdate ?? (await checkWithFallbacks());
      if (!update) return false;
      await update.download(toProgressHandler(onProgress), { timeout: 120_000 });
      downloadedUpdate = update;
      availableUpdate = null;
      return true;
    } catch (error) {
      console.warn("update download failed", error);
      availableUpdate = null;
      return false;
    } finally {
      downloadPromise = null;
    }
  })();

  return downloadPromise;
}

export async function installDownloadedUpdate(): Promise<boolean> {
  const update = downloadedUpdate;
  if (!update) return false;

  try {
    await runtimePrepareForUpdate();
    await update.install();
    downloadedUpdate = null;
    return true;
  } catch (error) {
    console.warn("update install failed", error);
    return false;
  } finally {
    if (downloadedUpdate === null) {
      update.close().catch(() => {});
    }
  }
}
