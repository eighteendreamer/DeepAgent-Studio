import { useCallback, useEffect, useRef, useState } from "react";
import { Check, Mic, MicOff, MonitorUp, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { listen } from "@tauri-apps/api/event";
import { skydiveOpen, skydiveClose, skydiveVoiceStart, skydiveVoiceStop } from "../api";
import { Button } from "./shadcn/button";

interface Props {
  open: boolean;
  onClose: () => void;
  onSubmit: (input: { skydiveSession: string; text: string; signal: AbortSignal }) => Promise<boolean | void>;
}

type Phase = "permission" | "opening" | "recording" | "idle" | "starting" | "transcribing" | "running";
type Session = { key?: string; controller: AbortController };

function release(key: string) {
  void skydiveClose(key).catch(() => console.error("[skydive] native session close failed"));
}

export function DASSkydivePanel({ open, onClose, onSubmit }: Props) {
  const { t } = useTranslation();
  const session = useRef<Session | null>(null);
  const close = useRef(onClose);
  close.current = onClose;
  const [phase, setPhase] = useState<Phase>("permission");
  const [task, setTask] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [screenPermission, setScreenPermission] = useState(true);
  const [voicePermission, setVoicePermission] = useState(true);

  const dispose = useCallback(() => {
    const previous = session.current;
    session.current = null;
    previous?.controller.abort();
    if (previous?.key) release(previous.key);
  }, []);

  const finishSession = useCallback(() => {
    dispose();
    close.current();
  }, [dispose]);

  useEffect(() => {
    if (!open) return;
    setPhase("permission");
    setTask("");
    setError(null);
    setScreenPermission(true);
    setVoicePermission(true);
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape") finishSession();
    };
    const unlisten = listen<string>("skydive://closed", ({ payload }) => {
      if (payload && payload === session.current?.key) finishSession();
    }).catch(() => undefined);
    window.addEventListener("keydown", escape);
    window.addEventListener("pagehide", finishSession);
    return () => {
      window.removeEventListener("keydown", escape);
      window.removeEventListener("pagehide", finishSession);
      void unlisten.then(remove => remove?.());
      dispose();
    };
  }, [open, dispose, finishSession]);

  const authorizeSession = async () => {
    if (session.current || !voicePermission) return;
    const active: Session = { controller: new AbortController() };
    session.current = active;
    setPhase("opening");
    setError(null);
    try {
      active.key = await skydiveOpen(screenPermission, voicePermission);
      if (active !== session.current) {
        release(active.key);
        return;
      }
      await skydiveVoiceStart(active.key);
      if (active === session.current) setPhase("recording");
    } catch (cause) {
      if (active !== session.current) return;
      dispose();
      setError(cause === "resources" ? t("composer.voice.resources") : t("skydive.voiceStartFailed", { error: String(cause) }));
      setPhase("permission");
    }
  };

  const toggleVoice = async () => {
    const active = session.current;
    if (!active?.key || (phase !== "recording" && phase !== "idle")) return;
    setError(null);
    const recording = phase === "recording";
    setPhase(recording ? "transcribing" : "starting");
    try {
      if (!recording) {
        await skydiveVoiceStart(active.key);
        if (session.current === active) {
          setTask("");
          setPhase("recording");
        }
        return;
      }
      const text = (await skydiveVoiceStop(active.key)).trim();
      if (session.current !== active) return;
      setTask(text);
      if (!text) setError(t("composer.voice.empty"));
      if (text) {
        setPhase("running");
        const submitted = await onSubmit({
          skydiveSession: active.key, text: "[DAS-Skydive] " + text, signal: active.controller.signal,
        });
        if (session.current !== active) return;
        if (!submitted) setError(t("skydive.notSubmitted"));
      }
      setPhase("idle");
    } catch (cause) {
      if (session.current !== active) return;
      setError(cause === "resources" ? t("composer.voice.resources") : t(recording ? "skydive.voiceStopFailed" : "skydive.voiceStartFailed", { error: String(cause) }));
      setPhase("idle");
    }
  };

  const listening = phase === "recording";
  const busy = !listening && phase !== "idle";
  const permissionBusy = phase === "opening";
  const permissionPrompt = phase === "permission" || permissionBusy;

  if (!open) return null;

  const displayText = error || task || (
    listening ? t("composer.voice.listening")
      : phase === "transcribing" ? t("composer.voice.transcribing")
      : phase === "starting" ? t("composer.voice.starting")
      : t("skydive.voicePlaceholder")
  );
  const indicatorClass = listening
    ? "bg-emerald-400 shadow-[0_0_12px_rgba(52,211,153,0.9)] animate-pulse"
    : busy
      ? "bg-sky-400 shadow-[0_0_12px_rgba(56,189,248,0.8)]"
      : "bg-white/35";

  if (permissionPrompt) {
    return (
      <div className="fixed inset-0 z-[100] flex items-center justify-center bg-black/35 px-4 backdrop-blur-sm" data-skydive-permissions>
        <section role="dialog" aria-modal="true" aria-labelledby="skydive-permission-title" aria-description={t("skydive.permissionDescription")} className="w-full max-w-[390px] rounded-2xl border border-border-theme bg-elevated-bg p-5 text-text-base shadow-2xl">
          <div className="flex items-center gap-3">
            <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-full bg-theme-accent/15 text-theme-accent">
              <MonitorUp className="h-5 w-5" />
            </div>
            <h2 id="skydive-permission-title" className="text-base font-semibold">{t("skydive.permissionTitle")}</h2>
          </div>
          <div className="mt-4 space-y-2">
            <label className="flex cursor-pointer items-center gap-3 rounded-xl border border-border-theme bg-sidebar-bg px-3 py-3">
              <input type="checkbox" disabled={permissionBusy} checked={screenPermission} onChange={event => setScreenPermission(event.target.checked)} className="sr-only" />
              <span className={`flex h-5 w-5 items-center justify-center rounded-md border ${screenPermission ? "border-theme-accent bg-theme-accent text-white" : "border-text-secondary"}`}>
                {screenPermission && <Check className="h-3.5 w-3.5" />}
              </span>
              <span className="text-sm">{t("skydive.screenPermission")}</span>
            </label>
            <label className="flex cursor-pointer items-center gap-3 rounded-xl border border-border-theme bg-sidebar-bg px-3 py-3">
              <input type="checkbox" disabled={permissionBusy} checked={voicePermission} onChange={event => setVoicePermission(event.target.checked)} className="sr-only" />
              <span className={`flex h-5 w-5 items-center justify-center rounded-md border ${voicePermission ? "border-theme-accent bg-theme-accent text-white" : "border-text-secondary"}`}>
                {voicePermission && <Check className="h-3.5 w-3.5" />}
              </span>
              <span className="text-sm">{t("skydive.voicePermission")}</span>
            </label>
          </div>
          {error && <p className="mt-3 text-xs text-red-500">{error}</p>}
          <div className="mt-5 flex justify-end gap-2">
            <Button variant="ghost" onClick={finishSession}>{t("skydive.cancel")}</Button>
            <Button onClick={() => void authorizeSession()} disabled={permissionBusy || !voicePermission}>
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
