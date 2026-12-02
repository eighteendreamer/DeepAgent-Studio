import { Button } from "../shadcn/button";
import { Textarea } from "../shadcn/textarea";
import { MarkdownText } from "../MarkdownText";
import { useEffect, useRef, useState } from "react";
import { Send, X, Wrench } from "lucide-react";
import { startChatV2 } from "../../api";
import type { RuntimeEvent } from "../../api";

interface RemoteChatPanelProps {
  connectionId: string | null;
  connected: boolean;
  onClose: () => void;
}

interface ToolCallDisplay {
  callId: string;
  name: string;
  status: "running" | "done" | "error";
  summary: string;
}

interface ChatMessage {
  role: "user" | "assistant";
  text: string;
  toolCalls?: ToolCallDisplay[];
}

const RUN_TIMEOUT_MS = 120_000;

export function RemoteChatPanel({ connectionId, connected, onClose }: RemoteChatPanelProps) {
  const [input, setInput] = useState("");
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [sending, setSending] = useState(false);
  const [currentAssistant, setCurrentAssistant] = useState<string>("");
  const [currentTools, setCurrentTools] = useState<ToolCallDisplay[]>([]);
  // Runtime events arrive asynchronously. Keep refs alongside the rendered
  // state so the completion handler never reads a stale React closure.
  const currentAssistantRef = useRef("");
  const currentToolsRef = useRef<ToolCallDisplay[]>([]);
  const failureRef = useRef<string | null>(null);
  const messagesEndRef = useRef<HTMLDivElement>(null);
  const sessionIdRef = useRef<string | null>(null);
  const abortRef = useRef(false);

  useEffect(() => {
    messagesEndRef.current?.scrollIntoView({ behavior: "auto", block: "end" });
  }, [messages, currentAssistant, currentTools, sending]);

  const handleSend = async () => {
    const text = input.trim();
    if (!text || !connectionId || !connected || sending) return;
    setSending(true);
    setInput("");
    setCurrentAssistant("");
    setCurrentTools([]);
    currentAssistantRef.current = "";
    currentToolsRef.current = [];
    failureRef.current = null;
    abortRef.current = false;

    const userMsg: ChatMessage = { role: "user", text };
    setMessages((prev) => [...prev, userMsg]);

    const mod = await import("@tauri-apps/api/event");
    const runId = crypto.randomUUID();

    const unlistenEvent = await mod.listen<unknown>("chat://event", (e) => {
      const raw = e.payload;
      const maybeEnvelope = raw as { run_id?: string; payload?: RuntimeEvent };
      if (maybeEnvelope && typeof maybeEnvelope === "object" && "run_id" in maybeEnvelope && "payload" in maybeEnvelope) {
        if (maybeEnvelope.run_id !== runId) return;
        if (maybeEnvelope.payload) handleRuntimeEvent(maybeEnvelope.payload);
      } else {
        handleRuntimeEvent(raw as RuntimeEvent);
      }
    });

    const unlistenCompleted = await mod.listen<unknown>("session://completed", (e) => {
      const p = e.payload as { run_id?: string; session_id?: string | null; status?: string; error?: string | null };
      if (p && p.run_id === runId) {
        if (p.session_id) sessionIdRef.current = p.session_id;
        if (p.status === "failed") {
          failureRef.current = p.error || "远程 AI 运行失败";
        }
        abortRef.current = true;
      }
    });

    const timeoutId = setTimeout(() => {
      abortRef.current = true;
    }, RUN_TIMEOUT_MS);

    try {
      const ack = await startChatV2(text, {
        sessionId: sessionIdRef.current,
        envMode: "remote",
        connectionId,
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
        text:
          currentAssistantRef.current ||
          failureRef.current ||
          "（AI 未返回内容）",
        toolCalls: currentToolsRef.current.length > 0 ? currentToolsRef.current : undefined,
      };
      setMessages((prev) => [...prev, finalMsg]);
    } catch (err) {
      const errMsg: ChatMessage = {
        role: "assistant",
        text: `Error: ${err instanceof Error ? err.message : String(err)}`,
      };
      setMessages((prev) => [...prev, errMsg]);
    } finally {
      clearTimeout(timeoutId);
      unlistenEvent();
      unlistenCompleted();
      setCurrentAssistant("");
      setCurrentTools([]);
      setSending(false);
    }
  };

  const handleRuntimeEvent = (event: RuntimeEvent) => {
    if (event.type === "session_registered") {
      const sessionId = event.session_id;
      if (typeof sessionId === "string" && sessionId) sessionIdRef.current = sessionId;
    } else if (event.type === "content_delta") {
      const delta = String(event.text ?? event.content ?? event.delta ?? "");
      if (!delta) return;
      currentAssistantRef.current += delta;
      setCurrentAssistant((prev) => prev + delta);
    } else if (event.type === "tool_started") {
      const toolName = (event.tool_name ?? event.name ?? "tool") as string;
      const toolInput = (event.input ?? event.arguments ?? {}) as Record<string, unknown>;
      const callId = String(event.call_id ?? `${toolName}-${currentToolsRef.current.length}`);
      let summary = "";
      if (toolName === "bash" && toolInput.command) {
        summary = String(toolInput.command);
      } else if (toolName === "read_file" && toolInput.path) {
        summary = String(toolInput.path);
      } else if (toolName === "list_dir" && toolInput.path) {
        summary = String(toolInput.path);
      } else {
        summary = JSON.stringify(toolInput).slice(0, 80);
      }
      const tool = { callId, name: toolName, status: "running" as const, summary };
      currentToolsRef.current = [...currentToolsRef.current, tool];
      setCurrentTools(currentToolsRef.current);
    } else if (event.type === "tool_completed") {
      const callId = String(event.call_id ?? "");
      const ok = event.ok !== false;
      currentToolsRef.current = currentToolsRef.current.map((tool) =>
        (callId && tool.callId === callId) || (!callId && tool.status === "running")
          ? { ...tool, status: ok ? "done" : "error" }
          : tool,
      );
      setCurrentTools(currentToolsRef.current);
    } else if (event.type === "run_completed" || event.type === "run_failed") {
      if (event.type === "run_failed" && !failureRef.current) {
        failureRef.current = String(event.reason ?? "远程 AI 运行失败");
      }
      abortRef.current = true;
    }
  };

  return (
    <section aria-label="远程 AI 助手" className="flex h-full min-h-0 w-full min-w-0 flex-col overflow-hidden bg-bg-base text-text-base">
      {/* Header */}
      <div className="flex shrink-0 items-center justify-between border-b border-border-theme px-4 py-3">
        <div className="flex items-center gap-2">
          <img src="/logo.png" alt="logo" className="h-5 w-5" />
          <span className="text-[14px] font-medium">远程 AI 助手</span>
        </div>
        <Button
          variant="ghost"
          size="icon"
          onClick={onClose}
          aria-label="收起 AI 对话"
          className="h-7 w-7 rounded-full"
        >
          <X className="h-4 w-4" />
        </Button>
      </div>

      {/* Messages */}
      <div role="log" aria-label="远程对话记录" aria-live="off" className="min-h-0 min-w-0 flex-1 overflow-y-auto overscroll-contain px-4 py-4 space-y-5">
        {messages.length === 0 && !sending && (
          <div className="flex h-full flex-col items-center justify-center gap-2 text-center">
            <img src="/logo.png" alt="" className="size-8" />
            <p className="text-sm font-medium">有什么可以帮你？</p>
          </div>
        )}
        {messages.map((msg, i) => (
          <MessageBubble key={i} msg={msg} />
        ))}
        {(sending || currentAssistant || currentTools.length > 0) && (
          <MessageBubble msg={{ role: "assistant", text: currentAssistant, toolCalls: currentTools }} pending={sending} />
        )}
        <div ref={messagesEndRef} />
      </div>

      {/* Input */}
      <div className="flex shrink-0 items-end gap-2 border-t border-border-theme p-3">
        <Textarea
          aria-label="消息内容"
          rows={2}
          disabled={!connected}
          value={input}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault();
              void handleSend();
            }
          }}
          placeholder="描述你想做什么…"
          className="min-h-16 max-h-40 min-w-0 flex-1 resize-none bg-elevated-bg shadow-none"
        />
        <Button
          variant="default"
          size="icon"
          onClick={() => void handleSend()}
          aria-label="发送消息"
          disabled={!connected || !input.trim() || sending}
          className="h-9 w-9 rounded-lg"
        >
          <Send className="h-4 w-4" />
        </Button>
      </div>
    </section>
  );
}

function MessageBubble({ msg, pending = false }: { msg: ChatMessage; pending?: boolean }) {
  return (
    <div className={`flex ${msg.role === "user" ? "justify-end" : "justify-start"}`}>
      <div
        className={`min-w-0 text-[13px] ${
          msg.role === "user"
            ? "max-w-[90%] rounded-xl bg-hover-bg px-3 py-2 text-text-base"
            : "w-full text-text-base"
        }`}
      >
        {msg.toolCalls && msg.toolCalls.length > 0 && (
          <div className="space-y-1 mb-1.5">
            {msg.toolCalls.map((tc, j) => (
              <div key={j} className="flex items-center gap-1.5 text-[12px]">
                <Wrench className="h-3 w-3 text-blue-500" />
                <span className="text-primary font-mono truncate max-w-[200px]">
                  {tc.name}
                </span>
                <span className="text-text-secondary truncate max-w-[120px]">
                  {tc.summary}
                </span>
                <span aria-label={tc.status === "running" ? "执行中" : tc.status === "done" ? "执行成功" : "执行失败"}
                  className={tc.status === "error" ? "text-red-500" : tc.status === "done" ? "text-green-600" : "text-text-secondary"}>
                  {tc.status === "running" ? "…" : tc.status === "done" ? "✓" : "×"}
                </span>
              </div>
            ))}
          </div>
        )}
        {msg.text && (
          msg.role === "assistant"
            ? <MarkdownText text={msg.text} className="min-w-0 break-words !text-[13px] [&_pre]:max-w-full" />
            : <div className="whitespace-pre-wrap break-words">{msg.text}</div>
        )}
        {pending && !msg.text && !msg.toolCalls?.length && <p role="status" className="text-text-secondary">等待模型响应…</p>}
      </div>
    </div>
  );
}
