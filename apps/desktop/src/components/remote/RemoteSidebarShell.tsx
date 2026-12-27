import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, Loader2, Server } from "lucide-react";
import { sshListConnections } from "../../api";
import { deferredPage } from "../DeferredPage";
import { Button } from "../shadcn/button";
import type { RemoteSidebarProps } from "./RemoteSidebar";

const Manager = deferredPage<React.ComponentProps<typeof import("./RemoteSidebar").RemoteConnectionManager>>(
  () => import("./RemoteSidebar").then(m => ({ default: m.RemoteConnectionManager })),
  "remote.selectConnection",
  () => <Loader2 role="status" className="mx-auto size-4 animate-spin text-text-secondary" />,
);

const SshForwardPanel = deferredPage<React.ComponentProps<typeof import("./SshForwardPanel").SshForwardPanel>>(
  () => import("./SshForwardPanel").then(m => ({ default: m.SshForwardPanel })), "remote.allConnections",
  () => <Loader2 role="status" className="mx-auto size-4 animate-spin text-text-secondary" />,
);

export function RemoteSidebar(props: RemoteSidebarProps) {
  const { t } = useTranslation();
  const { selected, connectRequestId } = props;
  const [managerOpen, setManagerOpen] = useState(false);
  const [connectingId, setConnectingId] = useState<string | null>(null);
  const [started, setStarted] = useState(false);

  // Keep the confirmation flow alive after the caller consumes a connect request.
  useEffect(() => { if (connectRequestId) setStarted(true); }, [connectRequestId]);

  return (
    <aside className="remote-sidebar flex h-full w-full min-w-0 flex-col bg-sidebar-bg no-select pb-2">
      <h2 className="flex h-10 shrink-0 items-center mx-[22px] mt-3.5 mb-2 text-[17px] font-semibold text-text-base">{t("sidebar.remote")}</h2>
      <div className="px-3 pb-2">
        <Button variant="ghost"
          type="button"
          aria-haspopup="dialog"
          aria-expanded={managerOpen}
          onPointerEnter={() => void Manager.preload().catch(() => {})}
          onClick={() => {
            setStarted(true);
            void sshListConnections().catch(() => {});
            setManagerOpen(true);
          }}
          className="flex h-[42px] w-full items-center gap-2.5 rounded-xl px-2.5 py-0 text-sm font-medium text-text-base transition-colors hover:bg-hover-bg"
        >
          <Server size={16} strokeWidth={1.8} className="shrink-0 text-text-secondary" aria-hidden="true" />
          <span className="min-w-0 flex-1 truncate text-left">
            {selected ? selected.name : t("remote.selectConnection")}
          </span>
          {connectingId !== null ? (
            <Loader2 size={14} strokeWidth={1.8} className="shrink-0 animate-spin text-text-secondary" aria-hidden="true" />
          ) : (
            <ChevronDown size={14} strokeWidth={1.8} className="shrink-0 text-text-secondary" aria-hidden="true" />
          )}
        </Button>
      </div>

      {(started || connectRequestId) && <Manager {...props} managerOpen={managerOpen} setManagerOpen={setManagerOpen}
        connectingId={connectingId} setConnectingId={setConnectingId} />}
      {selected?.status === "connected" && (
        <div className="min-h-0 flex-1 overflow-y-auto px-3 pb-2 [scrollbar-width:none]">
          <SshForwardPanel key={selected.id} connectionId={selected.id} />
        </div>
      )}
    </aside>
  );
}
