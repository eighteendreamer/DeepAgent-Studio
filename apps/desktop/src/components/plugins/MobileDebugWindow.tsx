import { useEffect, useMemo, useState } from "react";
import {
  Check,
  ChevronDown,
  Code2,
  Copy,
  Crosshair,
  Eye,
  FileCode2,
  Filter,
  Folder,
  Gauge,
  Globe2,
  Network,
  RefreshCw,
  Search,
  Smartphone,
  Terminal,
  Trash2,
  Wifi,
  X,
} from "lucide-react";
import type { MobileDebugSnapshot } from "./mobileDebugTypes";
import { ResizablePanel, ResizablePanels } from "../arc/resizable-panels/resizable-panels";
import { Button } from "../arc/button/button";
import { Input } from "../arc/input/input";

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
  const [copied, setCopied] = useState(false);
  const [pickerEnabled, setPickerEnabled] = useState(false);
  const [selectedElement, setSelectedElement] = useState("未选择元素");
  const [selectedDevice, setSelectedDevice] = useState(DEVICES[0].id);
  const [updatedAt, setUpdatedAt] = useState(() => new Date());
  const [selectedRequestId, setSelectedRequestId] = useState(NETWORK_REQUESTS[0].id);
  const [networkDetailTab, setNetworkDetailTab] = useState<NetworkDetailTab>("headers");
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
        setUpdatedAt(new Date());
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

  const activeOutput = useMemo(() => snapshot.logs, [snapshot.logs]);

  const copyOutput = async () => {
    const output = activeTab === "console"
      ? activeOutput
      : activeTab === "network"
        ? NETWORK_REQUESTS.map(request => `${request.status} ${request.method} ${request.path} ${request.duration}`).join("\n")
        : SOURCES_CODE;
    await navigator.clipboard?.writeText(output);
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1200);
  };

  const closeWindow = async () => {
    try {
      const { getCurrentWebviewWindow } = await import("@tauri-apps/api/webviewWindow");
      await getCurrentWebviewWindow().close();
    } catch {
      window.close();
    }
  };

  const refresh = () => {
    setUpdatedAt(new Date());
    setSnapshot(current => ({
      ...current,
      logs: `${current.logs}\nI/DebugPanel: refreshed at ${new Date().toLocaleTimeString()}`,
    }));
  };

  return (
    <main className="flex h-full min-h-0 flex-col overflow-hidden bg-[#f7f7f8] text-[#202124]">
      <header className="flex h-12 shrink-0 items-center justify-between border-b border-[#d8dadd] bg-[#fbfbfc] px-4">
        <div className="flex min-w-0 items-center gap-2">
          <span className="grid size-6 shrink-0 place-items-center rounded-md bg-primary/15 text-primary"><Smartphone className="size-3.5" /></span>
          <span className="truncate text-sm font-semibold">移动端调试</span>
          <span className="hidden truncate text-xs text-[#70757d] sm:inline">{snapshot.projectName} · {snapshot.packageName}</span>
          <span className="rounded-full bg-emerald-500/15 px-2 py-0.5 text-[11px] font-medium text-emerald-600">自定义面板</span>
        </div>
        <div className="flex items-center gap-1">
          <span className="mr-2 hidden text-[11px] text-[#858990] md:inline">更新于 {updatedAt.toLocaleTimeString()}</span>
          <button type="button" onClick={refresh} title="刷新调试数据" className="rounded-md p-1.5 text-[#5f6368] hover:bg-[#eceef1]"><RefreshCw className="size-4" /></button>
          <button type="button" onClick={closeWindow} title="关闭窗口" className="rounded-md p-1.5 text-[#5f6368] hover:bg-red-500/10 hover:text-red-500"><X className="size-4" /></button>
        </div>
      </header>

      <div className="flex h-11 shrink-0 items-center gap-1 border-b border-[#34363b] bg-[#202124] px-2 text-[#d8dbe1]">
        <button
          type="button"
          aria-pressed={pickerEnabled}
          title="选择页面元素"
          onClick={() => setPickerEnabled(value => !value)}
          className={`grid size-8 place-items-center rounded-md ${pickerEnabled ? "bg-[#3c4043] text-[#8ab4f8]" : "text-[#bdc1c6] hover:bg-[#303134]"}`}
        >
          <Crosshair className="size-4" />
        </button>

        {deviceMode === "adb" ? (
          <div className="ml-1 flex h-8 items-center gap-2 rounded-md border border-[#4b4e53] px-2.5 text-xs">
            <Wifi className="size-3.5 text-emerald-400" />
            <span>{snapshot.deviceLabel ?? "ADB 设备已连接"}</span>
          </div>
        ) : (
          <label className="relative ml-1 flex h-8 items-center gap-1 rounded-md border border-[#4b4e53] px-2 text-xs hover:bg-[#303134]">
            <Smartphone className="size-3.5 text-[#aeb4bd]" />
            <select
              aria-label="选择模拟设备"
              value={selectedDevice}
              onChange={event => setSelectedDevice(event.target.value)}
              className="max-w-32 appearance-none bg-transparent pr-4 text-xs text-[#e8eaed] outline-none"
            >
              {DEVICES.map(item => <option key={item.id} value={item.id} className="bg-[#202124]">{item.label} · {item.size}</option>)}
            </select>
            <ChevronDown className="pointer-events-none absolute right-1 size-3 text-[#9aa0a6]" />
          </label>
        )}

        <div className="ml-2 h-5 w-px bg-[#4b4e53]" />
        <nav className="flex h-full items-stretch gap-0.5" aria-label="调试面板">
          {DEVTOOLS_TABS.map(({ id, label, icon: Icon }) => (
            <button
              key={id}
              type="button"
              aria-selected={activeTab === id}
              onClick={() => setActiveTab(id)}
              className={`relative flex items-center gap-1.5 px-3 text-xs ${activeTab === id ? "text-[#8ab4f8]" : "text-[#bdc1c6] hover:bg-[#303134] hover:text-[#e8eaed]"}`}
            >
              <Icon className="size-3.5" />
              {label}
              {activeTab === id && <span className="absolute inset-x-2 bottom-0 h-0.5 rounded-full bg-[#8ab4f8]" />}
            </button>
          ))}
        </nav>
        <div className="ml-auto flex items-center gap-1 text-[11px] text-[#9aa0a6]">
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
          className="bg-[#f1f3f4]"
        >
          <section className="relative flex h-full min-w-0 items-center justify-center overflow-auto p-6">
            <div className="absolute left-4 top-3 flex items-center gap-2 text-[11px] text-[#6f7378]">
              <span className={`size-2 rounded-full ${deviceMode === "adb" ? "bg-emerald-500" : "bg-[#8ab4f8]"}`} />
              {deviceMode === "adb" ? "实时设备画面" : "SDK 模拟预览"}
            </div>
            <PhonePreview
              device={device}
              pickerEnabled={pickerEnabled}
              onSelectElement={setSelectedElement}
            />
            {pickerEnabled && (
              <div className="absolute bottom-4 left-1/2 -translate-x-1/2 rounded-md bg-[#202124]/90 px-3 py-1.5 text-[11px] text-white shadow-lg">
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
          className="bg-white"
        >
          <aside className="flex h-full min-w-0 flex-col">
            <div className="flex h-10 shrink-0 items-center justify-between border-b border-[#e1e3e6] px-3">
              <div className="flex items-center gap-2 text-xs font-medium text-[#3c4043]">
                {activeTab === "console" && <Terminal className="size-3.5 text-[#6f7378]" />}
                {activeTab === "network" && <Network className="size-3.5 text-[#6f7378]" />}
                {activeTab === "sources" && <FileCode2 className="size-3.5 text-[#6f7378]" />}
                {DEVTOOLS_TABS.find(item => item.id === activeTab)?.label}
              </div>
              <button type="button" onClick={copyOutput} className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] text-[#6f7378] hover:bg-[#f1f3f4]">
                {copied ? <Check className="size-3 text-emerald-500" /> : <Copy className="size-3" />}
                {copied ? "已复制" : "复制"}
              </button>
            </div>
            <DevtoolsPanel
              activeTab={activeTab}
              output={activeOutput}
              selectedRequestId={selectedRequestId}
              onSelectRequest={setSelectedRequestId}
              detailTab={networkDetailTab}
              onDetailTabChange={setNetworkDetailTab}
              filter={networkFilter}
              onFilterChange={setNetworkFilter}
              type={networkType}
              onTypeChange={setNetworkType}
            />
          </aside>
        </ResizablePanel>
      </ResizablePanels>

      <footer className="flex h-7 shrink-0 items-center gap-3 border-t border-[#d8dadd] bg-[#fbfbfc] px-3 text-[10px] text-[#777b82]">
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
        <button type="button" onClick={() => select("TextView · Sample App")} className="mt-7 block w-full text-left text-[clamp(22px,3.4vh,30px)] font-extrabold leading-none hover:outline hover:outline-2 hover:outline-[#8ab4f8]">Sample App</button>
        <div className="mt-2 text-xs text-[#686b85]">当前项目首页预览</div>
        <button type="button" onClick={() => select("ImageView · hero")} className="mt-5 h-[clamp(120px,16vh,170px)] w-full rounded-2xl bg-white/80 shadow-[0_5px_13px_rgba(79,70,145,0.12)] hover:outline hover:outline-2 hover:outline-[#8ab4f8]" aria-label="选择 hero 图片" />
        <div className="mt-3 grid grid-cols-2 gap-3">
          <button type="button" onClick={() => select("Card · left")} className="h-[clamp(74px,10vh,105px)] rounded-xl bg-white hover:outline hover:outline-2 hover:outline-[#8ab4f8]" aria-label="选择左侧卡片" />
          <button type="button" onClick={() => select("Card · right")} className="h-[clamp(74px,10vh,105px)] rounded-xl bg-white hover:outline hover:outline-2 hover:outline-[#8ab4f8]" aria-label="选择右侧卡片" />
        </div>
        <button type="button" onClick={() => select("Button · 继续")} className="mt-4 h-12 w-full rounded-xl bg-[#6154c6] hover:outline hover:outline-2 hover:outline-[#8ab4f8]" aria-label="选择继续按钮" />
      </div>
    </div>
  );
}

function DevtoolsPanel(props: {
  activeTab: DevtoolsTab;
  output: string;
  selectedRequestId: string;
  onSelectRequest: (id: string) => void;
  detailTab: NetworkDetailTab;
  onDetailTabChange: (tab: NetworkDetailTab) => void;
  filter: string;
  onFilterChange: (value: string) => void;
  type: NetworkType;
  onTypeChange: (type: NetworkType) => void;
}) {
  if (props.activeTab === "console") {
    return (
      <div className="min-h-0 flex-1 overflow-auto bg-[#202124] p-3 font-mono text-[11px] leading-5 text-[#d8dbe1]">
        <div className="mb-3 flex items-center gap-2 border-b border-[#3c4043] pb-2 text-[#9aa0a6]"><span className="rounded bg-[#303134] px-1.5 py-0.5 text-[10px]">Logcat</span><span>实时输出</span></div>
        <pre className="whitespace-pre-wrap">{props.output}</pre>
      </div>
    );
  }

  if (props.activeTab === "network") {
    return <NetworkPanel {...props} />;
  }

  return (
    <div className="flex min-h-0 flex-1 bg-white text-[11px]">
      <div className="w-44 shrink-0 overflow-auto border-r border-[#e1e3e6] bg-[#f8f9fa] p-2">
        <div className="mb-1 px-2 text-[#6f7378]">项目文件</div>
        {["app", "src", "MainActivity.kt", "AndroidManifest.xml", "res", "build.gradle.kts"].map((name, index) => (
          <div key={name} className={`flex items-center gap-1 rounded px-2 py-1.5 ${index === 2 ? "bg-[#e8f0fe] text-[#1967d2]" : "text-[#4f5357]"}`} style={{ paddingLeft: index === 2 || index === 3 ? 26 : index === 4 ? 14 : 8 }}>
            {name.includes(".") ? <FileCode2 className="size-3" /> : <Folder className="size-3" />}
            {name}
          </div>
        ))}
      </div>
      <pre className="min-w-0 flex-1 overflow-auto bg-[#202124] p-4 font-mono text-[11px] leading-5 text-[#d8dbe1]">{SOURCES_CODE}</pre>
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
  size: string;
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
    size: "2.4 kB",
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
    size: "128 kB",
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
    size: "0 B",
    type: "fetch",
    mimeType: "application/json",
    initiator: "AppConfig.kt:27",
    requestHeaders: [["Accept", "application/json"], ["If-None-Match", "\"config-2026\""]],
    responseHeaders: [["Cache-Control", "max-age=60"], ["ETag", "\"config-2026\""]],
    query: [],
    payload: "无请求体",
    response: "304 Not Modified\\n响应来自本地缓存",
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
    size: "418 B",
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

function NetworkPanel(props: {
  selectedRequestId: string;
  onSelectRequest: (id: string) => void;
  detailTab: NetworkDetailTab;
  onDetailTabChange: (tab: NetworkDetailTab) => void;
  filter: string;
  onFilterChange: (value: string) => void;
  type: NetworkType;
  onTypeChange: (type: NetworkType) => void;
}) {
  const [cleared, setCleared] = useState(false);
  const availableRequests = cleared ? [] : NETWORK_REQUESTS;
  const selected = availableRequests.find(request => request.id === props.selectedRequestId) ?? availableRequests[0];
  const filtered = availableRequests.filter(request =>
    (props.type === "all" || request.type === props.type) &&
    `${request.path} ${request.method} ${request.url}`.toLowerCase().includes(props.filter.toLowerCase()),
  );

  return (
    <div className="flex min-h-0 flex-1 flex-col bg-white text-[11px]">
      <div className="flex min-h-10 shrink-0 items-center gap-2 border-b border-[#e1e3e6] bg-[#f8f9fa] px-3">
        <Button type="button" variant="ghost" size="sm" className="!h-7 !px-2 !text-[#5f6368]" title="清空请求" onClick={() => { setCleared(true); props.onSelectRequest(""); }}>
          <Trash2 className="size-3.5" />
        </Button>
        <div className="relative min-w-0 flex-1 [&>div>label]:sr-only">
          <Search className="pointer-events-none absolute left-2 top-1/2 z-10 size-3.5 -translate-y-1/2 text-[#8a9098]" />
          <Input
            label="过滤请求"
            aria-label="过滤请求"
            value={props.filter}
            onChange={event => props.onFilterChange(event.target.value)}
            placeholder="过滤请求"
            className="!h-7 !rounded-md !border-[#d8dadd] !bg-white !pl-7 !text-[11px]"
          />
        </div>
        <span className="hidden items-center gap-1 text-[10px] text-[#7c828a] sm:flex"><Filter className="size-3" />{filtered.length}/{NETWORK_REQUESTS.length}</span>
      </div>
      <div className="flex shrink-0 items-center gap-1 overflow-x-auto border-b border-[#e1e3e6] bg-white px-3 py-1.5">
        {NETWORK_TYPES.map(item => (
          <Button
            key={item.id}
            type="button"
            variant={props.type === item.id ? "secondary" : "ghost"}
            size="sm"
            className={`!h-6 !rounded-full !px-2.5 !text-[10px] ${props.type === item.id ? "!border-[#8ab4f8] !bg-[#e8f0fe] !text-[#1967d2]" : "!text-[#5f6368]"}`}
            onClick={() => props.onTypeChange(item.id)}
          >
            {item.label}
          </Button>
        ))}
      </div>
      <div className="flex min-h-0 flex-1">
        <div className="flex min-w-[260px] flex-1 flex-col border-r border-[#d8dadd]">
          <div className="grid h-8 shrink-0 grid-cols-[45px_55px_minmax(0,1fr)_58px] items-center gap-2 border-b border-[#e1e3e6] bg-[#f8f9fa] px-3 text-[#6f7378]">
            <span>状态</span><span>方法</span><span>名称</span><span className="text-right">耗时</span>
          </div>
          <div className="min-h-0 flex-1 overflow-auto">
            {filtered.map(request => (
              <button
                key={request.id}
                type="button"
                onClick={() => props.onSelectRequest(request.id)}
                className={`grid w-full grid-cols-[45px_55px_minmax(0,1fr)_58px] items-center gap-2 border-b border-[#f1f3f4] px-3 py-2 text-left ${selected.id === request.id ? "bg-[#e8f0fe]" : "hover:bg-[#f8f9fa]"}`}
              >
                <span className={request.status >= 400 ? "text-red-600" : request.status >= 300 ? "text-amber-600" : "text-emerald-600"}>{request.status}</span>
                <span className="text-[#5f6368]">{request.method}</span>
                <span className="min-w-0 truncate font-mono text-[#3c4043]" title={request.url}>{request.path}</span>
                <span className="text-right text-[#777b82]">{request.duration.replace(" ", "")}</span>
              </button>
            ))}
            {filtered.length === 0 && <div className="p-5 text-center text-[#777b82]">没有匹配的请求</div>}
          </div>
          <div className="flex h-7 shrink-0 items-center border-t border-[#e1e3e6] px-3 text-[10px] text-[#777b82]">
            <span>{filtered.length} 个请求</span><span className="ml-auto">已传输 {NETWORK_REQUESTS.reduce((sum, request) => sum + (parseFloat(request.size) || 0), 0).toFixed(1)} kB</span>
          </div>
        </div>
        {selected ? (
          <NetworkRequestDetails request={selected} tab={props.detailTab} onTabChange={props.onDetailTabChange} />
        ) : (
          <section className="grid min-w-[320px] flex-[1.25] place-items-center bg-[#fbfbfc] p-6 text-center text-[#777b82]">
            <div>
              <Network className="mx-auto mb-2 size-7 text-[#aeb4bd]" />
              <p className="text-xs">请求详情</p>
              <p className="mt-1 text-[10px]">选择一条请求查看标头、响应和时间信息</p>
              {cleared && (
                <Button type="button" variant="secondary" size="sm" className="mt-3 !text-[10px]" onClick={() => setCleared(false)}>
                  恢复示例请求
                </Button>
              )}
            </div>
          </section>
        )}
      </div>
    </div>
  );
}

function NetworkRequestDetails({ request, tab, onTabChange }: { request: NetworkRequest; tab: NetworkDetailTab; onTabChange: (tab: NetworkDetailTab) => void }) {
  return (
    <section className="flex min-w-[320px] flex-[1.25] flex-col bg-white">
      <div className="flex h-10 shrink-0 items-center gap-1 border-b border-[#d8dadd] px-2">
        <span className="mr-1 grid size-6 shrink-0 place-items-center rounded-md bg-[#e8f0fe] text-[#1967d2]"><Globe2 className="size-3.5" /></span>
        <span className="min-w-0 flex-1 truncate font-mono text-[10px] text-[#3c4043]" title={request.url}>{request.path}</span>
        {NETWORK_DETAIL_TABS.map(item => (
          <button key={item.id} type="button" onClick={() => onTabChange(item.id)} className={`hidden px-1.5 py-2 text-[10px] md:block ${tab === item.id ? "border-b-2 border-[#1a73e8] text-[#1967d2]" : "text-[#6f7378] hover:text-[#3c4043]"}`}>
            {item.label}
          </button>
        ))}
        <select aria-label="请求详情标签" value={tab} onChange={event => onTabChange(event.target.value as NetworkDetailTab)} className="ml-auto max-w-20 border-0 bg-transparent text-[10px] text-[#5f6368] outline-none md:hidden">
          {NETWORK_DETAIL_TABS.map(item => <option key={item.id} value={item.id}>{item.label}</option>)}
        </select>
      </div>
      <div className="min-h-0 flex-1 overflow-auto">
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
    <div className="space-y-3 p-3 text-[10px]">
      <HeaderGroup title="常规">
        <KeyValue label="请求网址" value={request.url} />
        <KeyValue label="请求方法" value={request.method} />
        <KeyValue label="状态代码" value={`${request.status} ${request.statusText}`} status={request.status} />
        <KeyValue label="远程地址" value="127.0.0.1:443" />
        <KeyValue label="资源类型" value={`${request.type} · ${request.mimeType}`} />
      </HeaderGroup>
      <HeaderGroup title="查询字符串参数" open={request.query.length > 0}>
        {request.query.length ? request.query.map(([label, value]) => <KeyValue key={label} label={label} value={value} />) : <p className="px-2 pb-2 text-[#777b82]">无查询参数</p>}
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
  return <details open={open} className="border-b border-[#f1f3f4] pb-2"><summary className="cursor-pointer list-none px-1 py-1.5 text-xs font-medium text-[#3c4043]">▾ {title}</summary>{children}</details>;
}

function KeyValue({ label, value, status }: { label: string; value: string; status?: number }) {
  return <div className="grid grid-cols-[minmax(90px,35%)_minmax(0,1fr)] gap-2 px-2 py-1"><span className="text-[#6f7378]">{label}</span><span className={`break-all font-mono ${status && status < 300 ? "text-emerald-600" : "text-[#3c4043]"}`}>{value}</span></div>;
}

function CodeDetails({ title, value }: { title: string; value: string }) {
  return <div className="p-3"><h4 className="mb-2 text-xs font-medium text-[#3c4043]">{title}</h4><pre className="overflow-auto rounded-md bg-[#202124] p-3 font-mono text-[10px] leading-5 text-[#d8dbe1]">{value}</pre></div>;
}

function PreviewDetails({ request }: { request: NetworkRequest }) {
  if (request.type === "image") return <div className="grid h-full min-h-40 place-items-center p-5 text-center text-[#777b82]"><div><Eye className="mx-auto mb-2 size-6 text-[#8ab4f8]" /><p>图片资源预览</p><p className="mt-1 text-[10px]">{request.mimeType} · {request.size}</p></div></div>;
  return <div className="p-3"><h4 className="mb-2 text-xs font-medium text-[#3c4043]">JSON 预览</h4><pre className="rounded-md bg-[#f8f9fa] p-3 font-mono text-[10px] leading-5 text-[#3c4043]">{request.response}</pre></div>;
}

function TimingDetails({ request }: { request: NetworkRequest }) {
  return <div className="space-y-2 p-3"><div className="flex items-center justify-between text-xs text-[#3c4043]"><span className="inline-flex items-center gap-1"><Gauge className="size-3.5 text-[#6f7378]" />总耗时</span><strong>{request.duration}</strong></div>{request.timing.map(([label, value], index) => <div key={label} className="grid grid-cols-[90px_minmax(0,1fr)_45px] items-center gap-2 text-[10px]"><span className="text-[#6f7378]">{label}</span><span className="h-2 overflow-hidden rounded-full bg-[#e8f0fe]"><span className="block h-full rounded-full bg-[#8ab4f8]" style={{ width: `${Math.min(100, 22 + index * 13)}%` }} /></span><span className="text-right text-[#5f6368]">{value}</span></div>)}</div>;
}

const SOURCES_CODE = `package com.example.sample

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent { SampleApp() }
    }
}`;
