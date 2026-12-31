import { useCallback, useEffect, useRef, useState } from "react";
import { Check, Mic, MicOff, MonitorUp, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { skydiveCaptureScreen, skydiveVoiceCancel, skydiveVoiceStart, skydiveVoiceStop } from "../api";
import type { ComposerAttachment, PersistedAttachment } from "../types";
import { Button } from "./shadcn/button";

interface Props {
  open: boolean;
  onClose: () => void;
  onSubmit: (prompt: string, attachments: ComposerAttachment[]) => Promise<boolean | void>;
}

function attachmentFromPersisted(attachment: PersistedAttachment, dataUrl?: string): ComposerAttachment {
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
  const voiceActiveRef = useRef(false);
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

  const stopCapture = useCallback(() => {
    setCapturing(false);
  }, []);

  const startCapture = useCallback(async () => {
    try {
      await skydiveCaptureScreen();
      setCapturing(true);
      return true;
    } catch (cause) {
      const message = t("skydive.nativeCaptureFailed", { error: String(cause) });
      setError(message);
      setPermissionError(message);
      return false;
    }
  }, [t]);

  const submitTask = useCallback(async (prompt: string) => {
    if (!prompt || !capturing) {
      setError(t("skydive.captureRequired"));
      return;
    }
    if (busy) return;

    setBusy(true);
    setError(null);
    try {
      const persisted = await skydiveCaptureScreen();
      const attachment = attachmentFromPersisted(persisted);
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

  const startVoice = useCallback(async () => {
    if (voiceActiveRef.current) return true;
    try {
      await skydiveVoiceStart();
      voiceActiveRef.current = true;
      setListening(true);
      setInterim("正在录音…");
      setError(null);
      return true;
    } catch (cause) {
      const message = t("skydive.voiceStartFailed", { error: String(cause) });
      setError(message);
      setPermissionError(message);
      return false;
    }
  }, [t]);

  const stopVoice = useCallback(async () => {
    if (!voiceActiveRef.current) {
      setListening(false);
      return;
    }
    voiceActiveRef.current = false;
    setListening(false);
    setInterim("");
    try {
      const text = (await skydiveVoiceStop()).trim();
      if (!text) return;
      const nextTask = taskRef.current + (taskRef.current ? " " : "") + text;
      taskRef.current = nextTask;
      setTask(nextTask);
      void submitTask(nextTask);
    } catch (cause) {
      setError(t("skydive.voiceStopFailed", { error: String(cause) }));
    }
  }, [submitTask, t]);

  const cancelVoice = useCallback(async () => {
    if (!voiceActiveRef.current) return;
    voiceActiveRef.current = false;
    setListening(false);
    setInterim("");
    await skydiveVoiceCancel().catch(() => undefined);
  }, []);

  const toggleVoice = useCallback(() => {
    if (listening) {
      void stopVoice();
      return;
    }
    if (!capturing) {
      void startCapture().then(captureStarted => {
        if (captureStarted) void startVoice();
      });
      return;
    }
    void startVoice();
  }, [capturing, listening, startCapture, startVoice, stopVoice]);

  const authorizeSession = useCallback(async () => {
    setPermissionBusy(true);
    setPermissionError(null);
    const captureStarted = screenPermission ? await startCapture() : true;
    const voiceStarted = voicePermission ? await startVoice() : true;
    const allowed = captureStarted && voiceStarted;
    if (allowed) {
      setPermissionPrompt(false);
    }
    setPermissionBusy(false);
  }, [screenPermission, startCapture, startVoice, voicePermission]);

  const finishSession = useCallback(async () => {
    await cancelVoice();
    stopCapture();
    onClose();
  }, [cancelVoice, onClose, stopCapture]);

  useEffect(() => {
    if (!open) {
      void cancelVoice();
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
      if (event.key === "Escape") void finishSession();
    };
    window.addEventListener("keydown", handleEscape);
    return () => {
      window.removeEventListener("keydown", handleEscape);
      void cancelVoice();
      stopCapture();
    };
  }, [cancelVoice, finishSession, open, stopCapture]);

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
          <Button
            variant="ghost"
            size="icon"
            className="h-10 w-10 shrink-0 rounded-full text-slate-500 hover:bg-slate-200/70 hover:text-slate-800"
            onClick={() => void finishSession()}
            aria-label={t("skydive.close")}
            title={t("skydive.close")}
          >
            <X className="h-5 w-5" />
          </Button>
        </div>
      </div>
    </>
  );
}
