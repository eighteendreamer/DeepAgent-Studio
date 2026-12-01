import { WorkingOrb } from "./WorkingOrb";
import { formatMs } from "./format";
import { CollapseChevron } from "./CollapseBlurPanel";
import { Button } from "../shadcn/button";

export function WorkMetaRow({
  processing,
  totalMs,
  expanded,
  onToggle,
  activity,
  collapsible = true,
}: {
  processing: boolean;
  totalMs: number;
  expanded: boolean;
  onToggle: () => void;
  activity?: TurnActivity;
  collapsible?: boolean;
}) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (!processing || !activity?.startedAt) return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()),1000);
    return () => window.clearInterval(timer);
  },[processing,activity?.startedAt]);
  const elapsed = processing ? activity?.startedAt ? Math.max(0,now-activity.startedAt) : 0 : totalMs;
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
      <span role={processing ? "status" : undefined}>{processing ? progressLabel(activity?.progress) : "深度探索"}</span>
      {processing && activity?.progress?.kind === "tool_arguments" && !!activity.progress.argumentChars &&
        <span className="text-xs font-normal tabular-nums">已接收 {activity.progress.argumentChars.toLocaleString()} 字符</span>}
      {elapsed > 0 && <span className="text-[12px] font-normal text-text-secondary">{formatMs(elapsed)}</span>}
      {collapsible && <CollapseChevron open={expanded} className="opacity-45 group-hover:opacity-80" />}
    </Button>
  );
}
import { useEffect, useState } from "react";
import { progressLabel, type TurnActivity } from "./processDisclosure";
