import { useEffect, useMemo, useState } from "react";
import {
  Check,
  ChevronDown,
  Code2,
  Copy,
  Crosshair,
  FileCode2,
  Folder,
  Network,
  RefreshCw,
  Smartphone,
  Terminal,
  Wifi,
  X,
} from "lucide-react";
import type { MobileDebugSnapshot } from "./mobileDebugTypes";
import { ResizablePanel, ResizablePanels } from "../arc/resizable-panels/resizable-panels";

type DevtoolsTab = "console" | "network" | "sources";
type DeviceMode = "sdk" | "adb";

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
        ? NETWORK_ROWS.map(row => row.join(" | ")).join("\n")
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
            <DevtoolsPanel activeTab={activeTab} output={activeOutput} />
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

function DevtoolsPanel(props: { activeTab: DevtoolsTab; output: string }) {
  if (props.activeTab === "console") {
    return (
      <div className="min-h-0 flex-1 overflow-auto bg-[#202124] p-3 font-mono text-[11px] leading-5 text-[#d8dbe1]">
        <div className="mb-3 flex items-center gap-2 border-b border-[#3c4043] pb-2 text-[#9aa0a6]"><span className="rounded bg-[#303134] px-1.5 py-0.5 text-[10px]">Logcat</span><span>实时输出</span></div>
        <pre className="whitespace-pre-wrap">{props.output}</pre>
      </div>
    );
  }

  if (props.activeTab === "network") {
    return (
      <div className="min-h-0 flex-1 overflow-auto bg-white text-[11px]">
        <div className="flex h-8 items-center gap-2 border-b border-[#e1e3e6] bg-[#f8f9fa] px-3 text-[#6f7378]"><span className="w-10">状态</span><span className="w-14">方法</span><span className="flex-1">请求</span><span className="w-16 text-right">耗时</span></div>
        {NETWORK_ROWS.map(([status, method, path, duration]) => (
          <div key={path} className="flex items-center gap-2 border-b border-[#f1f3f4] px-3 py-2 text-[#3c4043] hover:bg-[#f8f9fa]"><span className="w-10 text-emerald-600">{status}</span><span className="w-14 text-[#5f6368]">{method}</span><span className="flex-1 truncate font-mono">{path}</span><span className="w-16 text-right text-[#777b82]">{duration}</span></div>
        ))}
      </div>
    );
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

const NETWORK_ROWS = [
  ["200", "GET", "/api/profile", "124 ms"],
  ["200", "GET", "/assets/hero.webp", "86 ms"],
  ["304", "GET", "/api/config", "41 ms"],
  ["200", "POST", "/api/session", "210 ms"],
] as const;

const SOURCES_CODE = `package com.example.sample

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent { SampleApp() }
    }
}`;
