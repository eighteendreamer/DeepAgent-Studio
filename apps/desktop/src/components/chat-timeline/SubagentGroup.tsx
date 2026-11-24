import { createContext, useContext } from "react";
import { ArrowRight, Bot, Check, CircleX, GitBranch, LoaderCircle, MinusCircle } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { SubagentSummary } from "../../types";
import { Button } from "../shadcn/button";
import { CollapseBlurPanel, CollapseChevron } from "./CollapseBlurPanel";
import { useProcessDetail } from "./ProcessDisclosureContext";
import { formatMs } from "./format";

export const SUBAGENT_GROUP_DETAIL = "subagent-collaboration";

export const SubagentWorkbenchContext = createContext<{
  open: (agent: SubagentSummary) => void;
  active?: SubagentSummary;
  settled: ReadonlyMap<string, SubagentSummary>;
} | null>(null);

const status = {
  running: { icon: LoaderCircle, label: "Running" },
  succeeded: { icon: Check, label: "Completed" },
  failed: { icon: CircleX, label: "Failed" },
  cancelled: { icon: MinusCircle, label: "Cancelled" },
};

export function SubagentStatus({ state }: { state: SubagentSummary["state"] }) {
  const { t } = useTranslation();
  const { icon: Icon, label } = status[state] ?? status.running;
  return (
    <span className={state === "running" ? "inline-flex shrink-0 items-center gap-1 text-[11px] text-primary" : "inline-flex shrink-0 items-center gap-1 text-[11px] text-text-secondary"}>
      <Icon size={12} aria-hidden="true" className={state === "running" ? "motion-safe:animate-spin" : undefined} />
      {t(`subagent.${state}`, { defaultValue: label })}
    </span>
  );
}

export function SubagentGroup({ agents }: { agents: SubagentSummary[] }) {
  const { t } = useTranslation();
  const workbench = useContext(SubagentWorkbenchContext);
  const [open, toggle] = useProcessDetail(SUBAGENT_GROUP_DETAIL, true);
  const displayAgents = agents.map((agent) => agent.state === "running"
    ? workbench?.settled.get(`${agent.parent_run_id}/${agent.id}`) ?? agent : agent);
  const finished = displayAgents.filter((agent) => agent.state !== "running").length;
  return (
    <div className="min-w-0" data-subagent-group>
      <Button variant="ghost" aria-expanded={open} onClick={toggle} className="group h-auto min-h-7 w-full justify-start gap-1.5 rounded-md px-1 py-0.5 text-left text-[13px] hover:bg-hover-bg">
        <GitBranch size={14} className="shrink-0" />{t("subagent.collaboration", { defaultValue: "Subagent collaboration" })}
        <CollapseChevron open={open} />
        <span className="ml-auto shrink-0 text-[11px] font-normal tabular-nums text-text-secondary">
          {t("subagent.progress", { finished, total: agents.length, defaultValue: "{{finished}}/{{total}} finished" })}
        </span>
      </Button>
      <CollapseBlurPanel open={open}>
        <div className="ml-2.5 border-l border-border-theme pl-2">
          {displayAgents.map((agent) => <SubagentRow key={agent.id} agent={agent} active={workbench?.active?.id === agent.id && workbench?.active?.parent_run_id === agent.parent_run_id} open={workbench?.open} />)}
        </div>
      </CollapseBlurPanel>
    </div>
  );
}

function SubagentRow({ agent, active, open }: { agent: SubagentSummary; active: boolean; open?: (agent: SubagentSummary) => void }) {
  const { t } = useTranslation();
  const [peek, togglePeek] = useProcessDetail(`subagent:${agent.id}`);
  const title = agent.description || agent.agent_type;
  const label = t("subagent.open", { title, defaultValue: "View {{title}} in the workbench" });
  return (
    <div className={active ? "min-w-0 rounded-md bg-hover-bg" : "min-w-0"}>
      <div className="flex min-w-0 items-center gap-0.5">
        <Button variant="ghost" data-subagent-id={agent.id} aria-label={label} title={label} aria-current={active ? "true" : undefined}
          disabled={!open} onClick={() => open?.(agent)} className="h-auto min-h-7 min-w-0 flex-1 justify-start gap-1.5 rounded-md px-1.5 py-0.5 text-left text-[13px] hover:bg-hover-bg">
          <Bot size={14} className="shrink-0" />
          <span className="min-w-0 flex-1 truncate text-text-base">{title}</span>
          <SubagentStatus state={agent.state} />
          {agent.duration_ms != null && <span className="max-sm:hidden shrink-0 text-[11px] font-normal tabular-nums">{formatMs(agent.duration_ms)}</span>}
          <ArrowRight size={12} className="shrink-0" aria-hidden="true" />
        </Button>
        <Button variant="ghost" size="icon" aria-label={t("subagent.summary", { title, defaultValue: "Summary for {{title}}" })} aria-expanded={peek} onClick={togglePeek}
          className="size-7 rounded-md hover:bg-hover-bg"><CollapseChevron open={peek} /></Button>
      </div>
      <CollapseBlurPanel open={peek}>
        <p className="ml-5 whitespace-pre-wrap break-words px-1.5 pb-1 text-[12px] text-text-secondary">
          {agent.summary?.trim() || t(`subagent.${agent.state}`, { defaultValue: (status[agent.state] ?? status.running).label })}
        </p>
      </CollapseBlurPanel>
    </div>
  );
}
