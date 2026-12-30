// Adapted from https://uiarc.dev/r/card-stack.json (MIT). Uses existing Framer Motion runtime.
"use client";

import { useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import type { KeyboardEvent, PointerEvent as ReactPointerEvent, ReactNode } from "react";
import { AnimatePresence, animate, motion, useMotionValue, useReducedMotion, useSpring, useTransform } from "framer-motion";
import type { MotionValue } from "framer-motion";
import { Check, RotateCcw, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { motionTokens } from "../motion-tokens";
import { modulo, SlideTrack, type LoopTransition } from "./slide-track";
import styles from "./card-stack.module.css";

export type CardDecision = "left" | "right";

export interface CardStackControlsState {
  activeIndex: number;
  count: number;
  next: (direction?: CardDecision) => void;
  prev: () => void;
  goTo: (index: number) => void;
  canPrev: boolean;
}

/**
 * A deck of cards reviewed one at a time: drag or flick the top card left or right, or use the buttons and arrow keys.
 * Supports both finite triage decks and continuous looping banners.
 */
export interface CardStackProps<T> {
  items: readonly T[];
  getKey: (item: T) => string;
  /** A short name for the card, used in its accessible label and announcements, such as "Lisbon". */
  getLabel: (item: T) => string;
  renderCard: (item: T) => ReactNode;
  onDecide?: (item: T, decision: CardDecision) => void;
  onUndo?: (item: T, decision: CardDecision) => void;
  onReset?: () => void;
  onActiveChange?: (index: number, item: T) => void;
  /** Keep cycling cards back to the bottom of the deck instead of reaching an empty state. */
  loop?: boolean;
  /** Navigate a looping banner without review decisions. Use onActiveChange for the current slide. */
  loopTransition?: LoopTransition<T>;
  /** Fill the entire container edge-to-edge like a carousel while keeping CardStack peel-out motion. */
  fullBleed?: boolean;
  /** Automatic advance interval in ms (active only when `loop` is true). */
  autoPlayMs?: number;
  /** Pause automatic advance while hovered. Defaults to true. */
  pauseOnHover?: boolean;
  /** Show left/right verdict stamps while dragging. Defaults to true. */
  showStamps?: boolean;
  /** Show default Pass / Undo / Keep controls below the stack. Defaults to true. */
  showControls?: boolean;
  /** Optional custom controls renderer below the stage. */
  renderControls?: (controls: CardStackControlsState) => ReactNode;
  /** Action names for each side, used on the buttons and the stamps that appear while dragging. */
  labels?: { left: string; right: string };
  /** Past tense of each action for announcements, such as "skipped" and "shortlisted". */
  outcomes?: { left: string; right: string };
  /** Accessible name for the stack. */
  label?: string;
  /** Shown once every card has been decided. Receives a function that brings all cards back. */
  renderEmpty?: (reset: () => void) => ReactNode;
  className?: string;
}

type Point = { x: number; y: number };
type Exit = Point & { tilt: number };
type Return = Exit & { delay: number };

/** Cards rendered in the stack. The last one waits invisibly one step behind and fades in as it rises. */
const VISIBLE = 4;
/** How far each card behind peeks out below the one in front, and how much smaller it is. */
const PEEK = 12;
const SHRINK = .05;
/** How far the cards behind rise while the top card is dragged away, in stack steps. */
const LIFT = .4;
/** Drag distance at which the cards behind have fully risen. */
const LIFT_DISTANCE = 160;
/** Degrees of rotation per pixel of horizontal travel. */
const ROTATE = .065;
/** A release faster than this (px/s) throws the card even when it has only moved a little. */
const FLICK = 500;

/** Vertical travel is not a decision, so past a small free zone it resists like a rubber band. */
const FREE_Y = 48;
const STRETCH_Y = 140;

const noop = () => () => {};
const resistY = (raw: number) => {
  const distance = Math.abs(raw);
  return distance <= FREE_Y ? raw : Math.sign(raw) * (FREE_Y + (1 - 1 / ((distance - FREE_Y) * .55 / STRETCH_Y + 1)) * STRETCH_Y);
};
const unresistY = (shown: number) => {
  const distance = Math.abs(shown);
  if (distance <= FREE_Y) return shown;
  const stretch = Math.min(distance - FREE_Y, STRETCH_Y - 1);
  return Math.sign(shown) * (FREE_Y + (1 / (1 - stretch / STRETCH_Y) - 1) * STRETCH_Y / .55);
};
const clampUnit = (value: number) => Math.min(1, Math.max(0, value));
// motion: a thrown card's follow-through carries the gesture's velocity off screen, a physical effect
const throwSpring = { type: "spring", visualDuration: .5, bounce: 0 } as const;
const fadeOut = { duration: motionTokens.duration.standard, delay: .12, ease: [...motionTokens.ease.standard] } as const;
const reducedFade = { duration: motionTokens.duration.fast, ease: "linear" } as const;

function velocityOf(samples: { t: number; x: number; y: number }[], now: number): Point {
  const recent = samples.filter(sample => now - sample.t <= 80);
  const first = recent[0], last = recent[recent.length - 1];
  if (!first || !last || first === last || now - last.t > 60) return { x: 0, y: 0 };
  const seconds = (last.t - first.t) / 1000;
  return { x: (last.x - first.x) / seconds, y: (last.y - first.y) / seconds };
}

interface CardProps {
  id: string;
  depth: number;
  decision: CardDecision | null;
  returnFrom?: Return;
  interactive: boolean;
  fullBleed: boolean;
  showStamps: boolean;
  zIndex: number;
  label: string;
  labels: { left: string; right: string };
  lift: MotionValue<number>;
  reduced: boolean;
  fling: (id: string) => Point | undefined;
  onDragStateChange?: (dragging: boolean) => void;
  onRelease: (id: string, offset: Point, velocity: Point, width: number) => boolean;
  onThrown: (id: string, exit: Exit) => void;
  onGone: (id: string) => void;
  children: ReactNode;
}

function StackCard({ id, depth, decision, returnFrom, interactive, fullBleed, showStamps, zIndex, label, labels, lift, reduced, fling, onDragStateChange, onRelease, onThrown, onGone, children }: CardProps) {
  const cardRef = useRef<HTMLDivElement>(null);
  // A card brought back by undo starts where it left the screen; with reduced motion it simply fades in at home.
  const travel = returnFrom && !reduced ? returnFrom : undefined;
  const x = useMotionValue(travel?.x ?? 0);
  const y = useMotionValue(travel?.y ?? 0);
  const tilt = useMotionValue(travel?.tilt ?? 1);
  const opacity = useMotionValue(returnFrom ? 0 : 1);
  const rotateFactor = fullBleed ? .036 : ROTATE;
  const rotate = useTransform([x, tilt], ([offset = 0, sign = 0]: number[]) => offset * rotateFactor * sign);
  // Depth springs toward its slot; while the top card is dragged away, the cards behind already start to rise.
  const depthTarget = useTransform(lift, value => depth - (depth > 0 ? value * LIFT : 0));
  const depthSpring = useSpring(depthTarget, motionTokens.spring.smooth);
  const shown = reduced ? depthTarget : depthSpring;
  const scale = useTransform(shown, value => 1 - value * (fullBleed ? .045 : SHRINK));
  const lower = useTransform(shown, value => value * (fullBleed ? 0 : PEEK));
  const presence = useTransform(shown, [VISIBLE - 2, VISIBLE - 1], [1, 0]);
  const shade = useTransform(shown, [0, 2], [0, fullBleed ? .65 : 1]);
  const keep = useTransform(x, [16, 96], [0, 1]);
  const pass = useTransform(x, [-96, -16], [1, 0]);
  const drag = useRef<{ ox: number; oy: number; samples: { t: number; x: number; y: number }[] } | null>(null);
  const settled = useRef(!returnFrom);
  const wasDecided = useRef(false);
  // A card flying home from undo or start over leaves the stack alone: the cards behind make room in one motion instead of
  // pausing half-risen until it lands. Grabbing it mid-flight hands the stack back to the drag.
  const homing = useRef(false);

  // The top card reports how far it has travelled, so the stack behind responds to the drag and the throw.
  useEffect(() => {
    if (!interactive) return;
    const update = () => { if (!homing.current) lift.set(clampUnit(Math.hypot(x.get(), y.get() * .5) / LIFT_DISTANCE)); };
    const offX = x.on("change", update), offY = y.on("change", update);
    return () => { offX(); offY(); };
  }, [interactive, lift, x, y]);

  useLayoutEffect(() => {
    if (decision) {
      // A key or button can decide the card mid-drag; the throw takes over from the finger.
      if (drag.current) onDragStateChange?.(false);
      drag.current = null;
      homing.current = false;
      cardRef.current?.removeAttribute("data-dragging");
      wasDecided.current = true;
      const direction = decision === "right" ? 1 : -1;
      const width = cardRef.current?.offsetWidth ?? 320;
      const cx = x.get(), cy = y.get();
      // Buttons and keys throw with a default flick; a drag keeps the finger's velocity.
      const velocity = fling(id) ?? (fullBleed ? { x: direction * 760, y: -70 } : { x: direction * 900, y: -120 });
      const speed = Math.hypot(velocity.x, velocity.y);
      // Leave along the flick when it heads the chosen way, otherwise along the drag, otherwise straight out.
      let ux = velocity.x, uy = velocity.y;
      if (speed < 200 || Math.sign(ux) !== direction) { ux = Math.abs(cx) > 8 ? cx : direction; uy = Math.abs(cx) > 8 ? cy * .5 : -.12; }
      const length = Math.hypot(ux, uy) || 1;
      ux /= length; uy /= length;
      if (Math.abs(ux) < .45) { ux = direction * .45; uy = Math.sign(uy || -1) * Math.sqrt(1 - .45 * .45); }
      // Far enough to clear a typical preview or card column; the fade finishes before the spring does.
      const reach = width * 1.6;
      const exit = { x: cx + ux * reach, y: cy + uy * reach, tilt: tilt.get() };
      onThrown(id, exit);
      if (reduced) { animate(opacity, 0, { ...reducedFade, onComplete: () => onGone(id) }); return; }
      animate(x, exit.x, { ...throwSpring, velocity: velocity.x });
      animate(y, exit.y, { ...throwSpring, velocity: velocity.y });
      animate(opacity, 0, { ...fadeOut, onComplete: () => onGone(id) });
      return;
    }
    // Undo, or a first mount from where the card left: come back from there, catching any flight in progress.
    if (!wasDecided.current && settled.current) return;
    wasDecided.current = false;
    settled.current = true;
    const delay = returnFrom?.delay ?? 0;
    if (reduced) { x.jump(0); y.jump(0); animate(opacity, 1, { ...reducedFade, delay }); return; }
    homing.current = true;
    animate(x, 0, { ...motionTokens.spring.smooth, delay, onComplete: () => { homing.current = false; } });
    animate(y, 0, { ...motionTokens.spring.smooth, delay });
    animate(opacity, 1, { duration: motionTokens.duration.fast, delay, ease: [...motionTokens.ease.enter] });
    // Only the decision drives this effect; the return position is read once at that moment.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [decision]);

  function down(event: ReactPointerEvent<HTMLDivElement>) {
    if (!interactive || event.button !== 0 || !event.isPrimary) return;
    if (event.target instanceof Element && event.target.closest("button, a, input, select, textarea, [role='button']")) return;
    x.stop(); y.stop();
    homing.current = false;
    // Grabbing the top half tips the card the way the hand moves; grabbing the bottom half tips it the other way.
    if (Math.abs(x.get()) < 2) {
      const rect = event.currentTarget.getBoundingClientRect();
      tilt.set(event.clientY < rect.top + rect.height / 2 ? 1 : -1);
    }
    drag.current = { ox: event.clientX - x.get(), oy: event.clientY - unresistY(y.get()), samples: [{ t: event.timeStamp, x: event.clientX, y: event.clientY }] };
    event.currentTarget.setPointerCapture(event.pointerId);
    event.currentTarget.setAttribute("data-dragging", "");
    onDragStateChange?.(true);
  }
  function move(event: ReactPointerEvent<HTMLDivElement>) {
    const state = drag.current;
    if (!state || !interactive) return;
    x.set(event.clientX - state.ox);
    y.set(resistY(event.clientY - state.oy));
    state.samples.push({ t: event.timeStamp, x: event.clientX, y: event.clientY });
    if (state.samples.length > 12) state.samples.shift();
  }
  function up(event: ReactPointerEvent<HTMLDivElement>) {
    const state = drag.current;
    drag.current = null;
    event.currentTarget.removeAttribute("data-dragging");
    if (event.currentTarget.hasPointerCapture(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId);
    if (state) onDragStateChange?.(false);
    if (!state || !interactive) return;
    const velocity = event.type === "pointercancel" ? { x: 0, y: 0 } : velocityOf(state.samples, event.timeStamp);
    if (onRelease(id, { x: x.get(), y: y.get() }, velocity, event.currentTarget.offsetWidth)) return;
    // Below the threshold the card springs home, keeping the release velocity so it settles instead of stopping dead.
    if (reduced) { x.jump(0); y.jump(0); return; }
    animate(x, 0, { ...motionTokens.spring.morph, velocity: velocity.x });
    animate(y, 0, { ...motionTokens.spring.morph, velocity: velocity.y });
  }

  const flying = decision !== null;
  return <motion.div className={styles.slot} style={{ zIndex, scale, y: lower, opacity: presence }} aria-hidden={interactive ? undefined : true} inert={!interactive || undefined}>
    <motion.div
      ref={cardRef}
      className={styles.card}
      style={{ x, y, rotate, opacity }}
      data-top={interactive ? "" : undefined}
      data-flying={flying ? "" : undefined}
      role={interactive ? "group" : undefined}
      aria-label={interactive ? label : undefined}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
    >
      <div className={styles.face}>
        {children}
        <motion.span className={styles.shade} style={{ opacity: shade }} aria-hidden="true" />
      </div>
      {showStamps && <>
        <motion.span className={styles.stamp} data-side="right" style={{ opacity: keep }} aria-hidden="true"><Check size={16} strokeWidth={2} />{labels.right}</motion.span>
        <motion.span className={styles.stamp} data-side="left" style={{ opacity: pass }} aria-hidden="true"><X size={16} strokeWidth={2} />{labels.left}</motion.span>
      </>}
    </motion.div>
  </motion.div>;
}

function Control({ children, onClick, disabled, tone }: { children: ReactNode; onClick: () => void; disabled: boolean; tone?: "primary" | "quiet" }) {
  // aria-disabled keeps focus on the button when the stack runs out, instead of dropping it to the page.
  return <button type="button" className={styles.control} data-tone={tone} aria-disabled={disabled || undefined} onClick={() => { if (!disabled) onClick(); }}>{children}</button>;
}

/** Renders a custom empty state; the reset handler travels as a prop so render never touches the stack's refs. */
function EmptySlot({ render, onReset }: { render: (reset: () => void) => ReactNode; onReset: () => void }) { return <>{render(onReset)}</>; }

interface FlyingEntry<T> {
  id: string;
  item: T;
  itemIndex: number;
  decision: CardDecision;
}

export function CardStack<T>({
  items,
  getKey,
  getLabel,
  renderCard,
  onDecide,
  onUndo,
  onReset,
  onActiveChange,
  loop = false,
  loopTransition,
  fullBleed = false,
  autoPlayMs = 0,
  pauseOnHover = true,
  showStamps = true,
  showControls = true,
  renderControls,
  labels: customLabels,
  outcomes,
  label,
  renderEmpty,
  className,
}: CardStackProps<T>) {
  const { t } = useTranslation();
  const labels = useMemo(() => customLabels ?? { left: t("arc.cardStack.pass"), right: t("arc.cardStack.keep") }, [customLabels, t]);
  const hydrated = useSyncExternalStore(noop, () => true, () => false);
  const reduced = !!useReducedMotion() && hydrated;
  const hintId = useId();
  const [position, setPosition] = useState(0);
  const [history, setHistory] = useState<{ id: string; itemIndex: number; decision: CardDecision }[]>([]);
  const [flying, setFlying] = useState<FlyingEntry<T>[]>([]);
  const [returning, setReturning] = useState<Record<string, Return>>({});
  const [message, setMessage] = useState("");
  const [hovered, setHovered] = useState(false);
  const [keyboardFocus, setKeyboardFocus] = useState(false);
  const [dragging, setDragging] = useState(false);
  const timeLeft = useRef(autoPlayMs);
  const lift = useMotionValue(0);
  // Where each thrown card left the screen, so undo and start over can bring it back from there. Only those handlers read it,
  // so it lives in a ref: recording an exit must not re-render the stack in the very frame the throw starts.
  const exits = useRef<Record<string, Exit>>({});
  const flings = useRef(new Map<string, Point>());

  const count = items.length;
  const transition = loop && count > 1 ? loopTransition : undefined;
  const activeIndex = count > 0 ? (loop ? modulo(position, count) : position) : 0;
  const top = count > 0 && (loop || position < count) ? items[activeIndex] : undefined;
  const remaining = loop ? count : Math.max(0, count - position);

  const slotId = useCallback((slotPosition: number) => {
    const item = items[modulo(slotPosition, count)];
    return loop ? `${getKey(item)}#${slotPosition}` : getKey(item);
  }, [count, getKey, items, loop]);

  useEffect(() => {
    if (top) onActiveChange?.(activeIndex, top);
  }, [activeIndex, onActiveChange, top]);

  const seek = useCallback((target: number) => {
    const index = modulo(target, count);
    setPosition(target);
    setMessage(t("arc.cardStack.position", { label: getLabel(items[index]), index: index + 1, count }));
  }, [count, getLabel, items, t]);

  const decide = useCallback((decision: CardDecision) => {
    if (!top || count === 0) return;
    if (loop && count < 2) return;
    if (transition) return seek(position + 1);
    const id = slotId(position);
    lift.set(0);
    setPosition(current => current + 1);
    setHistory(current => {
      const next = [...current, { id, itemIndex: activeIndex, decision }];
      return loop && next.length > count * 2 ? next.slice(-count) : next;
    });
    setFlying(current => [...current, { id, item: top, itemIndex: activeIndex, decision }]);
    setReturning({});
    if (loop) {
      const nextIndex = modulo(position + 1, count);
      setMessage(t("arc.cardStack.position", { label: getLabel(items[nextIndex]), index: nextIndex + 1, count }));
    } else {
      const left = remaining - 1;
      const decisionLabel = outcomes?.[decision] ?? labels[decision];
      setMessage(left
        ? t("arc.cardStack.decisionRemaining", { label: getLabel(top), decision: decisionLabel, remaining: left })
        : t("arc.cardStack.decisionReviewed", { label: getLabel(top), decision: decisionLabel }));
    }
    onDecide?.(top, decision);
  }, [activeIndex, count, getLabel, items, labels, lift, loop, onDecide, outcomes, position, remaining, seek, slotId, t, top, transition]);

  const undo = useCallback(() => {
    if (count === 0) return;
    if (loop) {
      if (count < 2) return;
      const targetPosition = position - 1;
      if (transition) return seek(targetPosition);
      const targetIndex = modulo(targetPosition, count);
      const item = items[targetIndex];
      const last = history[history.length - 1];
      const targetId = slotId(targetPosition);
      const exit = (last && last.id === targetId ? exits.current[last.id] : undefined) ?? { x: -320, y: -32, tilt: 1 };
      setPosition(targetPosition);
      if (last && last.id === targetId) setHistory(current => current.slice(0, -1));
      setFlying(current => current.filter(entry => entry.id !== targetId));
      setReturning({ [targetId]: { ...exit, delay: 0 } });
      setMessage(t("arc.cardStack.position", { label: getLabel(item), index: targetIndex + 1, count }));
      if (last) onUndo?.(item, last.decision);
      return;
    }
    const last = history[history.length - 1];
    const item = last ? items[last.itemIndex] : undefined;
    if (!last || !item) return;
    const exit = exits.current[last.id];
    setPosition(current => current - 1);
    setHistory(current => current.slice(0, -1));
    setFlying(current => current.filter(entry => entry.id !== last.id));
    setReturning(exit ? { [last.id]: { ...exit, delay: 0 } } : {});
    setMessage(t("arc.cardStack.restored", { label: getLabel(item) }));
    onUndo?.(item, last.decision);
  }, [count, getLabel, history, items, loop, onUndo, position, seek, slotId, t, transition]);

  const goTo = useCallback((targetIndex: number) => {
    if (!loop || count < 2) return;
    const normalized = modulo(targetIndex, count);
    if (normalized === activeIndex) return;
    const forwardSteps = modulo(normalized - activeIndex, count);
    if (transition) {
      seek(position + (forwardSteps <= count / 2 ? forwardSteps : forwardSteps - count));
      return;
    }
    const id = slotId(position);
    const decision: CardDecision = forwardSteps <= count / 2 ? "left" : "right";
    lift.set(0);
    setPosition(current => current + forwardSteps);
    setHistory(current => {
      const next = [...current, { id, itemIndex: activeIndex, decision }];
      return next.length > count * 2 ? next.slice(-count) : next;
    });
    setFlying(current => [...current, { id, item: items[activeIndex], itemIndex: activeIndex, decision }]);
    setReturning({});
    setMessage(t("arc.cardStack.position", { label: getLabel(items[normalized]), index: normalized + 1, count }));
  }, [activeIndex, count, getLabel, items, lift, loop, position, seek, slotId, t, transition]);

  function reset() {
    if (!history.length || loop) return;
    // The deck deals itself back: the card that will sit deepest returns first, the top card last.
    const visibleCount = Math.min(VISIBLE, items.length);
    const back: Record<string, Return> = {};
    items.slice(0, visibleCount).forEach((item, index) => {
      const key = getKey(item), exit = exits.current[key];
      if (exit && index < position) back[key] = { ...exit, delay: (visibleCount - 1 - index) * .06 };
    });
    setPosition(0);
    setHistory([]);
    setFlying([]);
    setReturning(back);
    setMessage(t("arc.cardStack.reset"));
    onReset?.();
  }

  const playing = loop && count > 1 && autoPlayMs > 0 && !reduced && !dragging && !hovered && !keyboardFocus;
  // Each new slide gets a full interval. Hover and tab visibility only suspend the clock.
  useEffect(() => { timeLeft.current = autoPlayMs; }, [autoPlayMs, position]);
  useEffect(() => {
    if (!playing) return;
    let timer: number | undefined;
    let started: number;
    function pause() {
      if (timer === undefined) return;
      window.clearTimeout(timer);
      timer = undefined;
      timeLeft.current = Math.max(0, timeLeft.current - (performance.now() - started));
    }
    function sync() {
      pause();
      if (document.hidden) return;
      started = performance.now();
      timer = window.setTimeout(() => decide("left"), timeLeft.current);
    }
    sync();
    document.addEventListener("visibilitychange", sync);
    return () => {
      pause();
      document.removeEventListener("visibilitychange", sync);
    };
  }, [playing, decide, autoPlayMs]);

  function release(id: string, offset: Point, velocity: Point, width: number) {
    const direction = Math.sign(offset.x);
    if (!direction || !top || slotId(position) !== id) return false;
    if (loop && count < 2) return false;
    const flick = Math.abs(velocity.x) > FLICK && Math.sign(velocity.x) === direction && Math.abs(offset.x) > 12;
    const far = Math.abs(offset.x) > Math.min(width * .35, 140) && !(Math.sign(velocity.x) === -direction && Math.abs(velocity.x) > 300);
    if (!flick && !far) return false;
    flings.current.set(id, velocity);
    decide(direction > 0 ? "right" : "left");
    return true;
  }

  function key(event: KeyboardEvent<HTMLDivElement>) {
    if (event.target !== event.currentTarget) return;
    if (transition && (event.key === "Home" || event.key === " ")) {
      event.preventDefault();
      if (event.key === "Home") goTo(0);
      else seek(position + 1);
      return;
    }
    if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
      event.preventDefault();
      if (loop && event.key === "ArrowLeft") undo();
      else decide(event.key === "ArrowRight" ? "right" : "left");
    } else if (event.key === "Backspace" || ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "z")) {
      event.preventDefault();
      undo();
    }
  }

  const slotCount = transition ? 0 : Math.min(VISIBLE, remaining);
  const activeSlots = Array.from({ length: slotCount }, (_, depth) => {
    const slotPosition = position + depth;
    const itemIndex = loop ? modulo(slotPosition, count) : slotPosition;
    return {
      id: slotId(slotPosition),
      item: items[itemIndex],
      itemIndex,
      depth,
      decision: null as CardDecision | null,
    };
  });
  const activeIds = new Set(activeSlots.map(slot => slot.id));
  const flyingSlots = flying
    .filter(entry => !activeIds.has(entry.id))
    .map(entry => ({
      id: entry.id,
      item: entry.item,
      itemIndex: entry.itemIndex,
      depth: 0,
      decision: entry.decision as CardDecision | null,
    }));
  const rendered = [...activeSlots, ...flyingSlots];
  const empty = !loop && position >= items.length && flying.length === 0;

  return <div
    className={[styles.root, className].filter(Boolean).join(" ")}
    data-full-bleed={fullBleed ? "" : undefined}
    onPointerEnter={event => { if (pauseOnHover && event.pointerType !== "touch") setHovered(true); }}
    onPointerLeave={() => setHovered(false)}
    onPointerDownCapture={() => setKeyboardFocus(false)}
    onFocusCapture={event => setKeyboardFocus(event.target.matches(":focus-visible"))}
    onBlurCapture={event => { if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setKeyboardFocus(false); }}
  >
    <div className={styles.stage} role="group" aria-roledescription={t("arc.cardStack.role")} aria-label={label ?? t("arc.cardStack.cards")} aria-describedby={hintId} tabIndex={0} onKeyDown={key}>
      {transition && <SlideTrack items={items} getKey={getKey} getLabel={getLabel} renderCard={renderCard}
        transition={transition} position={position} reduced={reduced} onSeek={seek} onDrag={setDragging} />}
      {rendered.map((slot, idx) => {
        const decision = slot.decision;
        return <StackCard
          key={slot.id}
          id={slot.id}
          depth={slot.depth}
          decision={decision}
          returnFrom={returning[slot.id]}
          interactive={!decision && slot.depth === 0}
          fullBleed={fullBleed}
          showStamps={showStamps}
          zIndex={decision ? 20 + idx : VISIBLE - slot.depth}
          label={t("arc.cardStack.position", { label: getLabel(slot.item), index: slot.itemIndex + 1, count })}
          labels={labels}
          lift={lift}
          reduced={reduced}
          fling={cardKey => { const velocity = flings.current.get(cardKey); flings.current.delete(cardKey); return velocity; }}
          onDragStateChange={setDragging}
          onRelease={release}
          onThrown={(cardKey, exit) => { exits.current[cardKey] = exit; }}
          onGone={cardKey => setFlying(current => current.filter(entry => entry.id !== cardKey))}
        >{renderCard(slot.item)}</StackCard>;
      })}
      <AnimatePresence initial={false}>
        {empty && <motion.div key="empty" className={styles.empty} initial={reduced ? { opacity: 0 } : { opacity: 0, y: 8, filter: `blur(${motionTokens.blur.soft}px)` }} animate={{ opacity: 1, y: 0, filter: "blur(0px)" }} exit={{ opacity: 0, transition: { duration: motionTokens.duration.instant } }} transition={reduced ? reducedFade : { duration: motionTokens.duration.standard, ease: [...motionTokens.ease.enter] }}>
          {renderEmpty ? <EmptySlot render={renderEmpty} onReset={reset} /> : <>
            <p className={styles.emptyTitle}>{t("arc.cardStack.reviewed")}</p>
            <button type="button" className={styles.control} onClick={reset}><RotateCcw size={16} strokeWidth={1.75} aria-hidden="true" />{t("arc.cardStack.startOver")}</button>
          </>}
        </motion.div>}
      </AnimatePresence>
    </div>
    {renderControls ? renderControls({
      activeIndex,
      count,
      next: (direction = "left") => decide(direction),
      prev: undo,
      goTo,
      canPrev: loop ? count > 1 : history.length > 0,
    }) : showControls ? <div className={styles.controls}>
      <Control onClick={() => decide("left")} disabled={!top}><X size={16} strokeWidth={1.75} aria-hidden="true" />{labels.left}</Control>
      <Control onClick={undo} disabled={!history.length} tone="quiet"><RotateCcw size={16} strokeWidth={1.75} aria-hidden="true" /><span className={styles.controlLabel}>{t("chatTimeline.undo")}</span></Control>
      <Control onClick={() => decide("right")} disabled={!top} tone="primary"><Check size={16} strokeWidth={1.75} aria-hidden="true" />{labels.right}</Control>
    </div> : null}
    <p id={hintId} className={styles.srOnly}>
      {loop
        ? t("arc.cardStack.loopHint")
        : t("arc.cardStack.finiteHint", { left: labels.left, right: labels.right })}
    </p>
    <p className={styles.srOnly} role="status" aria-live={playing ? "off" : "polite"}>{message}</p>
  </div>;
}

export default CardStack;
