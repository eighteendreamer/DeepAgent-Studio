import { FontAwesomeIcon } from "@fortawesome/react-fontawesome";
import { useCallback, useContext, useEffect, useRef, useState } from "react";

import { useTranslation } from "react-i18next";
import {
  ARCHIVE_CHANGED_EVENT,
  deleteAllArchivedConversations,
  deleteArchivedConversation,
  listArchivedConversations,
  unarchiveConversation,
} from "../../api";
import type { ArchivedConversation } from "../../types";
import { message } from "../message";
import { Button } from "../shadcn/button";
import { VirtualList, type VirtualListPosition } from "../ui/VirtualList";
import { SurfaceVisibility } from "../ui/SurfaceVisibility";

const archiveDate = new Intl.DateTimeFormat("zh-CN", {
  year: "numeric",
  month: "long",
  day: "numeric",
  hour: "2-digit",
  minute: "2-digit",
});
function formatArchiveDate(timestamp: number): string {
  return timestamp ? archiveDate.format(new Date(timestamp)) : "";
}
const archiveKey = (chat: ArchivedConversation) => chat.session_id;

export function ArchiveSettings() {
  const { t } = useTranslation();
  const visible = useContext(SurfaceVisibility);
  const [archives, setArchives] = useState<ArchivedConversation[]>([]);

  const [scrollContainer, setScrollContainer] = useState<HTMLElement | null>(null);
  const position = useRef<VirtualListPosition>({ filter: "", top: 0, width: 0, heights: new Map() });
  const attach = useCallback((node: HTMLDivElement | null) => {
    setScrollContainer(node?.closest<HTMLElement>("[data-settings-viewport]") ?? null);
  }, []);

  useEffect(() => {
    if (!visible) return;
    let request = 0;
    const reload = () => {
      const current = ++request;
      listArchivedConversations().then(value => {
        if (current === request) setArchives(value);
      }).catch(() => {
        if (current !== request) return;
        message.error(t("settings.archive.loadFailed"));
      });
    };
    const handleVisibilityChange = () => {
      if (document.visibilityState === "visible") reload();
    };
    reload();
    window.addEventListener(ARCHIVE_CHANGED_EVENT, reload);
    window.addEventListener("focus", reload);
    document.addEventListener("visibilitychange", handleVisibilityChange);
    return () => {
      request++;
      window.removeEventListener(ARCHIVE_CHANGED_EVENT, reload);
      window.removeEventListener("focus", reload);
      document.removeEventListener("visibilitychange", handleVisibilityChange);
    };
  }, [t, visible]);

  const handleUnarchive = (sessionId: string) => {
    unarchiveConversation(sessionId)
      .then(() => {
        setArchives((prev) => prev.filter((a) => a.session_id !== sessionId));
        message.success(t("settings.archive.chatUnarchived"));
      })
      .catch(() => message.error(t("settings.archive.actionFailed")));
  };

  const handleDelete = (sessionId: string) => {
    deleteArchivedConversation(sessionId)
      .then(() => {
        message.success(t("settings.archive.archiveDeleted"));
      })
      .catch(() => message.error(t("settings.archive.actionFailed")));
  };

  const handleDeleteAll = () => {
    deleteAllArchivedConversations()
      .then(() => {
        message.success(t("settings.archive.archiveCleared"));
      })
      .catch(() => message.error(t("settings.archive.actionFailed")));
  };

  return (
      <div ref={attach} className="pb-20 relative">
        <div className="mb-10 max-w-[700px] flex items-end justify-between">
          <h1 className="text-2xl font-semibold text-text-base mb-1">{t("settings.archive.title")}</h1>
          {archives.some((archive) => archive.deleted_at === null) && (
            <Button variant="destructive" size="sm"
              className="px-3 py-1.5 bg-red-100 hover:bg-red-200 text-red-600 rounded-full text-[12px] font-medium transition-colors"
              onClick={handleDeleteAll}
            >
              {t("settings.archive.deleteAll")}
            </Button>
          )}
        </div>

        <div className="max-w-[700px]">
          {archives.length > 0 ? (
            <VirtualList items={archives} itemKey={archiveKey} estimatedHeight={96} itemHeight={96}
              position={position.current} scrollContainer={scrollContainer} label={t("settings.archive.title")} empty={null}
              renderItem={(chat) => (
                <div className="h-24 pb-3">
                <div data-archive-id={chat.session_id} className="h-full min-w-0 gap-3 border border-border-theme rounded-xl p-4 flex items-center justify-between bg-white shadow-[0_1px_2px_rgb(0,0,0,0.02)]">
                  <div className="min-w-0">
                    <div className="truncate text-[14px] font-medium text-text-base mb-0.5">
                      {chat.title || t("settings.archive.untitled")}
                    </div>
                    <div className="truncate text-[12px] text-text-secondary">
                      {formatArchiveDate(chat.deleted_at ?? chat.archived_at)} • {chat.project || t("settings.archive.unknownProject")}
                    </div>
                  </div>
                  <div className="flex shrink-0 items-center space-x-4">
                    {chat.deleted_at === null && (
                      <Button variant="ghost" size="icon" aria-label="删除归档"
                        className="text-gray-400 hover:text-red-500 transition-colors"
                        onClick={() => handleDelete(chat.session_id)}
                      >
                        <FontAwesomeIcon icon={["far", "trash-can"]} className="text-[14px]" />
                      </Button>
                    )}
                    <Button variant="ghost" size="sm"
                      className="px-4 py-1.5 bg-black/5 hover:bg-black/5 rounded-full text-[12px] font-medium text-text-base transition-colors"
                      onClick={() => handleUnarchive(chat.session_id)}
                    >
                      {t("settings.archive.unarchive")}
                    </Button>
                  </div>
                </div>
                </div>
              )} />
          ) : (
            <div className="border border-border-theme rounded-xl p-4 bg-white shadow-[0_1px_2px_rgb(0,0,0,0.02)] flex justify-start items-center h-[60px]">
              <span className="text-[13px] text-text-secondary">{t("settings.archive.noArchivedChats")}</span>
            </div>
          )}
        </div>
      </div>
  );
}
