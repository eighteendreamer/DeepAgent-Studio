import { HoverInfo } from "../ui/HoverInfo";
import { useEffect, useMemo, useRef, useState } from "react";
import { useAppKeyboardShortcuts } from "../../keyboardShortcuts";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useTranslation } from "react-i18next";
import { BROWSER_ACCESS_CHANGED_EVENT, BROWSER_SETTINGS_CHANGED_EVENT, getBrowserSettings, listPluginApps } from "../../api";
import { ArrowLeft, ArrowRight, Globe, RotateCw, SquarePen, X } from "lucide-react";
import type { PluginDefinition } from "./pluginTypes";

interface BrowserPluginProps {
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

export function BrowserPlugin({ initialUrl = "", sessionId, active = true }: BrowserPluginProps) {
  const [url, setUrl] = useState(() => normalizeUrl(initialUrl));
  const [draftUrl, setDraftUrl] = useState(() => normalizeUrl(initialUrl));
  const [reloadKey, setReloadKey] = useState(0);
  const [editing, setEditing] = useState(false);
  const editingRef = useRef(false);
  const [full, setFull] = useState(true);
  const [capture, setCapture] = useState<{image:string;stamp:string}|null>(null);
  const [selection, setSelection] = useState<number[]|null>(null);
  const [canCapture, setCanCapture] = useState(false);
  const [selectionOnly,setSelectionOnly] = useState(false);
  const picture = useRef<HTMLImageElement>(null);
  const [note,setNote] = useState("");
  const [history, setHistory] = useState({ back: false, forward: false });
  const [nativeError, setNativeError] = useState<string | null>(null);
  const [tabId, setTabId] = useState<string | null>(null);
  const { t } = useTranslation();
  const [enabled, setEnabled] = useState<boolean | null>(null);
  const [pluginDisabled, setPluginDisabled] = useState(false);
  const contentRef = useRef<HTMLDivElement>(null);
  const canUseNativeWebview = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
  const host = useMemo(() => titleFromUrl(url), [url]);
  useAppKeyboardShortcuts({
    reloadBrowserPage: () => navigate(true),
    forceReloadBrowserPage: () => navigate(true),
  }, active);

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
        if (!disposed && label) void invoke("browser_tab_bounds", { id: label, bounds: bounds() }).catch(report);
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
      label = await invoke<string>("browser_tab_open", { sessionId: sessionId ?? null, url: next, bounds: bounds() });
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

  const box = selection && [Math.min(selection[0],selection[2]), Math.min(selection[1],selection[3]),
    Math.abs(selection[0]-selection[2]), Math.abs(selection[1]-selection[3])];
  const region = box && box[2]>0.005 && box[3]>0.005 ? box : null;
  async function annotate() {
    try {
      setNote(""); setSelection(null);
      setCapture(await invoke("browser_annotation",{id:tabId,validate:null}));
    } catch(e){setNativeError(String(e))}
  }
  async function attach(){
    const img=picture.current;
    if(!img||!capture||!sessionId||!img.naturalWidth||((selectionOnly||selection)&&!region))return;
    try{
      const [x,y,w,h]=region??[0,0,1,1];
      const canvas=document.createElement("canvas");
      // Round both edges inward to keep adjacent pixels out of the attachment.
      const left = Math.ceil(img.naturalWidth * x);
      const top = Math.ceil(img.naturalHeight * y);
      canvas.width = Math.max(0, Math.floor(img.naturalWidth * (x + w)) - left);
      canvas.height = Math.max(0, Math.floor(img.naturalHeight * (y + h)) - top);
      if (!canvas.width || !canvas.height) return;
      const ctx=canvas.getContext("2d")!;
      ctx.drawImage(img,left,top,canvas.width,canvas.height,0,0,canvas.width,canvas.height);
      const blob=await new Promise<Blob|null>(resolve=>canvas.toBlob(resolve,"image/png"));
      if(!blob)return;
      await invoke("browser_annotation",{id:tabId,validate:capture.stamp});
      if (picture.current !== img) return;
      const file=new File([blob],"annotation.png",{type:"image/png"});
      if(window.dispatchEvent(new CustomEvent("deepagent:annotation",{cancelable:true,detail:{sessionId,file,note}}))) {
        throw new Error(t("settings.browser.noSession"));
      }
      setCapture(null);
    }catch(e){setNativeError(String(e));setCapture(null)}
  }
  const navigate = (reload = false) => {
    const next = reload ? url : normalizeUrl(draftUrl);
    if (!next) return;
    setNativeError(null);
    if (canUseNativeWebview && tabId) {
      void invoke("browser_tab_navigate", { id: tabId, url: reload ? null : next })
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
    <div className="w-full h-full flex flex-col bg-elevated-bg">
      <div className="flex items-center gap-2 px-2 py-2 border-b border-border-theme flex-shrink-0">
        <div className="flex items-center text-text-secondary">
          {(["back", "forward"] as const).map(action => {
            const Icon = action === "back" ? ArrowLeft : ArrowRight;
            const label = t(`settings.browser.${action}`);
            return <HoverInfo key={action} content={label}><button type="button" aria-label={label}
              disabled={!tabId || !history[action]} className="rounded-md p-1.5 hover:bg-ui-tint disabled:opacity-35"
              onClick={() => void invoke("browser_tab_history", { id: tabId, action }).catch(error => setNativeError(String(error)))}>
              <Icon className="h-4 w-4" aria-hidden="true" />
            </button></HoverInfo>;
          })}
          <HoverInfo content={t("settings.browser.reload")}><button
            type="button"
            disabled={!url} aria-label={t("settings.browser.reload")}
            className="rounded-md p-1.5 hover:bg-ui-tint disabled:opacity-35"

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
            data-browser-address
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
            className="w-full min-w-0 rounded-lg border border-border-theme bg-ui-tint px-3 py-1.5 text-[13px] text-text-base outline-none focus:border-text-secondary"
            placeholder={t("settings.browser.url")}
            spellCheck={false}
            aria-label={t("settings.browser.address")}
          />
        </form>
        {tabId&&sessionId&&url&&canCapture&&<HoverInfo content={t("settings.browser.annotate")}>
          <button aria-label={t("settings.browser.annotate")} className="p-1.5 text-text-secondary" onClick={()=>void annotate()}><SquarePen size={16}/></button>
        </HoverInfo>}
      </div>
      {nativeError && <div role="alert" className="break-all px-3 py-2 text-xs text-destructive">{nativeError}</div>}

      {capture&&<div className="flex min-h-0 flex-1 flex-col items-center gap-2 overflow-auto p-3">
        <div className="flex w-full items-center justify-between text-sm">{t("settings.browser.selection")}
          <button aria-label={t("settings.browser.cancel")} onClick={()=>setCapture(null)}><X size={18}/></button>
        </div>
        <div className="relative max-w-full">
          <img ref={picture} alt={t("settings.browser.annotate")} draggable={false} className="block max-h-[55vh] max-w-full touch-none select-none cursor-crosshair"
            src={"data:image/png;base64,"+capture.image}
            onPointerDown={e=>{
              const r=e.currentTarget.getBoundingClientRect();
              const x=(e.clientX-r.left)/r.width,y=(e.clientY-r.top)/r.height;
              setSelection([x,y,x,y]); e.currentTarget.setPointerCapture(e.pointerId);
            }}
            onPointerMove={e=>{
              if(!e.currentTarget.hasPointerCapture(e.pointerId))return;
              const r=e.currentTarget.getBoundingClientRect();
              const clamp=(v:number)=>Math.max(0,Math.min(1,v));
              setSelection(prev=>prev&&[prev[0],prev[1],clamp((e.clientX-r.left)/r.width),clamp((e.clientY-r.top)/r.height)]);
            }}/>
          {region&&<div className="pointer-events-none absolute border-2 border-blue-500 bg-blue-500/10"
            style={{left:region[0]*100+"%",top:region[1]*100+"%",width:region[2]*100+"%",height:region[3]*100+"%"}}/>}
        </div>
        <textarea className="w-full rounded-lg border border-border-theme bg-ui-tint p-2 text-sm" placeholder={t("settings.browser.note")} value={note} onChange={e=>setNote(e.target.value)}/>
        <button className="rounded-lg bg-blue-600 px-3 py-2 text-sm text-white disabled:opacity-40" disabled={!!(selectionOnly||selection)&&!region} onClick={()=>void attach()}>{t("settings.browser.attach")}</button>
      </div>}
      <div ref={contentRef} className={capture?"hidden":"relative flex-1 overflow-hidden bg-elevated-bg"}>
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
  icon: ["fas", "globe"],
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
