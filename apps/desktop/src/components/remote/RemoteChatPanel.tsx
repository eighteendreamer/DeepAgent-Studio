import { Button } from "../shadcn/button";
import { Composer } from "../Composer";
import { MarkdownText } from "../MarkdownText";
import { ImagePreviewTrigger } from "../ImagePreviewTrigger";
import { ProcessToolRow } from "../chat-timeline/ProcessToolRow";
import { projectRemoteTranscript } from "./remoteTranscript";
import type { ComposerAttachment, MessagePart, RunAttachment } from "../../types";
import { useEffect, useRef, useState } from "react";
import { X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { cancelRun, startChatV2 } from "../../api";
import type { RemoteTerminalBinding, RuntimeEvent } from "../../api";
import type { TerminalViewHandle } from "../terminal/terminalViewTypes";

interface RemoteChatPanelProps {
  connectionId: string | null;
  connected: boolean;
  terminal?: TerminalViewHandle | null;
  onClose: () => void;
}

interface ChatMessage {
  role: "user" | "assistant";
  text?: string;
  parts?: MessagePart[];
  images?: ComposerAttachment[];
}

const RUN_TIMEOUT_MS = 120_000;

export function RemoteChatPanel({ connectionId, connected, terminal, onClose }: RemoteChatPanelProps) {
  const { t } = useTranslation();
  const [input, setInput] = useState("");
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [sending, setSending] = useState(false);
  const [currentParts, setCurrentParts] = useState<MessagePart[]>([]);
  const [stopping, setStopping] = useState(false);
  // Runtime events arrive asynchronously. Keep refs alongside the rendered
  // state so the completion handler never reads a stale React closure.
  const partsRef = useRef<MessagePart[]>([]);
  const runIdRef = useRef<string | null>(null);
  const failureRef = useRef<string | null>(null);
  const messagesEndRef = useRef<HTMLDivElement>(null);
  const sessionIdRef = useRef<string | null>(null);
  const abortRef = useRef(false);
  useEffect(() => () => { abortRef.current = true; if (runIdRef.current) void cancelRun(runIdRef.current).catch(error => console.error("remote panel cancellation failed", error)); }, []);

  useEffect(() => {
    messagesEndRef.current?.scrollIntoView({ behavior: "auto", block: "end" });
  }, [messages, currentParts, sending]);

  const stop = async () => {
    if (!runIdRef.current || stopping) return;
    setStopping(true);
    abortRef.current = true;
    try {
      await cancelRun(runIdRef.current);
    } catch (error) {
      console.error("remote cancel_run failed:", error);
      setStopping(false);
    }
  };

  const handleSend = async (attachments: ComposerAttachment[] = []) => {
    const text = input.trim();
    const images = attachments.filter(item => item.kind === "image" && item.status === "ready" && item.originalPath);
    if ((!text && !images.length) || !connectionId || !connected || runIdRef.current) return;
    const runAttachments: RunAttachment[] = images.map(image => ({
      type: "image", id: image.id, path: image.originalPath!, media_type: image.mime, sha256: image.sha256 ?? null,
    }));
    setSending(true);
    setInput("");
    setCurrentParts([]);
    partsRef.current = [];
    failureRef.current = null;
    abortRef.current = false;

    const userMsg: ChatMessage = { role: "user", text, images };
    setMessages((prev) => [...prev, userMsg]);

    const runId = crypto.randomUUID();
    runIdRef.current = runId;
    let unlistenEvent: (() => void) | undefined;
    let unlistenCompleted: (() => void) | undefined;
    let timeoutId: ReturnType<typeof setTimeout> | undefined;
    const boundTerminal = terminal;
    let remoteTerminal: RemoteTerminalBinding | undefined;

    try {
      if (!boundTerminal) throw new Error(t("remoteChat.openTerminalFirst"));
      remoteTerminal = await boundTerminal.prepareForAi();
      if (abortRef.current) throw new Error(t("remoteChat.stopped"));
      const mod = await import("@tauri-apps/api/event");
      unlistenEvent = await mod.listen<unknown>("chat://event", (e) => {
        const raw = e.payload;
        const maybeEnvelope = raw as { run_id?: string; payload?: RuntimeEvent };
        if (maybeEnvelope && typeof maybeEnvelope === "object" && "run_id" in maybeEnvelope && "payload" in maybeEnvelope) {
          if (maybeEnvelope.run_id !== runId) return;
          if (maybeEnvelope.payload) handleRuntimeEvent(maybeEnvelope.payload);
        }
      });

      unlistenCompleted = await mod.listen<unknown>("session://completed", (e) => {
        const p = e.payload as { run_id?: string; session_id?: string | null; status?: string; error?: string | null };
        if (p && p.run_id === runId) {
          if (p.session_id) sessionIdRef.current = p.session_id;
          if (p.status === "failed") {
            failureRef.current = p.error || t("remoteChat.runFailed");
          }
          if (p.status === "cancelled") failureRef.current = t("remoteChat.stopped");
          abortRef.current = true;
        }
      });

      timeoutId = setTimeout(() => {
        failureRef.current = t("remoteChat.timeout");
        void cancelRun(runId).catch(error => console.error("remote timeout cancellation failed:", error));
        abortRef.current = true;
      }, RUN_TIMEOUT_MS);

      const ack = await startChatV2(text || t("remoteChat.viewAttachment"), {
        sessionId: sessionIdRef.current,
        envMode: "remote",
        connectionId,
        remoteTerminal,
        attachments: runAttachments,
        runId,
      });
      if (ack.session_id) sessionIdRef.current = ack.session_id;

      // Wait for completion or timeout
      await new Promise<void>((resolve) => {
        const check = () => {
          if (abortRef.current) {
            resolve();
          } else {
            setTimeout(check, 200);
          }
        };
        check();
      });

      const finalMsg: ChatMessage = {
        role: "assistant",
        parts: [...partsRef.current, ...(failureRef.current
          ? [{ kind: "text" as const, text: failureRef.current, tone: "error" as const }]
          : partsRef.current.length ? [] : [{ kind: "text" as const, text: t("remoteChat.noResponse") }])],
      };
      setMessages((prev) => [...prev, finalMsg]);
    } catch (err) {
      const errMsg: ChatMessage = {
        role: "assistant",
        parts: [...partsRef.current, {
          kind: "text", text: err instanceof Error ? err.message : String(err), tone: "error",
        }],
      };
      setMessages((prev) => [...prev, errMsg]);
    } finally {
      if (remoteTerminal) await boundTerminal?.returnControl(remoteTerminal).catch(error => console.error("returning remote terminal control failed", error));
      clearTimeout(timeoutId);
      unlistenEvent?.();
      unlistenCompleted?.();
      runIdRef.current = null;
      setCurrentParts([]);
      setSending(false);
      setStopping(false);
    }
  };

  const handleRuntimeEvent = (event: RuntimeEvent) => {
    partsRef.current = projectRemoteTranscript(partsRef.current, event);
    setCurrentParts(partsRef.current);
    if (event.type === "session_registered") {
      const sessionId = event.session_id;
      if (typeof sessionId === "string" && sessionId) sessionIdRef.current = sessionId;
    } else if (event.type === "run_completed" || event.type === "run_failed") {
      if (event.type === "run_failed" && !failureRef.current) {
        failureRef.current = String(event.reason ?? t("remoteChat.runFailed"));
      }
      abortRef.current = true;
    }
  };

  return (
    <section aria-label={t("remoteChat.title")} className="flex h-full min-h-0 w-full min-w-0 flex-col overflow-hidden bg-bg-base text-text-base">
      {/* Header */}
      <div className="flex shrink-0 items-center justify-between px-3 py-3">
        <div className="flex items-center gap-2">
          <img src="/logo.png" alt="logo" className="h-5 w-5" />
          <span className="text-[14px] font-semibold">{t("remoteChat.title")}</span>
        </div>
        <Button
          variant="ghost"
          size="icon"
          onClick={onClose}
          aria-label={t("remoteChat.collapse")}
          className="size-8 rounded-xl"
        >
          <X className="h-4 w-4" />
        </Button>
      </div>

      {/* Messages */}
      <div role="log" aria-label={t("remoteChat.history")} aria-live="off" className="min-h-0 min-w-0 flex-1 overflow-y-auto overscroll-contain px-4 py-4 space-y-5">
        {messages.length === 0 && !sending && (
          <div className="flex h-full flex-col items-center justify-center gap-2 text-center">
            <img src="/logo.png" alt="" className="size-8" />
            <p className="text-sm font-medium">{t("remoteChat.empty")}</p>
          </div>
        )}
        {messages.map((msg, i) => (
          <MessageBubble key={i} msg={msg} />
        ))}
        {sending && <MessageBubble msg={{ role: "assistant", parts: currentParts }} pending />}
        <div ref={messagesEndRef} />
      </div>

      <div className="shrink-0 p-2">
        <Composer value={input} onChange={setInput} onSubmit={attachments => void handleSend(attachments)} controls="remote"
          busy={sending || !connected} onStop={sending ? () => void stop() : undefined} stopping={stopping}
          placeholder={t("remoteChat.placeholder")} textareaMaxHeight={180} />
      </div>
    </section>
  );
}

function MessageBubble({ msg, pending = false }: { msg: ChatMessage; pending?: boolean }) {
  const { t } = useTranslation();
  return (
    <div className={`flex ${msg.role === "user" ? "justify-end" : "justify-start"}`}>
      <div
        className={`min-w-0 text-[13px] ${
          msg.role === "user"
            ? "max-w-[90%] rounded-xl bg-hover-bg px-3 py-2 text-text-base"
            : "w-full text-text-base"
        }`}
      >
        {msg.role === "user" ? <>
          {!!msg.images?.length && <div className="mb-2 flex flex-wrap gap-2">{msg.images.map(image => <ImagePreviewTrigger
            key={image.id} src={image.dataUrl ?? ""} alt={image.name}
            triggerClassName="rounded-lg border border-border-theme" imageClassName="max-h-32 max-w-full object-contain" />)}</div>}
          <div className="whitespace-pre-wrap break-words">{msg.text}</div>
        </>
          : msg.parts?.map((part, index) => part.kind === "text"
            ? <MarkdownText key={index} text={part.text} streaming={pending} tone={part.tone} className="min-w-0 break-words !text-[13px] [&_pre]:max-w-full" />
            : part.kind === "tool" ? <ProcessToolRow key={part.tool.call_id} tool={part.tool} /> : null)}
        {pending && !msg.parts?.length && <p role="status" className="text-text-secondary">{t("remoteChat.waiting")}</p>}
      </div>
    </div>
  );
}
