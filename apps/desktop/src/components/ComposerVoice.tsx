import { useLayoutEffect, useRef, useState } from "react";
import { Loader2, Square, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { HoverInfo } from "./ui/HoverInfo";
import { Button } from "./shadcn/button";
import { maskThreadText } from "./settings/appearancePreferences";

type Update =
  | { kind: "listening" | "transcribing" }
  | { kind: "level"; peak: number; seconds: number }
  | { kind: "preview"; text: string };

export type VoiceError = "resources" | "microphone" | "busy" | "empty" | "failed";

export function ComposerVoice({ onEnd, streamerMode }: {
  onEnd: (text: string, error?: VoiceError) => void;
  streamerMode: boolean;
}) {
  const { t } = useTranslation();
  const [phase, setPhase] = useState<"starting" | "listening" | "transcribing">("starting");
  const [seconds, setSeconds] = useState(0);
  const [levels, setLevels] = useState(() => Array<number>(180).fill(0));
  const [preview, setPreview] = useState("");
  const controls = useRef<HTMLDivElement>(null);
  const previewRef = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const view = previewRef.current;
    if (view) view.scrollTop = view.scrollHeight;
  }, [preview]);
  const stop = useRef((_discard: boolean) => {});
  const finish = useRef(onEnd);
  useLayoutEffect(() => { finish.current = onEnd; });

  useLayoutEffect(() => {
    const frame = controls.current?.closest(".composer-frame");
    // Custom-protocol WebViews may not expose the secure-context randomUUID API.
    const id = crypto.randomUUID?.() ?? Array.from(crypto.getRandomValues(new Uint8Array(16)),
      byte => byte.toString(16).padStart(2, "0")).join("");
    let active = true;
    let listening = false;
    let signal: ((discard: boolean) => Promise<void>) | undefined;
    const end = (text = "", error?: VoiceError) => {
      if (!active) return;
      active = false;
      finish.current(text, error);
    };
    const discardCapture = () => { void signal?.(true).catch(() => {}); };
    stop.current = discard => {
      if (!active) return;
      if (discard) {
        discardCapture();
        end();
      } else if (listening) {
        listening = false;
        setPhase("transcribing");
        void signal?.(false).catch(() => { discardCapture(); end("", "failed"); });
      }
    };
    const keyDown = (event: KeyboardEvent) => {
      if (!active || event.isComposing || event.keyCode === 229) return;
      if (event.key !== "Escape" && event.key !== "Enter") return;
      if (event.target !== document.body && !frame?.contains(event.target as Node)) return;
      if (event.key === "Enter" && event.target instanceof HTMLButtonElement) return;
      event.preventDefault();
      event.stopPropagation();
      if (!event.repeat) stop.current(event.key === "Escape");
    };
    const leave = () => stop.current(true);
    const visibility = () => { if (document.hidden) leave(); };
    document.addEventListener("visibilitychange", visibility);
    window.addEventListener("keydown", keyDown, true);
    window.addEventListener("pagehide", leave);
    void (async () => {
      const { Channel, invoke } = await import("@tauri-apps/api/core");
      if (!active) return;
      signal = discard => invoke<void>("composer_voice_stop", { id, discard });
      const updates = new Channel<Update>(update => {
        if (!active) {
          // The start command may have reached the host after an early cancel.
          if (update.kind === "listening") discardCapture();
          return;
        }
        switch (update.kind) {
          case "listening":
            listening = true;
            setPhase("listening");
            break;
          case "level":
            setSeconds(update.seconds);
            setLevels(bars => [...bars.slice(1), Math.sqrt(update.peak / 32768)]);
            break;
          case "preview":
            setPreview(update.text);
            break;
          case "transcribing":
            listening = false;
            setPhase("transcribing");
            break;
        }
      });
      const text = await invoke<string>("composer_voice_start", { id, updates });
      end(text.trim());
    })().catch(error => {
      const code = String(error);
      end("", code === "resources" || code === "microphone" || code === "busy" || code === "empty" ? code : "failed");
    });
    return () => {
      document.removeEventListener("visibilitychange", visibility);
      window.removeEventListener("keydown", keyDown, true);
      window.removeEventListener("pagehide", leave);
      if (active) { active = false; discardCapture(); }
    };
  }, []);

  const cancel = t("composer.voice.cancel");
  const done = t("composer.voice.finish");
  const label = t(`composer.voice.${phase}`);
  return <div ref={controls} className="mt-2.5 min-w-0" data-voice-phase={phase}>
    <div ref={previewRef} role="status" className="mb-1 max-h-10 overflow-hidden break-words text-sm leading-5 text-text-secondary">
      {preview && phase === "listening" ? streamerMode ? maskThreadText(preview) : preview : label}
    </div>
    <div className="flex h-8 items-center gap-3">
      <HoverInfo content={cancel}>
        <Button type="button" size="icon" variant="ghost" aria-label={cancel} onClick={() => stop.current(true)}>
          <X className="size-4" />
        </Button>
      </HoverInfo>
      <span className="shrink-0 text-sm tabular-nums text-text-base">
        {String(Math.floor(seconds / 60)).padStart(2, "0")}:{String(seconds % 60).padStart(2, "0")}
      </span>
      <div aria-hidden="true" className="flex h-6 min-w-0 flex-1 items-center justify-end gap-[3px] overflow-hidden">
        {levels.map((level, i) => <span key={i}
          className="w-[3px] shrink-0 rounded-full bg-[var(--theme-accent)] transition-[height] duration-75 motion-reduce:transition-none"
          style={{ height: 2 + Math.round(22 * level), opacity: level ? 1 : 0.32 }} />)}
      </div>
      <HoverInfo content={phase === "listening" ? done : label}>
        <button type="button" aria-label={phase === "listening" ? done : label} disabled={phase !== "listening"}
          className="composer-send-btn bg-red-600 text-white enabled:hover:bg-red-700 disabled:bg-transparent disabled:text-text-secondary"
          onClick={() => stop.current(false)}>
          {phase === "listening" ? <Square size={14} fill="currentColor" /> : <Loader2 className="size-4 animate-spin motion-reduce:animate-none" />}
        </button>
      </HoverInfo>
    </div>
  </div>;
}
