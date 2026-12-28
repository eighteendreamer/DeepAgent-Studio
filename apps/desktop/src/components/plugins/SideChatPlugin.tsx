import { useState } from "react";
import { Composer } from "../Composer";
import { stripUserMarkers } from "../chat-timeline/chatMessageMapper";
import { useTranslation } from "react-i18next";
import { runChat } from "../../api";
import type { RuntimeEvent } from "../../api";
import type { ChatMessage } from "../../types";
import type { PluginDefinition } from "./pluginTypes";

/**
 * A lightweight, self-contained side chat: each submission runs an independent
 * streamed turn via the same `run_chat` backend the main chat uses, rendering
 * tokens into its own message list. (Each turn is its own quick session — this
 * is a scratch/side conversation, not the main project timeline.)
 */
export function SideChatPlugin() {
  const { t } = useTranslation();
  const [value, setValue] = useState("");
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [running, setRunning] = useState(false);

  const appendAssistant = (delta: string) => {
    setMessages((prev) => {
      const next = [...prev];
      const lastIdx = next.length - 1;
      if (lastIdx >= 0 && next[lastIdx].role === "assistant") {
        next[lastIdx] = { ...next[lastIdx], content: next[lastIdx].content + delta };
      }
      return next;
    });
  };

  const submit = (draft: string) => {
    const text = draft.trim();
    if (!text || running) return;
    setValue("");
    setMessages((prev) => [
      ...prev,
      { role: "user", content: text },
      { role: "assistant", content: "" },
    ]);
    setRunning(true);

    const onEvent = (event: RuntimeEvent) => {
      switch (event.type) {
        case "content_delta":
          appendAssistant(String(event.text ?? ""));
          break;
        case "tool_started":
          appendAssistant(`\n\n🔧 ${String(event.name ?? "tool")}…`);
          break;
        case "tool_completed":
          appendAssistant(event.ok ? " ✓" : " ✗");
          break;
        case "run_failed":
          setMessages((prev) => {
            const next = [...prev];
            const lastIdx = next.length - 1;
            if (lastIdx >= 0 && next[lastIdx].role === "assistant") {
              next[lastIdx] = {
                ...next[lastIdx],
                content:
                  next[lastIdx].content ||
                  `run failed: ${String(event.reason ?? "unknown error")}`,
                tone: "error",
              };
            }
            return next;
          });
          break;
        default:
          break;
      }
    };

    runChat(text, onEvent)
      .catch((err) => {
        setMessages((prev) => {
          const next = [...prev];
          const lastIdx = next.length - 1;
          if (lastIdx >= 0 && next[lastIdx].role === "assistant") {
            next[lastIdx] = { role: "assistant", content: `error: ${String(err)}`, tone: "error" };
          }
          return next;
        });
      })
      .finally(() => setRunning(false));
  };

  return (
    <div data-app-surface="workspace" className="flex h-full w-full min-w-0 flex-col bg-elevated-bg">
      {/* Chat Flow */}
      <div className="relative flex min-h-0 flex-1 flex-col">
        <div className="flex-1 overflow-y-auto overflow-x-hidden px-4 py-4 pb-40">
          {messages.map((m, i) =>
            m.role === "user" ? (
              <div key={i} className="side-chat-content-width flex flex-col items-end mb-8">
                <div data-app-surface="card" className="bg-ui-tint text-text-base px-4 py-3 rounded-[18px] text-sm max-w-[90%] whitespace-pre-wrap break-words">
                  {m.content}
                </div>
              </div>
            ) : (
              <div key={i} className="side-chat-content-width flex flex-col items-start mb-6 pl-2">
                <div
                  data-app-surface="copy"
                  className={`min-w-0 max-w-full break-words text-sm leading-relaxed whitespace-pre-wrap ${
                    m.tone === "error" ? "text-red-500" : "text-text-base"
                  }`}
                >
                  {m.content}
                </div>
              </div>
            )
          )}
        </div>

        {/* Composer */}
        <div className="absolute bottom-[30px] left-0 w-full min-w-0 px-4">
          <div className="side-chat-content-width">
            <Composer
              value={value}
              onChange={setValue}
              onSubmit={(_attachments, _skills, _mentions, displayText) =>
                submit(displayText === undefined ? value : stripUserMarkers(displayText))}
              placeholder={t("chatView.requestFollowUp")}
            />
          </div>
        </div>
      </div>
    </div>
  );
}

export const sideChatPluginDefinition: PluginDefinition = {
  type: "chat",
  icon: ["far", "comment-dots"],
  titleKey: "chat",
  descKey: "chatDesc",
  fallbackTitle: "Side Chat",
  fallbackDesc: "Start a side chat",
  getTabTitle: ({ t }) =>
    t?.("chatView.tools.chat", { defaultValue: "Side Chat" }) || "Side Chat",
  render: () => <SideChatPlugin />,
};
