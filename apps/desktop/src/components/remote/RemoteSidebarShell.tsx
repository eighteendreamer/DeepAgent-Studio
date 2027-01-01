import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Loader2, Plus, Search, Server } from "lucide-react";
import { sshListConnections } from "../../api";
import { deferredPage } from "../DeferredPage";
import { Button } from "../shadcn/button";
import { Input } from "../shadcn/input";
import type { RemoteSidebarProps } from "./RemoteSidebar";

const Manager = deferredPage<React.ComponentProps<typeof import("./RemoteSidebar").RemoteConnectionManager>>(
  () => import("./RemoteSidebar").then(m => ({ default: m.RemoteConnectionManager })),
  "remote.selectConnection",
  () => <Loader2 role="status" className="mx-auto size-4 animate-spin text-text-secondary" />,
);

export function RemoteSidebar(props: RemoteSidebarProps) {
  const { t } = useTranslation();
  const { selected, connectRequestId } = props;
  const [managerOpen, setManagerOpen] = useState(false);
  const [connectingId, setConnectingId] = useState<string | null>(null);
  const [started, setStarted] = useState(false);
  const [managerMode, setManagerMode] = useState<"list" | "create">("list");
  const [connections, setConnections] = useState<Awaited<ReturnType<typeof sshListConnections>>>([]);
  const [search, setSearch] = useState("");

  const loadConnections = () => {
    void sshListConnections().then(setConnections).catch(() => setConnections([]));
  };

  // Keep the confirmation flow alive after the caller consumes a connect request.
  useEffect(() => {
    if (connectRequestId) setStarted(true);
  }, [connectRequestId]);
  useEffect(() => {
    loadConnections();
  }, []);
  useEffect(() => {
    if (started && !managerOpen) loadConnections();
  }, [managerOpen, started]);

  const visibleConnections = connections.filter((connection) => {
    const query = search.trim().toLocaleLowerCase();
    if (!query) return true;
    return `${connection.name} ${connection.username}@${connection.host}:${connection.port}`.toLocaleLowerCase().includes(query);
  });

  const openCreateConnection = () => {
    setStarted(true);
    setManagerMode("create");
    loadConnections();
    setManagerOpen(true);
  };

  return (
    <aside className="remote-sidebar flex h-full w-full min-w-0 flex-col bg-sidebar-bg no-select pb-2">
      <h2 className="flex h-10 shrink-0 items-center mx-[22px] mt-3.5 mb-2 text-[17px] font-semibold text-text-base">{t("sidebar.remote")}</h2>
      <div className="flex shrink-0 items-center gap-2 px-3 pb-3">
        <div className="relative min-w-0 flex-1">
          <Search className="pointer-events-none absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-text-secondary" aria-hidden="true" />
          <Input
            value={search}
            onChange={(event) => setSearch(event.target.value)}
            placeholder="搜索连接"
            aria-label="搜索连接"
            className="h-9 rounded-xl pl-8 text-[13px]"
          />
        </div>
        <Button
          type="button"
          aria-haspopup="dialog"
          aria-expanded={managerOpen}
          onPointerEnter={() => void Manager.preload().catch(() => {})}
          onClick={openCreateConnection}
          className="h-9 shrink-0 gap-1.5 rounded-xl px-3 text-[13px]"
        >
          <Plus className="size-4" aria-hidden="true" />
          新建
        </Button>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto px-3 pb-2 [scrollbar-width:none]">
        {visibleConnections.length > 0 ? (
          <div className="space-y-1">
            {visibleConnections.map((connection) => (
              <Button
                key={connection.id}
                type="button"
                variant="ghost"
                onClick={() => props.onSelect(connection)}
                className={`flex h-auto w-full items-center gap-2.5 rounded-xl px-2.5 py-2.5 text-left transition-colors hover:bg-hover-bg ${selected?.id === connection.id ? "bg-sidebar-highlight" : ""}`}
              >
                <Server className="size-4 shrink-0 text-text-secondary" aria-hidden="true" />
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-[13px] font-medium text-text-base">{connection.name}</span>
                  <span className="mt-0.5 block truncate text-[11px] text-text-secondary">{connection.username}@{connection.host}:{connection.port}</span>
                </span>
                <span className={`size-2 shrink-0 rounded-full ${connection.status === "connected" ? "bg-emerald-500" : connection.status === "error" ? "bg-red-400" : "bg-gray-300"}`} aria-label={connection.status} />
              </Button>
            ))}
          </div>
        ) : (
          <button
            type="button"
            onClick={openCreateConnection}
            className="mt-10 flex w-full flex-col items-center rounded-xl border border-dashed border-border-theme px-4 py-8 text-center transition-colors hover:bg-hover-bg"
          >
            <Server className="mb-3 size-7 text-text-secondary" strokeWidth={1.5} aria-hidden="true" />
            <span className="text-[13px] font-medium text-text-base">点击新建添加远程连接</span>
            <span className="mt-1 text-[11px] text-text-secondary">连接服务器后可在工作区继续操作</span>
          </button>
        )}
      </div>

      {(started || connectRequestId) && <Manager {...props} managerOpen={managerOpen} setManagerOpen={setManagerOpen}
        connectingId={connectingId} setConnectingId={setConnectingId} openMode={managerMode} />}
    </aside>
  );
}
