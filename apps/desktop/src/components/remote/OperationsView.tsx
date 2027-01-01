import { useState } from "react";
import {
  Activity,
  Container,
  Globe,
  Network,
  PanelRightOpen,
  ShieldCheck,
  Server,
  type LucideIcon,
} from "lucide-react";
import type { SshConnection } from "../../api";
import { RemoteEmptyState } from "./RemoteEmptyState";
import { RemoteView } from "./RemoteView";

type OperationsTab = "servers" | "docker" | "website" | "certificates" | "monitoring" | "tunneling";

const OPERATIONS_TABS: { id: OperationsTab; label: string; icon: LucideIcon }[] = [
  { id: "servers", label: "服务器", icon: Server },
  { id: "docker", label: "Docker", icon: Container },
  { id: "website", label: "网站部署", icon: Globe },
  { id: "certificates", label: "SSL 证书", icon: ShieldCheck },
  { id: "monitoring", label: "网页监控", icon: Activity },
  { id: "tunneling", label: "内网穿透", icon: Network },
];

const TAB_COPY: Record<Exclude<OperationsTab, "servers">, { title: string; description: string; action: string }> = {
  docker: { title: "Docker", description: "管理 Docker 连接与容器环境", action: "新建连接" },
  website: { title: "网站部署", description: "双击左侧连接，管理站点配置和项目发布", action: "新建站点" },
  certificates: { title: "SSL 证书", description: "集中查看和配置站点证书", action: "新建证书" },
  monitoring: { title: "网页监控", description: "查看网站可用性与运行状态", action: "新建监控" },
  tunneling: { title: "内网穿透", description: "配置内网服务的访问通道", action: "新建隧道" },
};

export function OperationsView({
  connection,
  onCloseConnection,
}: {
  connection?: SshConnection | null;
  onCloseConnection: () => void;
}) {
  const [activeTab, setActiveTab] = useState<OperationsTab>("servers");
  const [chatOpen, setChatOpen] = useState(true);

  return (
    <div className="flex h-full min-h-0 w-full min-w-0 flex-col overflow-hidden bg-bg-base">
      <nav
        className="flex h-[44px] shrink-0 items-center gap-0.5 overflow-x-auto border-b border-border-theme px-3"
        aria-label="运维功能"
      >
        {OPERATIONS_TABS.map((tab) => {
          const active = activeTab === tab.id;
          return (
            <button
              key={tab.id}
              type="button"
              aria-current={active ? "page" : undefined}
              onClick={() => setActiveTab(tab.id)}
              className={`relative flex h-8 shrink-0 items-center gap-1.5 rounded-md px-2 text-[13px] transition-colors ${
                active
                  ? "font-semibold text-text-base"
                  : "text-text-secondary hover:bg-hover-bg hover:text-text-base"
              }`}
            >
              <tab.icon className="size-[15px]" strokeWidth={1.8} aria-hidden="true" />
              {tab.label}
              {active && <span className="absolute inset-x-2 -bottom-[6px] h-0.5 rounded-full bg-text-base" />}
            </button>
          );
        })}
        <button
          type="button"
          aria-label={chatOpen ? "收起远程聊天" : "打开远程聊天"}
          aria-expanded={chatOpen}
          aria-controls="remote-assistant"
          onClick={() => setChatOpen((open) => !open)}
          className="ml-auto flex size-8 shrink-0 items-center justify-center rounded-lg text-text-secondary transition-colors hover:bg-hover-bg hover:text-text-base"
        >
          <PanelRightOpen className="size-4" strokeWidth={1.8} aria-hidden="true" />
        </button>
      </nav>

      <div className="min-h-0 flex-1">
        {activeTab === "servers" ? (
          connection?.status === "connected" ? (
            <RemoteView
              connection={connection}
              chatOpen={chatOpen}
              onChatOpenChange={setChatOpen}
              onCloseConnection={onCloseConnection}
            />
          ) : <RemoteEmptyState connection={connection} />
        ) : (
          <OperationsPlaceholder tab={activeTab} />
        )}
      </div>
    </div>
  );
}

function OperationsPlaceholder({ tab }: { tab: Exclude<OperationsTab, "servers"> }) {
  const copy = TAB_COPY[tab];
  return (
    <section className="flex h-full flex-col items-center justify-center px-8 text-center">
      <div className="mb-5 flex size-16 items-center justify-center rounded-2xl bg-ui-tint-strong text-text-secondary">
        {tab === "docker" && <Container className="size-7" strokeWidth={1.6} />}
        {tab === "website" && <Globe className="size-7" strokeWidth={1.6} />}
        {tab === "certificates" && <ShieldCheck className="size-7" strokeWidth={1.6} />}
        {tab === "monitoring" && <Activity className="size-7" strokeWidth={1.6} />}
        {tab === "tunneling" && <Network className="size-7" strokeWidth={1.6} />}
      </div>
      <h2 className="text-xl font-semibold text-text-base">{copy.title}</h2>
      <p className="mt-2 max-w-md text-sm leading-6 text-text-secondary">{copy.description}</p>
      <button
        type="button"
        className="mt-6 rounded-xl bg-text-base px-4 py-2 text-sm font-medium text-bg-base transition-opacity hover:opacity-85"
        onClick={() => undefined}
      >
        {copy.action}
      </button>
    </section>
  );
}
