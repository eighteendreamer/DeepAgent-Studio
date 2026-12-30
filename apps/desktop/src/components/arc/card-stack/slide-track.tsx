import { useTranslation } from "react-i18next";
import { useLayoutEffect, useRef } from "react";
import type { PointerEvent, ReactNode } from "react";
import { animate, useMotionValue, useMotionValueEvent } from "framer-motion";
import styles from "./card-stack.module.css";

export interface LoopTransition<T> {
  /** Seconds to move one slide. Each layer can use --slide-offset (-1 to 1). */
  duration: number;
  /** Crossfade the entire slide when either end is a single piece of artwork. */
  fadeOnly?: (item: T) => boolean;
}

interface SlideTrackProps<T> {
  items: readonly T[];
  getKey: (item: T) => string;
  getLabel: (item: T) => string;
  renderCard: (item: T) => ReactNode;
  transition: LoopTransition<T>;
  position: number;
  reduced: boolean;
  onSeek: (position: number) => void;
  onDrag: (dragging: boolean) => void;
}

const smooth = (t: number) => t * t * (3 - 2 * t);
export const modulo = (value: number, count: number) => ((value % count) + count) % count;

export function SlideTrack<T>({ items, getKey, getLabel, renderCard, transition, position,
  reduced, onSeek, onDrag }: SlideTrackProps<T>) {
  const { t } = useTranslation();
  const track = useRef<HTMLDivElement>(null);
  const progress = useMotionValue(position);
  const drag = useRef<{ id: number; x: number; y: number; start: number; time: number } | null>(null);
  const moved = useRef(false);
  const count = items.length;

  // The unbounded position can cross the loop seam in either direction. Only
  // the two neighbours are painted, without re-rendering React on every frame.
  function paint(value: number) {
    const root = track.current;
    if (!root || !count) return;
    const base = Math.floor(value);
    const left = modulo(base, count);
    const right = modulo(base + 1, count);
    const mix = value - base;
    const fade = reduced || transition.fadeOnly?.(items[left]) || transition.fadeOnly?.(items[right]);
    for (let i = 0; i < count; i++) {
      const slide = root.children[i] as HTMLElement;
      const hidden = i !== left && (i !== right || mix === 0);
      if (slide.hidden !== hidden) slide.hidden = hidden;
      if (hidden) continue;
      const offset = i === left ? -mix : 1 - mix;
      slide.style.setProperty("--slide-offset", String(fade ? 0 : offset));
      slide.style.setProperty("--slide-opacity", String(!fade && i === right ? mix : 1));
      slide.style.opacity = fade && i === right ? String(mix) : "";
      slide.style.zIndex = fade && i === right ? "1" : "";
    }
  }
  useMotionValueEvent(progress, "change", paint);

  function settle(target: number) {
    const distance = Math.abs(progress.get() - target);
    if (!distance) return;
    const duration = (reduced ? .125 : transition.duration) * Math.max(.36, Math.min(1.7, Math.sqrt(distance)));
    animate(progress, target, { duration, ease: reduced ? "linear" : smooth });
  }

  useLayoutEffect(() => {
    paint(progress.get());
  });

  useLayoutEffect(() => {
    if (drag.current) {
      drag.current = null;
      onDrag(false);
    }
    settle(position);
    return () => progress.stop();
  }, [position, reduced, transition.duration, progress, onDrag]);

  function down(event: PointerEvent<HTMLDivElement>) {
    if (count < 2 || event.button !== 0 || !event.isPrimary) return;
    progress.stop();
    moved.current = false;
    drag.current = { id: event.pointerId, x: event.clientX, y: event.clientY, start: progress.get(), time: event.timeStamp };
    // Keep taps on a link targeted at the link. Drag events still bubble to the track.
    if (event.target instanceof Element) event.target.setPointerCapture(event.pointerId);
    onDrag(true);
  }

  function move(event: PointerEvent<HTMLDivElement>) {
    const state = drag.current;
    if (!state || event.pointerId !== state.id) return;
    if (Math.hypot(event.clientX - state.x, event.clientY - state.y) >= 5) moved.current = true;
    if (reduced) return;
    const distance = (state.x - event.clientX) / (event.currentTarget.clientWidth * .73);
    progress.set(state.start + Math.max(-1, Math.min(1, distance)));
  }

  function release(event: PointerEvent<HTMLDivElement>) {
    const state = drag.current;
    if (!state || event.pointerId !== state.id) return;
    drag.current = null;
    onDrag(false);
    const dx = state.x - event.clientX;
    const distance = Math.abs(dx);
    if (distance >= 5) moved.current = true;
    const flick = distance > 18 && distance > (event.timeStamp - state.time) * .54;
    const advance = distance > event.currentTarget.clientWidth * .16 || flick;
    const target = event.type !== "pointerup" || distance < 4
      ? position
      : Math.round(state.start) + (advance ? Math.sign(dx) : 0);
    if (target === position) settle(position);
    else onSeek(target);
  }

  return (
    <div className={styles.track} ref={track} onPointerDown={down} onPointerMove={move}
      onClickCapture={event => {
        if (event.detail && moved.current) {
          event.preventDefault();
          event.stopPropagation();
        }
      }}
      onPointerUp={release} onPointerCancel={release} onLostPointerCapture={release}>
      {items.map((item, i) => {
        const active = i === modulo(position, count);
        return <div key={getKey(item)} className={styles.slide} data-top={active ? "" : undefined}
          inert={!active || undefined} aria-hidden={!active || undefined} role="group"
          aria-label={t("arc.cardStack.position", { label: getLabel(item), index: i + 1, count })}>
          {renderCard(item)}
        </div>;
      })}
    </div>
  );
}
