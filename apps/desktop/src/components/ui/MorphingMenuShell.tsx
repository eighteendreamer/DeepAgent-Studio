import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type ReactNode, type RefObject } from "react";
import { cn } from "../shadcn/utils";
import { MenuTriggerOpenContext } from "./MorphPanelLayoutContext";
import { SpringSurface } from "./SpringSurface";
import "./menuSurface.css";

type Props = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  layoutId: string;
  trigger: ReactNode;
  liquid?: boolean;
  className?: string;
  panelLabel?: string;
  panelClassName?: string;
  panelShadow?: string;
  panelGap?: number;
  panelAlign?: "left" | "right";
  panelPlacement?: "above" | "below" | "auto";
  horizontalBoundaryRef?: RefObject<HTMLElement | null>;
  zIndex?: number;
  staggerContent?: boolean;
  unstyled?: boolean;
  triggerLayout?: "inline" | "block";
  children: ReactNode;
};

/** Compact toolbar controls keep their layout slot while the menu is open. */
export function MorphingMenuShell({ open, onOpenChange, layoutId, trigger, className, panelClassName, panelLabel,
  panelShadow, panelAlign = "left", panelPlacement = "above", panelGap: gap = 8, zIndex = 50,
  unstyled = false, triggerLayout = "inline", horizontalBoundaryRef, liquid, children,
}: Props) {
  const anchorRef = useRef<HTMLDivElement>(null);
  const buttonRef = useRef<HTMLButtonElement | null>(null);
  const panelRef = useRef<HTMLDivElement>(null);
  const latest = useRef(onOpenChange);
  latest.current = onOpenChange;
  const [present, setPresent] = useState(open);

  const navigateItems = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    const { key, target, currentTarget } = event;
    if (event.defaultPrevented || event.nativeEvent.isComposing || event.altKey || event.ctrlKey || event.metaKey) return;
    if (key !== "ArrowDown" && key !== "ArrowUp" && key !== "Home" && key !== "End") return;
    // Search fields, sliders and portalled submenus own their keyboard input.
    const rows = Array.from(currentTarget.querySelectorAll<HTMLButtonElement>(
      'button[data-menu-item]:enabled:not([aria-disabled="true"])',
    ));
    const index = rows.indexOf(target as HTMLButtonElement);
    if (!rows.length || (target !== currentTarget && index < 0)) return;
    event.preventDefault();
    const last = rows.length - 1;
    const next = key === "Home" ? 0 : key === "End" ? last
      : key === "ArrowUp" ? (index <= 0 ? last : index - 1)
      : index === last ? 0 : index + 1;
    rows[next].focus();
  };

  useLayoutEffect(() => {
    const anchor = anchorRef.current, panel = panelRef.current;
    if (!open || !anchor || !panel) return;
    setPresent(true);
    const boundary = horizontalBoundaryRef?.current ?? anchor.closest(".app-main-surface");
    // A docked panel can shrink the scrollable workspace without resizing the window.
    const viewport = anchor.closest("[data-menu-viewport]");
    const place = () => {
      const rect = anchor.getBoundingClientRect();
      const limit = boundary?.getBoundingClientRect();
      const clip = viewport?.getBoundingClientRect();
      const edge = 12;
      const min = Math.max(edge, limit?.left ?? edge);
      const max = Math.min(window.innerWidth - edge, limit?.right ?? window.innerWidth - edge);
      const above = rect.top - Math.max(0, clip?.top ?? 0) - edge - gap;
      const below = Math.min(window.innerHeight, clip?.bottom ?? window.innerHeight) - edge - rect.bottom - gap;
      panel.style.maxWidth = Math.max(0, max - min) + "px";
      const left = panelAlign === "left" ? rect.left : rect.right - panel.offsetWidth;
      const offset = Math.round(Math.max(min, Math.min(left, max - panel.offsetWidth)) - rect.left);
      panel.style.left = offset + "px";
      const preferAbove = panelPlacement === "above";
      const fits = panel.scrollHeight <= (preferAbove ? above : below);
      // A filterable menu must not flip sides as its result count changes.
      const useAbove = panelPlacement === "auto" || !fits ? above >= below : preferAbove;
      panel.dataset.side = useAbove ? "top" : "bottom";
      panel.style.transformOrigin = (rect.width / 2 - offset) + "px " + (useAbove ? "bottom" : "top");
      panel.style.maxHeight = Math.max(0, useAbove ? above : below) + "px";
      panel.style.top = useAbove ? "auto" : `calc(100% + ${gap}px)`;
      panel.style.bottom = useAbove ? `calc(100% + ${gap}px)` : "auto";
    };
    place();
    const resize = new ResizeObserver(place);
    resize.observe(anchor);
    resize.observe(panel);
    if (boundary) resize.observe(boundary);
    if (viewport) {
      resize.observe(viewport);
      viewport.addEventListener("scroll", place);
    }
    window.addEventListener("resize", place);
    const target = anchor.querySelector("button");
    buttonRef.current = target;
    // A quick reopen reuses the exiting node before its mutation observer runs.
    panel.inert = false;
    if (target === document.activeElement) panel.focus({ preventScroll: true });
    return () => {
      resize.disconnect();
      viewport?.removeEventListener("scroll", place);
      window.removeEventListener("resize", place);
      if (panel.contains(document.activeElement)) target?.focus({ preventScroll: true });
    };
  }, [open, panelAlign, panelPlacement, gap, horizontalBoundaryRef]);

  useEffect(() => {
    if (!open) return;
    const outside = (event: PointerEvent) => {
      if (!anchorRef.current?.contains(event.target as Node)) latest.current(false);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented || event.isComposing || event.repeat) return;
      event.preventDefault();
      anchorRef.current?.querySelector<HTMLButtonElement>(".morph-menu-compact button")?.focus({ preventScroll: true });
      latest.current(false);
    };
    document.addEventListener("pointerdown", outside);
    document.addEventListener("keydown", escape);
    return () => {
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("keydown", escape);
    };
  }, [open]);

  return <div className={cn("relative", className)}>
    <div ref={anchorRef} data-motion-id={layoutId} data-state={open ? "open" : "closed"}
      data-morph-placement={panelPlacement} className={cn("morph-menu-shell relative inline-flex max-w-full align-top", triggerLayout === "block" && "w-full")}
      onBlur={event => {
        if (open && panelLabel && event.relatedTarget && !event.currentTarget.contains(event.relatedTarget)) onOpenChange(false);
      }}
      style={{ zIndex: open || present ? zIndex : undefined }}>
      <div className={cn("morph-menu-compact inline-flex max-w-full", triggerLayout === "block" ? "w-full" : "w-max")}>
        <MenuTriggerOpenContext.Provider value={open}>{trigger}</MenuTriggerOpenContext.Provider>
      </div>
      {(open || present) && <SpringSurface ref={panelRef} data-morph-panel data-state={open ? "open" : "closed"}
        reveal={liquid ? "liquid" : undefined} anchor={buttonRef}
        role={panelLabel ? "dialog" : undefined} aria-label={panelLabel}
        onKeyDown={panelLabel ? navigateItems : undefined}
        aria-hidden={!open} tabIndex={-1} onMotionExit={() => setPresent(false)}
        className={cn("morph-menu-expanded absolute w-max overflow-y-auto overscroll-contain text-text-base shadow-[0_6px_24px_rgba(0,0,0,0.10)]", !unstyled && "bg-elevated-bg")}
        style={{ boxShadow: panelShadow }}>
        <div className={cn("morph-menu-content max-w-full", panelClassName)}>{children}</div>
      </SpringSurface>}
    </div>
  </div>;
}
