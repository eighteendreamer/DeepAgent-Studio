import { getInvoke } from "../../api";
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

export function endpoint(raw: string | undefined, dev: boolean) {
  // Explicitly empty overrides disable feedback. Development never defaults to production.
  if (raw === undefined && !dev) raw = "https://fsnode.pantoria.cn/api/v1/feedback";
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
  if (isSimulator(url)) {
    const health = await fetch(url, {
      method: "OPTIONS",
      redirect: "error",
      credentials: "omit",
      signal: AbortSignal.timeout(3000),
    });
    if (!health.ok || health.headers.get("X-Feedback-Mode") !== "local-simulation") {
      return { error: "simulation" };
    }
  }
  const response = await fetch(url, {
    method: "POST",
    body: form,
    credentials: "omit",
    redirect: "error",
    referrerPolicy: "no-referrer",
    signal: AbortSignal.timeout(90000),
  });
  if (isSimulator(url) && response.headers.get("X-Feedback-Mode") !== "local-simulation") {
    return { error: "simulation" };
  }
  const result = await response.json().catch(() => ({}));
  if (response.ok && typeof result?.feedbackId === "string" && /^FB-[A-F0-9]{16}$/.test(result.feedbackId))
    return { id: result.feedbackId as string };
  const code: string = result?.error;
  return {
    error:
      response.status === 429
        ? "busy"
        : response.status === 413
          ? "size"
          : ["image", "invalid", "diagnostic", "auth", "upload", "record", "conflict", "origin"].includes(
                code,
              )
            ? code
            : "network",
  };
}
