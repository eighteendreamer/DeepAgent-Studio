import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { WorkingOrb } from "./WorkingOrb";
import { formatMs } from "./format";
import { progressLabel, type TurnActivity } from "./processDisclosure";
import { CollapseChevron } from "./CollapseBlurPanel";
import { Button } from "../shadcn/button";
import { RollingNumber } from "../arc/input/input";

export function WorkMetaRow({
  processing,
  totalMs,
  itemCount = 0,
  toolCount = 0,
  expanded,
  onToggle,
  activity,
  collapsible = true,
}: {
  processing: boolean;
  totalMs: number;
  itemCount?: number;
  toolCount?: number;
  expanded: boolean;
  onToggle: () => void;
  activity?: TurnActivity;
  collapsible?: boolean;
}) {
  const { t } = useTranslation();
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (!processing || activity?.startedAt === undefined) return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()),1000);
    return () => window.clearInterval(timer);
  },[processing,activity?.startedAt]);
  const elapsed = processing ? activity?.startedAt !== undefined ? Math.max(0,now-activity.startedAt) : 0 : totalMs;
  const seconds = Math.floor(elapsed / 1000);
  return (
    <Button
      variant="ghost"
      type="button"
      data-process-toggle
      aria-expanded={collapsible ? expanded : undefined}
      onClick={collapsible ? onToggle : undefined}
      className="group h-auto w-fit max-w-full justify-start gap-1.5 rounded-md px-0 py-0.5 text-left text-[14px] font-medium text-text-secondary hover:bg-transparent hover:text-text-base"
    >
      <span className="flex h-5 w-5 items-center justify-center">
        <WorkingOrb active={processing} />
      </span>
      <span role={processing ? "status" : undefined}>{processing ? progressLabel(activity?.progress) : t("chatTimeline.deepExplore")}</span>
      {!processing && itemCount > 0 && (
        <span className="text-xs font-normal text-text-secondary/80">
          · {toolCount > 0
            ? t("chatTimeline.itemAndToolCount", { itemCount, toolCount })
            : t("chatTimeline.itemCount", { count: itemCount })}
        </span>
      )}
      {processing && activity?.progress?.retry && <span className="truncate text-xs font-normal">{activity.progress.retry.reason}</span>}
      {processing && activity?.progress?.kind === "tool_arguments" && !!activity.progress.argumentChars &&
        <span className="text-xs font-normal tabular-nums">{t("chatTimeline.receivedChars", { count: activity.progress.argumentChars.toLocaleString() })}</span>}
      {(processing || elapsed > 0) && <span data-elapsed-time
        className="inline-flex min-w-[3ch] shrink-0 items-baseline text-[12px] font-normal tabular-nums text-text-secondary"
        aria-label={processing ? t("chatTimeline.seconds", { count: seconds }) : undefined}>
        {processing ? <span aria-hidden="true"><RollingNumber word={String(seconds)} fast />s</span> : formatMs(elapsed)}
      </span>}
      {collapsible && <CollapseChevron open={expanded} className="opacity-45 group-hover:opacity-80" />}
    </Button>
  );
}
