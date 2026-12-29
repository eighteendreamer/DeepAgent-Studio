import { createRoot, type Root } from "react-dom/client";
import { useEffect, useState } from "react";
import { CircleAlert, CircleCheck, Info, LoaderCircle, TriangleAlert } from "lucide-react";
import { useTranslation } from "react-i18next";
import { COPY_HOLD_MS, COPY_PENDING_MS } from "./ui/CopyFeedback";

// A dependency-free, imperative toast/message API (antd-style):
//   message.error("..."), message.success("..."), message.info("..."),
//   message.warning("...").
// It lazily mounts a single fixed container at the top-center of the window and
// renders an animated stack of auto-dismissing notices.

type MessageType = "success" | "error" | "info" | "warning";

interface Notice {
  id: number;
  type: MessageType;
  text: string;
  duration: number;
  copy?: boolean;
}

const TYPE_META: Record<MessageType, { icon: typeof CircleCheck; color: string }> = {
  success: { icon: CircleCheck, color: "text-green-500" },
  error: { icon: CircleAlert, color: "text-red-500" },
  info: { icon: Info, color: "text-blue-500" },
  warning: { icon: TriangleAlert, color: "text-amber-500" },
};

// Module-level bridge so the imperative API can push into the mounted host.
let pushNotice: ((n: Omit<Notice, "id">) => void) | null = null;
const pendingNotices: Omit<Notice, "id">[] = [];
let seq = 0;
let root: Root | null = null;

function ensureHost() {
  if (root) return;
  const el = document.createElement("div");
  el.id = "message-root";
  document.body.appendChild(el);
  root = createRoot(el);
  root.render(<MessageHost />);
}

function MessageHost() {
  const [notices, setNotices] = useState<Notice[]>([]);

  useEffect(() => {
    pushNotice = (n) => {
      const id = ++seq;
      setNotices((prev) => [...(n.copy ? prev.filter(x => !x.copy) : prev), { ...n, id }]);
      if (!n.duration) return;
      window.setTimeout(() => {
        setNotices((prev) => prev.filter((x) => x.id !== id));
      }, n.duration);
    };
    pendingNotices.splice(0).forEach(pushNotice);
    return () => {
      pushNotice = null;
    };
  }, []);

  const copy = notices.find(n => n.copy);
  return <>
    <div className="fixed top-[calc(var(--app-content-top,0px)+1rem)] inset-x-0 z-[9999] flex flex-col items-center gap-2 pointer-events-none">
      {notices.filter(n => !n.copy).map((n) => {
        const meta = TYPE_META[n.type];
        return (
          <div
            key={n.id}
            role={n.type === "error" || n.type === "warning" ? "alert" : "status"}
            aria-atomic="true"
            className="message-notice ui-overlay pointer-events-auto flex items-center gap-2.5 bg-white border border-border-theme rounded-lg shadow-[0_6px_24px_rgb(0,0,0,0.12)] px-4 py-2.5 max-w-[480px]"
          >
            <meta.icon className={`${meta.color} size-4 shrink-0`} />
            <span className="text-[13px] text-text-base">{n.text}</span>
          </div>
        );
      })}
    </div>
    {copy && <CopyNotice notice={copy} />}
  </>;
}

function CopyNotice({ notice }: { notice: Notice }) {
  const { t } = useTranslation();
  return <div role="status" aria-atomic="true" className={`copy-notice ui-overlay ${notice.type === "info" ? "text-text-secondary" : "copy-" + notice.type}`}>
    {notice.type === "info" ? <LoaderCircle size={16} className="motion-safe:animate-spin" /> :
      notice.type === "error" ? <CircleAlert size={16} /> : <CircleCheck size={16} />}
    {t(`copyFeedback.${notice.text}`)}
  </div>;
}

function show(type: MessageType, text: string, duration = 3000, copy = false) {
  ensureHost();
  // Keep startup notices until the lazy host has registered its pusher.
  if (pushNotice) {
    pushNotice({ type, text, duration, copy });
  } else {
    pendingNotices.push({ type, text, duration, copy });
  }
}

// Menu triggers unmount after selection. The shared host owns the single result.
let latestCopy = 0;
async function copyWithNotice(target: "name" | "path" | "text", write: () => void | Promise<void>) {
  const revision = ++latestCopy;
  const waiting = window.setTimeout(() => {
    if (revision === latestCopy) show("info", "pending", 0, true);
  }, COPY_PENDING_MS);
  try {
    await write();
    if (revision === latestCopy) show("success", target, COPY_HOLD_MS, true);
  } catch {
    if (revision === latestCopy) show("error", "failed", COPY_HOLD_MS, true);
  } finally {
    window.clearTimeout(waiting);
  }
}

export const message = {
  copy: copyWithNotice,
  success: (text: string, duration?: number) => show("success", text, duration),
  error: (text: string, duration?: number) => show("error", text, duration),
  info: (text: string, duration?: number) => show("info", text, duration),
  warning: (text: string, duration?: number) => show("warning", text, duration),
};
