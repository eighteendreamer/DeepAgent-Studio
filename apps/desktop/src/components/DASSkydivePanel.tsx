import { useCallback, useEffect, useRef, useState } from "react";
import { Check, Mic, MicOff, MonitorUp } from "lucide-react";
import { useTranslation } from "react-i18next";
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
 * Minimal Skydive island. Authorization starts whole-screen capture and voice
 * transcription. A final transcript is sent through the Harness factory.
 */
export function DASSkydivePanel({ open, onClose, onSubmit }: Props) {
  const { t } = useTranslation();
  const videoRef = useRef<HTMLVideoElement>(null);
  const streamRef = useRef<MediaStream | null>(null);
  const speechRef = useRef<SpeechRecognitionLike | null>(null);
  const taskRef = useRef("");
  const [task, setTask] = useState("");
  const [interim, setInterim] = useState("");
  const [capturing, setCapturing] = useState(false);
  const [listening, setListening] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [permissionPrompt, setPermissionPrompt] = useState(false);
  const [screenPermission, setScreenPermission] = useState(true);
  const [voicePermission, setVoicePermission] = useState(true);
  const [permissionBusy, setPermissionBusy] = useState(false);
  const [permissionError, setPermissionError] = useState<string | null>(null);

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

  const startCapture = useCallback(async () => {
    if (!navigator.mediaDevices?.getDisplayMedia) {
      const message = t("skydive.unsupported");
      setError(message);
      setPermissionError(message);
      return false;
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
      return true;
    } catch (cause) {
      const message = t("skydive.startFailed", { error: String(cause) });
      setError(message);
      setPermissionError(message);
      stopCapture();
      return false;
    }
  }, [stopCapture, t]);

  const requestVoicePermission = useCallback(async () => {
    if (!navigator.mediaDevices?.getUserMedia) {
      setPermissionError(t("skydive.voicePermissionFailed"));
      return false;
    }
    try {
      const audioStream = await navigator.mediaDevices.getUserMedia({ audio: true });
      audioStream.getTracks().forEach(track => track.stop());
      return true;
    } catch (cause) {
      setPermissionError(t("skydive.voicePermissionFailed") + " " + String(cause));
      return false;
    }
  }, [t]);

  const submitTask = useCallback(async (prompt: string) => {
    const video = videoRef.current;
    if (!prompt || !video || !capturing || video.videoWidth < 1 || video.videoHeight < 1) {
      setError(t("skydive.captureRequired"));
      return;
    }
    if (busy) return;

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
      await onSubmit("[DAS-Skydive] " + prompt, [attachment]);
    } catch (cause) {
      setError(t("skydive.testFailed", { error: String(cause) }));
    } finally {
      setBusy(false);
    }
  }, [capturing, busy, onSubmit, t]);

  const startVoice = useCallback(() => {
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
      setInterim(interimText);
      if (!finalText.trim()) return;

      const nextTask = taskRef.current + (taskRef.current ? " " : "") + finalText.trim();
      taskRef.current = nextTask;
      setTask(nextTask);
      stopVoice();
      void submitTask(nextTask);
    };
    recognition.onerror = () => {
      if (!speechRef.current) return;
      setError(t("skydive.voiceFailed"));
      stopVoice();
    };
    recognition.onend = () => {
      if (speechRef.current === recognition) {
        speechRef.current = null;
        setListening(false);
        setInterim("");
      }
    };
    speechRef.current = recognition;
    setListening(true);
    recognition.start();
  }, [stopVoice, submitTask, t]);

  const toggleVoice = useCallback(() => {
    if (listening) stopVoice();
    else if (!capturing) {
      void startCapture().then(captureStarted => {
        if (captureStarted) startVoice();
      });
    } else startVoice();
  }, [capturing, listening, startCapture, startVoice, stopVoice]);

  const authorizeSession = useCallback(async () => {
    setPermissionBusy(true);
    setPermissionError(null);
    const captureStarted = screenPermission ? await startCapture() : true;
    const voiceGranted = voicePermission ? await requestVoicePermission() : true;
    const allowed = captureStarted && voiceGranted;
    if (allowed) {
      setPermissionPrompt(false);
      if (voicePermission) startVoice();
    }
    setPermissionBusy(false);
  }, [requestVoicePermission, screenPermission, startCapture, startVoice, voicePermission]);

  useEffect(() => {
    if (!open) {
      stopVoice();
      stopCapture();
      return;
    }

    taskRef.current = "";
    setTask("");
    setInterim("");
    setError(null);
    setPermissionError(null);
    setPermissionPrompt(true);
    setScreenPermission(true);
    setVoicePermission(true);
    const handleEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("keydown", handleEscape);
    return () => {
      window.removeEventListener("keydown", handleEscape);
      stopVoice();
      stopCapture();
    };
  }, [open, onClose, stopCapture, stopVoice]);

  if (!open) return null;

  const displayText = error || interim || task || t("skydive.voicePlaceholder");
  const indicatorClass = listening
    ? "bg-emerald-400 shadow-[0_0_12px_rgba(52,211,153,0.9)] animate-pulse"
    : busy
      ? "bg-sky-400 shadow-[0_0_12px_rgba(56,189,248,0.8)]"
      : "bg-white/35";

  if (permissionPrompt) {
    return (
      <div className="fixed inset-0 z-[100] flex items-center justify-center bg-black/35 px-4 backdrop-blur-sm" data-skydive-permissions>
        <section role="dialog" aria-modal="true" aria-labelledby="skydive-permission-title" className="w-full max-w-[390px] rounded-2xl border border-border-theme bg-elevated-bg p-5 text-text-base shadow-2xl">
          <div className="flex items-center gap-3">
            <div className="flex h-10 w-10 items-center justify-center rounded-full bg-theme-accent/15 text-theme-accent">
              <MonitorUp className="h-5 w-5" />
            </div>
            <div>
              <h2 id="skydive-permission-title" className="text-base font-semibold">{t("skydive.permissionTitle")}</h2>
              <p className="mt-1 text-xs text-text-secondary">{t("skydive.permissionDescription")}</p>
            </div>
          </div>
          <div className="mt-4 space-y-2">
            <label className="flex cursor-pointer items-center gap-3 rounded-xl border border-border-theme bg-sidebar-bg px-3 py-3">
              <input type="checkbox" checked={screenPermission} onChange={event => setScreenPermission(event.target.checked)} className="sr-only" />
              <span className={`flex h-5 w-5 items-center justify-center rounded-md border ${screenPermission ? "border-theme-accent bg-theme-accent text-white" : "border-text-secondary"}`}>
                {screenPermission && <Check className="h-3.5 w-3.5" />}
              </span>
              <span className="text-sm">{t("skydive.screenPermission")}</span>
            </label>
            <label className="flex cursor-pointer items-center gap-3 rounded-xl border border-border-theme bg-sidebar-bg px-3 py-3">
              <input type="checkbox" checked={voicePermission} onChange={event => setVoicePermission(event.target.checked)} className="sr-only" />
              <span className={`flex h-5 w-5 items-center justify-center rounded-md border ${voicePermission ? "border-theme-accent bg-theme-accent text-white" : "border-text-secondary"}`}>
                {voicePermission && <Check className="h-3.5 w-3.5" />}
              </span>
              <span className="text-sm">{t("skydive.voicePermission")}</span>
            </label>
          </div>
          {permissionError && <p className="mt-3 text-xs text-red-500">{permissionError}</p>}
          <div className="mt-5 flex justify-end gap-2">
            <Button variant="ghost" onClick={onClose} disabled={permissionBusy}>{t("skydive.cancel")}</Button>
            <Button onClick={() => void authorizeSession()} disabled={permissionBusy || (!screenPermission && !voicePermission)}>
              {permissionBusy ? t("skydive.requestingPermission") : t("skydive.allowAndStart")}
            </Button>
          </div>
        </section>
      </div>
    );
  }

  return (
    <>
      <video ref={videoRef} className="pointer-events-none fixed h-px w-px opacity-0" muted playsInline aria-hidden="true" />
      <div className="pointer-events-none fixed inset-x-0 top-4 z-[90] flex justify-center px-4" data-skydive-panel>
        <div className="pointer-events-auto flex w-full max-w-[390px] items-center gap-3 rounded-full border border-black/10 bg-white/95 px-4 py-2.5 text-slate-700 shadow-[0_8px_30px_rgba(15,23,42,0.18)] backdrop-blur-xl dark:border-white/10 dark:bg-[#f7f7f5]/95 dark:text-slate-700">
          <span className={"h-2.5 w-2.5 shrink-0 rounded-full transition-colors " + indicatorClass} aria-hidden="true" />
          <p className="min-w-0 flex-1 truncate text-sm" aria-live="polite">{displayText}</p>
          <Button
            variant="ghost"
            size="icon"
            className={"h-8 w-8 shrink-0 rounded-full text-slate-500 hover:bg-slate-200/70 hover:text-slate-800 " + (listening ? "bg-slate-200/80" : "")}
            onClick={toggleVoice}
            disabled={busy}
            aria-label={listening ? t("skydive.stopVoice") : t("skydive.startVoice")}
          >
            {listening ? <Mic className="h-4 w-4" /> : <MicOff className="h-4 w-4" />}
          </Button>
        </div>
      </div>
    </>
  );
}
