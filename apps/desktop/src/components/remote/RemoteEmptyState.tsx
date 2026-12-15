import { Loader2, Server } from "lucide-react";
import type { SshConnection } from "../../api";
import { useTranslation } from "react-i18next";

export function RemoteEmptyState({ connection }: { connection?: SshConnection | null }) {
  const { t } = useTranslation();
  const connecting = connection?.status === "connecting";
  return (
    <div className="flex h-full w-full flex-col items-center justify-center px-8">
      {connecting ? <Loader2 className="mb-4 size-8 animate-spin text-text-secondary" />
        : <Server className="mb-4 size-10 text-text-secondary" />}
      <div className="mb-1.5 text-[15px] font-medium text-text-base">
        {t(!connection ? "remote.emptyTitle" : connection.status === "error" ? "remote.connectFailed" : connecting ? "remote.connecting" : "remote.notConnected")}
      </div>
      <div className="text-center text-[13px] text-text-secondary">
        {connection ? `${connection.username}@${connection.host}:${connection.port}` : t("remote.emptyDesc")}
      </div>
    </div>
  );
}
