import { useEffect, useRef, useState } from "react";
import { ChevronDown, Download, ListChecks, LoaderCircle, Mic, Pause, Play, Square } from "lucide-react";
import { openPath } from "@tauri-apps/plugin-opener";
import type { RecordingSession, TranscriptSegment } from "../../types";
import {
  audioPauseRecording,
  audioResumeRecording,
  audioStartRecording,
  audioStopRecording,
  officeExportMinutesDocx,
  officeExportMinutesMarkdown,
  sendToChat,
  speechEngineInstalled,
  speechExportTranscript,
  speechGenerateMeetingMinutes,
  speechLiveTranscriptSubscribe,
  speechModelInstalled,
  speechSaveMeetingMinutes,
  speechSpeakerInstalled,
  speechSpeakerSegmentationInstalled,
  speechTranscribeFile,
  speechVadInstalled,
} from "../../api";
import type { PluginDefinition } from "./pluginTypes";
import { recordingFailure } from "./recordingFailure";
import { message } from "../message";
import { Button } from "../shadcn/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "../shadcn/collapsible";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "../shadcn/dropdown-menu";

const OPEN_RESOURCES_EVENT = "deepagent:open-resources";

function formatDuration(ms: number): string {
  const total = Math.floor(ms / 1000);
  return `${Math.floor(total / 60).toString().padStart(2, "0")}:${(total % 60).toString().padStart(2, "0")}`;
}

function speakerLabel(segment: TranscriptSegment, _index: number): string {
  return segment.speaker || "说话人待分析";
}

function openResources() {
  window.dispatchEvent(new CustomEvent(OPEN_RESOURCES_EVENT));
}

function fileName(path: string): string {
  return path.split(/[\\/]/).pop() || path;
}

export function RecordingPlugin() {
  const [session, setSession] = useState<RecordingSession | null>(null);
  const [elapsedMs, setElapsedMs] = useState(0);
  const [segments, setSegments] = useState<TranscriptSegment[] | null>(null);
  const [minutes, setMinutes] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [transcribing, setTranscribing] = useState(false);
  const [generatingMinutes, setGeneratingMinutes] = useState(false);
  const [speechReady, setSpeechReady] = useState<boolean | null>(null);
  const tickRef = useRef<number | null>(null);

  const status = session?.status ?? "idle";
  const isRecording = status === "recording";
  const isPaused = status === "paused";
  const isActive = isRecording || isPaused;
  const isDone = status === "done";

  useEffect(() => {
    let cancelled = false;
    Promise.all([
      speechEngineInstalled(),
      speechModelInstalled(),
      speechVadInstalled(),
      speechSpeakerInstalled(),
      speechSpeakerSegmentationInstalled(),
    ]).then(([engine, model, vad, speaker, segmentation]) => {
      if (!cancelled) setSpeechReady(engine && model && vad && speaker && segmentation);
    }).catch(() => { if (!cancelled) setSpeechReady(false); });
    return () => { cancelled = true; };
  }, []);

  useEffect(() => {
    if (!session?.id || !isActive) return undefined;
    let cleanup: (() => void) | undefined;
    void speechLiveTranscriptSubscribe(session.id, setSegments).then(unlisten => {
      cleanup = unlisten;
    });
    return () => cleanup?.();
  }, [session?.id, isActive]);

  useEffect(() => {
    if (!isRecording) return undefined;
    tickRef.current = window.setInterval(() => setElapsedMs(value => value + 1000), 1000);
    return () => { if (tickRef.current !== null) window.clearInterval(tickRef.current); };
  }, [isRecording]);

  const guard = async (action: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (e) {
      const failure = recordingFailure(e);
      setError(failure.detail);
      message.error(failure.message);
    } finally {
      setBusy(false);
    }
  };

  const start = () => guard(async () => {
    if (speechReady !== true) { openResources(); return; }
    setSegments(null);
    setMinutes(null);
    setElapsedMs(0);
    setSession(await audioStartRecording(`recording-${Date.now()}`));
  });

  const stop = () => guard(async () => {
    const stopped = await audioStopRecording(session!.id);
    setSession(stopped);
    setElapsedMs(stopped.duration_ms);
    if (stopped.audio_path) {
      setTranscribing(true);
      try { setSegments(await speechTranscribeFile(stopped.audio_path)); }
      finally { setTranscribing(false); }
    }
  });

  const runMinutes = () => guard(async () => {
    const text = (segments ?? []).map(segment => segment.text).join("\n").trim();
    if (!text) {
      message.warning("没有可整理的转写内容");
      return;
    }
    setGeneratingMinutes(true);
    try {
      const result = await speechGenerateMeetingMinutes(text);
      if (!session?.audio_path) throw new Error("录音文件不存在，无法保存会议纪要");
      await speechSaveMeetingMinutes(session.audio_path, text, result);
      setMinutes(result);
      message.success("会议纪要已生成");
    }
    finally { setGeneratingMinutes(false); }
  });

  const exportTranscript = (format: string) => guard(async () => {
    if (!session?.audio_path) return;
    const output = await speechExportTranscript(session.audio_path, format);
    message.success(`${format.toUpperCase()} 已导出：${fileName(output)}`, 8000, {
      label: "打开文件",
      onClick: () => openExportedFile(output),
    });
  });

  const exportWord = () => guard(async () => {
    if (!minutes) return;
    const output = await officeExportMinutesDocx(minutes);
    message.success(`Word 已导出：${fileName(output)}`, 8000, {
      label: "打开文件",
      onClick: () => openExportedFile(output),
    });
  });

  const exportMinutesMarkdown = () => guard(async () => {
    if (!minutes) return;
    const output = await officeExportMinutesMarkdown(minutes);
    message.success(`Markdown 已导出：${fileName(output)}`, 8000, {
      label: "打开文件",
      onClick: () => openExportedFile(output),
    });
  });

  const openExportedFile = (path: string) => {
    void openPath(path).catch(error => message.error(`打开文件失败：${String(error)}`));
  };

  const sendTranscript = () => {
    const text = (segments ?? []).map(segment => segment.text).join("\n").trim();
    if (text) {
      sendToChat(`<office-context>\n类型: 录音转写\n内容:\n${text}\n</office-context>`);
      message.success("转写内容已发送到对话");
    }
  };

  const failure = error ? recordingFailure(error) : null;

  return (
    <div className="flex h-full w-full flex-col overflow-hidden bg-white">
      <div className="min-h-0 flex-1 overflow-y-auto" style={{ scrollbarGutter: "stable" }}>
      <div className="mx-auto flex min-h-full w-full max-w-2xl flex-col px-8 py-10">
        {!isDone ? (
          <div className={`flex flex-1 flex-col items-center justify-center ${isActive ? "justify-start pt-16" : ""}`}>
            {isActive && <div className="mb-3 text-sm text-text-secondary">{isPaused ? "已暂停" : "正在录音"}</div>}
            {isActive && <div className="mb-8 font-mono text-5xl font-semibold tabular-nums">{formatDuration(elapsedMs)}</div>}
            <div className="flex items-center gap-3">
              {!isActive && <Button onClick={start} disabled={busy || speechReady === null} className="rounded-full px-6 py-3"><Mic className="mr-2 h-4 w-4" />开始录音</Button>}
              {isRecording && <Button variant="outline" onClick={() => void guard(async () => setSession(await audioPauseRecording(session!.id)))} disabled={busy}><Pause className="mr-2 h-4 w-4" />暂停</Button>}
              {isPaused && <Button variant="outline" onClick={() => void guard(async () => setSession(await audioResumeRecording(session!.id)))} disabled={busy}><Play className="mr-2 h-4 w-4" />继续</Button>}
              {isActive && <Button variant="outline" onClick={stop} disabled={busy}><Square className="mr-2 h-4 w-4" />停止录音</Button>}
            </div>
            {isActive && <div className="mt-8 w-full rounded-xl border border-border-theme bg-elevated-bg p-4">
              <div className="mb-3 text-sm font-medium">实时转写</div>
              <div className="h-48 overflow-y-auto text-sm text-text-secondary">
                {segments?.length ? segments.map((segment, i) => <p key={i} className="mb-2"><span className="mr-2 font-mono text-xs">{formatDuration(segment.start_ms)}</span>{segment.text}</p>) : "等待语音输入…"}
              </div>
            </div>}
            {speechReady === false && <button type="button" onClick={openResources} className="mt-5 text-sm text-primary hover:underline">前往按需下载资源</button>}
          </div>
        ) : (
          <div className="flex flex-col gap-6">
            <div className="flex items-center justify-between"><div><div className="text-lg font-semibold">录音转写</div><div className="text-xs text-text-secondary">{formatDuration(elapsedMs)}</div></div><Button variant="outline" onClick={start} disabled={busy}><Mic className="mr-2 h-4 w-4" />新建录音</Button></div>
            {transcribing ? <div className="flex items-center gap-2 text-sm text-text-secondary"><LoaderCircle className="h-4 w-4 animate-spin" />正在整理转写</div> : <div className="rounded-xl border border-border-theme p-4"><div className="mb-3 flex items-center justify-between"><div className="font-medium">转写文本</div><div className="flex shrink-0 items-center gap-3"><button type="button" className="text-sm text-primary" onClick={sendTranscript}>发送到对话</button><DropdownMenu><DropdownMenuTrigger asChild><Button variant="outline" size="sm"><Download className="h-4 w-4" />导出<ChevronDown className="h-3.5 w-3.5" /></Button></DropdownMenuTrigger><DropdownMenuContent align="end" sideOffset={6} motionTone="compact" className="min-w-36">{["json", "txt", "md", "srt", "vtt"].map(format => <DropdownMenuItem key={format} onSelect={() => void exportTranscript(format)}>导出 {format.toUpperCase()}</DropdownMenuItem>)}</DropdownMenuContent></DropdownMenu></div></div><div className="max-h-96 overflow-y-auto" style={{ scrollbarGutter: "stable" }}>{(segments ?? []).map((segment, i) => <div key={i} className="mb-3 break-words text-sm"><div className="mb-1 text-xs text-text-secondary"><span className="mr-3 font-mono">{formatDuration(segment.start_ms)}</span>{speakerLabel(segment, i)}</div>{segment.text}</div>)}</div></div>}
            {minutes && <div className="rounded-xl border border-border-theme p-4"><div className="mb-3 flex items-center justify-between"><div className="font-medium">会议纪要</div><DropdownMenu><DropdownMenuTrigger asChild><Button variant="outline" size="sm"><Download className="h-4 w-4" />导出<ChevronDown className="h-3.5 w-3.5" /></Button></DropdownMenuTrigger><DropdownMenuContent align="end" sideOffset={6} motionTone="compact" className="min-w-40"><DropdownMenuItem onSelect={exportWord}>导出 Word</DropdownMenuItem><DropdownMenuItem onSelect={exportMinutesMarkdown}>导出 Markdown</DropdownMenuItem></DropdownMenuContent></DropdownMenu></div><pre className="whitespace-pre-wrap text-sm font-sans">{minutes}</pre></div>}
          </div>
        )}
        {failure && <div role="alert" className="mt-5 rounded-lg border border-red-200 bg-red-50 p-3 text-sm text-red-600"><p>{failure.message}</p>{failure.permissionDenied && <Collapsible className="mt-2"><CollapsibleTrigger>错误详情</CollapsibleTrigger><CollapsibleContent className="break-all pt-2">{failure.detail}</CollapsibleContent></Collapsible>}</div>}
      </div>
      </div>
      {isDone && <div className="shrink-0 border-t border-border-theme bg-white/95 px-8 py-3 backdrop-blur-sm"><div className="mx-auto w-full max-w-2xl"><Button className="w-full" onClick={runMinutes} disabled={busy || generatingMinutes || !segments?.length}><ListChecks className="h-4 w-4" />{generatingMinutes ? "正在生成会议纪要" : minutes ? "重新生成会议纪要" : "生成会议纪要"}</Button></div></div>}
    </div>
  );
}

export const recordingPluginDefinition: PluginDefinition = {
  type: "recording", icon: ["fas", "microphone"], titleKey: "recording", descKey: "recordingDesc", fallbackTitle: "Recording", fallbackDesc: "Meeting recording and transcription", getTabTitle: ({ t }) => t?.("chatView.tools.recording", { defaultValue: "Recording" }) || "Recording", render: () => <RecordingPlugin />,
};
