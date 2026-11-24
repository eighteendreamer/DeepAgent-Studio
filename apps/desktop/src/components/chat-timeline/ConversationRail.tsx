import { memo, useCallback, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../shadcn/button";
import { createHoverCardHandle, HoverCard, HoverCardContent, HoverCardTrigger, type HoverCardHandle } from "../shadcn/hover-card";
import { deriveTurnSections } from "./deriveTurnSections";
import type { TimelineTurn } from "./timelineLayout";

const PITCH = 14;
const RAIL_OVERSCAN = 8;
const GRADIENT = [1, 0.68, 0.44, 0.25];

function snippet(text: string, limit: number) {
  const normalized = text.replace(/\s+/g, " ").trim();
  return normalized.length > limit ? normalized.slice(0, limit) + "…" : normalized;
}

/** Independent from the message tree: pointer motion only paints nearby line transforms.
 * Both the tick list and the transcript stay windowed even for thousands of turns. */
export const ConversationRail = memo(function ConversationRail({ turns, readingPosition, onJump }: {
  turns: TimelineTurn[];
  readingPosition: number;
  onJump: (key: string) => void;
}) {
  const { t } = useTranslation();
  const activeIndex = Math.round(readingPosition);
  const [handle] = useState(() => createHoverCardHandle<string>());
  const railRef = useRef<HTMLDivElement>(null);
  const lines = useRef(new Map<number, HTMLSpanElement>());
  const painted = useRef<number[]>([]);
  const pointerInside = useRef(false);
  const frame = useRef(0);
  const pointerY = useRef(0);
  const focusPending = useRef<number | null>(null);
  const [focusedIndex, setFocusedIndex] = useState(activeIndex);
  const [viewport, setViewport] = useState({ top: 0, height: 0 });
  // Allow the first and last ticks to reach the center, even if every turn fits.
  const edgeInset = Math.max(0, Math.floor((viewport.height - PITCH) / 2));
  const trackHeight = turns.length * PITCH;
  const indexByKey = useMemo(() => new Map(turns.map((item, index) => [item.key, index])), [turns]);

  const measure = useCallback(() => {
    const rail = railRef.current;
    if (!rail) return;
    setViewport(previous => previous.top === rail.scrollTop && previous.height === rail.clientHeight
      ? previous : { top: rail.scrollTop, height: rail.clientHeight });
  }, []);

  const resetGradient = useCallback(() => {
    for (const index of painted.current) {
      const line = lines.current.get(index);
      line?.style.removeProperty("--conversation-rail-scale");
      line?.style.removeProperty("opacity");
    }
    painted.current = [];
  }, []);

  const schedulePaint = useCallback(() => {
    if (frame.current) return;
    frame.current = requestAnimationFrame(() => {
      frame.current = 0;
      measure();
      resetGradient();
      const rail = railRef.current;
      if (!rail || !pointerInside.current) return;
      const focus = (pointerY.current - rail.getBoundingClientRect().top + rail.scrollTop - edgeInset) / PITCH - 0.5;
      const start = Math.max(0, Math.ceil(focus - 3));
      const end = Math.min(turns.length - 1, Math.floor(focus + 3));
      for (let index = start; index <= end; index++) {
        const line = lines.current.get(index);
        if (!line) continue;
        const distance = Math.min(3, Math.abs(index - focus));
        const step = Math.floor(distance);
        const scale = GRADIENT[step] + ((GRADIENT[step + 1] ?? GRADIENT[step]) - GRADIENT[step]) * (distance - step);
        line.style.setProperty("--conversation-rail-scale", String(scale));
        line.style.opacity = String(0.35 + scale * 0.65);
        painted.current.push(index);
      }
    });
  }, [edgeInset, measure, resetGradient, turns.length]);

  useLayoutEffect(() => {
    const rail = railRef.current;
    if (!rail) return;
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(rail);
    return () => {
      observer.disconnect();
      if (frame.current) cancelAnimationFrame(frame.current);
      frame.current = 0;
    };
  }, [measure]);

  useLayoutEffect(() => {
    const rail = railRef.current;
    if (!rail) return;
    rail.scrollTop = readingPosition * PITCH;
    if (!rail.contains(document.activeElement)) setFocusedIndex(activeIndex);
    measure();
  }, [readingPosition, activeIndex, viewport.height, measure]);

  const start = Math.max(0, Math.floor((viewport.top - edgeInset) / PITCH) - RAIL_OVERSCAN);
  const end = Math.min(turns.length, Math.ceil((viewport.top + viewport.height - edgeInset) / PITCH) + RAIL_OVERSCAN);
  useLayoutEffect(() => {
    const index = focusPending.current;
    if (index === null) return;
    const button = railRef.current?.querySelector<HTMLButtonElement>(`[data-rail-index="${index}"]`);
    if (button) {
      focusPending.current = null;
      button.focus({ preventScroll: true });
    }
  }, [start, end, focusedIndex]);

  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    const index = Number((event.target as HTMLElement).closest<HTMLElement>("[data-rail-index]")?.dataset.railIndex);
    if (!Number.isFinite(index)) return;
    let next: number;
    switch (event.key) {
      case "ArrowUp": next = Math.max(0, index - 1); break;
      case "ArrowDown": next = Math.min(turns.length - 1, index + 1); break;
      case "Home": next = 0; break;
      case "End": next = turns.length - 1; break;
      default: return;
    }
    event.preventDefault();
    handle.close();
    setFocusedIndex(next);
    focusPending.current = next;
    const rail = railRef.current!;
    rail.scrollTop = next * PITCH;
    measure();
  };

  const onPointerMove = (event: PointerEvent) => {
    pointerY.current = event.clientY;
    pointerInside.current = true;
    schedulePaint();
  };

  return <HoverCard handle={handle} onOpenChange={(open, details) => {
    if (open && details.reason === "trigger-press") details.cancel();
  }}>
    {({ payload }) => {
      const previewIndex = payload ? indexByKey.get(payload) : undefined;
      const turn = previewIndex === undefined ? undefined : turns[previewIndex].turn;
      return <>
        <nav aria-label={t("conversationRail.label")} data-conversation-rail
          className="pointer-events-auto relative w-10 max-h-full" style={{ height: trackHeight }}
          onKeyDown={onKeyDown}>
          <div ref={railRef} data-rail-scroll className="h-full overflow-y-auto overscroll-contain [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
            onScroll={schedulePaint} onPointerMove={onPointerMove}
            onPointerLeave={() => { pointerInside.current = false; resetGradient(); }}>
            <div className="relative w-full" style={{ height: trackHeight + 2 * edgeInset }}>
              <div className="absolute inset-x-0" style={{ top: edgeInset, height: trackHeight }}>
                {turns.slice(start, end).map((item, offset) => {
                  const index = start + offset;
                  return <RailTick key={item.key} itemKey={item.key} index={index}
                    prompt={snippet(item.turn.user?.text ?? t("conversationRail.automatic"), 200) || t("conversationRail.attachment")}
                    active={index === activeIndex} tabStop={index === Math.max(start, Math.min(end - 1, focusedIndex))} handle={handle}
                    lines={lines.current} onJump={onJump} />;
                })}
              </div>
            </div>
          </div>
          {viewport.top > edgeInset + 1 && <div className="pointer-events-none absolute inset-x-0 top-0 h-5 bg-gradient-to-b from-bg-base to-transparent" />}
          {viewport.top + viewport.height < edgeInset + trackHeight - 1 && <div className="pointer-events-none absolute inset-x-0 bottom-0 h-5 bg-gradient-to-t from-bg-base to-transparent" />}
        </nav>
        {turn && <HoverCardContent side="right" sideOffset={8} align="center" continuous
          className="w-[min(320px,calc(100vw-80px))] max-w-none p-3"
          onWheel={event => event.stopPropagation()}>
          <RailPreview turn={turn} />
        </HoverCardContent>}
      </>;
    }}
  </HoverCard>;
});

const RailTick = memo(function RailTick({ itemKey, index, prompt, active, tabStop, handle, lines, onJump }: {
  itemKey: string;
  index: number;
  prompt: string;
  active: boolean;
  tabStop: boolean;
  handle: HoverCardHandle<string>;
  lines: Map<number, HTMLSpanElement>;
  onJump: (key: string) => void;
}) {
  const { t } = useTranslation();
  const lineRef = useCallback((element: HTMLSpanElement | null) => {
    if (element) lines.set(index, element);
    else lines.delete(index);
  }, [index, lines]);
  return <HoverCardTrigger handle={handle} payload={itemKey} delay={120} closeDelay={100}
    render={<Button variant="ghost" />}
    data-rail-index={index} aria-label={t("conversationRail.turn", { count: index + 1, prompt })}
    aria-current={active ? "location" : undefined} tabIndex={tabStop ? 0 : -1}
    className="group !absolute left-0 !h-[14px] !w-10 !justify-start !rounded-none !border-0 !bg-transparent !p-0 !shadow-none hover:bg-transparent focus-visible:ring-0"
    style={{ top: index * PITCH }} onClick={() => { handle.close(); onJump(itemKey); }}>
    <span ref={lineRef} aria-hidden="true"
      className={`pointer-events-none ml-1 block h-[2px] w-8 origin-left rounded-full bg-current motion-safe:transition-[transform,opacity,color] motion-safe:duration-150 motion-safe:ease-out group-focus-visible:!scale-x-100 group-focus-visible:!opacity-100 ${active ? "text-text-base opacity-100" : "text-text-secondary opacity-[0.35]"}`}
      style={{ transform: `scaleX(var(--conversation-rail-scale, ${active ? 0.55 : 0.25}))` }} />
  </HoverCardTrigger>;
});

function RailPreview({ turn }: { turn: TimelineTurn["turn"] }) {
  const { t } = useTranslation();
  const response = useMemo(() => snippet(deriveTurnSections(turn, false).assistantContentBlocks.map(block => block.text).join("\n"), 400), [turn]);
  return <div className="flex flex-col gap-3">
    <div data-rail-preview-user className="max-w-[90%] self-end rounded-2xl rounded-tr-sm bg-gray-100 px-3 py-2 text-[12px] leading-5 text-text-base">
      <div className="line-clamp-3 [overflow-wrap:anywhere]">
        {snippet(turn.user?.text ?? t("conversationRail.automatic"), 200) || t("conversationRail.attachment")}
      </div>
    </div>
    <div data-rail-preview-answer className="line-clamp-3 text-[12px] leading-5 text-text-secondary [overflow-wrap:anywhere]">
      {response || t("conversationRail.noResponse")}
    </div>
  </div>;
}
