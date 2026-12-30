import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { loadDictation, type DictationStatus as Status } from "../desktopSettingsApi";
import { message } from "./message";

/** Shared status only; no transcript is broadcast between application windows. */
export function DictationStatus() {
  const { t } = useTranslation();
  const [status, setStatus] = useState<Status | null>(null);
  useEffect(() => {
    let live = true;
    let unlisten: (() => void) | undefined;
    void loadDictation().then(value => { if (live) setStatus(value.status); }).catch(() => {});
    import("@tauri-apps/api/event").then(({ listen }) => listen<Status>("dictation://changed", event => {
      if (!live) return;
      setStatus(event.payload);
      if (event.payload.error) message.warning(event.payload.error);
    })).then(fn => { if (live) unlisten = fn; else fn(); }).catch(() => {});
    return () => { live = false; unlisten?.(); };
  }, []);
  if (!status || !["recording", "transcribing"].includes(status.phase)) return null;
  return <div role="status" className="pointer-events-none fixed bottom-6 left-1/2 z-[9999] -translate-x-1/2 rounded-lg border border-border-theme bg-white px-4 py-2 text-[13px] text-text-base shadow-sm">{status.phase === "recording" ? t("dictation.recording") : t("dictation.transcribing")}</div>;
}
