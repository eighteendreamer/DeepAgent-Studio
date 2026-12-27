import { useTranslation } from "react-i18next";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "../shadcn/dropdown-menu";
import { HoverInfo } from "../ui/HoverInfo";
import { useState } from "react";
import { ArrowDown, ArrowUp, Check, CircleX, Clock, Coins, Copy, Ellipsis, MessageSquarePlus, GitBranch, Hash, Zap } from "lucide-react";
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
  onOpenChanges?: () => void;
  onUndoChanges?: () => void;
  undoing?: boolean;
  undone?: boolean;
  feedbackRunId?: string;
  readOnly?: boolean;
}) {
  const { t } = useTranslation();
  const [copied, setCopied] = useState(false);
  const durationMs = totalMs ?? 0;
  const hasMetrics = Boolean(usage) || durationMs > 0;

  const copyAnswer = () => {
    if (!answer) return;
    navigator.clipboard?.writeText(answer).then(
      () => {
        setCopied(true);
        window.setTimeout(() => setCopied(false), 1500);
      },
      () => {},
    );
  };

  if (!hasMetrics && !answer && !editedFiles?.length && !feedbackRunId) return null;

  return (
    <>
      <EditedFilesList files={editedFiles ?? []} onOpenChanges={onOpenChanges}
        onUndoChanges={onUndoChanges} undoing={undoing} undone={undone} />
      <div className="-mt-1 flex min-h-[30px] items-center justify-between gap-3 text-[11.5px] text-text-secondary">
        <div className="order-last flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 tabular-nums">
          {usage && (
            <>
              <span className="font-semibold text-text-base">
                <Hash size={12} className="mr-0.5 inline" />
                {formatTokens(usage.totalTokens)} tokens
              </span>
              <span className="text-text-tertiary">
                <ArrowUp size={12} className="mr-0.5 inline" />
                输入 {formatTokens(usage.promptTokens)}
              </span>
              <span className="text-text-tertiary">
                <ArrowDown size={12} className="mr-0.5 inline" />
                输出 {formatTokens(usage.completionTokens)}
              </span>
              {usage.promptTokens > 0 && (
                <span className={usage.cacheHitTokens > 0 ? "font-medium text-green-600" : "text-text-tertiary"}>
                  <Zap size={12} className="mr-0.5 inline" />
                  缓存命中 {formatTokens(usage.cacheHitTokens)}{` · ${(100 * usage.cacheHitTokens / usage.promptTokens).toFixed(1)}%`}
                </span>
              )}
              {usage.promptTokens > 0 && (
                <span className="text-text-tertiary">
                  <CircleX size={12} className="mr-0.5 inline" />
                  缓存未命中 {formatTokens(usage.cacheMissTokens)}
                </span>
              )}
              <span>
                <Coins size={12} className="mr-0.5 inline" />
                {typeof usage.costUsd === "number" ? `≈${formatUsd(usage.costUsd)}` : "未定价"}
              </span>
            </>
          )}
          {durationMs > 0 && (
            <span>
              <Clock size={12} className="mr-1 inline" />
              总耗时: {formatMs(durationMs)}
            </span>
          )}
        </div>
        <div className="flex shrink-0 items-center gap-1">
          {(answer || !readOnly) && <HoverInfo content="复制回答"><button
            type="button"
            onClick={copyAnswer}
            className="flex size-[30px] items-center justify-center rounded-lg transition hover:bg-hover-bg hover:text-text-base"
            aria-label="复制回答"
          >
            {copied ? <Check size={16} /> : <Copy size={16} />}
          </button></HoverInfo>}
          {!readOnly && onFork && <HoverInfo content="从这里创建分支"><button
            type="button"
            className="flex size-[30px] items-center justify-center rounded-lg transition hover:bg-hover-bg hover:text-text-base"
            onClick={() => onFork()}
            aria-label="从这里创建分支"
          >
            <GitBranch size={16} />
          </button></HoverInfo>}
          {feedbackRunId && <DropdownMenu modal={false}>
            <DropdownMenuTrigger asChild>
              <button type="button" className="flex size-[30px] items-center justify-center rounded-lg hover:bg-hover-bg"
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
