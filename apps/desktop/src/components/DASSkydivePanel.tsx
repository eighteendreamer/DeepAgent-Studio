import { useCallback, useEffect, useRef, useState } from "react";
import { Activity, Mic, MicOff, MonitorUp, MousePointer2, Square, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { getHarnessModelSelection } from "../harnessModelsApi";
import { attachmentIngest } from "../api";
import type { ComposerAttachment, PersistedAttachment } from "../types";
import { Button } from "./shadcn/button";

interface Props {
  open: boolean;
  onClose: () => void;
  onSubmit: (prompt: string, attachments: ComposerAttachment[]) => Promise<boolean | void>;
}

interface SpeechResultEvent extends Event {
  resultIndex: number;
  results: ArrayLike<ArrayLike<{ transcript: string }> & { isFinal: boolean }>;
}

interface SpeechRecognitionLike {
  lang: string;
  continuous: boolean;
  interimResults: boolean;
  onresult: ((event: SpeechResultEvent) => void) | null;
  onerror: ((event: Event) => void) | null;
  onend: (() => void) | null;
  start: () => void;
  stop: () => void;
}

type SpeechWindow = Window & {
  SpeechRecognition?: new () => SpeechRecognitionLike;
  webkitSpeechRecognition?: new () => SpeechRecognitionLike;
};

function attachmentFromPersisted(attachment: PersistedAttachment, dataUrl: string): ComposerAttachment {
  return {
    id: attachment.id,
    kind: "image",
    name: attachment.name,
    mime: attachment.mime,
    size: attachment.size_bytes,
    source: "picker",
    dataUrl,
    originalPath: attachment.original_path ?? undefined,
    sha256: attachment.sha256 ?? undefined,
    status: attachment.status === "ready" ? "ready" : "error",
    error: attachment.message ?? undefined,
  };
}

/**
 * DAS-Skydive MVP island. The capture stream stays hidden and is only used to
 * produce the temporary frame sent through the existing Harness model factory.
 */
export function DASSkydivePanel({ open, onClose, onSubmit }: Props) {
  const { t } = useTranslation();
  const videoRef = useRef<HTMLVideoElement>(null);
  const streamRef = useRef<MediaStream | null>(null);
  const speechRef = useRef<SpeechRecognitionLike | null>(null);
  const [model, setModel] = useState<string | null>(null);
  const [task, setTask] = useState("");
  const [interim, setInterim] = useState("");
  const [capturing, setCapturing] = useState(false);
  const [listening, setListening] = useState(false);
  const [busy, setBusy] = useState(false);
  const [sent, setSent] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const stopVoice = useCallback(() => {
    speechRef.current?.stop();
    speechRef.current = null;
    setListening(false);
    setInterim("");
  }, []);

  const stopCapture = useCallback(() => {
    streamRef.current?.getTracks().forEach(track => track.stop());
    streamRef.current = null;
    if (videoRef.current) videoRef.current.srcObject = null;
    setCapturing(false);
  }, []);

  useEffect(() => {
    if (!open) {
      stopVoice();
      stopCapture();
      return;
    }
    let cancelled = false;
    void getHarnessModelSelection()
      .then(selection => {
        if (!cancelled) {
          setModel(selection ? (selection.displayName || selection.modelName) + " · " + selection.protocol : null);
        }
      })
      .catch(() => {
        if (!cancelled) setModel(null);
      });
    return () => {
      cancelled = true;
      stopVoice();
      stopCapture();
    };
  }, [open, stopCapture, stopVoice]);

  const startCapture = useCallback(async () => {
    setError(null);
    setSent(false);
    if (!navigator.mediaDevices?.getDisplayMedia) {
      setError(t("skydive.unsupported"));
      return;
    }
    try {
      stopCapture();
      const stream = await navigator.mediaDevices.getDisplayMedia({
        video: { frameRate: { ideal: 15, max: 30 }, displaySurface: "monitor" } as MediaTrackConstraints,
        audio: false,
      });
      streamRef.current = stream;
      const track = stream.getVideoTracks()[0];
      track?.addEventListener("ended", stopCapture, { once: true });
      if (videoRef.current) {
        videoRef.current.srcObject = stream;
        await videoRef.current.play();
      }
      setCapturing(true);
    } catch (cause) {
      setError(t("skydive.startFailed", { error: String(cause) }));
      stopCapture();
    }
  }, [stopCapture, t]);

  const toggleVoice = useCallback(() => {
    if (listening) {
      stopVoice();
      return;
    }
    const SpeechRecognition = (window as SpeechWindow).SpeechRecognition ?? (window as SpeechWindow).webkitSpeechRecognition;
    if (!SpeechRecognition) {
      setError(t("skydive.voiceUnsupported"));
      return;
    }
    setError(null);
    const recognition = new SpeechRecognition();
    recognition.lang = "zh-CN";
    recognition.continuous = true;
    recognition.interimResults = true;
    recognition.onresult = event => {
      let finalText = "";
      let interimText = "";
      for (let index = event.resultIndex; index < event.results.length; index += 1) {
        const result = event.results[index];
        if (result.isFinal) finalText += result[0]?.transcript ?? "";
        else interimText += result[0]?.transcript ?? "";
      }
      if (finalText) {
        setTask(previous => previous + (previous ? " " : "") + finalText.trim());
      }
      setInterim(interimText);
    };
    recognition.onerror = () => {
      setError(t("skydive.voiceFailed"));
      stopVoice();
    };
    recognition.onend = () => {
      speechRef.current = null;
      setListening(false);
      setInterim("");
    };
    speechRef.current = recognition;
    setListening(true);
    recognition.start();
  }, [listening, stopVoice, t]);

  const executeProbe = useCallback(async () => {
    const prompt = task.trim();
    const video = videoRef.current;
    if (!prompt || !video || !capturing || video.videoWidth < 1 || video.videoHeight < 1) {
      setError(t("skydive.taskRequired"));
      return;
    }
    stopVoice();
    setBusy(true);
    setError(null);
    try {
      const canvas = document.createElement("canvas");
      canvas.width = video.videoWidth;
      canvas.height = video.videoHeight;
      canvas.getContext("2d")?.drawImage(video, 0, 0, canvas.width, canvas.height);
      const dataUrl = canvas.toDataURL("image/jpeg", 0.82);
      const persisted = await attachmentIngest({
        session_id: "skydive-mvp",
        kind: "image",
        name: "skydive-frame.jpg",
        mime: "image/jpeg",
        source: "picker",
        data_url: dataUrl,
      });
      const attachment = attachmentFromPersisted(persisted, dataUrl);
      if (attachment.status !== "ready" || !attachment.originalPath) {
        throw new Error(attachment.error || t("skydive.saveFrameFailed"));
      }
      await onSubmit("[DAS-Skydive MVP] " + prompt, [attachment]);
      setSent(true);
    } catch (cause) {
      setError(t("skydive.testFailed", { error: String(cause) }));
    } finally {
      setBusy(false);
    }
  }, [capturing, onSubmit, stopVoice, t, task]);

  if (!open) return null;

  return (
    <>
      <video ref={videoRef} className="pointer-events-none fixed h-px w-px opacity-0" muted playsInline aria-hidden="true" />
      <div className="pointer-events-none fixed inset-x-0 top-4 z-[90] flex justify-center px-4" data-skydive-panel>
        <section className="pointer-events-auto w-full max-w-[520px] rounded-[28px] border border-white/10 bg-[#171719]/95 p-2 text-white shadow-2xl backdrop-blur-xl">
          <header className="flex items-center gap-3 px-3 py-2">
            <div className={"flex h-9 w-9 items-center justify-center rounded-full " + (capturing ? "bg-emerald-500/20 text-emerald-300" : "bg-white/10 text-white/70")}>
              {capturing ? <Activity className="h-4 w-4" /> : <MonitorUp className="h-4 w-4" />}
            </div>
            <div className="min-w-0 flex-1">
              <p className="text-sm font-semibold">DAS-Skydive</p>
              <p className="truncate text-[11px] text-white/50">{model ? t("skydive.harnessModel", { model }) : t("skydive.loadingModel")}</p>
            </div>
            <span className="text-[11px] text-white/50">{capturing ? t("skydive.capturingWholeScreen") : t("skydive.chooseWholeScreen")}</span>
            <Button variant="ghost" size="icon" className="h-8 w-8 text-white/60 hover:bg-white/10 hover:text-white" onClick={onClose} aria-label={t("skydive.close")}>
              <X className="h-4 w-4" />
            </Button>
          </header>
          <div className="rounded-[22px] border border-white/10 bg-black/40 px-4 py-3">
            <div className="flex items-start gap-3">
              <MousePointer2 className="mt-1 h-4 w-4 shrink-0 text-sky-300" />
              <p className="min-h-10 flex-1 text-sm leading-6 text-white/85">{interim || task || t("skydive.voicePlaceholder")}</p>
            </div>
            {sent && <p className="mt-2 text-[11px] text-emerald-300">{t("skydive.sentToHarness")}</p>}
            {error && <p className="mt-2 text-[11px] text-red-300">{error}</p>}
          </div>
          <div className="flex items-center gap-2 px-2 pb-1 pt-2">
            <Button size="sm" variant={capturing ? "secondary" : "default"} onClick={() => void startCapture()} disabled={busy || capturing}>
              <MonitorUp className="mr-1.5 h-4 w-4" />
              {capturing ? t("skydive.screenReady") : t("skydive.startWholeScreen")}
            </Button>
            <Button size="sm" variant={listening ? "destructive" : "outline"} onClick={toggleVoice} disabled={busy}>
              {listening ? <MicOff className="mr-1.5 h-4 w-4" /> : <Mic className="mr-1.5 h-4 w-4" />}
              {listening ? t("skydive.stopVoice") : t("skydive.startVoice")}
            </Button>
            <Button size="sm" variant="secondary" className="ml-auto" onClick={() => void executeProbe()} disabled={!capturing || busy} data-skydive-execute>
              <Square className="mr-1.5 h-3.5 w-3.5 fill-current" />
              {busy ? t("skydive.executing") : t("skydive.execute")}
            </Button>
          </div>
        </section>
      </div>
    </>
  );
}
