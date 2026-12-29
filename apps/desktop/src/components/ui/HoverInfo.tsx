import { cloneElement, createContext, isValidElement, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type HTMLAttributes, type ReactElement, type ReactNode } from "react";

import { createHoverCardHandle, HoverCard, HoverCardContent, HoverCardTrigger, type HoverCardHandle } from "../shadcn/hover-card";
import { NAVIGATION_MOTION } from "./motion";
import { MenuTriggerOpenContext } from "./MorphPanelLayoutContext";

interface HoverInfoProps {
  content: ReactNode;
  children: ReactElement;
  side?: "top" | "right" | "bottom" | "left";
  suspended?: boolean;
}

type HintPayload = { content: ReactNode; side?: HoverInfoProps["side"] };
const HoverInfoGroupContext = createContext<{
  handle: HoverCardHandle<HintPayload>;
  dismiss: () => void;
  delay: number;
  closeDelay: number;
} | null>(null);

/** One information surface for one navigation/toolbar region. First hover waits;
 * sibling triggers update the existing payload and anchor without reopening it. */
export function HoverInfoGroup({ children, side, anchor, delay = NAVIGATION_MOTION.tooltipDelay, closeDelay = 0, passive = false, dismissKey }: {
  children: ReactElement<HTMLAttributes<HTMLElement>>;
  side?: HoverInfoProps["side"];
  anchor?: React.RefObject<HTMLElement | null>;
  delay?: number;
  closeDelay?: number;
  /** Keep pointer and wheel events on the underlying list, including between rows. */
  passive?: boolean;
  dismissKey?: number;
}) {
  const [handle] = useState(() => createHoverCardHandle<HintPayload>());
  const [open, setOpen] = useState(false);
  const inside = useRef(false);
  const dismiss = useCallback(() => handle.close(), [handle]);
  useLayoutEffect(() => {
    // Keyboard navigation can change the selection without moving the pointer.
    if (dismissKey === undefined) return;
    inside.current = false;
    if (handle.isOpen) dismiss();
  }, [dismissKey, handle, dismiss]);
  const context = useMemo(() => ({ handle, dismiss, delay, closeDelay }), [handle, dismiss, delay, closeDelay]);
  const region = cloneElement(children, {
    onPointerEnter: event => { inside.current = true; children.props.onPointerEnter?.(event); },
    onPointerOver: event => {
      // Wheel scrolling can put a section heading under a stationary pointer.
      if (passive && event.target instanceof Element) {
        inside.current = !!event.target.closest('[data-slot="hover-card-trigger"]');
        if (!inside.current && handle.isOpen) dismiss();
      }
      children.props.onPointerOver?.(event);
    },
    onPointerLeave: event => { inside.current = false; dismiss(); children.props.onPointerLeave?.(event); },
    onPointerDownCapture: event => { dismiss(); children.props.onPointerDownCapture?.(event); },
    onBlurCapture: event => {
      if (!event.currentTarget.contains(event.relatedTarget)) dismiss();
      children.props.onBlurCapture?.(event);
    },
  });
  return <HoverInfoGroupContext.Provider value={context}>
    <HoverCard handle={handle} open={open} onOpenChange={(next, details) => {
      if ((next && details.trigger?.hasAttribute("data-hover-info-disabled"))
        || (next && passive && details.reason === "trigger-hover" && !inside.current)
        || (!next && details.reason === "trigger-hover" && inside.current)) {
        details.cancel(); return;
      }
      setOpen(next);
    }}>
      {({ payload }) => <>{region}<HoverCardContent anchor={anchor} side={payload?.side ?? side} continuous passive={passive}>{payload?.content}</HoverCardContent></>}
    </HoverCard>
  </HoverInfoGroupContext.Provider>;
}

/** A short, non-underlined information card for an existing UI trigger. */
export function HoverInfo({ content, children, side, suspended }: HoverInfoProps) {
  const menuOpen = useContext(MenuTriggerOpenContext);
  const hidden = menuOpen || suspended;
  const group = useContext(HoverInfoGroupContext);
  const [open, setOpen] = useState(false);
  useEffect(() => { if (hidden) { setOpen(false); group?.dismiss(); } }, [hidden, group]);
  if (content == null || content === "") return children;
  const disabled = isValidElement<{ disabled?: boolean; className?: string }>(children)
    && children.props.disabled === true;
  const ariaLabel = typeof content === "string"
    && children.type === "button"
    && isValidElement<{ "aria-label"?: string }>(children)
    && !children.props["aria-label"]
    ? content
    : undefined;
  const trigger = disabled ? (
    <span
      className={children.props.className?.includes("w-full") ? "flex w-full" : "inline-flex max-w-full"}
      tabIndex={0}
      aria-label={typeof content === "string" ? content : undefined}
    >
      {children}
    </span>
  ) : children;

  if (group) return <HoverCardTrigger
    handle={group.handle}
    payload={{ content, side }}
    render={trigger}
    delay={group.delay}
    closeDelay={group.closeDelay}
    aria-label={ariaLabel}
    data-hover-info-disabled={hidden || undefined}
    className="!no-underline hover:!no-underline"
  />;

  return (
    <HoverCard open={open && !hidden} onOpenChange={(next, details) => {
      if (details.reason === "trigger-press" || (next && hidden)) details.cancel();
      else setOpen(next);
    }}>
      <HoverCardTrigger
        render={trigger}
        delay={NAVIGATION_MOTION.tooltipDelay}
        closeDelay={0}
        aria-label={ariaLabel}
        className="!no-underline hover:!no-underline"
      />
      <HoverCardContent side={side}>{content}</HoverCardContent>
    </HoverCard>
  );
}
