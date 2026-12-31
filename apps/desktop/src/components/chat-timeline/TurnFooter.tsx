import { useTranslation } from "react-i18next";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "../shadcn/dropdown-menu";
import { HoverInfo } from "../ui/HoverInfo";
import { CopyIndicator, useCopyFeedback } from "../ui/CopyFeedback";
import { writeClipboardText } from "../../clipboard";
import { ArrowDown, ArrowUp, CircleX, Clock, Coins, Ellipsis, MessageSquarePlus, GitBranch, Hash, Zap } from "lucide-react";
import type { EditedFile, TokenUsage } from "../../types";
import { formatUsd, formatMs, formatTokens } from "./format";
import { EditedFilesList } from "./EditedFilesList";

export function TurnFooter({
  usage,
  totalMs,
  answer,
  onFork,
  editedFiles,
  onOpenChanges,
  onUndoChanges,
  undoing,
  undone,
  feedbackRunId,
  readOnly = false,
}: {
  usage?: TokenUsage;
  totalMs?: number;
  answer: string;
  onFork?: () => void;
  editedFiles?: EditedFile[];
  onOpenChanges?: (path?: string) => void;
  onUndoChanges?: () => void;
  undoing?: boolean;
  undone?: boolean;
  feedbackRunId?: string;
  readOnly?: boolean;
}) {
  const { t } = useTranslation();
  const copy = useCopyFeedback();
  const durationMs = totalMs ?? 0;
  const hasMetrics = Boolean(usage) || durationMs > 0;

  const copyAnswer = () => {
    if (!answer) return;
    void copy.run(() => writeClipboardText(answer));
  };

  if (!hasMetrics && !answer && !editedFiles?.length && !feedbackRunId) return null;

  const metrics = (
    <>
      {usage && (
        <>
          <span className="turn-footer-metric whitespace-nowrap font-semibold text-text-base">
            <Hash size={12} className="mr-0.5 inline" />
            {formatTokens(usage.totalTokens)}<span className="turn-footer-label"> {t("chatTimeline.footer.tokens")}</span>
          </span>
          <span className="turn-footer-metric whitespace-nowrap text-text-tertiary" data-metric="input">
            <ArrowUp size={12} className="mr-0.5 inline" />
            <span className="turn-footer-label">{t("chatTimeline.footer.input")} </span>{formatTokens(usage.promptTokens)}
          </span>
          <span className="turn-footer-metric whitespace-nowrap text-text-tertiary" data-metric="output">
            <ArrowDown size={12} className="mr-0.5 inline" />
            <span className="turn-footer-label">{t("chatTimeline.footer.output")} </span>{formatTokens(usage.completionTokens)}
          </span>
          {usage.promptTokens > 0 && (
            <span data-metric="hit" className={`turn-footer-metric whitespace-nowrap ${usage.cacheHitTokens > 0 ? "font-medium text-green-600" : "text-text-tertiary"}`}>
              <Zap size={12} className="mr-0.5 inline" />
              <span className="turn-footer-label">{t("chatTimeline.footer.cacheHit")} </span>
              <span className="turn-footer-hit-count">{formatTokens(usage.cacheHitTokens)} · </span>
              {(100 * usage.cacheHitTokens / usage.promptTokens).toFixed(1)}%
            </span>
          )}
          {usage.promptTokens > 0 && (
            <span className="turn-footer-metric whitespace-nowrap text-text-tertiary" data-metric="miss">
              <CircleX size={12} className="mr-0.5 inline" />
              <span className="turn-footer-label">{t("chatTimeline.footer.cacheMiss")} </span>{formatTokens(usage.cacheMissTokens)}
            </span>
          )}
          <span className="turn-footer-metric whitespace-nowrap" data-metric="cost">
            <Coins size={12} className="mr-0.5 inline" />
            {typeof usage.costUsd === "number" ? `≈${formatUsd(usage.costUsd)}` : t("chatTimeline.footer.unpriced")}
          </span>
        </>
      )}
      {durationMs > 0 && (
        <span className="turn-footer-metric whitespace-nowrap" data-metric="duration">
          <Clock size={12} className="mr-1 inline" />
          <span className="turn-footer-label">{t("chatTimeline.footer.duration")} </span>{formatMs(durationMs)}
        </span>
      )}
    </>
  );

  return (
    <>
      <EditedFilesList files={editedFiles ?? []} onOpenChanges={onOpenChanges}
        onUndoChanges={onUndoChanges} undoing={undoing} undone={undone} />
      <div className="turn-footer -mt-1 flex min-h-[30px] items-center justify-between gap-x-3 text-[11.5px] text-text-secondary">
        <div className="turn-footer-metrics order-last flex min-w-0 flex-1 items-center justify-end tabular-nums">
          {hasMetrics && (
            <HoverInfo side="top" content={<div className="grid gap-1 tabular-nums">{metrics}</div>}>
              <span className="flex items-center gap-x-2">{metrics}</span>
            </HoverInfo>
          )}
        </div>
        <div className="turn-footer-actions message-actions flex shrink-0 items-center gap-1">
          {(answer || !readOnly) && <HoverInfo content={copy.status || t("chatTimeline.footer.copyAnswer")}><button
            type="button"
            onClick={copyAnswer}
            className="ui-icon-button flex size-[30px] transition-colors hover:text-text-base"
            aria-label={t("chatTimeline.footer.copyAnswer")}
          >
            <CopyIndicator feedback={copy} />
          </button></HoverInfo>}
          {!readOnly && onFork && <HoverInfo content={t("chatTimeline.footer.createBranch")}><button
            type="button"
            className="ui-icon-button flex size-[30px] transition-colors hover:text-text-base"
            onClick={() => onFork()}
            aria-label={t("chatTimeline.footer.createBranch")}
          >
            <GitBranch size={16} />
          </button></HoverInfo>}
          {feedbackRunId && <DropdownMenu modal={false}>
            <DropdownMenuTrigger asChild>
              <button type="button" className="ui-icon-button flex size-[30px] transition-colors hover:text-text-base"
                aria-label={t("feedback.more")} data-feedback-menu><Ellipsis size={15}/></button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              <DropdownMenuItem data-feedback-turn onSelect={() => window.dispatchEvent(new CustomEvent("deepagent:feedback-turn", {detail: feedbackRunId}))}>
                <MessageSquarePlus size={15} className="mr-2"/>{t("feedback.turn")}
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>}
        </div>
      </div>
    </>
  );
}
