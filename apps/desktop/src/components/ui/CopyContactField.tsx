import { Check, CircleAlert, Copy, Ellipsis } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { writeClipboardText } from "../../clipboard";

interface CopyContactFieldProps {
  label: string;
  value: string;
  icon: ReactNode;
  autoFocus?: boolean;
}

export function CopyContactField({ label, value, icon, autoFocus }: CopyContactFieldProps) {
  const { t } = useTranslation();
  const [state, setState] = useState<"idle" | "pending" | "copied" | "failed">("idle");
  const writing = useRef(false);
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => () => {
    writing.current = false;
    window.clearTimeout(timer.current);
  }, []);

  async function handleCopy() {
    if (writing.current) return;
    writing.current = true;
    window.clearTimeout(timer.current);
    // Most writes finish within a frame. Only show waiting feedback on a slow clipboard.
    timer.current = window.setTimeout(() => setState("pending"), 150);
    try {
      await writeClipboardText(value);
      if (!writing.current) return;
      window.clearTimeout(timer.current);
      setState("copied");
      timer.current = window.setTimeout(() => setState("idle"), 1600);
    } catch {
      window.clearTimeout(timer.current);
      setState("failed");
    } finally {
      writing.current = false;
    }
  }

  return (
    <button type="button" className="contact-copy-field" autoFocus={autoFocus} data-state={state}
      onClick={handleCopy} aria-label={`${t("settings.about.contactDialog.clickToCopy")} ${label} ${value}`}>
      <span>{icon}</span>
      <span><small>{label}</small>{value}</span>
      <span className="contact-copy-message">
        <span role="status">{state !== "idle" && t(`settings.about.contactDialog.${state}`)}</span>
      </span>
      <span className="contact-copy-indicator" aria-hidden="true">
        <Copy size={16} data-active={state === "idle"} />
        <Ellipsis size={16} data-active={state === "pending"} />
        <Check size={16} data-active={state === "copied"} />
        <CircleAlert size={16} data-active={state === "failed"} />
      </span>
    </button>
  );
}
