import { useTranslation } from "react-i18next";
import { HoverInfo } from "../ui/HoverInfo";
import { useEffect, useRef, useState } from "react";
import {
  Code2,
  Crosshair,
  Eye,
  FileCode2,
  Filter,
  Gauge,
  Network,
  Search,
  Smartphone,
  Terminal,
  Trash2,
  Wifi,
} from "lucide-react";
import { INITIAL_SNAPSHOT, type MobileDebugSnapshot } from "./mobileDebugTypes";
import { MobileProjectFiles } from "./MobileProjectFiles";
import { ResizablePanel, ResizablePanels } from "../arc/resizable-panels/resizable-panels";
import { RESIZABLE_LAYOUT_PRESETS } from "../arc/resizable-panels/layout-presets";
import { Button } from "../arc/button/button";
import { Select } from "../arc/select/select";
import tokens from "../shadcn/arc/control-tokens.module.css";
import { Input } from "../arc/input/input";
import { Drawer, DrawerContent, useDrawerItem } from "../arc/drawer/drawer";

type DevtoolsTab = "console" | "network" | "sources";
type DeviceMode = "sdk" | "adb";
type NetworkDetailTab = "headers" | "payload" | "preview" | "response" | "initiator" | "timing";

const DEVTOOLS_TABS: Array<{ id: DevtoolsTab; label: string; icon: typeof Terminal }> = [
  { id: "console", label: "mobileDebug.console", icon: Terminal },
  { id: "network", label: "mobileDebug.network", icon: Network },
  { id: "sources", label: "mobileDebug.tree", icon: FileCode2 },
];

const DEVICES = [
  { id: "pixel-9", label: "Pixel 9", size: "412 × 915", platform: "Android 15" },
  { id: "pixel-8", label: "Pixel 8", size: "412 × 915", platform: "Android 14" },
  { id: "galaxy-s24", label: "Galaxy S24", size: "360 × 780", platform: "Android 14" },
];

export function MobileDebugWindow() {
  const { t } = useTranslation();
  const [activeTab, setActiveTab] = useState<DevtoolsTab>("console");
  const [snapshot, setSnapshot] = useState<MobileDebugSnapshot>(INITIAL_SNAPSHOT);
  const [pickerEnabled, setPickerEnabled] = useState(false);
  const [selectedElement, setSelectedElement] = useState<string | null>(null);
  const [selectedDevice, setSelectedDevice] = useState(DEVICES[0].id);
  const [networkFilter, setNetworkFilter] = useState("");
  const [networkType, setNetworkType] = useState<NetworkType>("all");

  const deviceMode: DeviceMode = snapshot.connectionMode ?? "sdk";
  const device = DEVICES.find(item => item.id === selectedDevice) ?? DEVICES[0];

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;

    if (!("__TAURI_INTERNALS__" in window)) return;
    void import("@tauri-apps/api/event").then(async ({ listen, emit }) => {
      const stopSnapshot = await listen<MobileDebugSnapshot>("mobile-debug:snapshot", event => {
        if (!disposed) setSnapshot(event.payload);
      });
      if (disposed) return stopSnapshot();
      unlisten = stopSnapshot;
      const stopProject = await listen<string | null>("mobile-debug:project", event => {
        if (!disposed) setSnapshot(current => ({ ...current, projectPath: event.payload }));
      });
      if (disposed) return stopProject();
      unlisten = () => { stopSnapshot(); stopProject(); };
      await emit("mobile-debug:ready");
    }).catch(error => console.error(t("mobileDebug.initializationFailed"), error));

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [t]);

  return (
    <main className={`${tokens.tokens} flex h-full min-h-0 flex-col overflow-hidden bg-bg-base text-text-base`}>
      <div className="flex h-11 shrink-0 items-center gap-1 border-b border-border-theme bg-bg-base px-2">
        <Button
          type="button"
          variant="ghost"
          aria-pressed={pickerEnabled}
          title={t("mobileDebug.pick")}
          onClick={() => setPickerEnabled(value => !value)}
          className={`size-8 !rounded-md !p-0 ${pickerEnabled ? "!bg-selection-bg !text-text-base" : ""}`}
        >
          <Crosshair className="size-4" />
        </Button>

        {deviceMode === "adb" ? (
          <div className="ml-1 flex h-8 items-center gap-2 rounded-md border border-border-theme px-2.5 text-xs">
            <Wifi className="theme-diff-added size-3.5" />
            <span>{snapshot.deviceLabel ?? t("mobileDebug.deviceConnected")}</span>
          </div>
        ) : (
          <div className="relative ml-1 w-52 [&_label]:sr-only">
            <Smartphone className="pointer-events-none absolute left-2 top-1/2 z-10 size-3.5 -translate-y-1/2 text-text-secondary" />
            <Select
              label={t("mobileDebug.device")}
              value={selectedDevice}
              onValueChange={setSelectedDevice}
              options={DEVICES.map(item => ({ value: item.id, label: `${item.label} · ${item.size}` }))}
              className="!rounded-md !pl-7 !text-xs"
              popupClassName={tokens.tokens}
            />
          </div>
        )}

        <div className="ml-2 h-5 w-px bg-border-theme" />
        <nav className="flex h-full items-stretch gap-0.5" aria-label={t("mobileDebug.panel")}>
          {DEVTOOLS_TABS.map(({ id, label, icon: Icon }) => (
            <Button
              key={id}
              type="button"
              variant="ghost"
              animateLabel={false}
              aria-pressed={activeTab === id}
              onClick={() => setActiveTab(id)}
              className={`!rounded-none !px-3 !text-xs ${activeTab === id ? "!text-text-base" : ""}`}
            >
              <Icon className="size-3.5" />
              {t(label)}
              {activeTab === id && <span className="absolute inset-x-2 bottom-0 h-0.5 rounded-full bg-primary" />}
            </Button>
          ))}
        </nav>
        <div className="ml-auto flex items-center gap-1 text-[11px] text-text-secondary">
          {deviceMode === "adb" && !snapshot.deviceLabel ? (
            <span>{t("mobileDebug.connected")}</span>
          ) : (
            <>
              <span>{deviceMode === "adb" ? "ADB" : t("mobileDebug.sdk")}</span>
              <span>·</span>
              <span>{deviceMode === "adb" ? snapshot.deviceLabel : `${device.platform} ${device.size}`}</span>
            </>
          )}
        </div>
      </div>

      <ResizablePanels
        direction="horizontal"
        label={t("mobileDebug.workspace")}
        className="min-h-0 flex-1"
      >
        <ResizablePanel
          id="mobile-preview-pane"
          label={t("mobileDebug.previewMobile")}
          defaultSize={RESIZABLE_LAYOUT_PRESETS.mobileDebug.previewShare}
          minSize={320}
          className="bg-sidebar-bg"
        >
          <section className="relative flex h-full min-w-0 items-center justify-center overflow-auto p-6">
            <div className="absolute left-4 top-3 flex items-center gap-2 text-[11px] text-text-secondary">
              <span className={`size-2 rounded-full ${deviceMode === "adb" ? "theme-diff-added bg-current" : "bg-primary"}`} />
              {deviceMode === "adb" ? t("mobileDebug.live") : t("mobileDebug.simulation")}
            </div>
            <PhonePreview
              device={device}
              pickerEnabled={pickerEnabled}
              onSelectElement={setSelectedElement}
            />
            {pickerEnabled && (
              <div className="ui-overlay absolute bottom-4 left-1/2 -translate-x-1/2 rounded-md bg-elevated-bg border border-border-theme px-3 py-1.5 text-[11px] text-text-base shadow-lg">
                {t("mobileDebug.pickHint")}
              </div>
            )}
          </section>
        </ResizablePanel>

        <ResizablePanel
          id="mobile-debug-pane"
          label={t("mobileDebug.panel")}
          defaultSize={RESIZABLE_LAYOUT_PRESETS.mobileDebug.debugShare}
          minSize={350}
          className="bg-bg-base"
        >
          <aside className="flex h-full min-w-0 flex-col">
            <DevtoolsPanel
              activeTab={activeTab}
              output={snapshot.logs}
              projectPath={snapshot.projectPath}
              filter={networkFilter}
              onFilterChange={setNetworkFilter}
              type={networkType}
              onTypeChange={setNetworkType}
            />
          </aside>
        </ResizablePanel>
      </ResizablePanels>

      <footer className="flex h-7 shrink-0 items-center gap-3 border-t border-border-theme bg-bg-base px-3 text-[10px] text-text-secondary">
        <span className="inline-flex items-center gap-1"><Code2 className="size-3" />{t("mobileDebug.workbench")}</span>
        <span>{selectedElement ?? t("mobileDebug.none")}</span>
        <span className="ml-auto">{deviceMode === "adb" ? t("mobileDebug.connected") : t("mobileDebug.size", { size: device.size })}</span>
      </footer>
    </main>
  );
}

function PhonePreview(props: {
  device: { id: string };
  pickerEnabled: boolean;
  onSelectElement: (element: string) => void;
}) {
  const { t } = useTranslation();
  const select = (element: string) => {
    if (props.pickerEnabled) props.onSelectElement(element);
  };
  const frame = props.device.id === "galaxy-s24"
    ? { width: 270, height: 585 }
    : { width: 300, height: 650 };

  return (
    <div style={{ width: frame.width, height: frame.height }} className="relative min-w-[250px] max-w-full rounded-[42px] border-[6px] border-[#34363e] bg-[#f4f5ff] p-[14px] pt-[34px] shadow-[0_18px_40px_rgba(0,0,0,0.28)]">
      <div className="absolute left-1/2 top-3 h-3 w-24 -translate-x-1/2 rounded-full bg-[#2d2f35]" />
      <div className="h-full overflow-hidden rounded-[29px] bg-[linear-gradient(155deg,#9f91ff_0%,#cfc9ff_37%,#f5f5ff_37%,#f5f5ff_100%)] p-4 text-[#3c3e55]">
        <div className="flex justify-between text-xs font-bold"><span>4:11</span><span>5G　▰</span></div>
        <button type="button" onClick={() => select("TextView · Sample App")} className="mt-7 block w-full text-left text-[clamp(22px,3.4vh,30px)] font-extrabold leading-none hover:outline hover:outline-2 hover:outline-primary">Sample App</button>
        <div className="mt-2 text-xs text-[#686b85]">{t("mobileDebug.home")}</div>
        <button type="button" onClick={() => select("ImageView · hero")} className="mt-5 h-[clamp(120px,16vh,170px)] w-full rounded-2xl bg-white/80 shadow-[0_5px_13px_rgba(79,70,145,0.12)] hover:outline hover:outline-2 hover:outline-primary" aria-label={t("mobileDebug.hero")} />
        <div className="mt-3 grid grid-cols-2 gap-3">
          <button type="button" onClick={() => select("Card · left")} className="h-[clamp(74px,10vh,105px)] rounded-xl bg-[#fff] hover:outline hover:outline-2 hover:outline-primary" aria-label={t("mobileDebug.left")} />
          <button type="button" onClick={() => select("Card · right")} className="h-[clamp(74px,10vh,105px)] rounded-xl bg-[#fff] hover:outline hover:outline-2 hover:outline-primary" aria-label={t("mobileDebug.right")} />
        </div>
        <button type="button" onClick={() => select("Button · Continue")} className="mt-4 h-12 w-full rounded-xl bg-[#6154c6] hover:outline hover:outline-2 hover:outline-primary" aria-label={t("mobileDebug.continueButton")} />
      </div>
    </div>
  );
}

function DevtoolsPanel(props: {
  activeTab: DevtoolsTab;
  output: string;
  projectPath?: string | null;
  filter: string;
  onFilterChange: (value: string) => void;
  type: NetworkType;
  onTypeChange: (type: NetworkType) => void;
}) {
  const { t } = useTranslation();
  if (props.activeTab === "console") {
    return (
      <div className="min-h-0 flex-1 overflow-auto bg-bg-base p-3 font-mono text-[11px] leading-5 text-text-base">
        <div className="mb-3 flex items-center gap-2 border-b border-border-theme pb-2 text-text-secondary"><span className="rounded bg-hover-bg px-1.5 py-0.5 text-[10px]">Logcat</span><span>{t("mobileDebug.output")}</span></div>
        <pre className="whitespace-pre-wrap">{props.output}</pre>
      </div>
    );
  }

  if (props.activeTab === "network") {
    return <NetworkPanel {...props} />;
  }

  return <MobileProjectFiles key={props.projectPath} projectPath={props.projectPath} />;
}

type NetworkType = "all" | "fetch" | "document" | "image" | "script";

type NetworkRequest = {
  id: string;
  status: number;
  statusText: string;
  method: string;
  path: string;
  url: string;
  duration: string;
  bytes: number;
  type: Exclude<NetworkType, "all">;
  mimeType: string;
  initiator: string;
  requestHeaders: Array<[string, string]>;
  responseHeaders: Array<[string, string]>;
  query: Array<[string, string]>;
  payload: string | null;
  response: string | null;
  timing: Array<[string, string]>;
};

const NETWORK_REQUESTS: NetworkRequest[] = [
  {
    id: "profile",
    status: 200,
    statusText: "OK",
    method: "GET",
    path: "/api/profile",
    url: "https://api.sample.app/api/profile",
    duration: "124 ms",
    bytes: 2460,
    type: "fetch",
    mimeType: "application/json",
    initiator: "MainActivity.kt:42",
    requestHeaders: [["Accept", "application/json"], ["X-Client-Version", "1.0.0"], ["User-Agent", "DeepAgent Mobile Preview"]],
    responseHeaders: [["Content-Type", "application/json; charset=utf-8"], ["Cache-Control", "no-store"], ["Content-Length", "2460"]],
    query: [["locale", "zh-CN"], ["include", "profile,preferences"]],
    payload: null,
    response: '{\n  "id": "user_018",\n  "name": "Eighteen",\n  "role": "developer",\n  "preferences": {\n    "theme": "dark"\n  }\n}',
    timing: [["mobileDebug.queued", "2 ms"], ["mobileDebug.connect", "18 ms"], ["mobileDebug.send", "1 ms"], ["mobileDebug.wait", "96 ms"], ["mobileDebug.download", "7 ms"]],
  },
  {
    id: "hero",
    status: 200,
    statusText: "OK",
    method: "GET",
    path: "/assets/hero.webp",
    url: "https://cdn.sample.app/assets/hero.webp",
    duration: "86 ms",
    bytes: 128000,
    type: "image",
    mimeType: "image/webp",
    initiator: "HomeScreen.kt:18",
    requestHeaders: [["Accept", "image/avif,image/webp,image/*"], ["Cache-Control", "no-cache"]],
    responseHeaders: [["Content-Type", "image/webp"], ["Cache-Control", "public, max-age=3600"], ["ETag", "\"hero-2026\""]],
    query: [],
    payload: null,
    response: null,
    timing: [["mobileDebug.queued", "1 ms"], ["mobileDebug.connect", "12 ms"], ["mobileDebug.wait", "58 ms"], ["mobileDebug.download", "15 ms"]],
  },
  {
    id: "config",
    status: 304,
    statusText: "Not Modified",
    method: "GET",
    path: "/api/config",
    url: "https://api.sample.app/api/config",
    duration: "41 ms",
    bytes: 0,
    type: "fetch",
    mimeType: "application/json",
    initiator: "AppConfig.kt:27",
    requestHeaders: [["Accept", "application/json"], ["If-None-Match", "\"config-2026\""]],
    responseHeaders: [["Cache-Control", "max-age=60"], ["ETag", "\"config-2026\""]],
    query: [],
    payload: null,
    response: "304 Not Modified",
    timing: [["mobileDebug.queued", "1 ms"], ["mobileDebug.connect", "8 ms"], ["mobileDebug.checkCache", "32 ms"]],
  },
  {
    id: "session",
    status: 200,
    statusText: "OK",
    method: "POST",
    path: "/api/session",
    url: "https://api.sample.app/api/session",
    duration: "210 ms",
    bytes: 418,
    type: "fetch",
    mimeType: "application/json",
    initiator: "SessionRepository.kt:61",
    requestHeaders: [["Content-Type", "application/json"], ["Accept", "application/json"], ["X-Request-ID", "req_8f22c"]],
    responseHeaders: [["Content-Type", "application/json"], ["X-Request-ID", "req_8f22c"], ["Server-Timing", "app;dur=184"]],
    query: [],
    payload: '{\n  "device": "pixel-9",\n  "source": "preview"\n}',
    response: '{\n  "sessionId": "sess_preview_001",\n  "expiresIn": 3600\n}',
    timing: [["mobileDebug.queued", "3 ms"], ["mobileDebug.connect", "21 ms"], ["mobileDebug.send", "2 ms"], ["mobileDebug.wait", "176 ms"], ["mobileDebug.download", "8 ms"]],
  },
];

const NETWORK_TYPES: Array<{ id: NetworkType } & ({ label: string } | { labelKey: string })> = [
  { id: "all", labelKey: "mobileDebug.all" },
  { id: "fetch", label: "Fetch/XHR" },
  { id: "document", labelKey: "mobileDebug.document" },
  { id: "image", labelKey: "mobileDebug.image" },
  { id: "script", label: "JS" },
];

const NETWORK_DETAIL_TABS: Array<{ id: NetworkDetailTab; label: string }> = [
  { id: "headers", label: "mobileDebug.headers" },
  { id: "payload", label: "mobileDebug.payload" },
  { id: "preview", label: "mobileDebug.preview" },
  { id: "response", label: "mobileDebug.response" },
  { id: "initiator", label: "mobileDebug.initiator" },
  { id: "timing", label: "mobileDebug.timing" },
];

const REQUEST_COLUMNS = "!grid grid-cols-[44px_50px_minmax(0,1fr)_56px] items-center !gap-2 !px-3";
const DEFAULT_DETAILS_WIDTH = 480;
const MIN_DETAILS_WIDTH = 300;
// Leave the outer panel divider's hit area clear even when the drawer is fully expanded.
const DIVIDER_GAP = 8;

function NetworkPanel(props: {
  filter: string;
  onFilterChange: (value: string) => void;
  type: NetworkType;
  onTypeChange: (type: NetworkType) => void;
}) {
  const { t } = useTranslation();
  const [cleared, setCleared] = useState(false);
  const [selected, setSelected] = useState<NetworkRequest | null>(null);
  const [container, setContainer] = useState<HTMLDivElement | null>(null);
  const [preferredWidth, setPreferredWidth] = useState(DEFAULT_DETAILS_WIDTH);
  const [panelWidth, setPanelWidth] = useState(0);
  const maxWidth = Math.max(0, panelWidth - DIVIDER_GAP);
  const drawerWidth = Math.min(preferredWidth, maxWidth);
  const drag = useRef<{ x: number; width: number } | null>(null);
  const trigger = useRef<HTMLButtonElement | null>(null);
  const availableRequests = cleared ? [] : NETWORK_REQUESTS;
  const drawerItem = useDrawerItem(selected);
  const filtered = availableRequests.filter(request =>
    (props.type === "all" || request.type === props.type) &&
    `${request.path} ${request.method} ${request.url}`.toLowerCase().includes(props.filter.toLowerCase()),
  );

  useEffect(() => {
    if (!container) return;
    const observer = new ResizeObserver(([entry]) => setPanelWidth(Math.floor(entry.contentRect.width)));
    observer.observe(container);
    return () => observer.disconnect();
  }, [container]);

  function resizeDetails(width: number) {
    setPreferredWidth(Math.max(MIN_DETAILS_WIDTH, Math.min(width, maxWidth)));
  }

  return (
    <div
      ref={setContainer}
      className="relative isolate flex min-h-0 flex-1 flex-col overflow-hidden bg-bg-base text-xs"
      style={{ "--request-drawer-width": `${drawerWidth}px` } as React.CSSProperties}
    >
      <div className="flex min-h-10 shrink-0 items-center gap-2 border-b border-border-theme bg-sidebar-bg px-3">
        <Button type="button" variant="ghost" size="sm" className="!px-2" title={t("mobileDebug.clear")} onClick={() => { setCleared(true); setSelected(null); }}>
          <Trash2 className="size-3.5" />
        </Button>
        <div className="relative min-w-0 flex-1 [&>div>label]:sr-only">
          <Search className="pointer-events-none absolute left-2 top-1/2 z-[1] size-3.5 -translate-y-1/2 text-text-secondary" />
          <Input
            label={t("mobileDebug.filter")}
            aria-label={t("mobileDebug.filter")}
            value={props.filter}
            onChange={event => props.onFilterChange(event.target.value)}
            placeholder={t("mobileDebug.filter")}
            className="!min-h-7 !rounded-md !bg-bg-base !pl-7 !text-xs focus-visible:!border-primary"
          />
        </div>
        <span className="hidden items-center gap-1 text-[10px] text-text-secondary sm:flex"><Filter className="size-3" />{filtered.length}/{availableRequests.length}</span>
      </div>
      <div className="flex shrink-0 items-center gap-1 overflow-x-auto border-b border-border-theme bg-bg-base px-3 py-1.5">
        {NETWORK_TYPES.map(item => (
          <Button
            key={item.id}
            type="button"
            variant={props.type === item.id ? "secondary" : "ghost"}
            size="sm"
            aria-pressed={props.type === item.id}
            className={`!min-h-6 !rounded-full !px-2.5 !text-[11px] ${props.type === item.id ? "!bg-selection-bg !text-text-base" : ""}`}
            onClick={() => props.onTypeChange(item.id)}
          >
            {"labelKey" in item ? t(item.labelKey) : item.label}
          </Button>
        ))}
      </div>
      <div className={`${REQUEST_COLUMNS} h-8 shrink-0 border-b border-border-theme bg-sidebar-bg text-text-secondary`}>
        <span>{t("mobileDebug.status")}</span><span>{t("mobileDebug.method")}</span><span>{t("mobileDebug.name")}</span><span className="text-right">{t("mobileDebug.duration")}</span>
      </div>
      <div className="min-h-0 flex-1 overflow-auto">
        {filtered.map(request => (
          <Button
            key={request.id}
            type="button"
            variant="ghost"
            size="sm"
            animateLabel={false}
            aria-haspopup="dialog"
            aria-expanded={selected === request}
            onClick={event => {
              trigger.current = event.currentTarget;
              setSelected(request);
            }}
            className={`${REQUEST_COLUMNS} w-full !rounded-none !border-0 !border-b !border-border-theme !py-2 text-left !text-xs !font-normal aria-expanded:!bg-selection-bg`}
          >
            <span className={statusColor(request.status)}>{request.status}</span>
            <span>{request.method}</span>
            <HoverInfo content={request.url}><span className="min-w-0 truncate font-mono text-text-base">{request.path}</span></HoverInfo>
            <span className="text-right">{request.duration}</span>
          </Button>
        ))}
        {filtered.length === 0 && (
          <div className="p-5 text-center text-text-secondary">
            {cleared ? (
              <Button type="button" variant="secondary" size="sm" onClick={() => setCleared(false)}>{t("mobileDebug.restore")}</Button>
            ) : t("mobileDebug.noMatches")}
          </div>
        )}
      </div>
      <div className="flex h-7 shrink-0 items-center justify-between border-t border-border-theme px-3 text-[11px] text-text-secondary">
        <span>{t("mobileDebug.requests", { total: filtered.length })}</span>
        <span>{t("mobileDebug.transferred", { size: formatTransferredBytes(filtered.reduce((sum, request) => sum + request.bytes, 0)) })}</span>
      </div>
      <Drawer modal={false} open={selected !== null} onOpenChange={open => { if (!open) setSelected(null); }}>
        {drawerItem && (
          <DrawerContent
            container={container}
            side="right"
            title={`${drawerItem.method} ${drawerItem.path}`}
            description={drawerItem.url}
            closeLabel={t("mobileDebug.close")}
            className="!w-[var(--request-drawer-width)] dark:!shadow-lg"
            onInteractOutside={event => {
              if (event.target instanceof Element && event.target.closest('[aria-haspopup="dialog"], [data-slot="resizable-handle"]')) event.preventDefault();
            }}
            onCloseAutoFocus={event => {
              event.preventDefault();
              if (document.activeElement === document.body || container?.querySelector('[role="dialog"]')?.contains(document.activeElement)) {
                trigger.current?.focus({ preventScroll: true });
              }
            }}
          >
            <HoverInfo content={t("mobileDebug.resizeHint")}><div
              role="separator"
              aria-label={t("mobileDebug.resize")}
              aria-orientation="vertical"
              aria-valuemin={Math.min(MIN_DETAILS_WIDTH, maxWidth)}
              aria-valuemax={maxWidth}
              aria-valuenow={drawerWidth}
              aria-valuetext={t("mobileDebug.pixels", { width: drawerWidth })}
              tabIndex={0}
              aria-description={t("mobileDebug.resizeHint")}
              className="group absolute inset-y-0 left-0 z-10 flex w-3 cursor-col-resize touch-none select-none items-center outline-none"
              onPointerDown={event => {
                if (!event.isPrimary || event.button !== 0) return;
                event.preventDefault();
                event.currentTarget.setPointerCapture(event.pointerId);
                drag.current = { x: event.clientX, width: drawerWidth };
              }}
              onPointerMove={event => {
                if (drag.current && event.currentTarget.hasPointerCapture(event.pointerId)) {
                  resizeDetails(drag.current.width + drag.current.x - event.clientX);
                }
              }}
              onLostPointerCapture={() => { drag.current = null; }}
              onDoubleClick={() => setPreferredWidth(DEFAULT_DETAILS_WIDTH)}
              onKeyDown={event => {
                const step = event.shiftKey ? 64 : 16;
                if (event.key === "ArrowLeft") resizeDetails(drawerWidth + step);
                else if (event.key === "ArrowRight") resizeDetails(drawerWidth - step);
                else if (event.key === "Home") resizeDetails(MIN_DETAILS_WIDTH);
                else if (event.key === "End") resizeDetails(maxWidth);
                else return;
                event.preventDefault();
              }}
            >
              <span className="ml-0.5 h-8 w-1 rounded-full bg-border-theme transition-colors group-hover:bg-primary group-focus-visible:bg-primary group-active:bg-primary" />
            </div></HoverInfo>
            <NetworkRequestDetails key={drawerItem.id} request={drawerItem} />
          </DrawerContent>
        )}
      </Drawer>
    </div>
  );
}

function statusColor(status: number) {
  if (status >= 400) return "theme-diff-removed";
  if (status >= 300) return "text-[var(--theme-warning-text)]";
  return "theme-diff-added";
}

function formatTransferredBytes(bytes: number): string {
  return bytes >= 1000 ? `${Number((bytes / 1000).toFixed(1))} kB` : `${bytes} B`;
}

function NetworkRequestDetails({ request }: { request: NetworkRequest }) {
  const { t } = useTranslation();
  const [tab, setTab] = useState<NetworkDetailTab>("headers");
  const response = request.response ?? t("mobileDebug.imageResponse");
  const responseText = request.status === 304 ? `${response}\n${t("mobileDebug.fromCache")}` : response;
  return (
    <section className="flex min-h-0 flex-1 flex-col">
      <nav aria-label={t("mobileDebug.details")} className="flex shrink-0 overflow-x-auto border-b border-border-theme px-2">
        {NETWORK_DETAIL_TABS.map(item => (
          <Button
            key={item.id}
            type="button"
            variant="ghost"
            aria-pressed={tab === item.id}
            onClick={() => setTab(item.id)}
            className={`h-9 flex-1 !rounded-none !px-1 !text-xs ${tab === item.id ? "!border-b-primary !text-text-base" : ""}`}
          >
            {t(item.label)}
          </Button>
        ))}
      </nav>
      <div key={tab} className="min-h-0 flex-1 overflow-auto">
        {tab === "headers" && <HeadersDetails request={request} />}
        {tab === "payload" && <CodeDetails title={t("mobileDebug.requestPayload")} value={request.payload ?? t("mobileDebug.noBody")} />}
        {tab === "preview" && <PreviewDetails request={request} responseText={responseText} />}
        {tab === "response" && <CodeDetails title={t("mobileDebug.body")} value={responseText} />}
        {tab === "initiator" && <CodeDetails title={t("mobileDebug.initiator")} value={`${t("mobileDebug.source", { origin: request.initiator })}\n\n${t("mobileDebug.stack")}\n  MainActivity.onCreate\n  └─ ${request.initiator}\n     └─ ${request.method} ${request.path}`} />}
        {tab === "timing" && <TimingDetails request={request} />}
      </div>
    </section>
  );
}

function HeadersDetails({ request }: { request: NetworkRequest }) {
  const { t } = useTranslation();
  return (
    <div className="space-y-2 p-3 text-xs">
      <HeaderGroup title={t("mobileDebug.general")}>
        <KeyValue label={t("mobileDebug.url")} value={request.url} />
        <KeyValue label={t("mobileDebug.requestMethod")} value={request.method} />
        <KeyValue label={t("mobileDebug.code")} value={`${request.status} ${request.statusText}`} status={request.status} />
        <KeyValue label={t("mobileDebug.address")} value="127.0.0.1:443" />
        <KeyValue label={t("mobileDebug.type")} value={`${request.type} · ${request.mimeType}`} />
      </HeaderGroup>
      <HeaderGroup title={t("mobileDebug.query")} open={request.query.length > 0}>
        {request.query.length ? request.query.map(([label, value]) => <KeyValue key={label} label={label} value={value} />) : <p className="px-2 pb-2 text-text-secondary">{t("mobileDebug.noQuery")}</p>}
      </HeaderGroup>
      <HeaderGroup title={t("mobileDebug.requestHeaders")}>
        {request.requestHeaders.map(([label, value]) => <KeyValue key={label} label={label} value={value} />)}
      </HeaderGroup>
      <HeaderGroup title={t("mobileDebug.responseHeaders")}>
        {request.responseHeaders.map(([label, value]) => <KeyValue key={label} label={label} value={value} />)}
      </HeaderGroup>
    </div>
  );
}

function HeaderGroup({ title, children, open = true }: { title: string; children: React.ReactNode; open?: boolean }) {
  return <details open={open} className="border-b border-border-theme pb-2"><summary className="cursor-pointer px-1 py-1.5 text-xs font-medium text-text-base">{title}</summary>{children}</details>;
}

function KeyValue({ label, value, status }: { label: string; value: string; status?: number }) {
  return <div className="grid grid-cols-[minmax(90px,35%)_minmax(0,1fr)] gap-2 px-2 py-1"><span className="text-text-secondary">{label}</span><span className={`break-all font-mono ${status ? statusColor(status) : "text-text-base"}`}>{value}</span></div>;
}

function CodeDetails({ title, value }: { title: string; value: string }) {
  return <div className="p-3"><h4 className="mb-2 text-xs font-medium text-text-base">{title}</h4><pre className="overflow-auto rounded-md bg-sidebar-bg p-3 font-mono text-xs leading-5 text-text-base">{value}</pre></div>;
}

function PreviewDetails({ request, responseText }: { request: NetworkRequest; responseText: string }) {
  const { t } = useTranslation();
  if (request.type === "image") return <div className="grid h-full min-h-40 place-items-center p-5 text-center text-text-secondary"><div><Eye className="mx-auto mb-2 size-6 text-primary" /><p>{t("mobileDebug.imagePreview")}</p><p className="mt-1 text-[10px]">{request.mimeType} · {formatTransferredBytes(request.bytes)}</p></div></div>;
  return <CodeDetails title={t("mobileDebug.json")} value={responseText} />;
}

function TimingDetails({ request }: { request: NetworkRequest }) {
  const { t } = useTranslation();
  return <div className="space-y-2 p-3"><div className="flex items-center justify-between text-xs text-text-base"><span className="inline-flex items-center gap-1"><Gauge className="size-3.5 text-text-secondary" />{t("mobileDebug.total")}</span><strong>{request.duration}</strong></div>{request.timing.map(([label, value], index) => <div key={label} className="grid grid-cols-[90px_minmax(0,1fr)_45px] items-center gap-2 text-[10px]"><span className="text-text-secondary">{t(label)}</span><span className="h-2 overflow-hidden rounded-full bg-selection-bg"><span className="block h-full rounded-full bg-primary" style={{ width: `${Math.min(100, 22 + index * 13)}%` }} /></span><span className="text-right text-text-secondary">{value}</span></div>)}</div>;
}
