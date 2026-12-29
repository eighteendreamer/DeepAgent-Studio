import { HoverCard, HoverCardContent, HoverCardTrigger } from "./shadcn/hover-card";
import { useMemo, useState, useEffect, useRef } from "react";
import { CircularProgressbar, buildStyles } from "react-circular-progressbar";
import { Button } from "./shadcn/button";
import type { ContextBlockKind, ContextUsageSnapshot } from "../types";
import { formatTokens } from "./chat-timeline/format";
import { MOTION } from "./ui/motion";

interface Props {
  snapshot?: ContextUsageSnapshot | null;
  /**
   * Provider-resolved context window for the active model, from the backend
   * capability resolver. Used when there is no snapshot yet (e.g. an empty
   * session) so the denominator is the model's real capacity, never a
   * hardcoded guess. See deepagent-models::ModelCapabilityResolver.
   */
  contextWindow?: number;
  fallbackPromptTokens?: number;
  /** Hide popover while another toolbar overlay is open. */
  popoverSuppressed?: boolean;
  /** Increment to force-close the popover. */
  overlayCloseSignal?: number;
  onPopoverOpenChange?: (open: boolean) => void;
}

function capacityTone(ratio: number, isEmptySession: boolean): string {
  if (isEmptySession) return "var(--theme-text-secondary, #6b7280)";
  if (ratio >= 0.92) return "#dc4b41";
  if (ratio >= 0.8) return "#d99015";
  return "var(--theme-text-secondary, #6b7280)";
}

const CONTEXT_PARTS: Array<{ kind: ContextBlockKind | "other"; name: string; color: string }> = [
  { kind: "tool_result_refs", name: "工具结果", color: "#d99b35" },
  { kind: "tool_schemas", name: "工具定义", color: "#587ee8" },
  { kind: "stable_prefix", name: "稳定系统提示", color: "#20a783" },
  { kind: "recent_conversation", name: "最近对话", color: "#d66a88" },
  { kind: "dynamic_runtime", name: "动态环境", color: "#9676cb" },
  { kind: "other", name: "其他上下文", color: "#9da3ad" },
];

const PROJECTION_LABELS = {
  local_estimate: "本地估算",
  provider_calibrated: "按上次用量校准",
  remote_input_count: "服务端预先计数",
} as const;

/** Projected next request; legacy snapshots retain their original fallback. */
export function contextOccupancyTokens(snapshot: ContextUsageSnapshot): number {
  return snapshot.projected_request_tokens ?? snapshot.measured_prompt_tokens ?? snapshot.estimated_prompt_tokens;
}

export function ContextCapacityIndicator({
  snapshot,
  contextWindow: capabilityContextWindow = 0,
  fallbackPromptTokens = 0,
  popoverSuppressed = false,
  overlayCloseSignal = 0,
  onPopoverOpenChange,
}: Props) {
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLDivElement>(null);
  const lastOverlayCloseSignal = useRef(overlayCloseSignal);
  const lastReportedOpen = useRef(false);
  // The run's own snapshot wins (the runtime produced it from the same policy),
  // then the provider-resolved capability. Never a hardcoded cap.
  const contextWindow = snapshot?.context_window ?? capabilityContextWindow;
  const hasWindow = contextWindow > 0;
  const usedTokens = snapshot
    ? contextOccupancyTokens(snapshot)
    : Math.max(0, Math.round(fallbackPromptTokens));
  const isEmptySession = !snapshot && usedTokens === 0;
  // Without a denominator there is no meaningful occupancy — show an empty ring
  // rather than dividing by a placeholder.
  const ratio = !hasWindow
    ? 0
    : Math.max(0, Math.min(1, usedTokens / contextWindow));
  const percent = !hasWindow ? null : ratio > 0 && ratio < 0.005 ? "<1%" : `${Math.round(ratio * 100)}%`;
  const usage = hasWindow
    ? `${formatTokens(usedTokens)} / ${formatTokens(contextWindow)} tokens`
    : `${formatTokens(usedTokens)} tokens`;
  const stroke = capacityTone(ratio, isEmptySession);
  const blocks = snapshot?.blocks ?? [];
  const contextParts = useMemo(() => {
    const totals = new Map(CONTEXT_PARTS.map((part) => [part.kind, 0]));
    for (const block of blocks) {
      const kind = CONTEXT_PARTS.some((part) => part.kind === block.kind)
        ? block.kind
        : "other";
      totals.set(kind, (totals.get(kind) ?? 0) + block.tokens);
    }
    const namedTokens = Array.from(totals.values()).reduce((sum, value) => sum + value, 0);
    const remainder = Math.max(0, usedTokens - namedTokens);
    totals.set("other", (totals.get("other") ?? 0) + remainder);
    return CONTEXT_PARTS.map((part) => ({ ...part, tokens: totals.get(part.kind) ?? 0 }));
  }, [blocks, usedTokens]);
  const cacheTotal = (snapshot?.cache_hit_tokens ?? 0) + (snapshot?.cache_miss_tokens ?? 0);
  const cacheRatio =
    snapshot?.cache_hit_ratio ?? (cacheTotal > 0 ? (snapshot?.cache_hit_tokens ?? 0) / cacheTotal : undefined);

  useEffect(() => {
    if (popoverSuppressed && open) setOpen(false);
  }, [popoverSuppressed, open]);

  useEffect(() => {
    if (overlayCloseSignal > lastOverlayCloseSignal.current) {
      lastOverlayCloseSignal.current = overlayCloseSignal;
      setOpen(false);
    }
  }, [overlayCloseSignal]);

  useEffect(() => {
    if (open === lastReportedOpen.current) return;
    lastReportedOpen.current = open;
    onPopoverOpenChange?.(open);
  }, [open, onPopoverOpenChange]);

  const showPopover = open && !popoverSuppressed;

  return (
    <div ref={anchor} className="relative flex h-8 w-8 shrink-0 items-center justify-center">
      <HoverCard open={showPopover} onOpenChange={(next, details) => {
        if (details.reason === "trigger-press") details.cancel();
        else if (!popoverSuppressed) setOpen(next);
      }}>
      <HoverCardTrigger delay={120} closeDelay={150} render={<Button
        variant="ghost"
        size="icon"
        className={`size-8 hover:bg-ui-tint ${MOTION.fast}`}
        aria-label={`Context ${percent ?? usage}`}
        onClick={() => {
          if (!popoverSuppressed) setOpen((value) => !value);
        }}
      >
        <span className="block h-4 w-4 shrink-0" aria-hidden="true">
          <CircularProgressbar
            value={ratio}
            maxValue={1}
            strokeWidth={12.5}
            className="block h-full w-full [&_.CircularProgressbar-path]:transition-[stroke-dashoffset] [&_.CircularProgressbar-path]:duration-300 motion-reduce:[&_.CircularProgressbar-path]:transition-none"
            styles={buildStyles({
              pathColor: stroke,
              trailColor: "color-mix(in srgb, var(--theme-text-secondary, #6b7280) 30%, var(--theme-bg, #ffffff))",
              strokeLinecap: "round",
            })}
          />
        </span>
      </Button>} />

      <HoverCardContent motionTone={snapshot ? "menu" : "hint"} side="top" align="center"
        sideOffset={({ side }) => {
          // Detailed usage belongs immediately above the ring. The composer
          // frame includes the draft area, so offsetting by its top would add
          // the whole editor height to this popover and leave a large gap.
          if (snapshot) return 6;
          // A single-line hint fits above the ring in an empty editor. Keep details clear of the draft.
          const ring = anchor.current;
          const composer = ring?.closest(".composer-frame");
          if (!ring || !composer) return 6;
          const compact = isEmptySession && composer.querySelector(".composer-textarea--empty");
          const frame = (compact ? ring.closest(".composer-toolbar") ?? ring : composer).getBoundingClientRect();
          const rect = ring.getBoundingClientRect();
          return 6 + (side === "top" ? rect.top - frame.top : frame.bottom - rect.bottom);
        }}
        style={{ boxShadow: "var(--studio-menu-shadow)" }}
        className={`max-h-[var(--available-height)] overflow-y-auto overscroll-contain tabular-nums ${snapshot ? "w-[248px] p-3" : "px-2.5 py-1.5"}`}
      >
          {snapshot ? (
            <div className="mb-2">
              <div className="flex items-center justify-between gap-3 text-[13px] font-medium leading-5">
                <span>上下文占用</span>
                <span>{percent ?? "窗口未知"}</span>
              </div>
              <div className="mt-1 flex justify-between gap-2 text-xs text-text-secondary">
                <span>下次预计输入</span><span>{usage}</span>
              </div>
            </div>
          ) : (
            <div className="flex items-center gap-2 text-xs leading-4">
              <span className="font-medium">{isEmptySession ? "上下文" : "上次输入"}{percent && ` ${percent}`}</span>
              <span className="border-l border-border-theme pl-2 text-text-secondary">{usage}</span>
            </div>
          )}

          {snapshot?.projection_source && PROJECTION_LABELS[snapshot.projection_source] && (
            <div className="mt-1 flex justify-between gap-2 text-[11px] text-text-secondary">
              <span>计量方式</span><span>{PROJECTION_LABELS[snapshot.projection_source]}</span>
            </div>
          )}
          {snapshot?.last_request_prompt_tokens != null && (
            <div className="mt-1 flex justify-between gap-2 text-[11px] text-text-secondary">
              <span>上次实际输入</span><span>{formatTokens(snapshot.last_request_prompt_tokens)}</span>
            </div>
          )}
          {!!snapshot?.compaction_threshold && (
            <div className="mt-1 flex justify-between gap-2 text-[11px] text-text-secondary">
              <span>自动压缩阈值</span><span>{formatTokens(snapshot.compaction_threshold)}</span>
            </div>
          )}

          {snapshot && (blocks.length > 0 || usedTokens > 0) && (
            <div className="mt-2 border-t border-border-theme pt-2">
              <div className="text-[11px] text-text-secondary">上下文组成（估算）</div>
              <div
                className="mt-2 flex h-2 gap-0.5 overflow-hidden rounded-full bg-ui-tint"
                role="img"
                aria-label="上下文组成比例"
              >
                {contextParts.map((part) => part.tokens > 0 && (
                  <span
                    key={part.kind}
                    className="min-w-[2px] rounded-full transition-[flex-basis] duration-300 motion-reduce:transition-none"
                    style={{
                      backgroundColor: part.color,
                      flexBasis: `${Math.max(0.5, (part.tokens / Math.max(contextWindow, usedTokens, 1)) * 100)}%`,
                    }}
                    aria-hidden="true"
                  />
                ))}
              </div>
              <div className="mt-2 space-y-1">
                {contextParts.map((part) => part.tokens > 0 && (
                  <div key={part.kind} className="flex min-w-0 items-center justify-between gap-2 text-[11px] leading-4">
                    <span className="flex min-w-0 items-center gap-1.5 text-text-secondary">
                      <span className="size-1.5 shrink-0 rounded-[2px]" style={{ backgroundColor: part.color }} aria-hidden="true" />
                      <span className="truncate">{part.name}</span>
                    </span>
                    <span className="shrink-0 font-medium tabular-nums">{formatTokens(part.tokens)}</span>
                  </div>
                ))}
              </div>
            </div>
          )}

          {(cacheRatio != null || snapshot?.last_request_prompt_tokens != null) && (
            <div className="mt-2 flex items-center justify-between border-t border-border-theme pt-2 text-[11px] text-text-secondary">
              <span>上次缓存命中</span>
              <span className="font-medium text-text-base">
                {cacheRatio == null ? "未报告" : `${Math.round(cacheRatio * 100)}%`}
              </span>
            </div>
          )}
      </HoverCardContent>
      </HoverCard>
    </div>
  );
}
