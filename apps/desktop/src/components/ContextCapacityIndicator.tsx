import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "./shadcn/collapsible";
import { HoverCard, HoverCardContent, HoverCardTrigger } from "./shadcn/hover-card";
import { Popover, PopoverContent, PopoverTrigger } from "./shadcn/popover";
import { useMemo, useState, useEffect, useRef } from "react";
import { ChevronDown } from "lucide-react";
import { CircularProgressbar, buildStyles } from "react-circular-progressbar";
import { Button } from "./shadcn/button";
import type { ContextBlockKind, ContextUsageSnapshot } from "../types";
import { formatTokens } from "./chat-timeline/format";
import { HoverInfo, HoverInfoGroup } from "./ui/HoverInfo";
import { useTranslation } from "react-i18next";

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
  onCompact?: () => void;
}

function capacityTone(ratio: number): string {
  if (ratio >= 0.92) return "#dc4b41";
  if (ratio >= 0.8) return "#d99015";
  return "currentColor";
}

const CONTEXT_PARTS: Array<{ kind: ContextBlockKind | "other"; labelKey: string; color: string }> = [
  { kind: "tool_schemas", labelKey: "contextCapacity.parts.toolSchemas", color: "bg-[#adadaf] dark:bg-[#bebec5]" },
  { kind: "stable_prefix", labelKey: "contextCapacity.parts.systemPrompt", color: "bg-[#808083] dark:bg-[#8b8b94]" },
  { kind: "dynamic_runtime", labelKey: "contextCapacity.parts.dynamicRuntime", color: "bg-[#48484b] dark:bg-[#66666f]" },
  { kind: "recent_conversation", labelKey: "contextCapacity.parts.recentConversation", color: "bg-[#18181b] dark:bg-[#fafafa]" },
  { kind: "tool_result_refs", labelKey: "contextCapacity.parts.toolResults", color: "bg-[#646469] dark:bg-[#aaaab1]" },
  { kind: "other", labelKey: "contextCapacity.parts.other", color: "bg-[#ceced1] dark:bg-[#515156]" },
];

const PROJECTION_LABELS = {
  local_estimate: "contextCapacity.projection.localEstimate",
  provider_calibrated: "contextCapacity.projection.providerCalibrated",
  remote_input_count: "contextCapacity.projection.remoteInputCount",
} as const;

/** Projected next request; legacy snapshots retain their original fallback. */
export function contextOccupancyTokens(snapshot: ContextUsageSnapshot): number {
  return snapshot.projected_request_tokens ?? snapshot.measured_prompt_tokens ?? snapshot.estimated_prompt_tokens;
}

export function contextCapacity({
  snapshot, contextWindow: capabilityWindow = 0, fallbackPromptTokens = 0,
}: Pick<Props, "snapshot" | "contextWindow" | "fallbackPromptTokens">) {
  // Use the same projection and provider limit for both the garden and the ring.
  const contextWindow = snapshot?.context_window ?? capabilityWindow;
  const usedTokens = snapshot
    ? contextOccupancyTokens(snapshot)
    : Math.max(0, Math.round(fallbackPromptTokens));
  const ratio = contextWindow > 0 ? Math.max(0, Math.min(1, usedTokens / contextWindow)) : 0;
  return { contextWindow, usedTokens, ratio };
}

export function ContextCapacityIndicator({
  snapshot,
  contextWindow: capabilityContextWindow = 0,
  fallbackPromptTokens = 0,
  popoverSuppressed = false,
  overlayCloseSignal = 0,
  onPopoverOpenChange,
  onCompact,
}: Props) {
  const { t, i18n } = useTranslation();
  const [open, setOpen] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const ringRef = useRef<HTMLButtonElement>(null);
  const panelRef = useRef<HTMLDivElement>(null);
  const detailsButton = useRef<HTMLButtonElement>(null);
  const lastOverlayCloseSignal = useRef(overlayCloseSignal);
  const lastReportedOpen = useRef(false);
  const { contextWindow, usedTokens, ratio } = contextCapacity({
    snapshot, contextWindow: capabilityContextWindow, fallbackPromptTokens,
  });
  const hasWindow = contextWindow > 0;
  const isEmptySession = !snapshot && usedTokens === 0;
  const percent = !hasWindow ? null : ratio > 0 && ratio < 0.005 ? "<1%" : `${Math.round(ratio * 100)}%`;
  const usage = hasWindow
    ? `${formatTokens(usedTokens)} / ${formatTokens(contextWindow)} ${t("contextCapacity.tokens")}`
    : `${formatTokens(usedTokens)} ${t("contextCapacity.tokens")}`;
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
    return CONTEXT_PARTS.flatMap(part => {
      const tokens = totals.get(part.kind) ?? 0;
      if (tokens <= 0) return [];
      const name = t(part.labelKey);
      return [{ ...part, name, tokens, hint: `${name} · ${tokens.toLocaleString(i18n.language)} ${t("contextCapacity.tokens")}` }];
    });
  }, [blocks, t, i18n.language, usedTokens]);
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
    if (!open) setExpanded(false);
    lastReportedOpen.current = open;
    onPopoverOpenChange?.(open);
  }, [open, onPopoverOpenChange]);

  const showPopover = open && !popoverSuppressed;
  const trigger = (
    <Button
      ref={ringRef}
      data-context-trigger
      variant="ghost"
      size="icon"
      className="[--icon-feedback-size:100%] [--icon-feedback-radius:var(--ui-icon-radius)]
        [--ui-icon-hover:color-mix(in_srgb,var(--theme-fg)_5%,transparent)]
        hover:[--context-track:var(--theme-text-secondary)] focus-visible:[--context-track:var(--theme-text-secondary)]"
      aria-label={`${t("contextCapacity.context")} ${percent ?? usage}`}
    >
      <span className="block h-4 w-4 shrink-0" aria-hidden="true">
        <CircularProgressbar
          value={ratio}
          maxValue={1}
          strokeWidth={12.5}
          className="block h-full w-full
            [&_.CircularProgressbar-path]:transition-[stroke-dashoffset] [&_.CircularProgressbar-path]:duration-300
            [&_.CircularProgressbar-trail]:transition-colors [&_.CircularProgressbar-trail]:duration-100
            motion-reduce:[&_path]:!transition-none"
          styles={buildStyles({
            pathColor: capacityTone(ratio),
            trailColor: "var(--context-track, color-mix(in srgb, var(--theme-text-secondary, #6b7280) 30%, var(--theme-bg, #ffffff)))",
            strokeLinecap: "round",
          })}
        />
      </span>
    </Button>
  );

  return (
    <div className="relative flex h-8 w-8 shrink-0 items-center justify-center">
      {!snapshot ? (
        <HoverCard open={showPopover} onOpenChange={(next, details) => {
          if (details.reason === "trigger-press") details.cancel();
          else if (!popoverSuppressed) setOpen(next);
        }}>
          <HoverCardTrigger delay={120} closeDelay={150} render={trigger}
            onClick={() => !popoverSuppressed && setOpen(value => !value)} />
          <HoverCardContent liquidFrom={ringRef} side="top" align="center" sideOffset={6}
            style={{ boxShadow: "var(--studio-menu-shadow)" }} className="px-2.5 py-1.5 tabular-nums">
            <div className="flex items-center gap-2 text-xs leading-4">
              <span className="font-medium">{isEmptySession ? t("contextCapacity.context") : t("contextCapacity.lastInput")}{percent && ` ${percent}`}</span>
              <span className="border-l border-border-theme pl-2 text-text-secondary">{usage}</span>
            </div>
          </HoverCardContent>
        </HoverCard>
      ) : (
        <Popover open={showPopover} onOpenChange={next => { if (!popoverSuppressed) setOpen(next); }}>
          <PopoverTrigger openOnHover delay={120} closeDelay={150} render={trigger} />
          <PopoverContent ref={panelRef} liquidFrom={ringRef} side="top" align="center" sideOffset={6} aria-label={t("contextCapacity.usage")}
            initialFocus={type => type === "keyboard" ? detailsButton.current : false}
            style={{ boxShadow: "var(--studio-menu-shadow)" }}
            className="max-h-[var(--available-height)] w-[248px] max-w-[calc(100vw-24px)] overflow-y-auto overscroll-contain px-[13px] py-[11px] tabular-nums"
          >
            <Collapsible data-context-panel open={expanded} onOpenChange={setExpanded} className="text-xs leading-4">
              <div className="flex items-center justify-between">
                <span className="text-sm font-medium">{t("contextCapacity.context")}</span>
                <Button variant="secondary" className="h-6 rounded-full bg-ui-tint px-3 py-0 text-xs"
                  disabled={!onCompact || !usedTokens}
                  onClick={() => {
                    setOpen(false);
                    onCompact?.();
                  }}>{t("contextCapacity.compact")}</Button>
              </div>
              <div className="mt-2 flex items-baseline gap-1.5" role="group"
                aria-label={t("contextCapacity.occupancy", { percent: percent ?? t("contextCapacity.unknownWindow"), usage })}>
                <span className="text-[27px] font-medium leading-8 tracking-tight">{formatTokens(usedTokens)}</span>
                <span className="text-[13px] text-text-secondary">
                  {hasWindow && `/ ${formatTokens(contextWindow)}`}
                  <span className={hasWindow ? "context-detail-value" : undefined} aria-hidden={hasWindow && !expanded}> {t("contextCapacity.tokens")}</span>
                </span>
              </div>

              {contextParts.length > 0 && (
                <HoverInfoGroup passive side="top" anchor={panelRef}>
                  <div role="group" aria-label={t("contextCapacity.composition")}>
                    <div className="mt-2 flex h-8 gap-0.5">
                      {contextParts.map(part => (
                        <HoverInfo key={part.kind} content={part.hint}>
                          <span role="img" tabIndex={0} aria-label={part.hint}
                            className={`min-w-1 basis-0 rounded-[3px] transition-[flex-grow] duration-300 hover:brightness-110 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--theme-accent)] ${part.color}`}
                            style={{ flexGrow: part.tokens }} />
                        </HoverInfo>
                      ))}
                    </div>
                    <ul className="context-legend mt-3 grid grid-cols-[repeat(2,1fr)] gap-1.5">
                      {contextParts.map(part => (
                        <HoverInfo key={part.kind} content={part.hint}>
                          <li className="flex min-h-[25px] items-center gap-[3px] whitespace-nowrap rounded-full bg-ui-tint px-[5px] text-[11px] only:col-span-2 hover:bg-ui-tint-strong">
                            <span className={`size-[7px] shrink-0 rounded-[2px] ${part.color}`} aria-hidden="true" />
                            <span className="min-w-0 truncate">{part.name}</span>
                            <span className="context-detail-value ml-auto font-medium text-text-secondary" aria-hidden={!expanded}>
                              {formatTokens(part.tokens)}
                            </span>
                          </li>
                        </HoverInfo>
                      ))}
                    </ul>
                  </div>
                </HoverInfoGroup>
              )}

              <div className="mt-3 flex items-center justify-between border-t border-border-theme pt-1.5 text-text-secondary">
                <span>{t("contextCapacity.estimated")} <span className="ml-0.5 font-medium text-text-base">{percent ?? t("contextCapacity.unknownWindow")}</span></span>
                <CollapsibleTrigger render={
                  <Button ref={detailsButton} variant="ghost" size="sm" className="-mr-1 h-6 gap-1 px-1 py-0 text-xs text-text-secondary" />
                }>
                  {expanded ? t("contextCapacity.collapse") : t("contextCapacity.details")}
                  <ChevronDown size={13} className="ui-collapsible-chevron" aria-hidden />
                </CollapsibleTrigger>
              </div>
              <CollapsibleContent keepMounted className="ui-collapsible-content">
                <dl className="space-y-2 pb-1 pt-2 text-text-secondary [&>div]:flex [&>div]:justify-between [&_dd]:font-medium [&_dd]:text-text-base">
                  {snapshot.last_request_prompt_tokens != null && (
                    <div><dt>{t("contextCapacity.lastActualInput")}</dt><dd>{formatTokens(snapshot.last_request_prompt_tokens)}</dd></div>
                  )}
                  {snapshot.compaction_threshold != null && (
                    <div><dt>{t("contextCapacity.compactionThreshold")}</dt><dd>{formatTokens(snapshot.compaction_threshold)}</dd></div>
                  )}
                  {(cacheRatio != null || snapshot.last_request_prompt_tokens != null) && (
                    <div><dt>{t("contextCapacity.lastCacheHit")}</dt><dd>{cacheRatio == null ? t("contextCapacity.notReported") : `${Math.round(cacheRatio * 100)}%`}</dd></div>
                  )}
                  {snapshot.projection_source && PROJECTION_LABELS[snapshot.projection_source] && (
                    <div><dt>{t("contextCapacity.measurement")}</dt><dd>{t(PROJECTION_LABELS[snapshot.projection_source])}</dd></div>
                  )}
                </dl>
              </CollapsibleContent>
            </Collapsible>
          </PopoverContent>
        </Popover>
      )}
    </div>
  );
}
