import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import { ArrowLeft, AtSign, Check, ChevronRight, Globe, MessageSquare, Paperclip, Search, Terminal, type LucideIcon } from "lucide-react";
import { useTranslation } from "react-i18next";
import { searchSessions } from "../api";
import type { SessionSearchHit } from "../types";
import { MENU_LIST, MOTION } from "./ui/motion";
import { SpringSurface } from "./ui/SpringSurface";

export type ToolsPage = "root" | "mention" | "slash";
type Placement = "above" | "below";
type Action = {
  id: string;
  title: string;
  icon: LucideIcon;
  hint?: string;
  value?: string;
  child?: boolean;
  pressed?: boolean;
  disabled?: boolean;
  select: () => void;
};

type Props = {
  id: string;
  page: ToolsPage;
  query: string;
  placement: Placement;
  position: (side: Placement) => void;
  navigate: (page: ToolsPage | null) => void;
  search: (query: string) => void;
  matches: Action[];
  attachmentCount: number;
  limit: number;
  disabledTitle: string;
  upload: () => void;
  quote: (snippet: string) => void;
  web: boolean;
  webBlocked: boolean;
  toggleWeb: () => void;
  fileSearch: "idle" | "loading" | "error";
};

export function ComposerToolsMenu({ id, page, query, placement, position, navigate, search, matches,
  attachmentCount, limit, disabledTitle, upload, quote, web, webBlocked, toggleWeb, fileSearch }: Props) {
  const { t } = useTranslation();
  const panel = useRef<HTMLDivElement>(null);
  const backTarget = useRef<string | null>(null);
  const [history, setHistory] = useState<SessionSearchHit[]>([]);
  const [historyStatus, setHistoryStatus] = useState<"idle" | "loading" | "error">("idle");
  const term = page === "mention" ? query.trim() : "";

  // Keep browsing local history opt-in. The ordinary @ autocomplete only searches the project.
  useEffect(() => {
    setHistory([]);
    setHistoryStatus(term ? "loading" : "idle");
    if (!term) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      void searchSessions(term, undefined, 6).then(report => {
        if (cancelled) return;
        setHistory(report.results.filter(hit => hit.snippet.trim()));
        setHistoryStatus("idle");
      }).catch(() => { if (!cancelled) setHistoryStatus("error"); });
    }, 150);
    return () => { cancelled = true; window.clearTimeout(timer); };
  }, [term]);

  useLayoutEffect(() => {
    const menu = panel.current!;
    const surface = menu.closest<HTMLElement>("[data-message-composer-surface]")!;
    const frame = surface.closest<HTMLElement>(".composer-frame")!;
    const trigger = frame.querySelector<HTMLButtonElement>("[data-composer-tools-trigger]")!;
    const host = frame.closest<HTMLElement>("[data-menu-viewport]");
    const measure = () => {
      const rect = surface.getBoundingClientRect();
      const bounds = host?.getBoundingClientRect();
      const above = rect.top - Math.max(0, bounds?.top ?? 0) - 16;
      const below = Math.min(innerHeight, bounds?.bottom ?? innerHeight) - rect.bottom - 16;
      // Four actions, three 4px gaps and 8px of padding on both sides.
      const rootHeight = 4 * (frame.clientWidth >= 591 ? 36 : 52) + 3 * 4 + 16;
      const down = host ? below >= rootHeight || below >= above : above < 150 && below > above;
      position(down ? "below" : "above");
      menu.style.maxHeight = Math.max(0, Math.min(348, down ? below : above)) + "px";
    };
    const outside = (event: Event) => {
      if (!trigger.contains(event.target as Node) && !menu.contains(event.target as Node)) navigate(null);
    };
    measure();
    const resize = new ResizeObserver(measure);
    resize.observe(surface);
    if (host) resize.observe(host);
    window.addEventListener("resize", measure);
    document.addEventListener("scroll", measure, true);
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("focusin", outside);
    return () => {
      resize.disconnect();
      window.removeEventListener("resize", measure);
      document.removeEventListener("scroll", measure, true);
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("focusin", outside);
    };
  }, [navigate, position]);

  useLayoutEffect(() => {
    const menu = panel.current!;
    const focus = page === "root"
      ? backTarget.current && menu.querySelector<HTMLButtonElement>('[data-tool-action="' + backTarget.current + '"]')
      : menu.querySelector("input");
    (focus || menu).focus({ preventScroll: true });
    if (page !== "root") backTarget.current = page;
  }, [page]);

  const actions: Action[] = page === "root" ? [
    { id: "upload", icon: Paperclip, title: t("composer.addMenu.upload"),
      hint: attachmentCount >= limit ? disabledTitle : t("composer.addMenu.addFilesDesc"),
      value: attachmentCount + "/" + limit, disabled: attachmentCount >= limit, select: upload },
    { id: "mention", icon: AtSign, title: t("composer.addMenu.mention"), hint: t("composer.addMenu.mentionHint"),
      child: true, select: () => navigate("mention") },
    { id: "slash", icon: Terminal, title: t("composer.addMenu.slash"), hint: t("composer.addMenu.slashHint"),
      child: true, select: () => navigate("slash") },
    { id: "web", icon: Globe, title: t("composer.addMenu.web"),
      hint: t(webBlocked ? "composer.addMenu.slashFirst" : "composer.addMenu.webHint"),
      pressed: web, disabled: webBlocked, select: toggleWeb },
  ] : [...matches];
  if (term) {
    for (const hit of history) {
      actions.push({ id: "chat-" + hit.session.id + "-" + hit.sequence, icon: MessageSquare,
        title: hit.session.title || t("composer.addMenu.history"), hint: hit.snippet,
        select: () => quote(hit.snippet) });
    }
  }
  const loading = historyStatus === "loading" || fileSearch === "loading";
  const keyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229) return;
    const menu = event.currentTarget;
    const field = menu.querySelector("input");
    if (event.key === "Escape" || (field && event.target !== field && event.key === "ArrowLeft")) {
      event.preventDefault();
      event.stopPropagation();
      if (page === "root") {
        menu.closest(".composer-frame")?.querySelector<HTMLButtonElement>("[data-composer-tools-trigger]")?.focus({ preventScroll: true });
        navigate(null);
      } else navigate("root");
      return;
    }
    const rows = Array.from(menu.querySelectorAll<HTMLButtonElement>("[data-tool-action]:enabled"));
    const index = rows.indexOf(event.target as HTMLButtonElement);
    if (event.key === "Enter" && field && event.target === field) {
      event.preventDefault();
      if (!loading) rows[0]?.click();
    } else if (event.key === "ArrowRight" && rows[index]?.hasAttribute("aria-haspopup")) {
      event.preventDefault();
      rows[index].click();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const next = event.key === "ArrowDown" ? index + 1 : index - 1;
      if (field && (next === rows.length || next === -1)) field.focus();
      else (next < 0 ? rows[rows.length - 1] : rows[next] ?? rows[0])?.focus();
    }
  };

  return <SpringSurface ref={panel} id={id} role="dialog" aria-label={t("composer.addMenu.title")}
    data-composer-tools={page} data-state="open" tabIndex={-1} onKeyDown={keyDown}
    className={"absolute -inset-x-px z-50 flex flex-col overflow-hidden bg-elevated-bg p-2 text-text-base " +
      (placement === "below" ? "top-full mt-2" : "bottom-full mb-2")}>
    {page !== "root" && <div className="flex items-center gap-1 pb-1">
      <button type="button" className="grid size-8 shrink-0 place-items-center rounded-xl hover:bg-hover-bg"
        aria-label={t("composer.addMenu.back")} onClick={() => navigate("root")}><ArrowLeft size={16} /></button>
      <label className="studio-picker-search min-w-0 flex-1"><Search size={16} />
        <input value={query} aria-label={t("composer.addMenu." + page)} placeholder={t("composer.addMenu." + page + "Hint")}
          onChange={event => search(event.target.value)} />
      </label>
    </div>}
    <div key={page + query} className="custom-scrollbar min-h-0 overflow-y-auto overscroll-contain">
      {actions.map(({ id, title, icon: Icon, hint, value, child, pressed, disabled, select }) =>
        <button key={id} type="button" data-tool-action={id} onClick={select} disabled={disabled}
          aria-haspopup={child ? "dialog" : undefined} aria-pressed={pressed}
          className={`flex min-h-9 w-full items-center gap-2.5 rounded-xl px-2.5 py-2 text-left text-[13px] [&+button]:mt-1 disabled:opacity-50 ${MOTION.fast} ${MENU_LIST.choiceFeedback}`}>
          <Icon size={16} strokeWidth={1.8} className="shrink-0 text-text-secondary" />
          <span className="min-w-0 flex-1">
            <span className="block truncate font-medium">{title}</span>
            {hint && <span className={id.startsWith("chat-")
              ? "block whitespace-pre-wrap text-xs text-text-secondary [overflow-wrap:anywhere]"
              : "block truncate text-xs text-text-secondary"}>{hint}</span>}
          </span>
          {value && <span className="text-xs tabular-nums text-text-secondary">{value}</span>}
          {child && <ChevronRight size={16} className="shrink-0 text-text-secondary" />}
          {pressed && <Check size={16} className="shrink-0 text-primary" />}
        </button>)}
      <div role="status" className="px-2.5 text-xs leading-8 text-text-secondary">
        {fileSearch === "error" && <div>{t("composer.addMenu.fileFailed")}</div>}
        {historyStatus === "error" && <div>{t("composer.addMenu.historyFailed")}</div>}
        {loading ? t("composer.addMenu.loading") : !actions.length && fileSearch !== "error" && historyStatus !== "error" && t("composer.addMenu.empty")}
      </div>
    </div>
  </SpringSurface>;
}
