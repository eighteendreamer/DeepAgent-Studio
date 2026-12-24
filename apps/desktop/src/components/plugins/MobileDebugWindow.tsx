import { useEffect, useMemo, useState } from "react";
import { Camera, Check, Copy, Network, RefreshCw, Terminal, X } from "lucide-react";
import type { MobileDebugSnapshot } from "./mobileDebugTypes";

type DebugPanel = "screen" | "ui" | "logs";

const INITIAL_SNAPSHOT: MobileDebugSnapshot = {
  projectName: "Sample App",
  packageName: "com.example.sample",
  screen: "截图\nmobile-preview/screenshot-001.png\n状态：等待 Agent 采集",
  uiTree: "UI hierarchy\nRootFrameLayout\n  ├─ TextView  Sample App\n  ├─ ImageView  hero\n  └─ Button  继续",
  logs: "Logcat\nI/MainActivity: onCreate\nI/Network: GET /api/profile 200\nW/RenderThread: frame time 18ms",
};

const PANELS: Array<{ id: DebugPanel; label: string; icon: typeof Camera }> = [
  { id: "screen", label: "截图", icon: Camera },
  { id: "ui", label: "UI 树", icon: Network },
  { id: "logs", label: "Logcat", icon: Terminal },
];

export function MobileDebugWindow() {
  const [panel, setPanel] = useState<DebugPanel>("screen");
  const [snapshot, setSnapshot] = useState<MobileDebugSnapshot>(INITIAL_SNAPSHOT);
  const [copied, setCopied] = useState(false);
  const [updatedAt, setUpdatedAt] = useState(() => new Date());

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
        // Browser preview does not expose Tauri events. The local sample remains useful.
      });

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const activeOutput = useMemo(() => snapshot[panel === "screen" ? "screen" : panel === "ui" ? "uiTree" : "logs"], [panel, snapshot]);
  const copyOutput = async () => {
    await navigator.clipboard?.writeText(activeOutput);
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
    setSnapshot(current => ({ ...current, logs: `${current.logs}\nI/DebugPanel: refreshed at ${new Date().toLocaleTimeString()}` }));
  };

  return (
    <main className="flex h-full min-h-0 flex-col overflow-hidden bg-bg-base text-text-base">
      <header className="flex h-14 shrink-0 items-center justify-between border-b border-border-theme bg-sidebar-bg px-5">
        <div>
          <div className="flex items-center gap-2 text-sm font-semibold">
            <BugMark />
            移动端调试
            <span className="rounded-full bg-emerald-500/15 px-2 py-0.5 text-[11px] font-medium text-emerald-500">自定义面板</span>
          </div>
          <div className="mt-1 text-xs text-text-secondary">{snapshot.projectName} · {snapshot.packageName} · 更新于 {updatedAt.toLocaleTimeString()}</div>
        </div>
        <div className="flex items-center gap-1">
          <button type="button" onClick={refresh} title="刷新调试数据" className="rounded-md p-2 text-text-secondary hover:bg-ui-tint hover:text-text-base"><RefreshCw className="size-4" /></button>
          <button type="button" onClick={closeWindow} title="关闭窗口" className="rounded-md p-2 text-text-secondary hover:bg-red-500/15 hover:text-red-500"><X className="size-4" /></button>
        </div>
      </header>

      <div className="flex min-h-0 flex-1">
        <nav className="w-44 shrink-0 border-r border-border-theme bg-sidebar-bg p-3">
          <div className="mb-2 px-2 text-[11px] font-semibold uppercase tracking-[0.12em] text-text-secondary">调试工具</div>
          <div className="space-y-1">
            {PANELS.map(({ id, label, icon: Icon }) => (
              <button key={id} type="button" onClick={() => setPanel(id)} className={`flex w-full items-center gap-2 rounded-lg px-3 py-2 text-left text-sm ${panel === id ? "bg-primary/15 text-primary" : "text-text-secondary hover:bg-ui-tint hover:text-text-base"}`}>
                <Icon className="size-4" />
                {label}
              </button>
            ))}
          </div>
        </nav>

        <section className="min-w-0 flex-1 overflow-auto p-5">
          <div className="mb-4 flex items-center justify-between">
            <div>
              <h1 className="text-lg font-semibold">{PANELS.find(item => item.id === panel)?.label}</h1>
              <p className="mt-1 text-xs text-text-secondary">由 DeepAgent Studio 自己渲染的移动端调试结果</p>
            </div>
            <button type="button" onClick={copyOutput} className="inline-flex items-center gap-1.5 rounded-md border border-border-theme px-2.5 py-1.5 text-xs text-text-secondary hover:bg-ui-tint hover:text-text-base">
              {copied ? <Check className="size-3.5 text-emerald-500" /> : <Copy className="size-3.5" />}
              {copied ? "已复制" : "复制结果"}
            </button>
          </div>

          {panel === "screen" ? (
            <div className="grid min-h-[460px] grid-cols-[minmax(280px,0.9fr)_minmax(300px,1.1fr)] gap-5">
              <div className="flex items-center justify-center rounded-xl border border-border-theme bg-black/15 p-6">
                <div className="relative h-[390px] w-[210px] rounded-[28px] border-[5px] border-[#34363e] bg-[#f4f5ff] p-2.5 pt-6 shadow-xl">
                  <div className="absolute left-1/2 top-2 h-2.5 w-14 -translate-x-1/2 rounded-full bg-[#2d2f35]" />
                  <div className="h-full overflow-hidden rounded-[20px] bg-[linear-gradient(155deg,#9f91ff_0%,#cfc9ff_37%,#f5f5ff_37%,#f5f5ff_100%)] p-3 text-[#3c3e55]">
                    <div className="flex justify-between text-[8px] font-bold"><span>4:11</span><span>5G　▰</span></div>
                    <div className="mt-5 text-lg font-extrabold leading-none">Sample App</div>
                    <div className="mt-1 text-[8px] text-[#686b85]">当前项目首页预览</div>
                    <div className="mt-4 h-24 rounded-xl bg-white/80 shadow-sm" />
                    <div className="mt-2 grid grid-cols-2 gap-2"><div className="h-14 rounded-lg bg-white" /><div className="h-14 rounded-lg bg-white" /></div>
                    <div className="mt-3 h-8 rounded-lg bg-[#6154c6]" />
                  </div>
                </div>
              </div>
              <pre className="min-h-0 overflow-auto rounded-xl border border-border-theme bg-sidebar-bg p-4 font-mono text-xs leading-5 text-text-secondary">{snapshot.screen}</pre>
            </div>
          ) : (
            <pre className="min-h-[460px] overflow-auto rounded-xl border border-border-theme bg-[#101216] p-5 font-mono text-xs leading-6 text-slate-200">{activeOutput}</pre>
          )}
        </section>
      </div>
    </main>
  );
}

function BugMark() {
  return <span className="grid size-6 place-items-center rounded-md bg-primary/15 text-primary"><BugIcon className="size-3.5" /></span>;
}

function BugIcon(props: { className?: string }) {
  return <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" className={props.className} aria-hidden="true"><path d="M8 8h8v8a4 4 0 0 1-8 0V8Z" /><path d="M9 8V6a3 3 0 0 1 6 0v2M4 13h4m8 0h4M5 9l3 2m11-2-3 2M5 18l3-2m11 2-3-2" /></svg>;
}
