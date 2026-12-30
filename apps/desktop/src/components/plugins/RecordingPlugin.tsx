import { useTranslation } from "react-i18next";
import { useEffect, useRef, useState } from "react";
import { ChevronDown, Download, ListChecks, LoaderCircle, Mic, Pause, Play, Square } from "lucide-react";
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
import { MarkdownText } from "../MarkdownText";
import { Button } from "../shadcn/button";
import { Breadcrumb } from "../shadcn/arc/breadcrumb";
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

function openResources() {
  window.dispatchEvent(new CustomEvent(OPEN_RESOURCES_EVENT));
}

function fileName(path: string): string {
  return path.split(/[\\/]/).pop() || path;
}

export function RecordingPlugin() {
  const { t } = useTranslation();
  const [session, setSession] = useState<RecordingSession | null>(null);
  const [elapsedMs, setElapsedMs] = useState(0);
  const [segments, setSegments] = useState<TranscriptSegment[] | null>(null);
  const [minutes, setMinutes] = useState<string | null>(null);
  const [resultPage, setResultPage] = useState<"transcript" | "minutes">("transcript");
  const [busy, setBusy] = useState(false);
  const [transcribing, setTranscribing] = useState(false);
  const [generatingMinutes, setGeneratingMinutes] = useState(false);
  const [speechReady, setSpeechReady] = useState<boolean | null>(null);
  const tickRef = useRef<number | null>(null);
  const scrollRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    scrollRef.current?.scrollTo(0, 0);
  }, [resultPage]);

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
    try {
      await action();
    } catch (e) {
      const failure = recordingFailure(e, t("plugins.recording.permission"));
      message.error(failure.message);
    } finally {
      setBusy(false);
    }
  };

  const start = () => guard(async () => {
    if (speechReady !== true) { openResources(); return; }
    setSegments(null);
    setMinutes(null);
    setResultPage("transcript");
    setElapsedMs(0);
    setSession(await audioStartRecording(`recording-${Date.now()}`));
  });

  const stop = () => guard(async () => {
    const stopped = await audioStopRecording(session!.id);
    setSession(stopped);
    setElapsedMs(stopped.duration_ms);
    setResultPage("transcript");
    if (stopped.audio_path) {
      setTranscribing(true);
      try { setSegments(await speechTranscribeFile(stopped.audio_path)); }
      finally { setTranscribing(false); }
    }
  });

  const runMinutes = () => guard(async () => {
    const text = (segments ?? []).map(segment => segment.text).join("\n").trim();
    if (!text) {
      message.warning(t("plugins.recording.empty"));
      return;
    }
    scrollRef.current?.scrollTo(0, 0);
    setGeneratingMinutes(true);
    setResultPage("minutes");
    setMinutes("");
    try {
      const result = await speechGenerateMeetingMinutes(text, delta => {
        setMinutes(current => (current ?? "") + delta);
      });
      if (!result.trim()) throw new Error(t("plugins.recording.retry"));
      if (!session?.audio_path) throw new Error(t("plugins.recording.missingFile"));
      await speechSaveMeetingMinutes(session.audio_path, text, result);
      setMinutes(result);
      message.success(t("plugins.recording.generated"));
    } catch (error) {
      setMinutes(minutes);
      setResultPage(resultPage);
      throw error;
    } finally {
      setGeneratingMinutes(false);
    }
  });

  const exportTranscript = (format: string) => guard(async () => {
    if (!session?.audio_path) return;
    const output = await speechExportTranscript(session.audio_path, format);
    message.success(t("plugins.recording.exported", { format: format.toUpperCase(), file: fileName(output) }), 8000);
  });

  const exportWord = () => guard(async () => {
    if (!minutes) return;
    const output = await officeExportMinutesDocx(minutes);
    message.success(t("plugins.recording.exported", { format: "Word", file: fileName(output) }), 8000);
  });

  const exportMinutesMarkdown = () => guard(async () => {
    if (!minutes) return;
    const output = await officeExportMinutesMarkdown(minutes);
    message.success(t("plugins.recording.exported", { format: "Markdown", file: fileName(output) }), 8000);
  });

  const sendTranscript = () => {
    const text = (segments ?? []).map(segment => segment.text).join("\n").trim();
    if (text) {
      sendToChat(`<office-context>\n类型: 录音转写\n内容:\n${text}\n</office-context>`);
      message.success(t("plugins.recording.sent"));
    }
  };

  return (
    <div className="flex h-full w-full flex-col overflow-hidden bg-bg-base text-text-base">
      <div ref={scrollRef} className="min-h-0 flex-1 overflow-y-auto" style={{ scrollbarGutter: "stable" }}>
      <div className="mx-auto flex min-h-full w-full max-w-2xl flex-col px-8 py-10">
        {!isDone ? (
          <div className={`flex flex-1 flex-col items-center justify-center ${isActive ? "justify-start pt-16" : ""}`}>
            {isActive && <div className="mb-3 text-sm text-text-secondary">{isPaused ? t("plugins.recording.paused") : t("plugins.recording.active")}</div>}
            {isActive && <div className="mb-8 font-mono text-5xl font-semibold tabular-nums">{formatDuration(elapsedMs)}</div>}
            <div className="flex items-center gap-3">
              {!isActive && <Button onClick={start} disabled={busy || speechReady === null} className="rounded-full px-6 py-3"><Mic className="mr-2 h-4 w-4" />{t("plugins.recording.begin")}</Button>}
              {isRecording && <Button variant="outline" onClick={() => void guard(async () => setSession(await audioPauseRecording(session!.id)))} disabled={busy}><Pause className="mr-2 h-4 w-4" />{t("plugins.recording.pause")}</Button>}
              {isPaused && <Button variant="outline" onClick={() => void guard(async () => setSession(await audioResumeRecording(session!.id)))} disabled={busy}><Play className="mr-2 h-4 w-4" />{t("plugins.recording.resume")}</Button>}
              {isActive && <Button variant="outline" onClick={stop} disabled={busy}><Square className="mr-2 h-4 w-4" />{t("plugins.recording.end")}</Button>}
            </div>
            {isActive && <div className="mt-8 w-full rounded-xl border border-border-theme bg-elevated-bg p-4">
              <div className="mb-3 text-sm font-medium">{t("plugins.recording.live")}</div>
              <div className="h-48 overflow-y-auto text-sm text-text-secondary">
                {segments?.length ? segments.map((segment, i) => <p key={i} className="mb-2"><span className="mr-2 font-mono text-xs">{formatDuration(segment.start_ms)}</span>{segment.text}</p>) : t("plugins.recording.waiting")}
              </div>
            </div>}
            {speechReady === false && <button type="button" onClick={openResources} className="mt-5 text-sm text-primary hover:underline">{t("plugins.recording.resources")}</button>}
          </div>
        ) : (
          <div className="flex flex-col gap-6">
            <div className="sticky top-0 z-10 -my-3 flex flex-wrap items-center justify-between gap-3 bg-bg-base py-3">
              <div className="min-w-0">
                <Breadcrumb
                  ariaLabel={t("plugins.recording.pages")}
                  currentId={resultPage}
                  items={[
                    { id: "transcript", label: t("plugins.recording.transcriptTab"), onClick: () => setResultPage("transcript") },
                    ...(minutes !== null ? [{ id: "minutes", label: t("plugins.recording.minutes"), onClick: () => setResultPage("minutes") }] : []),
                  ]}
                />
                <div className="text-xs tabular-nums text-text-secondary">{formatDuration(elapsedMs)}</div>
              </div>
              <Button variant="outline" onClick={start} disabled={busy}><Mic className="mr-2 h-4 w-4" />{t("plugins.recording.newRecording")}</Button>
            </div>
            {resultPage === "minutes" && minutes !== null ? (
              <div className="rounded-xl border border-border-theme p-5">
                <div className="mb-4 flex items-center justify-between">
                  <div className="font-medium">{t("plugins.recording.minutes")}</div>
                  {!generatingMinutes && <DropdownMenu><DropdownMenuTrigger asChild><Button variant="outline" size="sm"><Download className="h-4 w-4" />{t("plugins.recording.export")}<ChevronDown className="h-3.5 w-3.5" /></Button></DropdownMenuTrigger><DropdownMenuContent align="end" sideOffset={6} motionTone="compact" className="min-w-40"><DropdownMenuItem onSelect={exportWord}>{t("plugins.recording.exportWord")}</DropdownMenuItem><DropdownMenuItem onSelect={exportMinutesMarkdown}>{t("plugins.recording.exportFormat", { format: "Markdown" })}</DropdownMenuItem></DropdownMenuContent></DropdownMenu>}
                </div>
                {generatingMinutes && !minutes.trim() ? (
                  <div role="status" className="flex items-center gap-2 text-sm text-text-secondary">
                    <LoaderCircle className="h-4 w-4 animate-spin" />{t("plugins.recording.generating")}…
                  </div>
                ) : (
                  <MarkdownText
                    text={minutes}
                    streaming={generatingMinutes}
                    forceMarkdown
                    className="user-markdown min-w-0 space-y-2 [&>h2:not(:first-child)]:mt-5"
                  />
                )}
              </div>
            ) : transcribing ? (
              <div className="flex items-center gap-2 text-sm text-text-secondary"><LoaderCircle className="h-4 w-4 animate-spin" />{t("plugins.recording.processing")}</div>
            ) : (
              <div className="rounded-xl border border-border-theme p-4">
                <div className="mb-3 flex items-center justify-between"><div className="font-medium">{t("plugins.recording.transcript")}</div><div className="flex shrink-0 items-center gap-3"><button type="button" className="text-sm text-primary" onClick={sendTranscript}>{t("plugins.recording.sendToChat")}</button><DropdownMenu><DropdownMenuTrigger asChild><Button variant="outline" size="sm"><Download className="h-4 w-4" />{t("plugins.recording.export")}<ChevronDown className="h-3.5 w-3.5" /></Button></DropdownMenuTrigger><DropdownMenuContent align="end" sideOffset={6} motionTone="compact" className="min-w-36">{["json", "txt", "md", "srt", "vtt"].map(format => <DropdownMenuItem key={format} onSelect={() => void exportTranscript(format)}>{t("plugins.recording.exportFormat", { format: format.toUpperCase() })}</DropdownMenuItem>)}</DropdownMenuContent></DropdownMenu></div></div>
                <div className="max-h-96 overflow-y-auto" style={{ scrollbarGutter: "stable" }}>{(segments ?? []).map((segment, i) => <div key={i} className="mb-3 break-words text-sm"><div className="mb-1 text-xs text-text-secondary"><span className="mr-3 font-mono">{formatDuration(segment.start_ms)}</span>{segment.speaker || t("plugins.recording.unknownSpeaker")}</div>{segment.text}</div>)}</div>
              </div>
            )}
          </div>
        )}
      </div>
      </div>
      {isDone && (
        <div className="shrink-0 border-t border-border-theme bg-bg-base px-8 py-3">
          <div className="mx-auto w-full max-w-2xl">
            <Button className="w-full" onClick={runMinutes} disabled={busy || generatingMinutes || !segments?.length}>
              <ListChecks className="h-4 w-4" />
              {generatingMinutes ? t("plugins.recording.generating") : minutes ? t("plugins.recording.regenerate") : t("plugins.recording.generateMinutes")}
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}

export const recordingPluginDefinition: PluginDefinition = {
  type: "recording", titleKey: "recording", descKey: "recordingDesc", fallbackTitle: "Recording", fallbackDesc: "Meeting recording and transcription", getTabTitle: ({ t }) => t?.("chatView.tools.recording", { defaultValue: "Recording" }) || "Recording", render: () => <RecordingPlugin />,
};
