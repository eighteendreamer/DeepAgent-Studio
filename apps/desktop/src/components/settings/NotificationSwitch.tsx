import { useLayoutEffect, useRef, useState, useSyncExternalStore, type PointerEvent } from "react";
import { Switch } from "../shadcn/switch";
import { popupEase } from "../ui/springMotion";
import { shouldReduceMotion, subscribeInteractionPreferences } from "./interactionPreferences";

const duration = 310;

type Props = {
  "aria-label": string;
  checked: boolean;
  disabled: boolean;
  onCheckedChange: (value: boolean) => Promise<void>;
};

type Drag = ReturnType<typeof geometry> & { id: number; origin: number; start: number; x: number; moved: boolean };

// The shared pill determines its own insets and travel, including under UI scaling.
function geometry(button: HTMLButtonElement) {
  const thumb = button.querySelector("span")!;
  const left = (button.clientHeight - thumb.offsetHeight) / 2;
  const right = button.clientWidth - thumb.offsetWidth - left;
  return { thumb, left, right };
}

const position = (thumb: HTMLElement) => new DOMMatrixReadOnly(getComputedStyle(thumb).transform).m41;

export function NotificationSwitch({ checked, onCheckedChange, disabled, ...props }: Props) {
  const root = useRef<HTMLButtonElement>(null);
  const drag = useRef<Drag | null>(null);
  const swallowClick = useRef(false);
  const motion = useRef<Animation | null>(null);
  const requested = useRef<boolean | undefined>(undefined);
  const reduced = useSyncExternalStore(subscribeInteractionPreferences, shouldReduceMotion);
  const [pending, setPending] = useState<boolean>();
  const shown = pending ?? checked;

  function settle(next: boolean) {
    const { thumb, left, right } = geometry(root.current!);
    const start = position(thumb);
    const end = next ? right : left;
    motion.current?.cancel();
    thumb.style.transform = "";
    if (reduced || Math.abs(end - start) < 0.15) return;
    const stretch = 1 + 0.244 * Math.abs(end - start) / (right - left);
    motion.current = thumb.animate([
      { transform: `translateX(${start}px) scale(1,1)` },
      { transform: `translateX(${start + (end - start) * 0.48}px) scale(${stretch},${1 / stretch})`, offset: 0.39 },
      { transform: `translateX(${end}px) scale(.91,1.07)`, offset: 0.76 },
      { transform: `translateX(${end}px) scale(1,1)` },
    ], { duration, easing: popupEase });
  }

  useLayoutEffect(() => {
    if (reduced) motion.current?.cancel();
    if (pending === undefined && requested.current !== undefined) {
      if (requested.current !== checked) motion.current?.cancel();
      requested.current = undefined;
    }
    if (disabled && drag.current) {
      drag.current = null;
      geometry(root.current!).thumb.style.transform = "";
    }
  }, [disabled, reduced, pending, checked]);

  async function change(next: boolean) {
    if (disabled || pending !== undefined) return;
    settle(next);
    if (next === checked) return;
    // Preview immediately; after IPC resolves, the parent owns the persisted value again.
    requested.current = next;
    setPending(next);
    try {
      await onCheckedChange(next);
    } finally {
      setPending(undefined);
    }
  }

  function move(event: PointerEvent<HTMLButtonElement>) {
    const state = drag.current;
    if (!state || event.pointerId !== state.id) return;
    const delta = event.clientX - state.origin;
    if (!state.moved && Math.abs(delta) < (event.pointerType === "touch" ? 7 : 4)) return;
    state.moved = true;
    const { thumb, left, right } = state;
    const x = Math.max(left, Math.min(right, state.start + delta));
    const stretch = reduced ? 1 : 1 + Math.min(.24, Math.abs(x - state.x) * .048, Math.min(x - left, right - x) / (thumb.offsetWidth / 2));
    state.x = x;
    motion.current?.cancel();
    thumb.style.transform = `translateX(${x}px) scale(${stretch},${1 / stretch})`;
  }

  function release(event: PointerEvent<HTMLButtonElement>) {
    const state = drag.current;
    if (!state || state.id !== event.pointerId) return;
    drag.current = null;
    if (!state.moved) return;
    swallowClick.current = true;
    void change(event.type === "pointerup" ? state.x >= (state.left + state.right) / 2 : checked);
  }

  return <Switch {...props} ref={root} checked={shown} disabled={disabled}
    className="touch-pan-y select-none before:absolute before:-inset-x-1.5 before:-inset-y-2.5 [&>span]:transition-none"
    style={{ transition: reduced ? "none" : `background-color ${duration}ms ${popupEase}` }}
    onCheckedChange={change}
    onPointerDown={event => {
      if (disabled || !event.isPrimary || event.button !== 0) return;
      swallowClick.current = false;
      const track = geometry(event.currentTarget);
      const start = position(track.thumb);
      drag.current = { ...track, id: event.pointerId, origin: event.clientX, start, x: start, moved: false };
      event.currentTarget.setPointerCapture(event.pointerId);
    }}
    onPointerMove={move}
    onPointerUp={release}
    onPointerCancel={release}
    onLostPointerCapture={release}
    onClick={event => {
      // Radix toggles on click. A drag has already settled on pointerup.
      if (swallowClick.current && event.detail) event.preventDefault();
      swallowClick.current = false;
    }}
  />;
}
