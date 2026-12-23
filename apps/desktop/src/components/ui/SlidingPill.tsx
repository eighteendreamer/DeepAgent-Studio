import { useCallback, useEffect, useLayoutEffect, useRef, useState, type FocusEvent, type MouseEvent } from "react";
import { cn } from "../shadcn/utils";

type Bounds = { top: number; height: number; left?: number; width?: number };
type IndicatorStyle = { active?: Bounds; preview?: Bounds };

/** Measure in layout coordinates so nested menu anchors and scroll offsets stay aligned. */
export function useSlidingIndicator({
  hoverSelector,
  activeSelector,
  followFocus = false,
  fitWidth = false,
}: {
  hoverSelector: string;
  activeSelector?: string;
  followFocus?: boolean;
  fitWidth?: boolean;
}) {
  const containerRef = useRef<HTMLDivElement>(null);
  const hoveredRef = useRef<Element | null>(null);
  const focusedRef = useRef<Element | null>(null);
  const [indicatorStyle, setIndicatorStyle] = useState<IndicatorStyle>({});

  const measure = useCallback((el: Element | null): Bounds | undefined => {
    if (!(el instanceof HTMLElement)) return;
    const container = containerRef.current;
    if (!container || !container.contains(el)) return;
    // A grouped trigger (e.g. Settings) can have its own positioned menu anchor.
    let top = el.offsetTop;
    let left = el.offsetLeft;
    for (let p = el.offsetParent; p instanceof HTMLElement && container.contains(p) && p !== container; p = p.offsetParent) {
      top += p.offsetTop;
      left += p.offsetLeft;
    }
    return { top, height: el.offsetHeight, ...(fitWidth && { left, width: el.offsetWidth }) };
  }, [fitWidth]);

  // Selection belongs to the current route/value. A transient preview can never replace it.
  const repositionPill = useCallback(() => {
    const container = containerRef.current;
    if (!container) return;
    const active = activeSelector ? container.querySelector(activeSelector) : null;
    const preview = hoveredRef.current ?? focusedRef.current;
    setIndicatorStyle({ active: measure(active), preview: preview === active ? undefined : measure(preview) });
  }, [activeSelector, measure]);

  useLayoutEffect(repositionPill, [repositionPill]);

  useEffect(() => {
    const container = containerRef.current;
    if (!container) return;
    const ro = new ResizeObserver(() => repositionPill());
    ro.observe(container);
    return () => ro.disconnect();
  }, [repositionPill]);

  const handleMouseOver = useCallback(
    (e: MouseEvent<HTMLDivElement>) => {
      const btn = (e.target as HTMLElement).closest(hoverSelector);
      const target = btn && e.currentTarget.contains(btn) &&
        !btn.matches(':disabled, [aria-disabled="true"], [data-disabled]') ? btn : null;
      if (hoveredRef.current === target) return;
      hoveredRef.current = target;
      repositionPill();
    },
    [hoverSelector, repositionPill],
  );

  const handleMouseLeave = useCallback(() => {
    hoveredRef.current = null;
    repositionPill();
  }, [repositionPill]);

  const handleFocus = useCallback((event: FocusEvent<HTMLDivElement>) => {
    const target = event.target.closest(hoverSelector);
    focusedRef.current = target?.matches(":focus-visible") ? target : null;
    if (focusedRef.current) hoveredRef.current = null;
    repositionPill();
  }, [hoverSelector, repositionPill]);

  const handleBlur = useCallback((event: FocusEvent<HTMLDivElement>) => {
    if (!event.currentTarget.contains(event.relatedTarget)) {
      focusedRef.current = null;
      repositionPill();
    }
  }, [repositionPill]);

  return {
    containerRef,
    containerProps: {
      onMouseOver: handleMouseOver, onMouseLeave: handleMouseLeave,
      onFocusCapture: followFocus ? handleFocus : undefined,
      onBlurCapture: followFocus ? handleBlur : undefined,
    },
    indicatorStyle,
  };
}

export function SlidingPill({ style: { active, preview }, className }: { style: IndicatorStyle; className?: string }) {
  const geometry = "absolute left-3 right-3 z-0 rounded-lg pointer-events-none";
  return <>
    {active && <div aria-hidden className={cn("ui-active-highlight", geometry, "bg-ui-tint-strong", className)} style={active} />}
    <div aria-hidden className={cn("ui-hover-highlight", geometry, className, "bg-ui-tint")}
      data-has-selection={active ? "" : undefined}
      style={preview ? { ...preview, ...(preview.width !== undefined && { right: "auto" }), opacity: 1 }
        : { top: 0, height: 0, opacity: 0 }} />
  </>;
}
