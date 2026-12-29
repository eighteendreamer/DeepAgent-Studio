import { Check, CircleAlert, Copy, Ellipsis } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import "./copyFeedback.css";

type CopyState = "idle" | "pending" | "copied" | "failed";
export const COPY_HOLD_MS = 1800;
export const COPY_PENDING_MS = 150;

export function useCopyFeedback(successLabel?: string) {
  const { t } = useTranslation();
  const [state, setState] = useState<CopyState>("idle");
  const revision = useRef(0);
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => () => {
    revision.current++;
    window.clearTimeout(timer.current);
  }, []);

  async function run(write: () => Promise<void>) {
    // A second click renews the hold even if React sees the same success state.
    const current = ++revision.current;
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setState("pending"), COPY_PENDING_MS);
    try {
      await write();
      if (current !== revision.current) return;
      window.clearTimeout(timer.current);
      setState("copied");
      timer.current = window.setTimeout(() => setState("idle"), COPY_HOLD_MS);
    } catch {
      if (current !== revision.current) return;
      window.clearTimeout(timer.current);
      setState("failed");
    }
  }

  const status = state === "idle" ? "" : state === "copied" && successLabel
    ? successLabel : t(`copyFeedback.${state}`);
  return { state, status, run };
}

export function CopyIndicator({ feedback, label }: {
  feedback: ReturnType<typeof useCopyFeedback>;
  label?: string;
}) {
  const { state, status } = feedback;
  return (
    <span className="copy-indicator" data-copy-state={state}>
      <span className="copy-face" data-visible={state === "idle"}>{label ?? <Copy size={16} />}</span>
      <span className="copy-face" data-visible={state === "pending"}><Ellipsis size={16} /></span>
      <span className="copy-face copy-success" data-visible={state === "copied"}><Check size={16} /></span>
      <span className="copy-face copy-error" data-visible={state === "failed"}><CircleAlert size={16} /></span>
      <span role="status" className="sr-only">{status}</span>
    </span>
  );
}
