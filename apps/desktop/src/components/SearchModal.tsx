import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { searchSessions } from "../api";
import type { Project, SessionSearchReport, SessionSummary } from "../types";
import { Button } from "./shadcn/button";
import { ListItem } from "./ui/ListItem";
import { CommandPalette } from "./arc/command-palette/command-palette";
import { HoverInfo } from "./ui/HoverInfo";
import { message } from "./message";

interface Props {
  isOpen: boolean;
  onClose: () => void;
  sessions: SessionSummary[];
  projects: Project[];
  onSelectSession: (id: string) => void;
}

export function SearchModal({ isOpen, onClose, sessions, projects, onSelectSession }: Props) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [report, setReport] = useState<SessionSearchReport | null>(null);
  const [reportQuery, setReportQuery] = useState("");
  const [searchError, setSearchError] = useState(false);
  const [loading, setLoading] = useState(false);
  const [retry, setRetry] = useState(0);
  const [auditQuery, setAuditQuery] = useState<string | null>(null);
  const reportCache = useRef(new Map<string, SessionSearchReport>());

  useEffect(() => {
    if (!isOpen || !query.trim()) {
      setReport(null);
      setReportQuery("");
      setSearchError(false);
      setLoading(false);
      return;
    }
    const normalizedQuery = query.trim();
    const validateAll = auditQuery === normalizedQuery;
    const cached = validateAll ? undefined : reportCache.current.get(normalizedQuery);
    if (cached) {
      setReport(cached);
      setReportQuery(normalizedQuery.toLowerCase());
      setSearchError(false);
      setLoading(false);
      return;
    }
    setSearchError(false);
    setLoading(true);
    let cancelled = false;
    const timer = window.setTimeout(() => {
      void searchSessions(normalizedQuery, undefined, 30, validateAll)
        .then((result) => {
          if (!cancelled) {
            // A new audit may discover corruption outside the query's matches.
            // Discard other cached reports which predate this integrity result.
            if (validateAll) reportCache.current.clear();
            else reportCache.current.set(normalizedQuery, result);
            if (reportCache.current.size > 32) {
              const oldest = reportCache.current.keys().next().value;
              if (oldest) reportCache.current.delete(oldest);
            }
            setReport(result);
            setReportQuery(normalizedQuery.toLowerCase());
            if (validateAll) {
              if (result.complete) message.success("当前范围历史校验完成");
              else message.warning(`历史校验尚未全部通过：${result.unavailable.length} 个会话暂不可用或待校验`);
            }
          }
        })
        .catch(() => {
          // Parser/SQLite errors may contain paths or transcript excerpts.
          // Do not dump them into the browser console or user-facing status.
          if (!cancelled) {
            setSearchError(true);
            if (validateAll) message.error("历史校验失败，请重试");
          }
        })
        .finally(() => {
          if (!cancelled) setLoading(false);
        });
    }, 120);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [isOpen, query, retry, auditQuery]);

  const results = useMemo(() => {
    const projectNames = new Set(projects.map((project) => project.name));
    const q = query.trim().toLowerCase();
    const visibleSessions = sessions
      .filter((session) => {
        if (!session.title?.trim()) return false;
        if (session.project && !projectNames.has(session.project)) return false;
        return true;
      })
      .sort((a, b) => b.updated_at - a.updated_at);
    if (!q) {
      return visibleSessions.map((session) => ({ session, sequence: null, snippet: null }));
    }
    const titleMatches = visibleSessions
      .filter(
        (session) =>
          session.title?.toLowerCase().includes(q) || session.project?.toLowerCase().includes(q),
      )
      .map((session) => ({ session, sequence: null, snippet: null }));
    const seen = new Set(titleMatches.map((result) => `${result.session.id}:title`));
    const bodyMatches = (reportQuery === q ? report?.results ?? [] : [])
      .filter((hit) => !seen.has(`${hit.session.id}:${hit.sequence}`))
      .map((hit) => ({
        session: hit.session,
        sequence: hit.sequence,
        snippet: hit.snippet,
      }));
    return [...titleMatches, ...bodyMatches];
  }, [projects, query, report, reportQuery, sessions]);

  useEffect(() => {
    if (!isOpen) return;
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.ctrlKey && /^[1-9]$/.test(e.key)) {
        const index = Number(e.key) - 1;
        const result = results[index];
        if (result) {
          e.preventDefault();
          onSelectSession(result.session.id);
          onClose();
        }
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [isOpen, onClose, onSelectSession, results]);

  useEffect(() => {
    if (!isOpen) { setQuery(""); setAuditQuery(null); }
  }, [isOpen]);

  const handleSelect = (id: string) => {
    onSelectSession(id);
    onClose();
  };

  if (!isOpen) return null;

  return (
    <CommandPalette open={isOpen} onClose={onClose} query={query} onQueryChange={next => {
      setQuery(next); setAuditQuery(null);
    }}
      placeholder={t("searchModal.searchChats")} footer={
        <div className="flex items-center justify-between text-[11px] text-text-secondary">
          <span>↑↓ 选择</span>
          {query.trim() && <HoverInfo content="主动检查当前可见范围的历史文件；日常搜索只校验命中记录。">
            <Button variant="ghost" size="sm" className="h-6 px-1.5" disabled={loading}
              onClick={() => {
                reportCache.current.clear();
                setAuditQuery(query.trim()); setRetry(value => value + 1);
              }}>
              {auditQuery === query.trim() && loading ? "正在校验…" : "校验历史"}
            </Button>
          </HoverInfo>}
          <span>Enter 打开 · Esc 关闭</span>
        </div>
      }>
        <div>
          {(loading || searchError || report?.complete === false) && (
            <div role="status" aria-live="polite" className="px-2 py-1.5 text-[12px] text-text-secondary">
              {loading ? auditQuery === query.trim() ? "正在校验历史文件…" : t("searchModal.searching", "正在搜索正文…")
                : searchError ? t("searchModal.failed", "正文搜索失败；标题结果仍可用，请重试。")
                : t("searchModal.incomplete", {
                    count: report?.unavailable.length ?? 0,
                    defaultValue: "正文结果不完整：有 {{count}} 个会话暂不可搜索，请稍后重试。",
                  })}
              {!loading && (
                <Button variant="ghost" size="sm" className="ml-1 h-6 px-1.5"
                  onClick={() => {
                    reportCache.current.delete(query.trim());
                    setRetry((value) => value + 1);
                  }}>
                  {t("searchModal.retry", "重试")}
                </Button>
              )}
            </div>
          )}
          <div className="px-2 py-2 text-[11px] font-medium uppercase tracking-wide text-text-secondary">{t("searchModal.recentChats")}</div>
          <div className="flex flex-col gap-1">
            {results.map((result, i) => (
              <ListItem
                key={`${result.session.id}:${result.sequence ?? "title"}`}
                className="px-2 py-2 rounded-lg cursor-pointer group"
                onClick={() => handleSelect(result.session.id)}
              >
                <div className="min-w-0 pr-3 flex-1">
                  <div className="text-[13px] text-text-base truncate">
                    {result.session.title}
                  </div>
                  {result.snippet && (
                    <div className="mt-0.5 text-[11px] text-text-secondary line-clamp-2">
                      {result.snippet}
                    </div>
                  )}
                </div>
                <div className="flex items-center space-x-2 flex-shrink-0">
                  <span className="text-[11px] text-text-secondary truncate max-w-[88px]">
                    {result.session.project}
                  </span>
                  {i < 9 && (
                    <span className="text-[10px] text-gray-400 bg-gray-50 border border-gray-200 rounded px-1.5 py-0.5 font-sans min-w-[38px] text-center group-hover:bg-white transition-colors">
                      Ctrl+{i + 1}
                    </span>
                  )}
                </div>
              </ListItem>
            ))}
            {results.length === 0 && !loading && !searchError && report?.complete !== false && (
              <div className="px-3 py-12 text-center text-[13px] text-text-secondary">
                {t("sidebar.noChats")}
              </div>
            )}
          </div>
        </div>
    </CommandPalette>
  );
}
