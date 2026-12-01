/** View state only. Run outcomes remain owned by the existing runtime/event log. */
export type ProcessPhase = "working" | "answering" | "settled";

export interface TurnActivity {
  id: string;
  phase: ProcessPhase;
  generation: number;
  startedAt?: number;
  progress?: TurnProgress;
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
}

/** One content-free activity projection for both live and durable events. */
export function projectTurnProgress(activity: TurnActivity | undefined, type: string,
  data: Record<string, unknown>, timestamp: number): TurnActivity | undefined {
  if (!activity || activity.phase === "settled") return activity;
  const previous = activity.progress;
  const step = typeof data.step === "number" ? data.step : previous?.step;
  if (step !== undefined && previous?.step !== undefined && step < previous.step) return activity;
  let progress: TurnProgress;
  switch (type) {
    case "model_request_started": case "model_attempt_reset": progress = {kind:"waiting",step}; break;
    case "reasoning_delta": case "reasoning_delta_batch": progress = {kind:"reasoning",step}; break;
    case "content_delta": case "content_delta_batch": progress = {kind:"content",step}; break;
    case "model_tool_progress": progress = {kind:"tool_arguments",step,
      name: typeof data.name === "string" ? data.name : undefined,
      argumentChars: typeof data.argument_chars === "number" ? Math.max(0,data.argument_chars) : 0,
      complete: data.complete === true}; break;
    case "tool_started": progress = {kind:"tool",step,name:typeof data.name === "string" ? data.name : undefined}; break;
    case "verification_started": progress = {kind:"verification",step,name:typeof data.kind === "string" ? data.kind : undefined}; break;
    default: return activity;
  }
  if (previous && Object.keys(progress).every(key => progress[key as keyof TurnProgress] === previous[key as keyof TurnProgress])) return activity;
  return {...activity,startedAt:activity.startedAt ?? timestamp,progress};
}

export function progressLabel(progress?: TurnProgress): string {
  switch (progress?.kind) {
    case "waiting": return "等待模型响应";
    case "reasoning": return "正在思考";
    case "content": return "正在输出";
    case "tool_arguments": return progress.complete ? "准备执行工具" :
      progress.name === "write_file" || progress.name === "edit_file" ? "正在生成文件内容" : "正在生成工具参数";
    case "tool": return progress.name === "write_file" ? "正在写入文件" : progress.name === "read_file" ? "正在读取文件" : "正在执行工具";
    case "verification": return progress.name === "adversarial" ? "正在审查结果" : progress.name === "stall_classification" ? "正在确认完成状态" : "正在校验";
    default: return "深度探索";
  }
}

export function advanceTurnActivity(
  activity: TurnActivity | undefined,
  phase: ProcessPhase,
  reset = false,
): TurnActivity | undefined {
  if (!activity || activity.phase === "settled" || (!reset && activity.phase === phase)) return activity;
  return { ...activity, phase, generation: activity.generation + 1 };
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
