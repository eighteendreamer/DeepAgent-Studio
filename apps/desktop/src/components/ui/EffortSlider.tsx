import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import { Slider as SliderPrimitive } from "../shadcn/slider";
import { Button } from "../shadcn/button";
import type { SliderStop } from "./Slider";
import { createEffortMotion } from "./effortMotion";

type Gesture = { id: number; startX: number; moved: boolean; thumb?: { value: number; step: number } };

type Props<T extends string> = {
  stops: SliderStop<T>[];
  value: T;
  onChange: (value: T) => void;
  onPreview?: (value: T) => void;
  showStops?: boolean;
  ariaLabel: string;
  disabled?: boolean;
};

function nearestEnabledIndex<T extends string>(stops: SliderStop<T>[], index: number): number {
  if (!stops[index]?.disabled) return index;
  for (let distance = 1; distance < stops.length; distance += 1) {
    const lower = index - distance;
    if (lower >= 0 && !stops[lower]?.disabled) return lower;
    const upper = index + distance;
    if (upper < stops.length && !stops[upper]?.disabled) return upper;
  }
  return index;
}

export function EffortSlider<T extends string>({ stops, value, onChange, onPreview, showStops = true, ariaLabel, disabled }: Props<T>) {
  const active = Math.max(0, stops.findIndex(stop => stop.value === value));
  const max = Math.max(0, stops.length - 1);
  const unavailable = disabled || !stops.some(stop => !stop.disabled);
  const [preview, setPreview] = useState(active);
  const [dragging, setDragging] = useState(false);
  const previewRef = useRef(active);
  const draggingRef = useRef(false);
  const gesture = useRef<Gesture | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const motion = useRef<ReturnType<typeof createEffortMotion> | null>(null);
  const selected = nearestEnabledIndex(stops, Math.min(max, Math.max(0, Math.round(preview))));
  // A click targets a stop immediately. Only a drag follows the continuous pointer position.
  const ratio = max ? (dragging ? preview : selected) / max : 0;

  const updatePreview = (next: number) => {
    previewRef.current = Math.max(0, Math.min(max, next));
    setPreview(previewRef.current);
    const index = nearestEnabledIndex(stops, Math.round(previewRef.current));
    if (stops[index]) onPreview?.(stops[index].value);
  };
  const commit = (next: number) => {
    if (unavailable) return;
    const index = nearestEnabledIndex(stops, Math.max(0, Math.min(max, Math.round(next))));
    updatePreview(index);
    if (stops[index] && stops[index].value !== value) onChange(stops[index].value);
  };
  const cancel = () => {
    draggingRef.current = false;
    gesture.current = null;
    setDragging(false);
    updatePreview(active);
  };

  useEffect(() => {
    // Respect optimistic updates and a parent's rollback after a failed save.
    if (!draggingRef.current) {
      previewRef.current = active;
      setPreview(active);
    }
  }, [active]);

  useLayoutEffect(() => {
    const root = rootRef.current;
    const canvas = canvasRef.current;
    if (!root || !canvas) return;
    const controller = createEffortMotion(root, canvas, ratio);
    motion.current = controller;
    return () => {
      controller.dispose();
      motion.current = null;
    };
  }, []);

  useLayoutEffect(() => { motion.current?.moveTo(ratio, dragging); }, [ratio, dragging]);

  return (
    <div ref={rootRef} className="reasoning-effort" data-dragging={dragging || undefined}
      style={{ "--effort-steps": Math.max(1, max) } as CSSProperties} data-disabled={unavailable || undefined}>
      <SliderPrimitive appearance="effort" min={0} max={Math.max(1, max)} step={0.001}
        value={[preview]} disabled={unavailable || max === 0}
        thumbProps={{ "aria-label": ariaLabel, "aria-valuenow": selected, "aria-valuetext": stops[selected]?.label }}
        onValueChange={([next]) => { if (!gesture.current?.thumb) updatePreview(next); }}
        onValueCommit={([next]) => commit(next)}
        onPointerDown={event => { if (unavailable || !event.isPrimary || event.button !== 0) event.preventDefault(); }}
        onPointerDownCapture={event => {
          if (unavailable || max === 0 || !event.isPrimary || event.button !== 0) return;
          const { left, width } = event.currentTarget.getBoundingClientRect();
          const visible = motion.current?.getRatio() ?? ratio;
          const grab = Math.abs(event.clientX - left - visible * width) <= 16;
          gesture.current = {
            id: event.pointerId, startX: event.clientX, moved: false,
            thumb: grab && width ? { value: visible * max, step: width / max } : undefined,
          };
        }}
        onPointerMove={event => {
          const current = gesture.current;
          if (!current || event.pointerId !== current.id) return;
          const delta = event.clientX - current.startX;
          if (!current.moved && Math.abs(delta) >= 2) {
            current.moved = true;
            draggingRef.current = true;
            setDragging(true);
          }
          // Preserve the grab offset, including when catching the thumb mid-snap.
          // Radix still owns capture, track clicks, focus and the single release commit.
          if (current.thumb) {
            event.preventDefault();
            if (current.moved) updatePreview(current.thumb.value + delta / current.thumb.step);
          }
        }}
        onPointerUpCapture={event => {
          if (event.pointerId !== gesture.current?.id) return;
          gesture.current = null;
          draggingRef.current = false;
          setDragging(false);
          updatePreview(nearestEnabledIndex(stops, Math.round(previewRef.current)));
        }}
        onPointerCancel={cancel}
        onLostPointerCapture={() => { if (gesture.current) cancel(); }}
        onKeyDownCapture={event => {
          let next = selected;
          if (["ArrowRight", "ArrowUp", "PageUp"].includes(event.key)) next++;
          else if (["ArrowLeft", "ArrowDown", "PageDown"].includes(event.key)) next--;
          else if (event.key === "Home") next = 0;
          else if (event.key === "End") next = max;
          else return;
          event.preventDefault();
          event.stopPropagation();
          commit(next);
        }}>
        <div className="reasoning-effort-fill" aria-hidden="true"><canvas ref={canvasRef} /></div>
        <div className="reasoning-effort-dots" aria-hidden="true">
          {stops.map(stop => <span key={stop.value} />)}
        </div>
        <span className="reasoning-effort-thumb" aria-hidden="true" />
      </SliderPrimitive>
      {showStops && (
        <div className="reasoning-effort-stops">
          {stops.map((stop, index) => (
            <Button key={stop.value} variant="ghost" size="sm" disabled={unavailable || stop.disabled} aria-pressed={index === selected}
              className={`h-auto rounded px-0.5 py-[3px] text-[11px] font-normal hover:bg-transparent ${stop.disabled ? "text-text-tertiary opacity-45" : ""}`}
              onClick={() => commit(index)}><span className="truncate">{stop.label}</span></Button>
          ))}
        </div>
      )}
    </div>
  );
}
