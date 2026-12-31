import { MessageSquare, Trash2 } from "lucide-react";
import { useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";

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

const archiveKey = (chat: ArchivedConversation) => chat.session_id;

export function ArchiveSettings() {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const archiveDate = useMemo(() => new Intl.DateTimeFormat(locale, {
    year: "numeric", month: "long", day: "numeric", hour: "2-digit", minute: "2-digit",
  }), [locale]);
  const formatArchiveDate = (timestamp: number) => timestamp ? archiveDate.format(timestamp) : "";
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

  const project = archives[0]?.project;
  const groupName = project && archives.every(chat => chat.project === project) ? project : t("settings.archive.title");

  return (
      <div ref={attach} className="pb-20 relative">
        <div className="preference-heading-row mb-5">
          <h1 className="text-2xl font-semibold text-text-base mb-1">{t("settings.archive.title")}</h1>
          {archives.some((archive) => archive.deleted_at === null) && (
            <Button variant="destructive" size="sm"
              className="preference-action" data-tone="danger"
              onClick={handleDeleteAll}
            >
              {t("settings.archive.deleteAll")}
            </Button>
          )}
        </div>

        {archives.length > 0 && <h2 className="preference-heading mb-3 truncate">{groupName} · {archives.length}</h2>}
        <div className="preference-card">
          {archives.length > 0 ? (
            <VirtualList items={archives} itemKey={archiveKey} estimatedHeight={73} itemHeight={73}
              position={position.current} scrollContainer={scrollContainer} label={t("settings.archive.title")} empty={null}
              renderItem={(chat) => (
                <div data-archive-id={chat.session_id} className="flex h-[73px] min-w-0 items-center gap-3.5 border-b border-border-theme">
                  <span className="grid size-10 shrink-0 place-items-center rounded-[14px] bg-hover-bg text-text-secondary"><MessageSquare size={18} aria-hidden /></span>
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-[15px] leading-[22px] font-medium text-text-base mb-1">
                      {chat.title || t("settings.archive.untitled")}
                    </div>
                    <div className="truncate text-[13px] leading-[18px] text-text-secondary">
                      {formatArchiveDate(chat.deleted_at ?? chat.archived_at)} • {chat.project || t("settings.archive.unknownProject")}
                    </div>
                  </div>
                  <div className="flex shrink-0 items-center space-x-4">
                    {chat.deleted_at === null && (
                      <Button variant="ghost" size="icon" aria-label={t("settings.archive.delete")}
                        className="text-gray-400 hover:text-red-500 transition-colors"
                        onClick={() => handleDelete(chat.session_id)}
                      >
                        <Trash2 size={16} aria-hidden />
                      </Button>
                    )}
                    <Button variant="ghost" size="sm"
                      className="preference-action"
                      onClick={() => handleUnarchive(chat.session_id)}
                    >
                      {t("settings.archive.unarchive")}
                    </Button>
                  </div>
                </div>
              )} />
          ) : (
            <div className="flex justify-start items-center h-[60px]">
              <span className="text-[13px] text-text-secondary">{t("settings.archive.noArchivedChats")}</span>
            </div>
          )}
        </div>
      </div>
  );
}
