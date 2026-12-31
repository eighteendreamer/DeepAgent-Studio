import {
  memo,
  useCallback,
  useContext,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { useAppKeyboardShortcuts } from "../../keyboardShortcuts";
import { CommandPalette } from "../arc/command-palette/command-palette";
import { Button } from "../shadcn/button";
import type { ChatMessage, ComposerMention, ComposerSkillSelection, WorkspaceChangeTurn } from "../../types";
import { createTimelineProjection } from "./timelineProjection";
import { MessageTurn } from "./MessageTurn";
import { ConversationRail } from "./ConversationRail";
import { ProcessStoreContext } from "./ProcessDisclosureContext";
import { turnEpoch } from "./processDisclosure";
import { SUBAGENT_GROUP_DETAIL } from "./SubagentGroup";
import type { Turn } from "./timelineTypes";
import { TIMELINE_JUMP_INSET_PX, layoutTimeline, timelineReadingPosition, timelineWindow, type TimelineTurn } from "./timelineLayout";
import type { NavigateTimeline } from "./useTimelineScroll";
import type { TranscriptFrame } from "./transcriptFrame";

const noSubscription = () => () => {};
const noTranscript = () => null;

const VIRTUALIZE_TURN_THRESHOLD = 8;

export type SubagentSourceTarget = { parentRunId: string; id: string };

export function ChatTimeline({
  messages,
  transcriptFrame,
  busy,
  onResend,
  onFork,
  reviewMarkdown,
  onOpenUrl,
  onOpenPlanPreview,
  onOpenChanges,
  onUndoChanges,
  undoingRunId,
  changeTurns,
  scrollContainer,
  railHost,
  navigateTo,
  sourceTarget,
  preserveAnchor,
}: {
  messages: ChatMessage[];
  transcriptFrame?: TranscriptFrame;
  busy: boolean;
  onFork?: () => void;
  reviewMarkdown?: string;
  onResend?: (text: string, skills?: ComposerSkillSelection[], mentions?: ComposerMention[]) => void;
  onOpenUrl?: (url: string) => void;
  onOpenPlanPreview?: (markdown: string) => void;
  onOpenChanges?: (runId: string, path?: string) => void;
  onUndoChanges?: (runId: string) => void;
  undoingRunId?: string | null;
  changeTurns?: WorkspaceChangeTurn[];
  scrollContainer?: HTMLDivElement | null;
  railHost?: HTMLDivElement | null;
  navigateTo?: NavigateTimeline;
  sourceTarget?: SubagentSourceTarget;
  preserveAnchor?: boolean;
}) {
  const [project] = useState(createTimelineProjection);
  const live = useSyncExternalStore(transcriptFrame?.subscribe ?? noSubscription,
    transcriptFrame?.read ?? noTranscript, noTranscript);
  const timelineTurns = useMemo(() => {
    if (!live || live === transcriptFrame?.initial) return project(messages);
    // Task conversations can have an intro supplied by the automation view.
    return project(messages.length === live.length ? live : [...messages.slice(0, messages.length - live.length), ...live]);
  }, [project, messages, live, transcriptFrame]);

  return (
    <MeasuredChatTimeline
      turns={timelineTurns}
      busy={busy}
      onFork={onFork}
      reviewMarkdown={reviewMarkdown}
      onResend={onResend}
      onOpenUrl={onOpenUrl}
      onOpenPlanPreview={onOpenPlanPreview}
      onOpenChanges={onOpenChanges}
      onUndoChanges={onUndoChanges}
      undoingRunId={undoingRunId}
      changeTurns={changeTurns}
      scrollContainer={scrollContainer}
      railHost={railHost}
      navigateTo={navigateTo}
      sourceTarget={sourceTarget}
      preserveAnchor={preserveAnchor}
    />
  );
}

function MeasuredChatTimeline({
  turns,
  busy,
  onResend,
  onFork,
  reviewMarkdown,
  onOpenUrl,
  onOpenPlanPreview,
  onOpenChanges,
  onUndoChanges,
  undoingRunId,
  changeTurns,
  scrollContainer,
  railHost,
  navigateTo,
  sourceTarget,
  preserveAnchor,
}: {
  turns: TimelineTurn[];
  busy: boolean;
  onFork?: () => void;
  reviewMarkdown?: string;
  onResend?: (text: string, skills?: ComposerSkillSelection[], mentions?: ComposerMention[]) => void;
  onOpenUrl?: (url: string) => void;
  onOpenPlanPreview?: (markdown: string) => void;
  onOpenChanges?: (runId: string, path?: string) => void;
  onUndoChanges?: (runId: string) => void;
  undoingRunId?: string | null;
  changeTurns?: WorkspaceChangeTurn[];
  scrollContainer?: HTMLDivElement | null;
  railHost?: HTMLDivElement | null;
  navigateTo?: NavigateTimeline;
  sourceTarget?: SubagentSourceTarget;
  preserveAnchor?: boolean;
}) {
  const changesByRun = useMemo(() => new Map((changeTurns ?? []).map(turn => [turn.run_id, turn])), [changeTurns]);
  const rootRef = useRef<HTMLDivElement>(null);
  const processStore = useContext(ProcessStoreContext);
  const elementsRef = useRef(new Map<string, HTMLDivElement>());
  const sizeByKeyRef = useRef(new Map<string, number>());
  const [measureVersion, setMeasureVersion] = useState(0);
  const virtualized = turns.length > VIRTUALIZE_TURN_THRESHOLD && !!navigateTo;
  const [viewport, setViewport] = useState(() => ({
    top: 0,
    height: scrollContainer?.clientHeight ?? 0,
    width: 0,
    contentTop: 0,
    scrollRange: 0,
  }));

  const updateViewport = useCallback(() => {
    const container = scrollContainer;
    const root = rootRef.current;
    if (!container || !root) return;
    const contentTop = root.getBoundingClientRect().top - container.getBoundingClientRect().top + container.scrollTop;
    const next = {
      top: container.scrollTop - contentTop,
      height: container.clientHeight,
      width: container.clientWidth,
      contentTop,
      scrollRange: container.scrollHeight - container.clientHeight,
    };
    setViewport(previous => previous.top === next.top && previous.height === next.height
      && previous.width === next.width && previous.contentTop === next.contentTop && previous.scrollRange === next.scrollRange
      ? previous : next);
  }, [scrollContainer]);

  useLayoutEffect(() => {
    const container = scrollContainer;
    if (!container) return;

    let frame = 0;
    const flushViewport = () => {
      frame = 0;
      updateViewport();
    };
    const scheduleViewportUpdate = () => {
      if (frame) return;
      frame = window.requestAnimationFrame(flushViewport);
    };

    updateViewport();
    container.addEventListener("scroll", scheduleViewportUpdate, { passive: true });
    const observer = new ResizeObserver(scheduleViewportUpdate);
    observer.observe(container);
    if (rootRef.current) observer.observe(rootRef.current);

    return () => {
      container.removeEventListener("scroll", scheduleViewportUpdate);
      observer.disconnect();
      if (frame) window.cancelAnimationFrame(frame);
    };
  }, [scrollContainer, updateViewport]);

  useLayoutEffect(() => {
    const liveKeys = new Set(turns.map((turn) => turn.key));
    for (const key of sizeByKeyRef.current.keys()) {
      if (!liveKeys.has(key)) sizeByKeyRef.current.delete(key);
    }
  }, [turns]);

  const observerRef = useRef<ResizeObserver | null>(null);
  useLayoutEffect(() => {
    const observer = new ResizeObserver(entries => {
      let changed = false;
      for (const entry of entries) {
        const key = (entry.target as HTMLElement).dataset.timelineTurn;
        if (!key || elementsRef.current.get(key) !== entry.target) continue;
        const height = Math.ceil(entry.borderBoxSize?.[0]?.blockSize ?? entry.contentRect.height);
        if (!height || Math.abs((sizeByKeyRef.current.get(key) ?? 0) - height) < 2) continue;
        sizeByKeyRef.current.set(key, height);
        changed = true;
      }
      if (changed) setMeasureVersion(version => version + 1);
    });
    observerRef.current = observer;
    for (const element of elementsRef.current.values()) observer.observe(element);
    return () => { observer.disconnect(); observerRef.current = null; };
  }, []);

  const layout = useMemo(() => {
    void measureVersion;
    return layoutTimeline(turns, sizeByKeyRef.current);
  }, [measureVersion, turns]);
  const layoutRef = useRef(layout);
  layoutRef.current = layout;
  const indexByKey = useMemo(() => new Map(turns.map((item, index) => [item.key, index])), [turns]);
  const indexByKeyRef = useRef(indexByKey);
  indexByKeyRef.current = indexByKey;

  const registerElement = useCallback((key: string, element: HTMLDivElement | null) => {
    const old = elementsRef.current.get(key);
    if (old) observerRef.current?.unobserve(old);
    if (element) {
      elementsRef.current.set(key, element);
      observerRef.current?.observe(element);
    } else elementsRef.current.delete(key);
  }, []);

  const jumpTo = useCallback((key: string, subagentId?: string, offset = TIMELINE_JUMP_INSET_PX) => {
    const container = scrollContainer;
    if (!container || !navigateTo || !indexByKeyRef.current.has(key)) return;
    navigateTo({ key, offset, getTop: () => {
      const root = rootRef.current;
      if (!root) return null;
      // A mounted row is authoritative; otherwise use the SAME prefix offsets as windowing.
      const element = elementsRef.current.get(key);
      const index = indexByKeyRef.current.get(key);
      if (index === undefined) return null;
      const source = subagentId ? element?.querySelector<HTMLElement>(`[data-subagent-id="${CSS.escape(subagentId)}"]`) : null;
      const top = (source?.getClientRects().length ? source : element)?.getBoundingClientRect().top
        ?? root.getBoundingClientRect().top + layoutRef.current.items[index].top;
      return top - container.getBoundingClientRect().top + container.scrollTop;
    } });
    updateViewport();
  }, [navigateTo, scrollContainer, updateViewport]);

  useLayoutEffect(() => {
    if (!preserveAnchor || !scrollContainer) return;
    const bounds = scrollContainer.getBoundingClientRect();
    const row = Array.from(scrollContainer.querySelectorAll<HTMLElement>("[data-process-turn]"))
      .find(node => node.getBoundingClientRect().bottom > bounds.top && node.getBoundingClientRect().top < bounds.bottom);
    if (row?.dataset.processTurn) {
      jumpTo(row.dataset.processTurn, undefined, row.getBoundingClientRect().top - bounds.top);
    }
  }, [preserveAnchor, scrollContainer, jumpTo]);

  useLayoutEffect(() => {
    if (!sourceTarget) return;
    const item = indexByKeyRef.current.get(sourceTarget.parentRunId);
    if (item === undefined) return;
    const activity = layoutRef.current.items[item].turn.activity;
    const phase = activity?.phase ?? "settled";
    processStore?.read(sourceTarget.parentRunId, turnEpoch(phase), phase === "working");
    processStore?.setOpen(sourceTarget.parentRunId, true);
    processStore?.setDetail(sourceTarget.parentRunId, SUBAGENT_GROUP_DETAIL, true);
    jumpTo(sourceTarget.parentRunId, sourceTarget.id);
    let frame = 0;
    let attempts = 0;
    const focusSource = () => {
      const row = elementsRef.current.get(sourceTarget.parentRunId)
        ?.querySelector<HTMLButtonElement>(`[data-subagent-id="${CSS.escape(sourceTarget.id)}"]`);
      if (row && row.getClientRects().length > 0) {
        jumpTo(sourceTarget.parentRunId, sourceTarget.id);
        row.focus({ preventScroll: true });
      } else if (++attempts < 24) {
        frame = requestAnimationFrame(focusSource);
      }
    };
    frame = requestAnimationFrame(focusSource);
    return () => cancelAnimationFrame(frame);
  }, [sourceTarget, jumpTo, processStore]);

  // Rows measured after a jump (or a process expansion) can shift its prefix.
  // Re-resolve the target in the scroll owner before paint, then refresh windowing.
  useLayoutEffect(() => {
    navigateTo?.();
    updateViewport();
  }, [layout, navigateTo, updateViewport]);

  const visibleItems = useMemo(() => {
    if (!virtualized) return layout.items;
    // A newly opened conversation follows the tail before its scroller attaches.
    const top = viewport.scrollRange > 0 ? viewport.top : Math.max(0, layout.totalHeight - viewport.height);
    return timelineWindow(layout.items, top, viewport.height);
  }, [layout, viewport.height, viewport.top, viewport.scrollRange, virtualized]);
  const readingPosition = timelineReadingPosition(layout.items, viewport.top + viewport.contentTop, viewport.scrollRange, viewport.contentTop);
  const [finding, setFinding] = useState(false);
  useAppKeyboardShortcuts({ search: () => setFinding(true) }, !!navigateTo, "workspace");

  return (
    <>
    {finding && <FindTurn turns={turns} onClose={() => setFinding(false)} onJump={jumpTo} />}
    <div ref={rootRef} className="mx-auto w-full max-w-4xl" data-timeline-root>
      <div className={virtualized ? "relative w-full" : "flex w-full flex-col gap-8"} style={virtualized ? { height: layout.totalHeight } : undefined}>
        {visibleItems.map((item) => (
          <MeasuredTurn
            key={item.key}
            itemKey={item.key}
            top={item.top}
            virtualized={virtualized}
            turn={item.turn}
            processing={item.turn.activity ? item.turn.activity.phase !== "settled" : busy && item.index === turns.length - 1}
            busy={busy}
            onFork={item.index === turns.length - 1 ? onFork : undefined}
            reviewMarkdown={item.index === turns.length - 1 ? reviewMarkdown : undefined}
            onResend={onResend}
            onOpenUrl={onOpenUrl}
            onOpenPlanPreview={onOpenPlanPreview}
            onOpenChanges={onOpenChanges}
            onUndoChanges={onUndoChanges}
            undoing={undoingRunId === item.turn.activity?.id}
            change={changesByRun.get(item.turn.activity?.id ?? "")}
            registerElement={registerElement}
          />
        ))}
      </div>
    </div>
    {railHost && navigateTo && viewport.width >= 560 && viewport.scrollRange > 60 && turns.length >= 2 && createPortal(
      <ConversationRail turns={turns} readingPosition={readingPosition} onJump={jumpTo} />,
      railHost,
    )}
    </>
  );
}

function FindTurn({ turns, onClose, onJump }: { turns: TimelineTurn[]; onClose: () => void; onJump: (key: string) => void }) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const matches = useMemo(() => {
    const needle = query.trim().toLocaleLowerCase();
    if (!needle) return [];
    return turns.flatMap(({ key, turn }) => {
      for (const block of [turn.user, ...turn.blocks]) {
        if (block?.kind !== "user" && block?.kind !== "assistant") continue;
        const start = block.text.toLocaleLowerCase().indexOf(needle);
        if (start >= 0) return [{ key, text: block.text.slice(Math.max(0, start - 32), start + needle.length + 64) }];
      }
      return [];
    });
  }, [query, turns]);
  const select = (key: string) => { onClose(); onJump(key); };
  return <CommandPalette open onClose={onClose} query={query} onQueryChange={text => { setQuery(text); setIndex(0); }}
    placeholder={t("settings.shortcuts.searchDesc")} onKeyDown={event => {
      if (!matches.length || event.nativeEvent.isComposing) return;
      if (event.key === "Enter" && matches[index]) {
        event.preventDefault();
        select(matches[index].key);
      } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        setIndex((index + (event.key === "ArrowDown" ? 1 : -1) + matches.length) % matches.length);
      }
    }}>
    {query.trim() && !matches.length && <p className="p-4 text-sm text-text-secondary">{t("searchModal.noMatchingTurn")}</p>}
    {matches.map(({ key, text }, i) => <Button variant="ghost" key={key}
      ref={i === index ? node => { node?.scrollIntoView({ block: "nearest" }); } : undefined}
      className={`w-full justify-start ${i === index ? "bg-hover-bg" : ""}`} onClick={() => select(key)}>
      <span className="truncate">{text}</span>
    </Button>)}
  </CommandPalette>;
}

const MeasuredTurn = memo(function MeasuredTurn({
  itemKey,
  top,
  virtualized,
  turn,
  processing,
  busy,
  onResend,
  onFork,
  reviewMarkdown,
  onOpenUrl,
  onOpenPlanPreview,
  onOpenChanges,
  onUndoChanges,
  undoing,
  change,
  registerElement,
}: {
  itemKey: string;
  top: number;
  virtualized: boolean;
  turn: Turn;
  processing: boolean;
  busy: boolean;
  onFork?: () => void;
  reviewMarkdown?: string;
  onResend?: (text: string, skills?: ComposerSkillSelection[], mentions?: ComposerMention[]) => void;
  onOpenUrl?: (url: string) => void;
  onOpenPlanPreview?: (markdown: string) => void;
  onOpenChanges?: (runId: string, path?: string) => void;
  onUndoChanges?: (runId: string) => void;
  undoing?: boolean;
  change?: WorkspaceChangeTurn;
  registerElement: (key: string, element: HTMLDivElement | null) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const element = ref.current;
    if (!element) return;
    registerElement(itemKey, element);

    return () => registerElement(itemKey, null);
  }, [itemKey, registerElement]);

  return (
    <div
      ref={ref}
      className={virtualized ? "absolute left-0 right-0" : "min-w-0"}
      style={virtualized ? { transform: `translateY(${top}px)` } : undefined}
      data-timeline-turn={itemKey}
    >
      <MessageTurn
        turn={turn}
        processing={processing}
        busy={busy}
        onFork={onFork}
        reviewMarkdown={reviewMarkdown}
        onResend={onResend}
        onOpenUrl={onOpenUrl}
        onOpenPlanPreview={onOpenPlanPreview}
        onOpenChanges={onOpenChanges}
        onUndoChanges={onUndoChanges}
        undoing={undoing}
        change={change}
      />
    </div>
  );
});
