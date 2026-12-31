/// <reference types="vite/client" />
// Synthetic local acceptance fixture. Uses the production timeline and scroll owner.
import React, { useMemo, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import "../src/i18n";
import "../src/icons";
import "../src/styles.css";
import { ChatTimeline } from "../src/components/chat-timeline/ChatTimeline";
import { useTimelineScroll } from "../src/components/chat-timeline/useTimelineScroll";
import { ProcessStoreContext } from "../src/components/chat-timeline/ProcessDisclosureContext";
import { ProcessDisclosureStore } from "../src/components/chat-timeline/processDisclosure";
import { Button } from "../src/components/shadcn/button";
import type { ChatMessage } from "../src/types";
import { bootstrapTheme } from "../src/theme/themeBootstrap";
import { defaultV2State } from "../src/theme/themeStorage";
import { THEME_STORAGE_KEY } from "../src/theme/themeTypes";
import { ThemeProvider, useThemeContext } from "../src/theme/ThemeProvider";

const initialTheme = defaultV2State();
initialTheme.mode = "light";
localStorage.setItem(THEME_STORAGE_KEY, JSON.stringify(initialTheme));
bootstrapTheme();

function Fixture() {
  const theme = useThemeContext();
  const [count, setCount] = useState(200);
  const [session, setSession] = useState(0);
  const [revision, setRevision] = useState(0);
  const [narrow, setNarrow] = useState(false);
  const [host, setHost] = useState<HTMLDivElement | null>(null);
  const [store] = useState(() => new ProcessDisclosureStore());
  const container = useRef<HTMLDivElement>(null);
  const [scroller, setScroller] = useState<HTMLDivElement | null>(null);
  const attachScroller = React.useCallback((element: HTMLDivElement | null) => {
    container.current = element;
    setScroller(element);
  }, []);
  const content = useRef<HTMLDivElement>(null);
  const history = useMemo(() => {
    const result: ChatMessage[] = [];
    for (let index = 0; index < count; index++) {
      const id = `s${session}-t${index}`;
      const turn = { id, phase: "settled" as const, generation: 0 };
      const text = `第 ${index + 1} 轮回答：复用聊天时间线的高度缓存，点击刻度即可定位。\n\n`
        + "这一段用于验证不同消息高度、滚动定位和流式更新时的阅读位置。\n\n".repeat(6 + index % 9);
      result.push({ id: `${id}-user`, role: "user", content: `问题 ${index + 1}：如何精确跳转到对应轮次？`, turn });
      result.push({ id: `${id}-answer`, role: "assistant", content: text, turn, parts: [
        { kind: "reasoning", text: "用于检查展开和收起过程后，导航目标仍然保持在原来的位置。\n\n".repeat(20) },
        { kind: "text", text },
      ] });
    }
    return result;
  }, [count, session]);
  // Match the production accumulator: immutable history retains object identity;
  // a streaming delta replaces only the live assistant message.
  const messages = useMemo(() => {
    if (!revision) return history;
    const last = history[history.length - 1];
    const text = last.content + "新增的流式内容。\n\n".repeat(revision * 10);
    return [...history.slice(0, -1), { ...last, content: text,
      parts: last.parts?.map(part => part.kind === "text" ? { ...part, text } : part) }];
  }, [history, revision]);
  const navigate = useTimelineScroll(container, content, messages, 200, String(session));
  return <ProcessStoreContext.Provider value={store}>
    <div className="flex h-full flex-col bg-bg-base p-5 font-sans text-text-base">
      <div className="mb-4 flex flex-wrap items-center gap-2">
        <span className="mr-3 font-medium">对话刻度 · 定位验证</span>
        {[1, 2, 48, 49, 200, 1000].map(value => <Button key={value} variant="outline" data-fixture-count={value}
          onClick={() => { setCount(value); setSession(value => value + 1); setRevision(0); }}>{value} 轮</Button>)}
        <Button variant="outline" data-fixture-append onClick={() => setRevision(value => value + 1)}>追加输出</Button>
        <Button variant="outline" data-fixture-add-turn onClick={() => setCount(value => value + 1)}>新增一轮</Button>
        <Button variant="outline" data-fixture-session onClick={() => setSession(value => value + 1)}>切换会话</Button>
        <Button variant="outline" data-fixture-narrow onClick={() => setNarrow(value => !value)}>切换宽度</Button>
        <Button variant="outline" data-fixture-theme onClick={() => theme.setMode(theme.activeIsDark ? "light" : "dark")}>切换主题</Button>
      </div>
      <div className="mb-2 text-xs text-text-secondary" data-fixture-state data-session={session} data-count={count}>
        {count} 轮 · 会话 {session} · 输出更新 {revision}
      </div>
      <div data-conversation-panel className="relative flex min-h-0 flex-1 flex-col overflow-hidden rounded-xl border border-border-theme"
        style={{ width: narrow ? 500 : "100%" }}>
        <div ref={attachScroller} data-chat-scroll className="stable-scrollbar-gutter min-h-0 flex-1 overflow-y-auto px-6 py-4"
          style={{ paddingBottom: 200, overflowAnchor: "none" }}>
          <div ref={content}><ChatTimeline key={session} messages={messages} busy={false} onResend={() => {}}
            scrollContainer={scroller} navigateTo={navigate} railHost={host} /></div>
        </div>
        <div ref={setHost} className="pointer-events-none absolute left-1 top-4 z-20 flex w-10 items-center" style={{ bottom: 200 }} />
        <div className="pointer-events-none absolute bottom-6 rounded-xl border border-border-theme bg-elevated-bg p-5 text-text-secondary" style={{ left: 56, right: 56 }}>
          要求后续变更…<div className="mt-8 text-xs">固定输入区 · 刻度导航位于聊天区左侧</div>
        </div>
      </div>
    </div>
  </ProcessStoreContext.Provider>;
}

const root = createRoot(document.getElementById("root")!);
import.meta.hot?.dispose(() => root.unmount());
root.render(<React.StrictMode><ThemeProvider><Fixture /></ThemeProvider></React.StrictMode>);
