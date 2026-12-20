import { Archive, CheckCircle2, Download, ExternalLink, MonitorCog, Package, type LucideIcon } from "lucide-react";
import { type ReactNode } from "react";
import { Button } from "../shadcn/arc/button";
import { Switch } from "../shadcn/arc/switch";
import { WorkspaceToolsSettings } from "./WorkspaceToolsSettings";

type Props = {
  onOpenResources?: () => void;
};

function Section({
  title,
  children,
}: {
  title: string;
  children: ReactNode;
}) {
  return (
    <section className="mb-10">
      <h2 className="mb-3 text-[15px] font-semibold text-text-base">{title}</h2>
      <div className="divide-y divide-border-theme border-y border-border-theme">{children}</div>
    </section>
  );
}

function Row({
  icon: Icon,
  title,
  status,
  children,
}: {
  icon: LucideIcon;
  title: string;
  status?: string;
  children: ReactNode;
}) {
  return (
    <div className="flex min-h-[62px] items-center gap-3 py-3">
      <Icon className="size-[18px] shrink-0 text-text-secondary" aria-hidden="true" />
      <div className="min-w-0 flex-1">
        <div className="text-sm font-medium text-text-base">{title}</div>
        {status && <div className="mt-0.5 text-xs text-text-secondary">{status}</div>}
      </div>
      <div className="flex shrink-0 items-center gap-2">{children}</div>
    </div>
  );
}

export function SystemManagementSettings({ onOpenResources }: Props) {
  return (
    <div className="w-full pb-16">
      <header className="mb-10 flex flex-wrap items-center justify-between gap-3">
        <h1 className="text-2xl font-semibold text-text-base">系统管理</h1>
        <span className="inline-flex items-center gap-1.5 rounded-full bg-green-500/10 px-2.5 py-1 text-xs font-medium text-green-600 dark:text-green-400">
          <CheckCircle2 className="size-3.5" aria-hidden="true" />
          运行正常
        </span>
      </header>

      <Section title="系统集成">
        <Row icon={MonitorCog} title="登录后启动" status="未配置">
          <Switch aria-label="登录后启动" checked={false} disabled />
        </Row>
        <Row icon={ExternalLink} title="命令行工具 PATH" status="未配置">
          <Switch aria-label="命令行工具 PATH" checked={false} disabled />
        </Row>
      </Section>

      <Section title="环境诊断">
        <WorkspaceToolsSettings compact onOpenResources={onOpenResources} />
      </Section>

      <Section title="资源维护">
        <Row icon={Package} title="按需下载资源">
          <Button variant="secondary" size="sm" onClick={onOpenResources} disabled={!onOpenResources}>
            <Download size={14} aria-hidden="true" />
            打开资源
          </Button>
        </Row>
      </Section>

      <Section title="备份与迁移">
        <Row icon={Archive} title="备份与恢复" status="即将支持">
          <Button variant="secondary" size="sm" disabled>
            选择备份
          </Button>
        </Row>
      </Section>
    </div>
  );
}
