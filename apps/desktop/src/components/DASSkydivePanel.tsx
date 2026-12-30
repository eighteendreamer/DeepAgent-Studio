import { useCallback, useEffect, useRef, useState } from "react";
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
 * Minimal Skydive probe. The browser owns the short-lived display stream for
 * the preview. Model dispatch deliberately goes through the existing Harness
 * submit path so provider protocols remain behind the model factory.
 */
export function DASSkydivePanel({ open, onClose, onSubmit }: Props) {
  const { t } = useTranslation();
  const videoRef = useRef<HTMLVideoElement>(null);
  const streamRef = useRef<MediaStream | null>(null);
  const [model, setModel] = useState<string | null>(null);
  const [task, setTask] = useState("");
  const [capturing, setCapturing] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const stopCapture = useCallback(() => {
    streamRef.current?.getTracks().forEach(track => track.stop());
    streamRef.current = null;
    if (videoRef.current) videoRef.current.srcObject = null;
    setCapturing(false);
  }, []);

  useEffect(() => {
    if (!open) {
      stopCapture();
      return;
    }
    let cancelled = false;
    void getHarnessModelSelection()
      .then(selection => {
        if (!cancelled) setModel(selection ? `${selection.displayName || selection.modelName} · ${selection.protocol}` : null);
      })
      .catch(() => {
        if (!cancelled) setModel(null);
      });
    return () => {
      cancelled = true;
      stopCapture();
    };
  }, [open, stopCapture]);

  const startCapture = useCallback(async () => {
    setError(null);
    if (!navigator.mediaDevices?.getDisplayMedia) {
      setError(t("skydive.unsupported"));
      return;
    }
    try {
      stopCapture();
      const stream = await navigator.mediaDevices.getDisplayMedia({
        video: { frameRate: { ideal: 15, max: 30 } },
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
  }, [stopCapture]);

  const executeProbe = useCallback(async () => {
    const prompt = task.trim();
    const video = videoRef.current;
    if (!prompt || !video || !capturing || video.videoWidth < 1 || video.videoHeight < 1) {
      setError(t("skydive.taskRequired"));
      return;
    }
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
      await onSubmit(`[DAS-Skydive MVP] ${prompt}`, [attachment]);
    } catch (cause) {
      setError(t("skydive.testFailed", { error: String(cause) }));
    } finally {
      setBusy(false);
    }
  }, [capturing, onSubmit, task]);

  if (!open) return null;

  return (
    <div className="fixed inset-0 z-[80] flex items-center justify-center bg-black/35 p-6" data-skydive-panel>
      <section className="w-full max-w-3xl overflow-hidden rounded-2xl border border-border-theme bg-elevated-bg shadow-2xl">
        <header className="flex items-center justify-between border-b border-border-theme px-5 py-4">
          <div>
            <h2 className="text-base font-semibold text-text-base">DAS-Skydive MVP</h2>
          <p className="mt-1 text-xs text-text-secondary">
              {model ? t("skydive.harnessModel", { model }) : t("skydive.loadingModel")}
            </p>
          </div>
          <Button variant="ghost" size="sm" onClick={onClose}>{t("skydive.close")}</Button>
        </header>
        <div className="grid gap-4 p-5 md:grid-cols-[1.35fr_1fr]">
          <div className="overflow-hidden rounded-xl border border-border-theme bg-black">
            <video ref={videoRef} className="aspect-video w-full object-contain" muted playsInline />
            <div className="flex items-center justify-between border-t border-white/10 px-3 py-2 text-xs text-white/70">
              <span>{capturing ? t("skydive.capturing") : t("skydive.notCapturing")}</span>
              <span>{t("skydive.harnessRoute")}</span>
            </div>
          </div>
          <div className="flex flex-col gap-3">
            <div className="rounded-xl border border-border-theme bg-sidebar-bg p-3 text-xs leading-5 text-text-secondary">
              {t("skydive.description")}
            </div>
            <textarea
              value={task}
              onChange={event => setTask(event.target.value)}
              placeholder={t("skydive.taskPlaceholder")}
              className="min-h-24 resize-none rounded-xl border border-border-theme bg-sidebar-bg px-3 py-2 text-sm text-text-base outline-none placeholder:text-text-secondary focus:border-theme-accent"
              disabled={busy}
            />
            <div className="flex gap-2">
              <Button size="sm" onClick={() => void startCapture()} disabled={busy} data-skydive-start>
                {capturing ? t("skydive.restartCapture") : t("skydive.startCapture")}
              </Button>
              <Button size="sm" variant="outline" onClick={stopCapture} disabled={!capturing || busy}>
                {t("skydive.stopCapture")}
              </Button>
              <Button size="sm" variant="secondary" onClick={() => void executeProbe()} disabled={!capturing || busy} data-skydive-execute>
                {busy ? t("skydive.executing") : t("skydive.execute")}
              </Button>
            </div>
            {error && <p className="text-xs text-red-500">{error}</p>}
          </div>
        </div>
      </section>
    </div>
  );
}
