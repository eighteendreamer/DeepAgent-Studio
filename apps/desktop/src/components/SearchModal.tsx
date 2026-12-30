import { useEffect, useMemo, useRef, useState } from "react";
import { MessageSquare } from "lucide-react";
import "./SessionSearch.css";
import { useTranslation } from "react-i18next";
import { searchSessions } from "../api";
import { CHAT_SHORTCUT_IDS } from "../keyboardShortcutDefaults";
import { useAppKeyboardShortcuts, useKeyboardBindings } from "../keyboardShortcuts";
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
  const [active, setActive] = useState(0);
  const list = useRef<HTMLDivElement>(null);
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
              if (result.complete) message.success(t("searchModal.validationComplete"));
              else message.warning(t("searchModal.validationIncomplete", { count: result.unavailable.length }));
            }
          }
        })
        .catch(() => {
          // Parser/SQLite errors may contain paths or transcript excerpts.
          // Do not dump them into the browser console or user-facing status.
          if (!cancelled) {
            setSearchError(true);
            if (validateAll) message.error(t("searchModal.validationFailed"));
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

  const { label } = useKeyboardBindings();
  useAppKeyboardShortcuts(Object.fromEntries(CHAT_SHORTCUT_IDS.map((id, index) => [id, () => {
    if (results[index]) handleSelect(results[index].session.id);
  }])), isOpen, "modal");

  useEffect(() => {
    if (!isOpen) { setActive(0); setQuery(""); setAuditQuery(null); }
  }, [isOpen]);

  const handleSelect = (id: string) => {
    onSelectSession(id);
    onClose();
  };

  const selected = Math.min(active, Math.max(0, results.length - 1));
  useEffect(() => {
    list.current?.querySelector<HTMLElement>('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
  }, [selected]);

  if (!isOpen) return null;

  return (
    <CommandPalette open={isOpen} onClose={onClose} query={query} onQueryChange={next => {
      setQuery(next); setAuditQuery(null); setActive(0);
    }}
      onKeyDown={event => {
        if (!results.length || event.nativeEvent.isComposing) return;
        if (event.key === "ArrowDown" || event.key === "ArrowUp") {
          event.preventDefault();
          setActive((selected + (event.key === "ArrowDown" ? 1 : -1) + results.length) % results.length);
        } else if (event.key === "Enter") {
          event.preventDefault();
          handleSelect(results[selected].session.id);
        }
      }}
      placeholder={t("searchModal.searchChats")} footer={
        <div className="flex items-center gap-5 text-[13px] leading-[18px] text-text-secondary">
          <span>{t("searchModal.selectHint")}</span>
          {query.trim() && <HoverInfo content={t("searchModal.validateVisibleHint")}>
            <Button variant="ghost" size="sm" className="h-6 px-1.5" disabled={loading}
              onClick={() => {
                reportCache.current.clear();
                setAuditQuery(query.trim()); setRetry(value => value + 1);
              }}>
              {auditQuery === query.trim() && loading ? t("searchModal.validating") : t("searchModal.validateHistory")}
            </Button>
          </HoverInfo>}
          <span>{t("searchModal.openCloseHint")}</span>
        </div>
      }>
        <div>
          {(loading || searchError || report?.complete === false) && (
            <div role="status" aria-live="polite" className="px-2 py-1.5 text-[12px] text-text-secondary">
              {loading ? auditQuery === query.trim() ? t("searchModal.validatingHistory") : t("searchModal.searching")
                : searchError ? t("searchModal.failed")
                : t("searchModal.incomplete", {
                    count: report?.unavailable.length ?? 0,
                  })}
              {!loading && (
                <Button variant="ghost" size="sm" className="ml-1 h-6 px-1.5"
                  onClick={() => {
                    reportCache.current.delete(query.trim());
                    setRetry((value) => value + 1);
                  }}>
                  {t("searchModal.retry")}
                </Button>
              )}
            </div>
          )}
          <div className="mb-5 text-[13px] leading-[18px] text-text-secondary">{t("searchModal.recentChats")}</div>
          <div ref={list} data-session-results role="listbox" aria-label={t("searchModal.searchChats")} className="flex flex-col gap-1">
            {results.map((result, i) => (
              <ListItem
                key={`${result.session.id}:${result.sequence ?? "title"}`}
                role="option"
                aria-selected={selected === i}
                selected={selected === i}
                onPointerMove={() => setActive(i)}
                className="group min-h-11 cursor-pointer gap-2.5 rounded-xl px-2.5 py-2"
                onClick={() => handleSelect(result.session.id)}
              >
                <MessageSquare size={16} strokeWidth={1.8} aria-hidden className="shrink-0 text-text-secondary" />
                <div className="min-w-0 pr-3 flex-1">
                  <div className="text-sm text-text-base truncate">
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
                  {label(CHAT_SHORTCUT_IDS[i]) && (
                    <span className="min-w-[38px] rounded-md bg-ui-tint px-[7px] py-[3px] text-center font-sans text-xs leading-4 text-text-secondary">
                      {label(CHAT_SHORTCUT_IDS[i])}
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
