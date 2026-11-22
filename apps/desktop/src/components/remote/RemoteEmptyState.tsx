import { Server } from "lucide-react";
import { useTranslation } from "react-i18next";

export function RemoteEmptyState() {
  const { t } = useTranslation();
  return (
    <div className="flex h-full w-full flex-col items-center justify-center px-8">
      <Server className="mb-4 h-10 w-10 text-gray-300" />
      <div className="mb-1.5 text-[15px] font-medium text-text-base">
        {t("remote.emptyTitle")}
      </div>
      <div className="text-center text-[13px] text-text-secondary">
        {t("remote.emptyDesc")}
      </div>
    </div>
  );
}

export function RemoteSidebarFallback() {
  const { t } = useTranslation();
  return (
    <aside className="flex h-full w-full flex-col overflow-hidden bg-sidebar-bg">
      <div className="flex h-12 shrink-0 items-center border-b border-border-theme px-4">
        <span className="truncate text-[13px] font-medium text-text-base">
          {t("remote.selectConnection")}
        </span>
      </div>
      <div className="flex min-h-0 flex-1 items-center justify-center px-4 text-center text-[12px] text-text-secondary">
        {t("remote.emptyTitle")}
      </div>
    </aside>
  );
}
