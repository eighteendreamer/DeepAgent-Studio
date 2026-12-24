import { useEffect, useRef, useState } from "react";
import {
  Code2,
  Crosshair,
  Eye,
  FileCode2,
  Filter,
  Folder,
  Gauge,
  Network,
  Search,
  Smartphone,
  Terminal,
  Trash2,
  Wifi,
} from "lucide-react";
import type { MobileDebugSnapshot } from "./mobileDebugTypes";
import { ResizablePanel, ResizablePanels } from "../arc/resizable-panels/resizable-panels";
import { Button } from "../arc/button/button";
import { Select } from "../arc/select/select";
import tokens from "../shadcn/arc/control-tokens.module.css";
import { Input } from "../arc/input/input";
import { Drawer, DrawerContent, useDrawerItem } from "../arc/drawer/drawer";

type DevtoolsTab = "console" | "network" | "sources";
type DeviceMode = "sdk" | "adb";
type NetworkDetailTab = "headers" | "payload" | "preview" | "response" | "initiator" | "timing";

const INITIAL_SNAPSHOT: MobileDebugSnapshot = {
  projectName: "Sample App",
  packageName: "com.example.sample",
  screen: "截图\nmobile-preview/screenshot-001.png\n状态：等待 Agent 采集",
  uiTree: "UI hierarchy\nRootFrameLayout\n  ├─ TextView  Sample App\n  ├─ ImageView  hero\n  └─ Button  继续",
  logs: "I/MainActivity: onCreate\nI/Network: GET /api/profile 200\nW/RenderThread: frame time 18ms",
};

const DEVTOOLS_TABS: Array<{ id: DevtoolsTab; label: string; icon: typeof Terminal }> = [
  { id: "console", label: "控制台", icon: Terminal },
  { id: "network", label: "网络", icon: Network },
  { id: "sources", label: "文件树", icon: FileCode2 },
];

const DEVICES = [
  { id: "pixel-9", label: "Pixel 9", size: "412 × 915", platform: "Android 15" },
  { id: "pixel-8", label: "Pixel 8", size: "412 × 915", platform: "Android 14" },
  { id: "galaxy-s24", label: "Galaxy S24", size: "360 × 780", platform: "Android 14" },
];

export function MobileDebugWindow() {
  const [activeTab, setActiveTab] = useState<DevtoolsTab>("console");
  const [snapshot, setSnapshot] = useState<MobileDebugSnapshot>(INITIAL_SNAPSHOT);
  const [pickerEnabled, setPickerEnabled] = useState(false);
  const [selectedElement, setSelectedElement] = useState("未选择元素");
  const [selectedDevice, setSelectedDevice] = useState(DEVICES[0].id);
  const [networkFilter, setNetworkFilter] = useState("");
  const [networkType, setNetworkType] = useState<NetworkType>("all");

  const deviceMode: DeviceMode = snapshot.connectionMode ?? "sdk";
  const device = DEVICES.find(item => item.id === selectedDevice) ?? DEVICES[0];

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;

    void import("@tauri-apps/api/event")
      .then(({ listen }) => listen<MobileDebugSnapshot>("mobile-debug:snapshot", event => {
        if (disposed) return;
        setSnapshot(event.payload);
      }))
      .then(stop => {
        if (disposed) stop();
        else unlisten = stop;
      })
      .catch(() => {
        // The browser preview has no Tauri event bus. The local sample remains usable.
      });

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  return (
    <main className={`${tokens.tokens} flex h-full min-h-0 flex-col overflow-hidden bg-bg-base text-text-base`}>
      <div className="flex h-11 shrink-0 items-center gap-1 border-b border-border-theme bg-bg-base px-2">
        <Button
          type="button"
          variant="ghost"
          aria-pressed={pickerEnabled}
          title="选择页面元素"
          onClick={() => setPickerEnabled(value => !value)}
          className={`size-8 !rounded-md !p-0 ${pickerEnabled ? "!bg-selection-bg !text-text-base" : ""}`}
        >
          <Crosshair className="size-4" />
        </Button>

        {deviceMode === "adb" ? (
          <div className="ml-1 flex h-8 items-center gap-2 rounded-md border border-border-theme px-2.5 text-xs">
            <Wifi className="theme-diff-added size-3.5" />
            <span>{snapshot.deviceLabel ?? "ADB 设备已连接"}</span>
          </div>
        ) : (
          <div className="relative ml-1 w-52 [&_label]:sr-only">
            <Smartphone className="pointer-events-none absolute left-2 top-1/2 z-10 size-3.5 -translate-y-1/2 text-text-secondary" />
            <Select
              label="选择模拟设备"
              value={selectedDevice}
              onValueChange={setSelectedDevice}
              options={DEVICES.map(item => ({ value: item.id, label: `${item.label} · ${item.size}` }))}
              className="!rounded-md !pl-7 !text-xs"
              popupClassName={tokens.tokens}
            />
          </div>
        )}

        <div className="ml-2 h-5 w-px bg-border-theme" />
        <nav className="flex h-full items-stretch gap-0.5" aria-label="调试面板">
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
              {label}
              {activeTab === id && <span className="absolute inset-x-2 bottom-0 h-0.5 rounded-full bg-primary" />}
            </Button>
          ))}
        </nav>
        <div className="ml-auto flex items-center gap-1 text-[11px] text-text-secondary">
          <span>{deviceMode === "adb" ? "ADB" : "SDK 预览"}</span>
          <span>·</span>
          <span>{deviceMode === "adb" ? snapshot.deviceLabel ?? "connected" : `${device.platform} ${device.size}`}</span>
        </div>
      </div>

      <ResizablePanels
        direction="horizontal"
        label="移动端预览与调试面板"
        className="min-h-0 flex-1"
      >
        <ResizablePanel
          id="mobile-preview-pane"
          label="移动端预览"
          defaultSize={57}
          minSize={320}
          className="bg-sidebar-bg"
        >
          <section className="relative flex h-full min-w-0 items-center justify-center overflow-auto p-6">
            <div className="absolute left-4 top-3 flex items-center gap-2 text-[11px] text-text-secondary">
              <span className={`size-2 rounded-full ${deviceMode === "adb" ? "theme-diff-added bg-current" : "bg-primary"}`} />
              {deviceMode === "adb" ? "实时设备画面" : "SDK 模拟预览"}
            </div>
            <PhonePreview
              device={device}
              pickerEnabled={pickerEnabled}
              onSelectElement={setSelectedElement}
            />
            {pickerEnabled && (
              <div className="absolute bottom-4 left-1/2 -translate-x-1/2 rounded-md bg-elevated-bg border border-border-theme px-3 py-1.5 text-[11px] text-text-base shadow-lg">
                点击预览中的控件可选择元素
              </div>
            )}
          </section>
        </ResizablePanel>

        <ResizablePanel
          id="mobile-debug-pane"
          label="调试面板"
          defaultSize={43}
          minSize={350}
          className="bg-bg-base"
        >
          <aside className="flex h-full min-w-0 flex-col">
            <DevtoolsPanel
              activeTab={activeTab}
              output={snapshot.logs}
              filter={networkFilter}
              onFilterChange={setNetworkFilter}
              type={networkType}
              onTypeChange={setNetworkType}
            />
          </aside>
        </ResizablePanel>
      </ResizablePanels>

      <footer className="flex h-7 shrink-0 items-center gap-3 border-t border-border-theme bg-bg-base px-3 text-[10px] text-text-secondary">
        <span className="inline-flex items-center gap-1"><Code2 className="size-3" />DeepAgent Studio 调试工作台</span>
        <span>{selectedElement}</span>
        <span className="ml-auto">{deviceMode === "adb" ? "ADB 已连接" : `窗口大小 ${device.size}`}</span>
      </footer>
    </main>
  );
}

function PhonePreview(props: {
  device: { id: string };
  pickerEnabled: boolean;
  onSelectElement: (element: string) => void;
}) {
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
        <div className="mt-2 text-xs text-[#686b85]">当前项目首页预览</div>
        <button type="button" onClick={() => select("ImageView · hero")} className="mt-5 h-[clamp(120px,16vh,170px)] w-full rounded-2xl bg-white/80 shadow-[0_5px_13px_rgba(79,70,145,0.12)] hover:outline hover:outline-2 hover:outline-primary" aria-label="选择 hero 图片" />
        <div className="mt-3 grid grid-cols-2 gap-3">
          <button type="button" onClick={() => select("Card · left")} className="h-[clamp(74px,10vh,105px)] rounded-xl bg-[#fff] hover:outline hover:outline-2 hover:outline-primary" aria-label="选择左侧卡片" />
          <button type="button" onClick={() => select("Card · right")} className="h-[clamp(74px,10vh,105px)] rounded-xl bg-[#fff] hover:outline hover:outline-2 hover:outline-primary" aria-label="选择右侧卡片" />
        </div>
        <button type="button" onClick={() => select("Button · 继续")} className="mt-4 h-12 w-full rounded-xl bg-[#6154c6] hover:outline hover:outline-2 hover:outline-primary" aria-label="选择继续按钮" />
      </div>
    </div>
  );
}

function DevtoolsPanel(props: {
  activeTab: DevtoolsTab;
  output: string;
  filter: string;
  onFilterChange: (value: string) => void;
  type: NetworkType;
  onTypeChange: (type: NetworkType) => void;
}) {
  if (props.activeTab === "console") {
    return (
      <div className="min-h-0 flex-1 overflow-auto bg-bg-base p-3 font-mono text-[11px] leading-5 text-text-base">
        <div className="mb-3 flex items-center gap-2 border-b border-border-theme pb-2 text-text-secondary"><span className="rounded bg-hover-bg px-1.5 py-0.5 text-[10px]">Logcat</span><span>实时输出</span></div>
        <pre className="whitespace-pre-wrap">{props.output}</pre>
      </div>
    );
  }

  if (props.activeTab === "network") {
    return <NetworkPanel {...props} />;
  }

  return (
    <div className="flex min-h-0 flex-1 bg-bg-base text-[11px]">
      <div className="w-44 shrink-0 overflow-auto border-r border-border-theme bg-sidebar-bg p-2">
        <div className="mb-1 px-2 text-text-secondary">项目文件</div>
        {["app", "src", "MainActivity.kt", "AndroidManifest.xml", "res", "build.gradle.kts"].map((name, index) => (
          <div key={name} className={`flex items-center gap-1 rounded px-2 py-1.5 ${index === 2 ? "bg-selection-bg" : ""}`} style={{ paddingLeft: index === 2 || index === 3 ? 26 : index === 4 ? 14 : 8 }}>
            {name.includes(".") ? <FileCode2 className="size-3" /> : <Folder className="size-3" />}
            {name}
          </div>
        ))}
      </div>
      <pre className="min-w-0 flex-1 overflow-auto bg-bg-base p-4 font-mono text-[11px] leading-5 text-text-base">{SOURCES_CODE}</pre>
    </div>
  );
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
  payload: string;
  response: string;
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
    payload: "无请求体",
    response: '{\n  "id": "user_018",\n  "name": "Eighteen",\n  "role": "developer",\n  "preferences": {\n    "theme": "dark"\n  }\n}',
    timing: [["排队", "2 ms"], ["连接", "18 ms"], ["请求发送", "1 ms"], ["等待响应", "96 ms"], ["内容下载", "7 ms"]],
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
    payload: "无请求体",
    response: "[图片响应] 预览面板中显示资源缩略图",
    timing: [["排队", "1 ms"], ["连接", "12 ms"], ["等待响应", "58 ms"], ["内容下载", "15 ms"]],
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
    payload: "无请求体",
    response: "304 Not Modified\n响应来自本地缓存",
    timing: [["排队", "1 ms"], ["连接", "8 ms"], ["缓存检查", "32 ms"]],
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
    timing: [["排队", "3 ms"], ["连接", "21 ms"], ["请求发送", "2 ms"], ["等待响应", "176 ms"], ["内容下载", "8 ms"]],
  },
];

const NETWORK_TYPES: Array<{ id: NetworkType; label: string }> = [
  { id: "all", label: "全部" },
  { id: "fetch", label: "Fetch/XHR" },
  { id: "document", label: "文档" },
  { id: "image", label: "图片" },
  { id: "script", label: "JS" },
];

const NETWORK_DETAIL_TABS: Array<{ id: NetworkDetailTab; label: string }> = [
  { id: "headers", label: "标头" },
  { id: "payload", label: "负载" },
  { id: "preview", label: "预览" },
  { id: "response", label: "响应" },
  { id: "initiator", label: "启动器" },
  { id: "timing", label: "时间" },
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
        <Button type="button" variant="ghost" size="sm" className="!px-2" title="清空请求" onClick={() => { setCleared(true); setSelected(null); }}>
          <Trash2 className="size-3.5" />
        </Button>
        <div className="relative min-w-0 flex-1 [&>div>label]:sr-only">
          <Search className="pointer-events-none absolute left-2 top-1/2 z-[1] size-3.5 -translate-y-1/2 text-text-secondary" />
          <Input
            label="过滤请求"
            aria-label="过滤请求"
            value={props.filter}
            onChange={event => props.onFilterChange(event.target.value)}
            placeholder="过滤请求"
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
            {item.label}
          </Button>
        ))}
      </div>
      <div className={`${REQUEST_COLUMNS} h-8 shrink-0 border-b border-border-theme bg-sidebar-bg text-text-secondary`}>
        <span>状态</span><span>方法</span><span>名称</span><span className="text-right">耗时</span>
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
            <span className="min-w-0 truncate font-mono text-text-base" title={request.url}>{request.path}</span>
            <span className="text-right">{request.duration}</span>
          </Button>
        ))}
        {filtered.length === 0 && (
          <div className="p-5 text-center text-text-secondary">
            {cleared ? (
              <Button type="button" variant="secondary" size="sm" onClick={() => setCleared(false)}>恢复示例请求</Button>
            ) : "没有匹配的请求"}
          </div>
        )}
      </div>
      <div className="flex h-7 shrink-0 items-center justify-between border-t border-border-theme px-3 text-[11px] text-text-secondary">
        <span>{filtered.length} 个请求</span>
        <span>已传输 {formatTransferredBytes(filtered.reduce((sum, request) => sum + request.bytes, 0))}</span>
      </div>
      <Drawer modal={false} open={selected !== null} onOpenChange={open => { if (!open) setSelected(null); }}>
        {drawerItem && (
          <DrawerContent
            container={container}
            side="right"
            title={`${drawerItem.method} ${drawerItem.path}`}
            description={drawerItem.url}
            closeLabel="关闭请求详情"
            className="!w-[var(--request-drawer-width)] !shadow-lg"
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
            <div
              role="separator"
              aria-label="调整请求详情宽度"
              aria-orientation="vertical"
              aria-valuemin={Math.min(MIN_DETAILS_WIDTH, maxWidth)}
              aria-valuemax={maxWidth}
              aria-valuenow={drawerWidth}
              aria-valuetext={`${drawerWidth} 像素`}
              tabIndex={0}
              title="拖动调整详情宽度，双击恢复默认宽度"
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
            </div>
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
  const [tab, setTab] = useState<NetworkDetailTab>("headers");
  return (
    <section className="flex min-h-0 flex-1 flex-col">
      <nav aria-label="请求详情" className="flex shrink-0 overflow-x-auto border-b border-border-theme px-2">
        {NETWORK_DETAIL_TABS.map(item => (
          <Button
            key={item.id}
            type="button"
            variant="ghost"
            aria-pressed={tab === item.id}
            onClick={() => setTab(item.id)}
            className={`h-9 flex-1 !rounded-none !px-1 !text-xs ${tab === item.id ? "!border-b-primary !text-text-base" : ""}`}
          >
            {item.label}
          </Button>
        ))}
      </nav>
      <div key={tab} className="min-h-0 flex-1 overflow-auto">
        {tab === "headers" && <HeadersDetails request={request} />}
        {tab === "payload" && <CodeDetails title="请求负载" value={request.payload} />}
        {tab === "preview" && <PreviewDetails request={request} />}
        {tab === "response" && <CodeDetails title="响应正文" value={request.response} />}
        {tab === "initiator" && <CodeDetails title="启动器" value={`由 ${request.initiator} 发起\n\n调用链\n  MainActivity.onCreate\n  └─ ${request.initiator}\n     └─ ${request.method} ${request.path}`} />}
        {tab === "timing" && <TimingDetails request={request} />}
      </div>
    </section>
  );
}

function HeadersDetails({ request }: { request: NetworkRequest }) {
  return (
    <div className="space-y-2 p-3 text-xs">
      <HeaderGroup title="常规">
        <KeyValue label="请求网址" value={request.url} />
        <KeyValue label="请求方法" value={request.method} />
        <KeyValue label="状态代码" value={`${request.status} ${request.statusText}`} status={request.status} />
        <KeyValue label="远程地址" value="127.0.0.1:443" />
        <KeyValue label="资源类型" value={`${request.type} · ${request.mimeType}`} />
      </HeaderGroup>
      <HeaderGroup title="查询字符串参数" open={request.query.length > 0}>
        {request.query.length ? request.query.map(([label, value]) => <KeyValue key={label} label={label} value={value} />) : <p className="px-2 pb-2 text-text-secondary">无查询参数</p>}
      </HeaderGroup>
      <HeaderGroup title="请求标头">
        {request.requestHeaders.map(([label, value]) => <KeyValue key={label} label={label} value={value} />)}
      </HeaderGroup>
      <HeaderGroup title="响应标头">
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

function PreviewDetails({ request }: { request: NetworkRequest }) {
  if (request.type === "image") return <div className="grid h-full min-h-40 place-items-center p-5 text-center text-text-secondary"><div><Eye className="mx-auto mb-2 size-6 text-primary" /><p>图片资源预览</p><p className="mt-1 text-[10px]">{request.mimeType} · {formatTransferredBytes(request.bytes)}</p></div></div>;
  return <CodeDetails title="JSON 预览" value={request.response} />;
}

function TimingDetails({ request }: { request: NetworkRequest }) {
  return <div className="space-y-2 p-3"><div className="flex items-center justify-between text-xs text-text-base"><span className="inline-flex items-center gap-1"><Gauge className="size-3.5 text-text-secondary" />总耗时</span><strong>{request.duration}</strong></div>{request.timing.map(([label, value], index) => <div key={label} className="grid grid-cols-[90px_minmax(0,1fr)_45px] items-center gap-2 text-[10px]"><span className="text-text-secondary">{label}</span><span className="h-2 overflow-hidden rounded-full bg-selection-bg"><span className="block h-full rounded-full bg-primary" style={{ width: `${Math.min(100, 22 + index * 13)}%` }} /></span><span className="text-right text-text-secondary">{value}</span></div>)}</div>;
}

const SOURCES_CODE = `package com.example.sample

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent { SampleApp() }
    }
}`;
