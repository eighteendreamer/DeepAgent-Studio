import { Loader2, Server } from "lucide-react";
import type { SshConnection } from "../../api";
import { useTranslation } from "react-i18next";

export function RemoteEmptyState({ connection }: { connection?: SshConnection | null }) {
  const { t } = useTranslation();
  const connecting = connection?.status === "connecting";
  return (
    <div className="flex h-full w-full flex-col items-center justify-center gap-3.5 px-8">
      {connecting ? <Loader2 className="size-[34px] animate-spin text-text-secondary" />
        : <Server className="size-[34px] text-text-secondary" />}
      <div className="text-center text-lg font-bold leading-7 text-text-base">
        {t(!connection ? "remote.emptyTitle" : connection.status === "error" ? "remote.connectFailed" : connecting ? "remote.connecting" : "remote.notConnected")}
      </div>
      <div className="text-center text-[13px] leading-[18px] text-text-secondary">
        {connection ? `${connection.username}@${connection.host}:${connection.port}` : t("remote.emptyDesc")}
      </div>
    </div>
  );
}
