import { getInvoke } from "../../api";
import { writeClipboardText } from "../../clipboard";
import type { SessionSummary } from "../../types";

// Disambiguate duplicate titles locally without changing the title or the session identity.
export function sessionOptions(sessions: SessionSummary[], fallback: string) {
  const titles = sessions.map((item) => item.title?.trim() || fallback);
  const counts = new Map<string, number>();
  for (const title of titles) counts.set(title, (counts.get(title) ?? 0) + 1);
  return sessions.map(({ id, updated_at }, index) => {
    const title = titles[index];
    const updated = updated_at && (counts.get(title) ?? 0) > 1
      ? new Date(updated_at < 1e11 ? updated_at * 1000 : updated_at)
      : undefined;
    return { id, title, updated };
  });
}

export type LocalTurn = {
  id: string;
  number: number;
  timestamp: number | null;
  status: string;
  label: string;
};
export type Scope = { session: string; turns: LocalTurn[] };
export type Kind = "bug" | "idea" | "other";
export type Draft = { kind: Kind; text: string; email: string; images: File[] };
export const emptyDraft: Draft = { kind: "bug", text: "", email: "", images: [] };
export const failed = (turn: LocalTurn) =>
  ["failed", "blocked", "max_turns", "budget_exceeded", "context_exhausted", "interrupted"].includes(
    turn.status,
  );

export function recommended(rows: LocalTurn[], run?: string) {
  // An explicit shortcut must never silently switch to another turn.
  return run ? rows.find((row) => row.id === run) : (rows.find(failed) ?? rows[0]);
}
export async function listTurns(sessionId: string) {
  const invoke = getInvoke();
  if (!invoke) throw new Error("desktop");
  return invoke<LocalTurn[]>("feedback_turns", { sessionId });
}
export async function snapshot(scope: Scope) {
  const invoke = getInvoke();
  if (!invoke) throw new Error("desktop");
  return invoke<string>("feedback_preview", {
    sessionId: scope.session,
    runIds: scope.turns.map((row) => row.id),
  });
}
export function feedbackBody(id: string, draft: Draft, approved?: string) {
  const form = new FormData();
  form.set("id", id);
  form.set("description", draft.text.trim());
  form.set("kind", draft.kind);
  if (draft.email.trim()) form.set("email", draft.email.trim());
  const log = draft.kind === "bug" && approved;
  form.set("consent", String(Boolean(log)));
  if (log) form.set("snapshot", log);
  draft.images.forEach((img, i) => form.append("screenshot", img, `image-${i + 1}`));
  return form;
}

const officialEndpoint = "https://fsnode.pantoria.cn/api/v1/feedback";

export function endpoint(raw: string | undefined, dev: boolean) {
  // Explicitly empty overrides disable feedback. Development never defaults to production.
  if (raw === undefined && !dev) raw = officialEndpoint;
  if (dev && raw === officialEndpoint) return "/api/v1/feedback";
  if (!raw) return;
  try {
    const url = new URL(raw);
    if (url.username || url.password || url.search || url.hash || url.pathname !== "/api/v1/feedback") return;
    if (
      url.protocol === "https:" ||
      (dev && url.protocol === "http:" && ["127.0.0.1", "localhost"].includes(url.hostname))
    )
      return url.href;
  } catch {
    return;
  }
}

// The loopback port is reserved for compose.local.yaml. Check the fixture before sending any data.
export function isSimulator(url?: string) {
  return url === "http://127.0.0.1:18787/api/v1/feedback";
}

export async function sendFeedback(url: string, form: FormData) {
  const simulator = isSimulator(url);
  if (simulator) {
    const health = await fetch(url, {
      method: "OPTIONS",
      redirect: "error",
      credentials: "omit",
      signal: AbortSignal.timeout(3000),
    }).catch(() => null);
    if (!health?.ok || health.headers.get("X-Feedback-Mode") !== "local-simulation") {
      return { error: "simulation" };
    }
  }
  const signal = AbortSignal.timeout(90000);
  try {
    const response = await fetch(url, {
      method: "POST",
      body: form,
      credentials: "omit",
      redirect: "error",
      referrerPolicy: "no-referrer",
      signal,
    });
    if (simulator && response.headers.get("X-Feedback-Mode") !== "local-simulation") {
      return { error: "simulation" };
    }
    const result = await response.json().catch(() => null);
    if (signal.aborted) return { error: "timeout" };
    if (response.ok) {
      if (typeof result?.feedbackId === "string" && /^FB-[A-F0-9]{16}$/.test(result.feedbackId)) {
        return { id: result.feedbackId as string };
      }
      return { error: "receipt" };
    }
    if (response.status === 429) return { error: "busy" };
    if (response.status === 413) return { error: "size" };
    if (response.status === 403) return { error: "origin" };
    if (response.status === 504 || response.status === 408) return { error: "timeout" };
    const code: string = result?.error;
    if (
      [
        "image",
        "invalid",
        "diagnostic",
        "consent",
        "auth",
        "upload",
        "record",
        "conflict",
        "origin",
        "network",
      ].includes(code)
    ) {
      return { error: code };
    }
    return { error: "service" };
  } catch (error) {
    if (signal.aborted || (error instanceof Error && error.name === "TimeoutError"))
      return { error: "timeout" };
    return { error: simulator ? "simulation" : "network" };
  }
}

export async function submitFeedback(url: string, form: FormData) {
  const snapshot = form.get("snapshot");
  let compressed = false;
  if (typeof snapshot === "string" && snapshot.length >= 32 * 1024 && typeof CompressionStream !== "undefined") {
    try {
      const source = new Blob([snapshot]);
      const stream = source.stream().pipeThrough(new CompressionStream("gzip"));
      const packed = await new Response(stream).blob();
      if (packed.size < source.size) {
        form.set("snapshot_gzip", packed.slice(0, packed.size, "application/gzip"), "diagnostic.json.gz");
        form.delete("snapshot");
        compressed = true;
      }
    } catch {
      // Older WebViews can still submit the original multipart text field.
    }
  }
  let result = await sendFeedback(url, form);
  if (compressed && typeof snapshot === "string") {
    form.delete("snapshot_gzip");
    form.set("snapshot", snapshot);
    // Pre-compression services reject unknown multipart fields before delivery.
    if (result.error === "invalid") result = await sendFeedback(url, form);
  }
  if (!result.id) return result;
  // A rejected clipboard write must never turn an accepted submission into a retry.
  try {
    const invoke = getInvoke();
    if (!invoke) return { ...result, copied: false };
    // Only platforms explicitly lacking native support use the WebView clipboard.
    const native = await invoke<boolean>("feedback_copy_receipt", { id: result.id });
    if (native === false) await writeClipboardText(result.id);
    return { ...result, copied: true };
  } catch {
    return { ...result, copied: false };
  }
}
