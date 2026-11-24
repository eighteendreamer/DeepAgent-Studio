import {
  memo,
  useCallback,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";
import type { ChatMessage, ComposerMention, ComposerSkillSelection } from "../../types";
import { chatMessagesToBlocks } from "./chatMessageMapper";
import { groupTurns, stableTurnKey } from "./groupTurns";
import { MessageTurn } from "./MessageTurn";
import { ConversationRail } from "./ConversationRail";
import type { Turn } from "./timelineTypes";
import { layoutTimeline, timelineIndexAt, timelineWindow, type TimelineTurn } from "./timelineLayout";
import type { NavigateTimeline } from "./useTimelineScroll";

const VIRTUALIZE_TURN_THRESHOLD = 48;

export function ChatTimeline({
  messages,
  busy,
  onResend,
  onOpenUrl,
  scrollContainerRef,
  railHost,
  navigateTo,
}: {
  messages: ChatMessage[];
  busy: boolean;
  onResend: (text: string, skills?: ComposerSkillSelection[], mentions?: ComposerMention[]) => void;
  onOpenUrl?: (url: string) => void;
  scrollContainerRef?: RefObject<HTMLDivElement | null>;
  railHost?: HTMLDivElement | null;
  navigateTo?: NavigateTimeline;
}) {
  const turns = useMemo(() => groupTurns(chatMessagesToBlocks(messages)), [messages]);
  const timelineTurns = useMemo<TimelineTurn[]>(
    () => turns.map((turn, index) => ({ turn, key: stableTurnKey(turn, index) })),
    [turns],
  );

  return (
    <MeasuredChatTimeline
      turns={timelineTurns}
      busy={busy}
      onResend={onResend}
      onOpenUrl={onOpenUrl}
      scrollContainerRef={scrollContainerRef}
      railHost={railHost}
      navigateTo={navigateTo}
    />
  );
}

function MeasuredChatTimeline({
  turns,
  busy,
  onResend,
  onOpenUrl,
  scrollContainerRef,
  railHost,
  navigateTo,
}: {
  turns: TimelineTurn[];
  busy: boolean;
  onResend: (text: string, skills?: ComposerSkillSelection[], mentions?: ComposerMention[]) => void;
  onOpenUrl?: (url: string) => void;
  scrollContainerRef?: RefObject<HTMLDivElement | null>;
  railHost?: HTMLDivElement | null;
  navigateTo?: NavigateTimeline;
}) {
  const rootRef = useRef<HTMLDivElement>(null);
  const elementsRef = useRef(new Map<string, HTMLDivElement>());
  const sizeByKeyRef = useRef(new Map<string, number>());
  const [measureVersion, setMeasureVersion] = useState(0);
  const virtualized = turns.length > VIRTUALIZE_TURN_THRESHOLD && !!scrollContainerRef;
  const [viewport, setViewport] = useState(() => ({
    top: 0,
    height: scrollContainerRef?.current?.clientHeight ?? 0,
    width: 0,
    overflows: false,
    atBottom: true,
  }));

  const updateViewport = useCallback(() => {
    const container = scrollContainerRef?.current;
    const root = rootRef.current;
    if (!container || !root) return;
    const contentTop = root.getBoundingClientRect().top - container.getBoundingClientRect().top + container.scrollTop;
    const next = {
      top: container.scrollTop - contentTop,
      height: container.clientHeight,
      width: container.clientWidth,
      overflows: container.scrollHeight > container.clientHeight + 60,
      atBottom: container.scrollHeight - container.clientHeight - container.scrollTop <= 24,
    };
    setViewport(previous => previous.top === next.top && previous.height === next.height
      && previous.width === next.width && previous.overflows === next.overflows && previous.atBottom === next.atBottom
      ? previous : next);
  }, [scrollContainerRef]);

  useLayoutEffect(() => {
    const container = scrollContainerRef?.current;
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
  }, [scrollContainerRef, updateViewport]);

  useLayoutEffect(() => {
    const liveKeys = new Set(turns.map((turn) => turn.key));
    for (const key of sizeByKeyRef.current.keys()) {
      if (!liveKeys.has(key)) sizeByKeyRef.current.delete(key);
    }
  }, [turns]);

  const updateMeasuredHeight = useCallback((key: string, height: number) => {
    const rounded = Math.ceil(height);
    const previous = sizeByKeyRef.current.get(key);
    if (previous && Math.abs(previous - rounded) < 2) return;
    sizeByKeyRef.current.set(key, rounded);
    setMeasureVersion((version) => version + 1);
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
    if (element) elementsRef.current.set(key, element);
    else elementsRef.current.delete(key);
  }, []);

  const jumpTo = useCallback((key: string) => {
    const container = scrollContainerRef?.current;
    if (!container || !navigateTo || !indexByKeyRef.current.has(key)) return;
    navigateTo({ key, offset: 16, getTop: () => {
      const root = rootRef.current;
      if (!root) return null;
      // A mounted row is authoritative; otherwise use the SAME prefix offsets as windowing.
      const element = elementsRef.current.get(key);
      const index = indexByKeyRef.current.get(key);
      if (index === undefined) return null;
      const top = element?.getBoundingClientRect().top
        ?? root.getBoundingClientRect().top + layoutRef.current.items[index].top;
      return top - container.getBoundingClientRect().top + container.scrollTop;
    } });
    updateViewport();
  }, [navigateTo, scrollContainerRef, updateViewport]);

  // Rows measured after a jump (or a process expansion) can shift its prefix.
  // Re-resolve the target in the scroll owner before paint, then refresh windowing.
  useLayoutEffect(() => {
    navigateTo?.();
    updateViewport();
  }, [layout, navigateTo, updateViewport]);

  const visibleItems = useMemo(() => {
    return virtualized ? timelineWindow(layout.items, viewport.top, viewport.height) : layout.items;
  }, [layout.items, viewport.height, viewport.top, virtualized]);
  const activeIndex = viewport.atBottom ? Math.max(0, turns.length - 1) : timelineIndexAt(layout.items, viewport.top + 18);

  return (
    <>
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
            onResend={onResend}
            onOpenUrl={onOpenUrl}
            onHeightChange={updateMeasuredHeight}
            registerElement={registerElement}
          />
        ))}
      </div>
    </div>
    {railHost && navigateTo && viewport.width >= 560 && viewport.overflows && turns.length >= 2 && createPortal(
      <ConversationRail turns={turns} activeIndex={activeIndex} onJump={jumpTo} />,
      railHost,
    )}
    </>
  );
}

const MeasuredTurn = memo(function MeasuredTurn({
  itemKey,
  top,
  virtualized,
  turn,
  processing,
  busy,
  onResend,
  onOpenUrl,
  onHeightChange,
  registerElement,
}: {
  itemKey: string;
  top: number;
  virtualized: boolean;
  turn: Turn;
  processing: boolean;
  busy: boolean;
  onResend: (text: string, skills?: ComposerSkillSelection[], mentions?: ComposerMention[]) => void;
  onOpenUrl?: (url: string) => void;
  onHeightChange: (key: string, height: number) => void;
  registerElement: (key: string, element: HTMLDivElement | null) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const element = ref.current;
    if (!element) return;
    registerElement(itemKey, element);

    const measure = () => onHeightChange(itemKey, element.getBoundingClientRect().height);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      registerElement(itemKey, null);
      observer.disconnect();
    };
  }, [itemKey, onHeightChange, registerElement]);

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
        onResend={onResend}
        onOpenUrl={onOpenUrl}
      />
    </div>
  );
});
