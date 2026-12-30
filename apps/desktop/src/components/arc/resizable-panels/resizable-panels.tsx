"use client";

// Adapted from Arc UI: https://uiarc.dev/r/resizable-panels.json
// Local extensions: controlled collapse and responsive overlays. Motion uses
// the application's existing framer-motion runtime rather than a second copy.
import { Children, Fragment, isValidElement, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { CSSProperties, KeyboardEvent as ReactKeyboardEvent, PointerEvent as ReactPointerEvent, ReactElement, ReactNode } from "react";
import { animate, motion, motionValue, useReducedMotion, useTransform } from "framer-motion";
import type { AnimationPlaybackControls, MotionValue, ValueAnimationTransition } from "framer-motion";
import { useTranslation } from "react-i18next";
import { motionTokens } from "../motion-tokens";
import styles from "./resizable-panels.module.css";
import { Button } from "../../shadcn/button";

/** One pane of a `ResizablePanels` group. It only carries configuration; the group renders it. */
export interface ResizablePanelProps {
  /** Stable id, also used by the dividers' `aria-controls`. */
  id: string;
  /** Names the pane for its divider, for example "Folders". */
  label: string;
  /** Starting share of the group. Shares are relative, so they need not add up to 100. */
  defaultSize: number;
  /** Size in px along the group's axis where the pane starts to resist. */
  minSize?: number;
  maxSize?: number;
  /** Dragging well past the minimum, or flicking toward the edge, snaps the pane closed. */
  collapsible?: boolean;
  defaultCollapsed?: boolean;
  /** Controlled counterpart to defaultCollapsed, shared with toolbar buttons. */
  collapsed?: boolean;
  onCollapsedChange?: (collapsed: boolean) => void;
  /** Preferred width when this pane overlays a narrow workspace. */
  overlaySize?: number;
  className?: string;
  children?: ReactNode;
}

/**
 * A split view whose panes people resize by dragging the dividers between them, the way a mail or code editor window works.
 * Use it when people need to trade space between side-by-side content for the task at hand. Dividers follow the pointer 1:1, resist past
 * a pane's limits, and snap collapsible panes closed. Each divider is a focusable separator: arrows resize, Home and End jump to the limits,
 * Enter hides or restores a collapsible pane, and a double-click resets the layout. The group needs a definite height.
 */
export interface ResizablePanelsProps {
  /** Preferred size when switching tools in a two-pane desktop layout. */
  initialPaneWidth?: number;
  initialPaneIndex?: 0 | 1;
  /** Side-by-side by default; vertical groups resize top/bottom panes. */
  direction?: "horizontal" | "vertical";
  /** Names the group for assistive technology. */
  label?: string;
  /** `ResizablePanel` elements, in order. The set of panes should stay the same for the life of the group. */
  children: ReactNode;
  /** Called with each pane's share in percent after a resize settles. */
  onLayoutChange?: (sizes: number[]) => void;
  className?: string;
  /** Overlay a pane without remounting its contents or the other panes. */
  overlay?: number;
  /** Automatically overlay the last pane below this container width in px. */
  overlayBelow?: number;
}

type Mode = "open" | "before" | "after";
type Drag = { handle: number; pointer: number; startX: number; a0: number; b0: number; pair: number; lo: number; hi: number; mode: Mode; startMode: Mode; moved: boolean; catching: boolean; samples: [number, number][] };

const DEFAULT_MIN = 80;
/** How far in px a pane can be pulled past a limit before it stops giving. */
const STRETCH = 44;
/** Keyboard steps in px; Shift takes the larger one. */
const STEP = 16, BIG_STEP = 64;
const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value));
/** Past a limit every pixel costs more, like pulling against elastic. */
const rubber = (overshoot: number) => overshoot * STRETCH * .55 / (STRETCH + .55 * overshoot);
const band = (value: number, lo: number, hi: number) => value < lo ? lo - rubber(lo - value) : value > hi ? hi + rubber(value - hi) : value;
/** A collapsible pane snaps closed once the pointer is this far below its minimum. */
const collapseAt = (min: number) => min - Math.max(min * .5, 40);
/** Short momentum projection, used only to decide whether a flick collapses or restores a pane. */
const project = (velocity: number, rate = .99) => velocity / 1000 * rate / (1 - rate);
const toShares = (values: number[]) => { const total = values.reduce((sum, value) => sum + value, 0) || 1; return values.map(value => value / total * 100); };

function velocityOf(samples: [number, number][], now: number) {
  const recent = samples.filter(([time]) => now - time <= 90);
  const first = recent[0], last = recent[recent.length - 1];
  if (!first || !last || recent.length < 2 || now - last[0] > 50) return 0;
  const [firstTime, firstX] = first, [lastTime, lastX] = last;
  return lastTime > firstTime ? (lastX - firstX) / ((lastTime - firstTime) / 1000) : 0;
}

/** Carries a pane's configuration into `ResizablePanels`. Rendered on its own it shows its children unchanged. */
export function ResizablePanel({ children }: ResizablePanelProps) {
  return <>{children}</>;
}

export function ResizablePanels({ label, children, onLayoutChange, className, overlay, overlayBelow, initialPaneWidth, initialPaneIndex = 0, direction = "horizontal" }: ResizablePanelsProps) {
  const { t } = useTranslation();
  const vertical = direction === "vertical";
  function axisPosition(event: { clientX: number; clientY: number }) { return vertical ? event.clientY : event.clientX; }
  const configs = Children.toArray(children).filter((child): child is ReactElement<ResizablePanelProps> => isValidElement(child)).map(child => child.props);
  const count = configs.length;
  const reduced = useReducedMotion() ?? false;
  const startsCollapsed = (config: ResizablePanelProps) => Boolean(config.collapsible && (config.collapsed ?? config.defaultCollapsed));
  // Sizes are flex-grow factors: the default shares before the first interaction, then px. Flex keeps them proportional as the group resizes.
  const [sizes] = useState(() => configs.map(config => motionValue(startsCollapsed(config) ? 0 : config.defaultSize)));
  const [fades] = useState(() => configs.map(config => motionValue(startsCollapsed(config) ? 0 : 1)));
  const [collapsed, setCollapsed] = useState(() => configs.map(startsCollapsed));
  const [free, setFree] = useState(() => configs.map(() => false));
  const [resizing, setResizing] = useState<number | null>(null);
  const [shares, setShares] = useState(() => toShares(configs.map(config => startsCollapsed(config) ? 0 : config.defaultSize)));
  const [available, setAvailable] = useState(0);
  const [containerWidth, setContainerWidth] = useState(0);
  const groupRef = useRef<HTMLDivElement>(null);
  const panelRefs = useRef<(HTMLDivElement | null)[]>([]);
  const restoreSizes = useRef<(number | null)[]>(configs.map(config => config.overlaySize ?? null));
  const running = useRef<AnimationPlaybackControls[]>([]);
  const token = useRef(0);
  const goals = useRef<number[] | null>(null);
  const stale = useRef(true);
  const drag = useRef<Drag | null>(null);
  const configsRef = useRef(configs);
  configsRef.current = configs;
  const collapsedRef = useRef(collapsed);
  const overlayIndex = overlay ?? (overlayBelow && containerWidth > 0 && containerWidth < overlayBelow ? count - 1 : undefined);
  const overlayOpen = overlayIndex !== undefined && !collapsed[overlayIndex];
  const controlledKey = configs.map(config => config.collapsed === undefined ? "" : String(config.collapsed)).join(",");

  // Overlaying makes the other panes inert. Move focus with it so Escape and
  // keyboard navigation remain inside the visible workspace.
  useEffect(() => {
    if (!overlayOpen || overlayIndex === undefined) return;
    const panel = panelRefs.current[overlayIndex];
    if (panel && !panel.contains(document.activeElement)) panel.focus({ preventScroll: true });
  }, [overlayOpen, overlayIndex]);

  // Existing toolbar buttons and pointer/keyboard gestures converge here.
  useLayoutEffect(() => {
    configs.forEach((config, index) => {
      if (config.collapsed === undefined || !config.collapsible || config.collapsed === collapsedRef.current[index]) return;
      const handle = index === 0 ? 0 : index - 1;
      const side = index === 0 ? "before" : "after";
      if (config.collapsed) collapse(handle, side);
      else restore(handle, side);
    });
    // Only a controlled-state change should start a programmatic animation.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [controlledKey]);

  useEffect(() => () => {
    token.current += 1;
    running.current.forEach(controls => controls.stop());
  }, []);
  // A group narrower than every minimum together scales the minimums down in proportion, the same floor the CSS applies,
  // so the panes fill the group instead of overflowing it and a press never re-lays them out.
  const minTotal = configs.reduce((sum, config) => sum + (config.minSize ?? DEFAULT_MIN), 0);
  const minOf = (index: number) => { const min = configs[index]?.minSize ?? DEFAULT_MIN; return available > 0 && available < minTotal ? min * available / minTotal : min; };
  const maxOf = (index: number) => configs[index]?.maxSize ?? Infinity;

  // Content fades as a pane is squeezed below its minimum, so a collapsing pane dissolves rather than crushes.
  const minKey = configs.map((_, index) => minOf(index)).join();
  useLayoutEffect(() => {
    const mins = minKey.split(",").map(Number);
    const stops = sizes.map((size, index) => size.on("change", value => fades[index]?.set(clamp(value / Math.max(1, mins[index] ?? DEFAULT_MIN), 0, 1))));
    return () => stops.forEach(stop => stop());
  }, [sizes, fades, minKey]);

  useLayoutEffect(() => {
    const group = groupRef.current;
    if (!group || typeof ResizeObserver === "undefined") return;
    const measure = () => {
      stale.current = true;
      setContainerWidth(group.getBoundingClientRect().width);
      setAvailable(panelRefs.current.reduce((sum, node) => sum + (node?.getBoundingClientRect()[vertical ? "height" : "width"] ?? 0), 0));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(group);
    return () => observer.disconnect();
  }, [vertical]);

  /** Starts an interaction: stops anything in flight and makes sure the sizes are the px widths on screen, so nothing moves. */
  function begin(involved: number[]) {
    token.current += 1;
    running.current.forEach(controls => controls.stop());
    running.current = [];
    // Only a group resize (or the first interaction) can put the sizes out of step with the screen; otherwise they are the truth,
    // even before a jump has painted.
    if (stale.current) {
      stale.current = false;
      const widths = panelRefs.current.slice(0, count).map(node => node?.getBoundingClientRect()[vertical ? "height" : "width"] ?? 0);
      if (widths.some((width, index) => Math.abs(width - sizes[index]!.get()) > .5)) widths.forEach((width, index) => sizes[index]!.jump(width));
    }
    // Freed panes drop their CSS limits while JS owns them, so rubber-banding and collapsing can go past them.
    if (involved.some(index => !free[index])) setFree(current => current.map((value, index) => value || involved.includes(index)));
    return sizes.map(size => size.get());
  }

  function commit() {
    panelRefs.current.forEach(node => node?.style.removeProperty("--panel-slide"));
    const values = sizes.map(size => size.get());
    setFree(configs.map(() => false));
    setShares(toShares(values));
    onLayoutChange?.(toShares(values));
  }

  /** Keep the open width while a pane slides shut or open, so the contents move instead of reflowing. */
  function pinSlide(index: number, width: number) {
    if (width < 1) return;
    panelRefs.current[index]?.style.setProperty("--panel-slide", `${width}px`);
  }

  /** Springs panes to new widths from wherever they are, keeping their velocity, then hands the limits back to CSS. */
  function glide(targets: (number | null)[], transition: ValueAnimationTransition<number> = motionTokens.spring.smooth) {
    const mine = token.current;
    const finals = targets.map((target, index) => target ?? sizes[index]!.get());
    goals.current = finals;
    // Assistive technology hears the destination right away rather than after the spring's tail settles.
    setShares(toShares(finals));
    const moving = targets.flatMap((target, index) => target === null || Math.abs(target - sizes[index]!.get()) < .01 ? [] : [[index, target] as const]);
    moving.forEach(([index, target]) => {
      const current = sizes[index]!.get();
      if (target <= .5 && current > 1) pinSlide(index, current);
      else if (current <= .5 && target > 1) pinSlide(index, target);
    });
    let pending = moving.length;
    const done = () => { if (token.current === mine) commit(); };
    if (reduced || !pending) { moving.forEach(([index, target]) => sizes[index]!.jump(target)); done(); return; }
    running.current = moving.map(([index, target]) => animate(sizes[index], target, { ...transition, onComplete: () => { pending -= 1; if (!pending) done(); } }));
  }

  function limits(handle: number, a: number, b: number) {
    const pair = a + b;
    let lo = Math.max(minOf(handle), pair - maxOf(handle + 1)), hi = Math.min(maxOf(handle), pair - minOf(handle + 1));
    // A group too narrow for every minimum may already hold a pane below it; never yank it to the limit on grab.
    if (a > 0 && b > 0) { lo = Math.min(lo, a); hi = Math.max(hi, a); }
    if (lo > hi) lo = hi = clamp((lo + hi) / 2, 0, pair);
    return { pair, lo: clamp(lo, 0, pair), hi: clamp(hi, 0, pair) };
  }

  function resolve(handle: number, raw: number, pair: number, lo: number, hi: number): { mode: Mode; size: number } {
    if (configs[handle]!.collapsible && raw < collapseAt(minOf(handle))) return { mode: "before", size: 0 };
    if (configs[handle + 1]!.collapsible && pair - raw < collapseAt(minOf(handle + 1))) return { mode: "after", size: pair };
    return { mode: "open", size: band(raw, lo, hi) };
  }

  function setCollapsedPair(handle: number, mode: Mode) {
    updateCollapsed(collapsedRef.current.map((value, index) => index === handle ? mode === "before" : index === handle + 1 ? mode === "after" : value));
  }

  function updateCollapsed(next: boolean[]) {
    const previous = collapsedRef.current;
    collapsedRef.current = next;
    setCollapsed(next);
    next.forEach((value, index) => {
      if (value !== previous[index]) configsRef.current[index]?.onCollapsedChange?.(value);
    });
  }

  function remember(handle: number, a: number, b: number, mode: Mode) {
    if (mode === "before" && a > 0) restoreSizes.current[handle] = a;
    if (mode === "after" && b > 0) restoreSizes.current[handle + 1] = b;
  }

  function modeOf(handle: number): Mode {
    return collapsedRef.current[handle] ? "before" : collapsedRef.current[handle + 1] ? "after" : "open";
  }

  /** Sets a pane pair to a new boundary. Any change of collapse state springs; everything else moves with the pointer. */
  function moveBoundary(current: Drag, size: number) {
    const [a, b] = [sizes[current.handle]!, sizes[current.handle + 1]!];
    if (current.catching && !reduced) {
      if (Math.abs(a.get() - size) < .75) { current.catching = false; running.current.forEach(controls => controls.stop()); running.current = []; }
      else { running.current = [animate(a, size, motionTokens.spring.smooth), animate(b, current.pair - size, motionTokens.spring.smooth)]; return; }
    }
    a.set(size);
    b.set(current.pair - size);
  }

  function onPointerDown(handle: number, event: ReactPointerEvent<HTMLDivElement>) {
    if (drag.current || (event.pointerType === "mouse" && event.button !== 0)) return;
    const values = begin([handle, handle + 1]);
    const { pair, lo, hi } = limits(handle, values[handle]!, values[handle + 1]!);
    event.currentTarget.setPointerCapture(event.pointerId);
    event.currentTarget.focus({ preventScroll: true });
    event.preventDefault();
    const mode = modeOf(handle);
    drag.current = { handle, pointer: event.pointerId, startX: axisPosition(event), a0: values[handle]!, b0: values[handle + 1]!, pair, lo, hi, mode, startMode: mode, moved: false, catching: false, samples: [[event.timeStamp, axisPosition(event)]] };
  }

  function onPointerMove(event: ReactPointerEvent<HTMLDivElement>) {
    const current = drag.current;
    if (!current || current.pointer !== event.pointerId) return;
    const dx = axisPosition(event) - current.startX;
    if (!current.moved) { if (Math.abs(dx) < 2) return; current.moved = true; setResizing(current.handle); }
    const next = resolve(current.handle, current.a0 + dx, current.pair, current.lo, current.hi);
    if (next.mode !== current.mode) { current.mode = next.mode; current.catching = true; }
    moveBoundary(current, next.size);
    current.samples.push([event.timeStamp, axisPosition(event)]);
    if (current.samples.length > 16) current.samples.shift();
  }

  function finish(event: ReactPointerEvent<HTMLDivElement>, cancelled: boolean) {
    const current = drag.current;
    if (!current || current.pointer !== event.pointerId) return;
    drag.current = null;
    if (event.currentTarget.hasPointerCapture(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId);
    setResizing(null);
    const { handle, pair, lo, hi } = current;
    if (!current.moved) {
      commit();
      return;
    }
    const raw = current.a0 + axisPosition(event) - current.startX;
    const velocity = cancelled ? 0 : velocityOf(current.samples, event.timeStamp);
    const flung = resolve(handle, raw + project(velocity), pair, lo, hi);
    // A flick toward an edge collapses; a flick back out restores. Otherwise the divider stays where it was let go, inside its limits.
    const mode = cancelled ? current.startMode : flung.mode !== "open" ? flung.mode : "open";
    const size = mode === "before" ? 0 : mode === "after" ? pair : cancelled ? current.a0 : clamp(raw, lo, hi);
    remember(handle, current.a0, current.b0, mode);
    setCollapsedPair(handle, mode);
    glide(sizes.map((_, index) => index === handle ? size : index === handle + 1 ? pair - size : null));
  }

  function restore(handle: number, side: Mode) {
    const values = begin([handle, handle + 1]);
    const { pair, lo, hi } = limits(handle, values[handle]!, values[handle + 1]!);
    const size = side === "before" ? clamp(restoreSizes.current[handle] ?? minOf(handle), lo, hi) : clamp(pair - (restoreSizes.current[handle + 1] ?? minOf(handle + 1)), lo, hi);
    setCollapsedPair(handle, "open");
    glide(sizes.map((_, index) => index === handle ? size : index === handle + 1 ? pair - size : null));
  }

  function collapse(handle: number, side: Mode) {
    const values = begin([handle, handle + 1]);
    const pair = values[handle]! + values[handle + 1]!;
    remember(handle, values[handle]!, values[handle + 1]!, side);
    setCollapsedPair(handle, side);
    glide(sizes.map((_, index) => index === handle ? (side === "before" ? 0 : pair) : index === handle + 1 ? (side === "before" ? pair : 0) : null));
  }

  /** Resets to the default shares, fitted to the current width so every pane respects its limits. */
  function reset() {
    const values = begin(configs.map((_, index) => index));
    const total = values.reduce((sum, value) => sum + value, 0);
    const wanted = configs.map(config => startsCollapsed(config) ? 0 : config.defaultSize);
    const targets = [...wanted];
    const frozen = wanted.map(value => value === 0);
    for (let pass = 0; pass < count; pass++) {
      const fixed = targets.reduce((sum, value, index) => frozen[index] ? sum + value : sum, 0);
      const share = wanted.reduce((sum, value, index) => frozen[index] ? sum : sum + value, 0);
      let violated = false;
      targets.forEach((_, index) => {
        if (frozen[index]) return;
        const size = share ? wanted[index]! / share * (total - fixed) : 0;
        const bounded = clamp(size, minOf(index), maxOf(index));
        targets[index] = size;
        if (bounded !== size) { targets[index] = bounded; frozen[index] = true; violated = true; }
      });
      if (!violated) break;
    }
    updateCollapsed(configs.map(startsCollapsed));
    glide(targets);
  }

  function onKeyDown(handle: number, event: ReactKeyboardEvent<HTMLDivElement>) {
    const key = vertical ? ({ ArrowUp: "ArrowLeft", ArrowDown: "ArrowRight" }[event.key] ?? event.key) : event.key;
    const current = drag.current;
    if (event.key === "Escape" && current) {
      // Escape during a drag puts the divider back where it started.
      event.preventDefault();
      drag.current = null;
      if (event.currentTarget.hasPointerCapture(current.pointer)) event.currentTarget.releasePointerCapture(current.pointer);
      setResizing(null);
      setCollapsedPair(handle, current.startMode);
      glide(sizes.map((_, index) => index === handle ? current.a0 : index === handle + 1 ? current.b0 : null));
      return;
    }
    if (current || (vertical && ["ArrowLeft", "ArrowRight"].includes(event.key)) || !["ArrowLeft", "ArrowRight", "Home", "End", "Enter"].includes(key)) return;
    event.preventDefault();
    const mode = modeOf(handle);
    const canCollapseBefore = Boolean(configs[handle]!.collapsible), canCollapseAfter = Boolean(configs[handle + 1]!.collapsible);
    if (key === "Enter") {
      if (mode !== "open") restore(handle, mode);
      else if (canCollapseBefore) collapse(handle, "before");
      else if (canCollapseAfter) collapse(handle, "after");
      return;
    }
    // Repeated presses build on where the divider is heading, not on where the spring happens to be this frame.
    const heading = goals.current && (sizes[handle]!.isAnimating() || sizes[handle + 1]!.isAnimating()) ? goals.current : null;
    const values = begin([handle, handle + 1]);
    const pair = values[handle]! + values[handle + 1]!;
    const a = heading ? clamp(heading[handle]!, 0, pair) : values[handle]!, step = event.shiftKey ? BIG_STEP : STEP;
    const { lo, hi } = limits(handle, a, pair - a);
    // Arrows walk out of a collapsed pane at its minimum, and past a limit into collapse when the pane allows it.
    if (key === "ArrowLeft" && mode === "after") return restoreTo(handle, hi, pair);
    if (key === "ArrowRight" && mode === "before") return restoreTo(handle, lo, pair);
    if (key === "ArrowLeft" && a <= lo + .5 && canCollapseBefore && mode === "open") return collapse(handle, "before");
    if (key === "ArrowRight" && a >= hi - .5 && canCollapseAfter && mode === "open") return collapse(handle, "after");
    if (mode !== "open") return;
    const size = key === "Home" ? lo : key === "End" ? hi : clamp(a + (key === "ArrowLeft" ? -step : step), lo, hi);
    glide(sizes.map((_, index) => index === handle ? size : index === handle + 1 ? pair - size : null), key.startsWith("Arrow") ? motionTokens.spring.snappy : motionTokens.spring.smooth);
  }

  function restoreTo(handle: number, size: number, pair: number) {
    setCollapsedPair(handle, "open");
    glide(sizes.map((_, index) => index === handle ? size : index === handle + 1 ? pair - size : null));
  }

  // Switch presets without remounting editors or resetting a resize within the same tool.
  useLayoutEffect(() => {
    if (!initialPaneWidth || count !== 2 || vertical || overlayIndex !== undefined || drag.current) return;
    restoreSizes.current[initialPaneIndex] = initialPaneWidth;
    if (collapsedRef.current[0] || collapsedRef.current[1]) return;
    const widths = panelRefs.current.map(node => node?.getBoundingClientRect().width ?? 0);
    const other = widths[0]! + widths[1]! - initialPaneWidth;
    if (other < minOf(1 - initialPaneIndex) || Math.abs(widths[initialPaneIndex]! - initialPaneWidth) < 0.5) return;
    begin([0, 1]);
    glide(initialPaneIndex === 0 ? [initialPaneWidth, other] : [other, initialPaneWidth]);
  }, [initialPaneWidth, initialPaneIndex, overlayIndex, count, vertical]);

  return <div ref={groupRef} className={[styles.group, className].filter(Boolean).join(" ")} role="group" aria-label={label} data-resizing={resizing !== null || undefined}
    data-slot="resizable-panels" data-direction={direction} data-overlay={overlayIndex === undefined ? undefined : overlayIndex === 0 ? "start" : "end"}
    onKeyDown={event => {
      if (event.key !== "Escape" || event.defaultPrevented || !overlayOpen) return;
      event.preventDefault();
      collapse(overlayIndex === 0 ? 0 : overlayIndex - 1, overlayIndex === 0 ? "before" : "after");
    }}>
    {configs.map((config, index) => <Fragment key={config.id}>
      {index > 0 && <Handle before={configs[index - 1]!} after={config} share={shares[index - 1]!} available={available} limits={available ? limits(index - 1, shares[index - 1]! / 100 * available, shares[index]! / 100 * available) : null}
        direction={direction} mode={collapsed[index - 1] ? "before" : collapsed[index] ? "after" : "open"} active={resizing === index - 1}
        onPointerDown={event => onPointerDown(index - 1, event)} onPointerMove={onPointerMove} onPointerUp={event => finish(event, false)} onPointerCancel={event => finish(event, true)}
        onKeyDown={event => onKeyDown(index - 1, event)} onDoubleClick={reset} />}
      <Pane config={config} size={sizes[index]!} fade={fades[index]!} collapsed={collapsed[index]!} free={free[index]!} overlay={overlayIndex === index}
        vertical={vertical} blocked={overlayOpen && overlayIndex !== index} anchor={index === 0 && count > 1 ? "end" : "start"} minTotal={minTotal} gaps={count - 1} paneRef={node => { panelRefs.current[index] = node; }} />
    </Fragment>)}
    {overlayOpen && <Button variant="ghost" className={styles.backdrop} aria-label={t("arc.resizable.collapse", { label: configs[overlayIndex]!.label })} tabIndex={-1}
      onClick={() => collapse(overlayIndex === 0 ? 0 : overlayIndex - 1, overlayIndex === 0 ? "before" : "after")} />}
  </div>;
}

function Pane({ config, size, fade, collapsed, free, overlay, blocked, anchor, minTotal, gaps, paneRef, vertical }: { config: ResizablePanelProps; size: MotionValue<number>; fade: MotionValue<number>; collapsed: boolean; free: boolean; overlay: boolean; blocked: boolean; anchor: "start" | "end"; minTotal: number; gaps: number; paneRef: (node: HTMLDivElement | null) => void; vertical: boolean }) {
  const grow = useTransform(size, value => Math.max(0, value));
  const min = config.minSize ?? DEFAULT_MIN;
  // The group is a size container: below the sum of the minimums, each floor becomes its share of the room between the dividers.
  const style = { flexGrow: grow, "--panel-min": `min(${min}px, (100${vertical ? "cqh" : "cqw"} - ${gaps}px) * ${+(min / Math.max(1, minTotal)).toFixed(5)})`, "--panel-max": config.maxSize ? `${config.maxSize}px` : "none", "--panel-overlay-size": `${config.overlaySize ?? min}px` } as unknown as CSSProperties;
  // The content stays anchored to the moving edge, so a closing pane slides away like a drawer instead of being crushed.
  return <motion.div ref={paneRef} id={config.id} tabIndex={overlay ? -1 : undefined} className={[styles.panel, config.className].filter(Boolean).join(" ")} style={style} data-slot="resizable-panel" data-overlay={overlay || undefined} data-collapsed={collapsed || undefined} data-free={free || undefined} data-anchor={anchor}>
    <motion.div className={styles.content} data-slot="resizable-panel-content" style={{ opacity: fade }} inert={collapsed || blocked}>{config.children}</motion.div>
  </motion.div>;
}

type HandleProps = {
  direction: "horizontal" | "vertical";
  before: ResizablePanelProps; after: ResizablePanelProps; share: number; available: number; limits: { lo: number; hi: number } | null; mode: Mode; active: boolean;
  onPointerDown: (event: ReactPointerEvent<HTMLDivElement>) => void; onPointerMove: (event: ReactPointerEvent<HTMLDivElement>) => void; onPointerUp: (event: ReactPointerEvent<HTMLDivElement>) => void;
  onPointerCancel: (event: ReactPointerEvent<HTMLDivElement>) => void; onKeyDown: (event: ReactKeyboardEvent<HTMLDivElement>) => void; onDoubleClick: () => void;
};

/** A one pixel divider with a wider grab area, hidden while a neighbouring pane is collapsed. */
function Handle({ before, after, share, available, limits, mode, active, onPointerDown, onPointerMove, onPointerUp, onPointerCancel, onKeyDown, onDoubleClick, direction }: HandleProps) {
  const { t } = useTranslation();
  const now = Math.round(share);
  const min = limits && available ? Math.round(limits.lo / available * 100) : 0;
  const max = limits && available ? Math.round(limits.hi / available * 100) : 100;
  return <div role="separator" tabIndex={0} aria-orientation={direction === "vertical" ? "horizontal" : "vertical"} aria-controls={`${before.id} ${after.id}`} aria-label={t("arc.resizable.resize", { before: before.label, after: after.label, dimension: t(direction === "vertical" ? "arc.resizable.height" : "arc.resizable.width") })} aria-valuenow={now} aria-valuemin={Math.min(min, now)} aria-valuemax={Math.max(max, now)}
    aria-valuetext={`${now}%`} className={styles.handle} data-slot="resizable-handle" data-collapsed={mode === "open" ? undefined : mode} data-active={active || undefined}
    onPointerDown={onPointerDown} onPointerMove={onPointerMove} onPointerUp={onPointerUp} onPointerCancel={onPointerCancel} onKeyDown={onKeyDown} onDoubleClick={onDoubleClick}>
    <span className={styles.grip} aria-hidden="true" />
  </div>;
}

export default ResizablePanels;
