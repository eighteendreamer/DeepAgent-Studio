/** View state only. Run outcomes remain owned by the existing runtime/event log. */
import i18n from "../../i18n";
export type ProcessPhase = "working" | "answering" | "settled";

export interface TurnActivity {
  id: string;
  phase: ProcessPhase;
  generation: number;
  startedAt?: number;
  progress?: TurnProgress;
  fileDrafts?: TurnProgress[];
  /** Undefined infers the answer from text; null marks a turn with no answer. */
  finalAnswer?: string | null;
  subagents?: import("../../types").SubagentSummary[];
}

export interface TurnProgress {
  kind: "waiting" | "reasoning" | "content" | "tool_arguments" | "tool" | "verification";
  step?: number;
  name?: string;
  argumentChars?: number;
  complete?: boolean;
  index?: number;
  callId?: string;
  draft?: ModelFileDraft;
  /** Display-only retry metadata; raw provider errors never enter the view. */
  retry?: { attempt: number; maxAttempts: number; retrying: boolean; reason: string };
}

function retrySummary(data: Record<string, unknown>): NonNullable<TurnProgress["retry"]> {
  const error = typeof data.reason === "string" ? data.reason.slice(0, 4096).toLowerCase() : "";
  let reason = i18n.t("chatTimeline.modelInterrupted");
  if (error.includes("idle timeout")) reason = i18n.t("chatTimeline.modelResponseTimeout");
  else if (/timeout|timed out/.test(error)) reason = /connect|error sending request/.test(error)
    ? i18n.t("chatTimeline.modelConnectionTimeout") : i18n.t("chatTimeline.modelRequestTimeout");
  else if (/rate.?limit|\b429\b/.test(error)) reason = i18n.t("chatTimeline.modelRateLimited");
  else if (/connect|network|eof|closed|reset/.test(error)) reason = i18n.t("chatTimeline.modelDisconnected");
  else if (/\b5\d\d\b|server error/.test(error)) reason = i18n.t("chatTimeline.modelUnavailable");
  const attempt = typeof data.attempt === "number" && Number.isFinite(data.attempt)
    ? Math.max(1, Math.floor(data.attempt)) : 1;
  const maxAttempts = typeof data.max_attempts === "number" && Number.isFinite(data.max_attempts)
    ? Math.max(attempt, Math.floor(data.max_attempts)) : attempt;
  return { attempt, maxAttempts, retrying: data.retrying !== false, reason };
}

export interface ModelFileDraft {
  path?: string | null;
  before: string;
  after: string;
  before_start_line: number;
  after_start_line: number;
  edit_index: number;
  truncated: boolean;
}

function readFileDraft(value: unknown): ModelFileDraft | undefined {
  if (!value || typeof value !== "object") return undefined;
  const draft = value as Record<string, unknown>;
  if (typeof draft.before !== "string" || typeof draft.after !== "string") return undefined;
  return {
    path: typeof draft.path === "string" ? draft.path.slice(0, 2048) : undefined,
    before: draft.before.slice(-8192), after: draft.after.slice(-8192),
    before_start_line: Math.max(1, Number(draft.before_start_line) || 1),
    after_start_line: Math.max(1, Number(draft.after_start_line) || 1),
    edit_index: Math.max(0, Number(draft.edit_index) || 0), truncated: draft.truncated === true,
  };
}

/** Durable metadata and live-only bounded file code share the activity owner. */
export function projectTurnProgress(activity: TurnActivity | undefined, type: string,
  data: Record<string, unknown>, timestamp: number): TurnActivity | undefined {
  if (!activity || activity.phase === "settled") return activity;
  const previous = activity.progress;
  const step = typeof data.step === "number" ? data.step : previous?.step;
  if (step !== undefined && previous?.step !== undefined && step < previous.step) return activity;
  let progress: TurnProgress;
  let fileDrafts = activity.fileDrafts;
  switch (type) {
    case "model_request_started":
      progress = {kind:"waiting",step,
        retry: step === previous?.step ? previous?.retry : undefined};
      if (!progress.retry) fileDrafts = [];
      break;
    case "model_attempt_reset": {
      const retry = retrySummary(data);
      progress = {kind:"waiting",step,retry};
      fileDrafts = fileDrafts?.map(draft => ({...draft,complete:false,retry}));
      break;
    }
    case "reasoning_delta": case "reasoning_delta_batch": progress = {kind:"reasoning",step,retry:previous?.retry}; break;
    case "content_delta": case "content_delta_batch": progress = {kind:"content",step,retry:previous?.retry}; break;
    case "model_tool_progress": progress = {kind:"tool_arguments",step,
      name: typeof data.name === "string" ? data.name : undefined,
      argumentChars: typeof data.argument_chars === "number" ? Math.max(0,data.argument_chars) : 0,
      complete: data.complete === true,
      index: typeof data.index === "number" ? data.index : 0,
      callId: typeof data.call_id === "string" ? data.call_id : undefined,
      draft: readFileDraft(data.file_draft)};
      if (["write_file", "edit_file", "multi_edit"].includes(progress.name ?? "")) {
        const drafts = fileDrafts?.filter(draft => draft.step === step) ?? [];
        const index = drafts.findIndex(draft => draft.index === progress.index);
        const old = drafts[index];
        // Initial packets contain an empty draft. Keep the interrupted preview
        // explicitly labelled until the replacement actually has file content.
        const hasContent = !!(progress.draft?.before || progress.draft?.after || progress.complete ||
          (!progress.draft && progress.argumentChars));
        const display = old?.retry && !hasContent
          ? {...old,callId:progress.callId ?? old.callId} : progress;
        progress = {...progress,retry:display.retry};
        fileDrafts = index < 0 ? [...drafts, display] : drafts.map((draft, i) => i === index ? display : draft);
      }
      break;
    case "tool_started": case "tool_blocked":
      progress = {kind:"tool",step,name:typeof data.name === "string" ? data.name : undefined};
      fileDrafts = fileDrafts?.filter(draft => draft.callId && typeof data.call_id === "string"
        ? draft.callId !== data.call_id : draft.name !== data.name);
      break;
    case "verification_started": progress = {kind:"verification",step,name:typeof data.kind === "string" ? data.kind : undefined}; break;
    default: return activity;
  }
  if (previous && fileDrafts === activity.fileDrafts && Object.keys(progress).every(key => progress[key as keyof TurnProgress] === previous[key as keyof TurnProgress])) return activity;
  return {...activity,startedAt:activity.startedAt ?? timestamp,progress,fileDrafts};
}

export function progressLabel(progress?: TurnProgress): string {
  if (progress?.retry) {
    return progress.retry.retrying
      ? i18n.t("chatTimeline.retryingModel", { attempt: progress.retry.attempt, maxAttempts: progress.retry.maxAttempts })
      : i18n.t("chatTimeline.modelRequestFailed", { attempt: progress.retry.attempt, maxAttempts: progress.retry.maxAttempts });
  }
  switch (progress?.kind) {
    case "waiting": return i18n.t("chatTimeline.waitingModel");
    case "reasoning": return i18n.t("chatTimeline.thinking");
    case "content": return i18n.t("chatTimeline.outputting");
    case "tool_arguments": return progress.complete ? i18n.t("chatTimeline.prepareTool") :
      progress.name === "write_file" || progress.name === "edit_file" ? i18n.t("chatTimeline.generatingFile") : i18n.t("chatTimeline.generatingToolArgs");
    case "tool": return progress.name === "write_file" ? i18n.t("chatTimeline.writingFile") : progress.name === "read_file" ? i18n.t("chatTimeline.readingFile") : i18n.t("chatTimeline.executingTool");
    case "verification": return progress.name === "adversarial" ? i18n.t("chatTimeline.reviewingResult") : progress.name === "stall_classification" ? i18n.t("chatTimeline.confirmingCompletion") : i18n.t("chatTimeline.verifying");
    default: return i18n.t("chatTimeline.deepExplore");
  }
}

export function advanceTurnActivity(
  activity: TurnActivity | undefined,
  phase: ProcessPhase,
  reset = false,
): TurnActivity | undefined {
  if (!activity || activity.phase === "settled" || (!reset && activity.phase === phase)) return activity;
  return { ...activity, phase, generation: activity.generation + 1,
    ...(phase === "settled" ? { fileDrafts: undefined, progress: undefined } : {}) };
}

/**
 * Disclosure epoch for a turn.
 *
 * Only the settled transition is a disclosure boundary. A live run flips
 * between "working" and "answering" on every tool call and every burst of
 * text; if each flip were its own epoch, the process panel would fold and
 * unfold repeatedly mid-run, which reads as flicker. Keeping one "live" epoch
 * means the panel keeps whatever the user last chose until the run ends, and
 * folds exactly once when it settles.
 */
export function turnEpoch(phase: ProcessPhase): string {
  return phase === "settled" ? "settled" : "live";
}

export interface DisclosureSnapshot {
  epoch: string;
  open: boolean;
  detailsReset: boolean;
  details: Readonly<Record<string, boolean>>;
}

/** Owned by App, outside both session frames and virtualized rows. */
export class ProcessDisclosureStore {
  private entries = new Map<string, DisclosureSnapshot>();
  private listeners = new Map<string, Set<() => void>>();

  read(key: string, epoch: string, defaultOpen: boolean): DisclosureSnapshot {
    const previous = this.entries.get(key);
    if (previous?.epoch === epoch) return previous;
    // A subscription from the previous render must not rewind a newer phase.
    if (previous && (previous.epoch === "settled" ||
      (epoch !== "settled" && Number.parseInt(previous.epoch, 10) > Number.parseInt(epoch, 10)))) return previous;
    const snapshot = { epoch, open: defaultOpen, detailsReset: !defaultOpen, details: {} };
    this.entries.set(key, snapshot);
    return snapshot;
  }

  subscribe(key: string, listener: () => void): () => void {
    const listeners = this.listeners.get(key) ?? new Set();
    listeners.add(listener);
    this.listeners.set(key, listeners);
    return () => {
      listeners.delete(listener);
      if (!listeners.size) this.listeners.delete(key);
    };
  }

  setOpen(key: string, open: boolean): void {
    const previous = this.entries.get(key);
    if (!previous || previous.open === open) return;
    this.publish(key, {
      ...previous,
      open,
      detailsReset: previous.detailsReset || !open,
      details: open ? previous.details : {},
    });
  }

  setDetail(key: string, id: string, open: boolean): void {
    const previous = this.entries.get(key);
    if (!previous || previous.details[id] === open) return;
    this.publish(key, { ...previous, details: { ...previous.details, [id]: open } });
  }

  private publish(key: string, snapshot: DisclosureSnapshot): void {
    this.entries.set(key, snapshot);
    this.listeners.get(key)?.forEach((listener) => listener());
  }
}
