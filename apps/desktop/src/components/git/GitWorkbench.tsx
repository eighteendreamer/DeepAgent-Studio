import { GitBranch, GitCommitHorizontal, GitMerge, Link, ListChecks, Upload, X, type LucideIcon } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { GitChanges, GitProjectStatus } from "../../types";
import { GitChangesPanel } from "./GitChangesPanel";
import { GitLogView } from "./GitLogView";
import { GitProjectsPanel } from "./GitProjectsPanel";
import { GitPushPanel } from "./GitPushPanel";
import { GitIntegrationPanel } from "./GitIntegrationPanel";
import { GitConnectionSettings } from "../settings/GitConnectionSettings";
import { Button } from "../shadcn/button";
import { HoverInfo } from "../ui/HoverInfo";
import { Panel } from "../ui/Panel";

interface Props {
  projectPath: string;
  status: GitProjectStatus | null;
  changes: GitChanges | null;
  loading?: boolean;
  onRefresh?: () => Promise<void> | void;
  onClose?: () => void;
}

type Tab = "changes" | "branches" | "push" | "log" | "delivery" | "connection";

export function FloatingGitWorkbench(props: Props) {
  const { t } = useTranslation();
  return <Panel menu={false} role="region" aria-label={t("git.workbench")} className="absolute inset-0 z-[60] overflow-hidden bg-bg-base motion-safe:animate-[view-frame-in_150ms_ease-out]">
    <GitWorkbench {...props} />
  </Panel>;
}

export function GitWorkbench({ projectPath, status, changes, loading = false, onRefresh, onClose }: Props) {
  const { t } = useTranslation();
  const [tab, setTab] = useState<Tab>("changes");
  const [visitedTabs, setVisitedTabs] = useState<Set<Tab>>(() => new Set(["changes"]));

  const selectTab = (next: Tab) => {
    setTab(next);
    setVisitedTabs((current) => new Set(current).add(next));
  };

  return (
    <div className="flex h-full min-h-0 flex-col bg-bg-base px-[clamp(12px,2vw,28px)] pb-6">
      <div className="mb-[18px] flex min-h-[79px] shrink-0 flex-wrap items-center justify-between gap-3 border-b border-border-theme pb-[18px] pt-3">
        <div className="flex min-w-0 items-center gap-2.5">
          <GitBranch aria-hidden size={19} className="shrink-0 text-text-secondary" />
          <h1 className="text-xl font-bold leading-7">{t("git.title")}</h1>
          <span aria-hidden="true" className="text-text-secondary">/</span>
          <HoverInfo content={projectPath}>
            <span className="min-w-0 max-w-[18ch] truncate text-base font-medium">
              {projectPath.split(/[\\/]/).filter(Boolean).pop() ?? projectPath}
            </span>
          </HoverInfo>
          <span className="flex h-[26px] min-w-0 items-center gap-1.5 rounded-lg bg-ui-tint px-2 text-[13px] font-medium">
            <GitBranch aria-hidden size={14} className="shrink-0 text-text-secondary" />
            <HoverInfo content={status?.current_branch}>
              <span className="max-w-[20ch] truncate">
                {status?.current_branch ?? t("git.detachedHead")}
              </span>
            </HoverInfo>
          </span>
        </div>
        <div className="flex max-w-full items-center gap-3.5">
          <div className="flex min-w-0 flex-wrap items-center gap-0.5 rounded-xl bg-ui-tint p-1 sm:flex-nowrap sm:overflow-x-auto">
          <TabButton active={tab === "changes"} onClick={() => selectTab("changes")} icon={ListChecks} label={t("git.tabs.changes")} />
          <TabButton active={tab === "branches"} onClick={() => selectTab("branches")} icon={GitBranch} label={t("git.tabs.branches")} />
          <TabButton active={tab === "push"} onClick={() => selectTab("push")} icon={Upload} label={t("git.tabs.push")} />
          <TabButton active={tab === "log"} onClick={() => selectTab("log")} icon={GitCommitHorizontal} label={t("git.tabs.log")} />
          <TabButton active={tab === "delivery"} onClick={() => selectTab("delivery")} icon={GitMerge} label={t("git.tabs.delivery")} />
          <TabButton active={tab === "connection"} onClick={() => selectTab("connection")} icon={Link} label={t("git.tabs.connection")} />
          </div>
          {onClose && (
            <Button variant="ghost" size="icon" className="rounded-[10px]"
              onClick={onClose}
              aria-label={t("git.close")}
            >
              <X aria-hidden size={17} />
            </Button>
          )}
        </div>
      </div>
      <div className="min-h-0 flex-1">
        {tab === "delivery" && <div className="h-full overflow-auto"><GitIntegrationPanel key={projectPath} path={projectPath} onRefresh={onRefresh} /></div>}
        {tab === "connection" && <div className="h-full overflow-auto"><GitConnectionSettings key={projectPath} path={projectPath} /></div>}
        <div className={tab === "changes" ? "h-full min-h-0" : "hidden h-full min-h-0"}>
          <GitChangesPanel projectPath={projectPath} changes={changes} loading={loading} onRefresh={onRefresh} />
        </div>
        <div className={tab === "branches" ? "h-full min-h-0" : "hidden h-full min-h-0"}>
          {visitedTabs.has("branches") ? <GitProjectsPanel activeProjectPath={projectPath} onRefresh={onRefresh} /> : null}
        </div>
        <div className={tab === "push" ? "h-full min-h-0" : "hidden h-full min-h-0"}>
          {visitedTabs.has("push") ? <GitPushPanel projectPath={projectPath} onRefresh={onRefresh} /> : null}
        </div>
        <div className={tab === "log" ? "h-full min-h-0" : "hidden h-full min-h-0"}>
          {visitedTabs.has("log") ? <GitLogView projectPath={projectPath} onRefresh={onRefresh} /> : null}
        </div>
      </div>
    </div>
  );
}

function TabButton({
  active,
  onClick,
  icon: Icon,
  label,
}: {
  active: boolean;
  onClick: () => void;
  icon: LucideIcon;
  label: string;
}) {
  return (
    <Button variant="ghost" size="sm"
      type="button"
      className={`inline-flex h-8 shrink-0 items-center rounded-[9px] px-2.5 sm:px-[15px] text-[13px] font-medium transition-colors ${
        active ? "bg-elevated-bg text-text-base shadow-sm" : "text-text-secondary hover:text-text-base"
      }`}
      aria-pressed={active}
      onClick={onClick}
    >
      <Icon aria-hidden size={14} className="sr-only" />
      {label}
    </Button>
  );
}
