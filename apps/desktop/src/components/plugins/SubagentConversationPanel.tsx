import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { ChevronDown, LocateFixed, Lock } from "lucide-react";
import { useTranslation } from "react-i18next";
import { getSubagentConversation } from "../../api";
import type { ChatMessage, SubagentConversation, SubagentSummary } from "../../types";
import { ChatTimeline } from "../chat-timeline/ChatTimeline";
import { mapConversationPart } from "../chat-timeline/conversationParts";
import { SubagentStatus } from "../chat-timeline/SubagentGroup";
import { Button } from "../shadcn/button";
import { HoverInfo } from "../ui/HoverInfo";
import {
  DropdownMenu, DropdownMenuContent, DropdownMenuRadioGroup, DropdownMenuRadioItem, DropdownMenuTrigger,
} from "../shadcn/base-dropdown-menu";

const REFRESH_MS = 1200;

export function SubagentConversationPanel({ sessionId, agent, agents, visible, onSelect, onLocate }: {
  sessionId: string;
  agent: SubagentSummary;
  agents: SubagentSummary[];
  visible: boolean;
  onSelect: (agent: SubagentSummary) => void;
  onLocate: (agent: SubagentSummary) => void;
}) {
  const { t } = useTranslation();
  const key = `${agent.parent_run_id}/${agent.id}`;
  const current = agents.find((item) => item.id === agent.id) ?? agent;
  const [views, setViews] = useState<Map<string, SubagentConversation>>(() => new Map());
  const [failure, setFailure] = useState<{ key: string; reason: string }>();
  const [refresh, setRefresh] = useState(0);
  const view = views.get(key);
  const state = view?.agent.state ?? current.state;
  const title = current.description || current.agent_type;
  const scrollRef = useRef<HTMLDivElement>(null);
  const headerRef = useRef<HTMLHeadingElement>(null);
  const switchRef = useRef<HTMLButtonElement>(null);
  const scrollByKey = useRef(new Map<string, number>());

  useEffect(() => {
    if (!visible) return;
    let stopped = false;
    let timer: number | undefined;
    let lastSnapshot: string | undefined;
    const load = async () => {
      try {
        const next = await getSubagentConversation(sessionId, agent.parent_run_id, agent.id);
        if (stopped) return;
        const snapshot = JSON.stringify(next);
        if (snapshot !== lastSnapshot) {
          lastSnapshot = snapshot;
          setViews((items) => new Map(items).set(key, next));
        }
        setFailure(undefined);
        if (next.agent.state === "running") timer = window.setTimeout(load, REFRESH_MS);
      } catch (error) {
        if (!stopped) setFailure({ key, reason: String(error) });
      }
    };
    void load();
    return () => { stopped = true; if (timer !== undefined) window.clearTimeout(timer); };
  }, [sessionId, agent.parent_run_id, agent.id, key, current.state, visible, refresh]);

  useLayoutEffect(() => {
    if (!visible) return;
    if (scrollRef.current) scrollRef.current.scrollTop = scrollByKey.current.get(key) ?? 0;
    headerRef.current?.focus({ preventScroll: true });
  }, [key, visible]);

  const messages = useMemo<ChatMessage[]>(() => {
    const assignment = view?.assignment?.trim() || title;
    const output = view?.agent.summary ?? current.summary ?? "";
    const parts = (view?.parts ?? []).map(mapConversationPart);
    const summary = state === "succeeded" || state === "failed" ? output.trim() || null : null;
    const last = parts[parts.length - 1];
    const finalText = last?.kind === "text" ? last.text.trim() : "";
    // A persisted summary can be the last paragraph of a longer answer.
    const finalAnswer = summary && finalText.endsWith("\n" + summary) ? finalText : summary;
    if (finalAnswer && finalText !== finalAnswer) {
      parts.push({ kind: "text", text: finalAnswer });
    }
    const turn = { id: `subagent:${key}`, phase: state === "running" ? "working" as const : "settled" as const,
      generation: 0, finalAnswer: state === "running" ? undefined : finalAnswer };
    return [
      { id: `${key}:assignment`, role: "user", content: assignment, turn,
        runMs: view?.agent.duration_ms ?? current.duration_ms ?? undefined },
      { id: `${key}:result`, role: "assistant", content: "", parts, turn,
        tone: state === "failed" ? "error" : undefined },
    ];
  }, [current.summary, current.duration_ms, key, state, title, view]);

  return (
    <section data-subagent-conversation data-app-surface="workspace" className="flex h-full min-h-0 min-w-0 flex-col bg-bg-base">
      <header className="flex min-h-[43px] min-w-0 items-center gap-1.5 border-b border-border-theme px-3.5">
        <HoverInfo content={title}><h2 ref={headerRef} tabIndex={-1} className="min-w-0 truncate text-sm font-semibold text-text-base outline-none">{title}</h2></HoverInfo>
        {agents.length > 1 && <DropdownMenu liquidFrom={switchRef}>
          <DropdownMenuTrigger ref={switchRef} render={<Button variant="ghost" size="icon" className="size-[26px]" />} aria-label={t("subagent.switch", { defaultValue: "Switch subagent" })}>
            <ChevronDown size={14} />
          </DropdownMenuTrigger>
          <DropdownMenuContent className="max-w-[min(300px,90vw)] min-w-52">
            <DropdownMenuRadioGroup value={agent.id} onValueChange={(id) => {
              const next = agents.find((item) => item.id === id);
              if (next && next.id !== agent.id) onSelect(next);
            }}>
              {agents.map((item) => (
                <DropdownMenuRadioItem key={item.id} value={item.id}>
                  <span className="min-w-0 flex-1 truncate">{item.description || item.agent_type}</span>
                  <SubagentStatus state={item.id === agent.id ? state : item.state} />
                </DropdownMenuRadioItem>
              ))}
            </DropdownMenuRadioGroup>
          </DropdownMenuContent>
        </DropdownMenu>}
        <div className="ml-auto flex shrink-0 items-center [&>span]:text-xs [&_svg]:size-3.5" role="status"><SubagentStatus state={state} /></div>
        <HoverInfo content={t("subagent.locate", { defaultValue: "Locate task in main chat" })}><Button variant="ghost" size="icon" className="size-[26px] hover:bg-hover-bg" onClick={() => onLocate(agent)}
          aria-label={t("subagent.locate", { defaultValue: "Locate task in main chat" })}>
          <LocateFixed size={16} />
        </Button></HoverInfo>
      </header>
      <div ref={scrollRef} onScroll={(event) => {
        if (visible && event.currentTarget.clientHeight > 0) scrollByKey.current.set(key, event.currentTarget.scrollTop);
      }} className="stable-scrollbar-gutter min-h-0 flex-1 overflow-x-hidden overflow-y-auto px-4 py-4">
        <div key={key} className="motion-safe:animate-[view-frame-in_120ms_ease-out]">
          <ChatTimeline messages={messages} busy={state === "running"} />
        </div>
        {failure?.key === key && <div role="status" className="mt-4 flex flex-wrap items-center gap-2 text-[12px] text-text-secondary">
          <HoverInfo content={failure.reason}><span tabIndex={0} className="min-w-0 break-words">{t("subagent.loadFailed", { defaultValue: "Could not load the execution record." })}</span></HoverInfo>
          <Button variant="ghost" size="sm" className="h-7 px-2" onClick={() => setRefresh((n) => n + 1)}>{t("subagent.retry", { defaultValue: "Retry" })}</Button>
        </div>}
      </div>
      <footer className="mx-4 flex shrink-0 items-center gap-2 border-t border-border-theme py-4 text-xs text-text-secondary">
        <Lock size={14} className="shrink-0" />{t("subagent.readOnly", { defaultValue: "Read only · Continue in the main chat" })}
      </footer>
    </section>
  );
}
