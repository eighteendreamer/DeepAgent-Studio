import { useState } from "react";
import { Bug, FolderOpen, X } from "lucide-react";

const DEBUG_OUTPUTS = {
  screen: "截图\nmobile-preview/screenshot-001.png\n状态：等待 Agent 采集",
  ui: "UI hierarchy\nRootFrameLayout\n  ├─ TextView  Sample App\n  ├─ ImageView  hero\n  └─ Button  继续",
  logs: "Logcat\nI/MainActivity: onCreate\nI/Network: GET /api/profile 200\nW/RenderThread: frame time 18ms",
} as const;

type DebugKind = keyof typeof DEBUG_OUTPUTS;

function PhonePreview() {
  return (
    <div className="relative h-[min(76vh,720px)] w-[min(38vh,360px)] min-w-[250px] max-w-[calc(100%-20px)] rounded-[42px] border-[6px] border-[#34363e] bg-[#f4f5ff] p-[14px] pt-[34px] shadow-[0_18px_40px_rgba(0,0,0,0.42)]">
      <div className="absolute left-1/2 top-3 h-3 w-24 -translate-x-1/2 rounded-full bg-[#2d2f35]" />
      <div className="h-full overflow-hidden rounded-[29px] bg-[linear-gradient(155deg,#9f91ff_0%,#cfc9ff_37%,#f5f5ff_37%,#f5f5ff_100%)] p-4 text-[#3c3e55]">
        <div className="flex justify-between text-xs font-bold"><span>4:11</span><span>5G　▰</span></div>
        <div className="mt-7 text-[clamp(22px,3.4vh,30px)] font-extrabold leading-none">Sample App</div>
        <div className="mt-2 text-xs text-[#686b85]">当前项目首页预览</div>
        <div className="mt-5 h-[clamp(120px,16vh,170px)] rounded-2xl bg-white/80 shadow-[0_5px_13px_rgba(79,70,145,0.12)]" />
        <div className="mt-3 grid grid-cols-2 gap-3"><div className="h-[clamp(74px,10vh,105px)] rounded-xl bg-white" /><div className="h-[clamp(74px,10vh,105px)] rounded-xl bg-white" /></div>
        <div className="mt-4 h-12 rounded-xl bg-[#6154c6]" />
      </div>
    </div>
  );
}

export function MobilePreviewPlugin() {
  const [view, setView] = useState<"preview" | "files">("preview");
  const [debugOpen, setDebugOpen] = useState(false);
  const [debugKind, setDebugKind] = useState<DebugKind>("screen");

  return (
    <div data-app-surface="mobile-preview" className="flex h-full min-h-0 min-w-0 flex-col overflow-hidden bg-bg-base">
      <div className="flex h-10 shrink-0 items-center gap-1 border-b border-border-theme px-2">
        <button type="button" onClick={() => setDebugOpen(value => !value)} className={`rounded-md px-3 py-1.5 text-sm ${debugOpen ? "bg-primary/20 text-primary" : "text-text-secondary hover:bg-ui-tint"}`}><Bug className="mr-1 inline size-3.5" />调试</button>
        <button type="button" onClick={() => { setView("preview"); setDebugOpen(false); }} className={`rounded-md px-3 py-1.5 text-sm ${view === "preview" && !debugOpen ? "bg-primary/20 text-primary" : "text-text-secondary hover:bg-ui-tint"}`}>预览</button>
        <button type="button" onClick={() => { setView("files"); setDebugOpen(false); }} className={`rounded-md px-3 py-1.5 text-sm ${view === "files" ? "bg-primary/20 text-primary" : "text-text-secondary hover:bg-ui-tint"}`}><FolderOpen className="mr-1 inline size-3.5" />文件树</button>
      </div>
      <div className="relative min-h-0 flex-1 overflow-hidden">
        {view === "preview" ? (
          <div className="flex h-full min-h-0 items-center justify-center p-2">
            <PhonePreview />
          </div>
        ) : (
          <div className="h-full overflow-auto p-4 text-sm text-text-secondary">
            <div className="overflow-hidden rounded-lg border border-border-theme bg-sidebar-bg">
              <div className="border-b border-border-theme px-3 py-2 text-xs text-text-secondary">当前项目 · 文件树</div>
              <div className="space-y-0.5 p-2 font-mono text-xs"><div className="rounded px-2 py-1 hover:bg-ui-tint">▾ app/</div><div className="rounded px-2 py-1 pl-6 hover:bg-ui-tint">▾ src/</div><div className="rounded px-2 py-1 pl-10 hover:bg-ui-tint">▣ MainActivity.kt</div><div className="rounded px-2 py-1 pl-10 hover:bg-ui-tint">▣ AndroidManifest.xml</div><div className="rounded px-2 py-1 pl-6 hover:bg-ui-tint">▾ res/</div><div className="rounded px-2 py-1 hover:bg-ui-tint">▣ build.gradle.kts</div></div>
            </div>
          </div>
        )}
        {debugOpen && <div className="absolute inset-x-0 bottom-0 max-h-[48%] border-t border-border-theme bg-sidebar-bg shadow-[0_-16px_30px_rgba(0,0,0,0.3)]"><div className="flex items-center justify-between border-b border-border-theme px-3 py-2 text-xs font-semibold"><span>调试</span><button type="button" onClick={() => setDebugOpen(false)} className="text-text-secondary hover:text-text-base"><X className="size-3.5" /></button></div><div className="flex gap-1 border-b border-border-theme px-2 py-1.5">{(["screen", "ui", "logs"] as DebugKind[]).map(kind => <button key={kind} type="button" onClick={() => setDebugKind(kind)} className={`rounded px-2 py-1 text-xs ${debugKind === kind ? "bg-primary/20 text-primary" : "text-text-secondary hover:bg-ui-tint"}`}>{kind === "screen" ? "截图" : kind === "ui" ? "UI 树" : "Logcat"}</button>)}</div><pre className="max-h-36 overflow-auto whitespace-pre-wrap p-3 font-mono text-[11px] leading-5 text-text-secondary">{DEBUG_OUTPUTS[debugKind]}</pre></div>}
      </div>
    </div>
  );
}
