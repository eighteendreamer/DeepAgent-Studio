import { HoverInfo } from "../ui/HoverInfo";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useAppKeyboardShortcuts } from "../../keyboardShortcuts";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useTranslation } from "react-i18next";
import { BROWSER_ACCESS_CHANGED_EVENT, BROWSER_SETTINGS_CHANGED_EVENT, getBrowserSettings, listPluginApps } from "../../api";
import { ArrowLeft, ArrowRight, Globe, RotateCw, SquarePen } from "lucide-react";
import { BrowserAnnotation } from "./BrowserAnnotation";
import type { PluginDefinition } from "./pluginTypes";

interface BrowserPluginProps {
  focusRequest?: number;
  initialUrl?: string;
  sessionId?: string | null;
  active?: boolean;
}

function normalizeUrl(input: string): string {
  const trimmed = input.trim();
  if (!trimmed) return "";
  if (/^https?:\/\//i.test(trimmed)) return trimmed;
  if (/^(?:localhost|127(?:\.\d+){3}|\[::1\])(?::\d+)?(?:[/?#]|$)/i.test(trimmed)) {
    return `http://${trimmed}`;
  }
  return `https://${trimmed}`;
}

function titleFromUrl(url: string): string {
  if (!url) return "";
  try {
    return new URL(normalizeUrl(url)).host;
  } catch {
    return url;
  }
}

export function BrowserPlugin({ initialUrl = "", sessionId, active = true, focusRequest }: BrowserPluginProps) {
  const address = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (!active || !focusRequest) return;
    const frame = requestAnimationFrame(() => {
      address.current?.focus();
      address.current?.select();
    });
    return () => cancelAnimationFrame(frame);
  }, [active, focusRequest]);
  const [url, setUrl] = useState(() => normalizeUrl(initialUrl));
  const [draftUrl, setDraftUrl] = useState(() => normalizeUrl(initialUrl));
  const [reloadKey, setReloadKey] = useState(0);
  const [editing, setEditing] = useState(false);
  const editingRef = useRef(false);
  const [full, setFull] = useState(true);
  const [capture, setCapture] = useState<{ image: string; stamp: string } | null>(null);
  const [canCapture, setCanCapture] = useState(false);
  const [selectionOnly, setSelectionOnly] = useState(false);
  const [history, setHistory] = useState({ back: false, forward: false });
  const [nativeError, setNativeError] = useState<string | null>(null);
  const [tabId, setTabId] = useState<string | null>(null);
  const { t } = useTranslation();
  const [enabled, setEnabled] = useState<boolean | null>(null);
  const [pluginDisabled, setPluginDisabled] = useState(false);
  const contentRef = useRef<HTMLDivElement>(null);
  const activeRef = useRef(active);
  activeRef.current = active;
  const visibilityRevision = useRef(0);
  const canUseNativeWebview = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
  const host = useMemo(() => titleFromUrl(url), [url]);
  useAppKeyboardShortcuts({
    reloadBrowserPage: () => navigate(true),
    forceReloadBrowserPage: () => navigate(true, true),
  }, active && enabled !== false && !capture, "tool");

  useEffect(() => {
    if (!canUseNativeWebview) return;
    let disposed = false;
    let generation = 0;
    const stops: (() => void)[] = [];
    async function refresh() {
      const request = ++generation;
      try {
        const [settings, apps] = await Promise.all([getBrowserSettings(), listPluginApps()]);
        if (!disposed && request === generation) {
          const available = apps.some(app => app.plugin_id === "browser@builtin" && app.component === "builtin:browser");
          setPluginDisabled(!available);
          setFull(settings.policy?.show_full_url ?? true);
          setCanCapture(settings.screenshots_enabled);
          setSelectionOnly(settings.policy?.selection_only ?? false);
          setCapture(null);
          setEnabled(settings.enabled && available);
        }
      } catch (error) {
        if (!disposed && request === generation) {
          setEnabled(null);
          setNativeError(String(error));
        }
      }
    }
    void Promise.all([BROWSER_SETTINGS_CHANGED_EVENT, BROWSER_ACCESS_CHANGED_EVENT].map(event =>
      listen(event, () => { void refresh(); }).then(stop => {
        if (disposed) stop(); else stops.push(stop);
      }),
    )).then(refresh).catch(error => { if (!disposed) setNativeError(String(error)); });
    return () => { disposed = true; stops.forEach(stop => stop()); };
  }, [canUseNativeWebview]);

  useEffect(() => {
    const next = normalizeUrl(initialUrl);
    setUrl(next);
    setDraftUrl(next);
    setTabId(null);
    setCapture(null);
    setHistory({ back: false, forward: false });
    if (!canUseNativeWebview || enabled !== true || !contentRef.current) return;
    const container = contentRef.current;
    let disposed = false;
    let label: string | null = null;
    let unlisten: (() => void) | undefined;
    let frame = 0;
    let request = 0;
    function locationChanged(value: string) {
      const nextUrl = value === "about:blank" ? "" : value;
      setUrl(nextUrl);
      if (!editingRef.current) setDraftUrl(nextUrl);
    }
    async function refreshHistory() {
      if (!label || disposed) return;
      const version = ++request;
      const state = await invoke<{back: boolean; forward: boolean; url: string}>("browser_tab_history", { id: label, action: "state" });
      if (disposed || request !== version || typeof state.url !== "string") return;
      setHistory({ back: state.back, forward: state.forward });
      locationChanged(state.url);
    }
    const bounds = () => {
      const { x, y, width, height } = container.getBoundingClientRect();
      return { x, y, width, height };
    };
    const sync = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        if (!disposed && label) {
          const rect = activeRef.current ? bounds() : { x: 0, y: 0, width: 0, height: 0 };
          void invoke("browser_tab_bounds", { id: label, bounds: rect }).catch(report);
        }
      });
    };
    function report(error: unknown) {
      if (!disposed) setNativeError(String(error));
    }
    const observer = new ResizeObserver(sync);
    observer.observe(container);
    window.addEventListener("resize", sync);
    void (async () => {
      setNativeError(null);
      unlisten = await listen<{ id: string; url: string }>("workspace-browser://location", ({ payload }) => {
        if (payload.id !== label) return;
        setCapture(null);
        locationChanged(payload.url);
        setNativeError(null);
        void refreshHistory().catch(report);
      });
      if (disposed) { unlisten(); return; }
      const initialBounds = activeRef.current ? bounds() : { x: 0, y: 0, width: 0, height: 0 };
      label = await invoke<string>("browser_tab_open", { sessionId: sessionId ?? null, url: next, bounds: initialBounds });
      if (disposed) { await invoke("browser_tab_close", { id: label }); return; }
      setTabId(label);
      sync();
      await refreshHistory();
    })().catch(report);
    // Same-document history updates do not always fire a WebView load event.
    const timer = typeof window.setInterval === "function" ? window.setInterval(() => {
      if (container.getBoundingClientRect().width && document.visibilityState === "visible") void refreshHistory().catch(report);
    }, 1200) : undefined;
    return () => {
      if (timer !== undefined) window.clearInterval(timer);
      disposed = true;
      observer.disconnect();
      window.removeEventListener("resize", sync);
      cancelAnimationFrame(frame);
      unlisten?.();
      if (label) void invoke("browser_tab_close", { id: label }).catch(error => {
        console.warn("Could not close workspace browser tab", error);
      });
    };
  }, [canUseNativeWebview, enabled, initialUrl, sessionId]);

  // The browser tab is retained while the sidebar is collapsed, but its
  // native Tauri WebView is outside the DOM tree and cannot be clipped by the
  // panel's CSS animation. Toggle native visibility before the panel moves.
  // Keep this separate from the tab lifetime effect so reopening does not
  // recreate the page or lose its history.
  useLayoutEffect(() => {
    if (!canUseNativeWebview || !tabId) return;
    const revision = ++visibilityRevision.current;
    void (async () => {
      await invoke("browser_tab_visibility", { id: tabId, visible: active });
      if (revision !== visibilityRevision.current || !active) return;
      const rect = contentRef.current?.getBoundingClientRect();
      if (!rect) return;
      await invoke("browser_tab_bounds", {
        id: tabId,
        bounds: { x: rect.x, y: rect.y, width: rect.width, height: rect.height },
      });
    })().catch(error => {
      if (revision === visibilityRevision.current) setNativeError(String(error));
    });
    return () => {
      visibilityRevision.current += 1;
    };
  }, [active, canUseNativeWebview, tabId]);

  async function annotate() {
    try {
      setNativeError(null);
      setCapture(await invoke("browser_annotation", { id: tabId, validate: null }));
    } catch (error) {
      setNativeError(String(error));
    }
  }
  const navigate = (reload = false, ignoreCache = false) => {
    const next = reload ? url : normalizeUrl(draftUrl);
    if (!next) return;
    setNativeError(null);
    if (canUseNativeWebview && tabId) {
      void invoke("browser_tab_navigate", { id: tabId, url: reload ? null : next, ignoreCache })
        .catch(error => setNativeError(String(error)));
    } else if (!canUseNativeWebview) {
      setDraftUrl(next);
      setUrl(next);
      if (reload) setReloadKey(key => key + 1);
    }
  };

  if (enabled === false) {
    return <div role="status" className="flex h-full items-center justify-center p-6 text-sm text-text-secondary">
      {t(pluginDisabled ? "settings.browser.pluginDisabled" : "settings.browser.disabled")}
    </div>;
  }

  return (
    <div className="flex h-full w-full flex-col gap-3 bg-bg-base px-4 py-3 [&_button_svg]:stroke-[1.8]">
      <div className={capture ? "hidden" : "flex h-10 shrink-0 items-center gap-1"}>
        <div className="flex items-center gap-1 text-text-secondary">
          {(["back", "forward"] as const).map(action => {
            const Icon = action === "back" ? ArrowLeft : ArrowRight;
            const label = t(`settings.browser.${action}`);
            return <HoverInfo key={action} content={label}><button type="button" aria-label={label}
              disabled={!tabId || !history[action]} className="ui-icon-button flex size-8 disabled:opacity-35"
              onClick={() => void invoke("browser_tab_history", { id: tabId, action }).catch(error => setNativeError(String(error)))}>
              <Icon className="h-4 w-4" aria-hidden="true" />
            </button></HoverInfo>;
          })}
          <HoverInfo content={t("settings.browser.reload")}><button
            type="button"
            disabled={!url} aria-label={t("settings.browser.reload")}
            className="ui-icon-button flex size-8 disabled:opacity-35"

            onClick={() => navigate(true)}
          >
            <RotateCw className="h-4 w-4" aria-hidden="true" />
          </button></HoverInfo>
        </div>
        <form
          className="min-w-0 flex-1"
          onSubmit={(event) => {
            event.preventDefault();
            navigate();
            event.currentTarget.querySelector("input")?.blur();
          }}
        >
          <input
            ref={address} data-browser-address
            value={editing ? draftUrl : full ? url : host}
            onFocus={event => {
              editingRef.current = true;
              setEditing(true);
              setDraftUrl(url);
              const input = event.currentTarget;
              requestAnimationFrame(() => { if (document.activeElement === input) input.select(); });
            }}
            onKeyDown={event => { if (event.key === "Escape") event.currentTarget.blur(); }}
            onChange={(event) => setDraftUrl(event.target.value)}
            onBlur={() => { editingRef.current = false; setEditing(false); }}
            className="h-10 w-full min-w-0 rounded-xl border border-border-theme bg-transparent px-3 py-1.5 text-[13px] text-text-base outline-none focus:border-text-secondary"
            placeholder={t("settings.browser.url")}
            spellCheck={false}
            aria-label={t("settings.browser.address")}
          />
        </form>
        {tabId&&sessionId&&url&&canCapture&&<HoverInfo content={t("settings.browser.annotate")}>
          <button aria-label={t("settings.browser.annotate")} className="ui-icon-button flex size-8 text-text-secondary" onClick={()=>void annotate()}><SquarePen size={16}/></button>
        </HoverInfo>}
      </div>
      {nativeError && <div role="alert" className="break-all px-3 py-2 text-xs text-destructive">{nativeError}</div>}

      {capture && tabId && sessionId && <BrowserAnnotation
        capture={capture} tabId={tabId} sessionId={sessionId} selectionOnly={selectionOnly}
        onClose={() => setCapture(null)} onError={setNativeError}
      />}
      <div ref={contentRef} className={capture?"hidden":"relative flex-1 overflow-hidden rounded-[20px] bg-elevated-bg"}>
        {!url ? (
          <div className="absolute inset-0 flex flex-col items-center justify-center px-6 text-center">
            <Globe className="mb-3 h-8 w-8 text-text-secondary" aria-hidden="true" />
            <div className="mb-1 text-[14px] font-medium text-text-base">{t("settings.browser.title")}</div>
          </div>
        ) : !canUseNativeWebview && (
          <iframe key={reloadKey} title="browser" src={url} className="h-full w-full border-0 bg-white" />
        )}
      </div>
    </div>
  );
}

export const browserPluginDefinition: PluginDefinition = {
  type: "browser",
  titleKey: "browser",
  descKey: "browserDesc",
  fallbackTitle: "Browser",
  fallbackDesc: "Open website",
  getTabTitle: ({ t }, options) =>
    options?.url
      ? titleFromUrl(options.url)
      : t?.("chatView.tools.browser", { defaultValue: "Browser" }) || "Browser",
  render: ({ tab }) => <BrowserPlugin initialUrl={tab.url} />,
};
