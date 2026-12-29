import {
  createContext, forwardRef, useCallback, useContext, useImperativeHandle,
  useLayoutEffect, useMemo, useRef, type HTMLAttributes, type Ref,
} from "react";
import { createPopupReveal, INTERACTION_PREFERENCES_CHANGED, prefersReducedMotion, type PopupReveal } from "./springMotion";
import { createLiquidMenuReveal } from "./liquidMenuMotion";
import "./menuSurface.css";

type PopupActions = { unmount: () => void; close: () => void };
type PopupChange = { isCanceled: boolean; preventUnmountOnClose: () => void };
type MotionContext = { onExited: () => void; liquidFrom?: { current: HTMLElement | null } };
export const SpringPopupContext = createContext<MotionContext | null>(null);

// Base UI's documented external-animation lifecycle; business open state closes immediately.
export function usePopupMotionRoot(externalActions?: Ref<PopupActions | null>, liquidFrom?: MotionContext["liquidFrom"]) {
  const actionsRef = useRef<PopupActions | null>(null);
  useImperativeHandle(externalActions, () => ({
    unmount: () => actionsRef.current?.unmount(), close: () => actionsRef.current?.close(),
  }), []);
  const context = useMemo(() => ({ onExited: () => actionsRef.current?.unmount(), liquidFrom }), [liquidFrom]);
  const onChange = (open: boolean, details: PopupChange) => {
    if (details.isCanceled) return;
    if (!open && !prefersReducedMotion()) details.preventUnmountOnClose();
  };
  return { actionsRef, context, onChange };
}

type Props = HTMLAttributes<HTMLDivElement> & {
  motionTone?: "menu" | "hint" | "compact";
  reveal?: PopupReveal;
  anchor?: { current: HTMLElement | null };
  openingPointer?: { current: boolean };
  onMotionExit?: () => void;
};

/** Radix and Base UI own placement. Animate the surface within its positioned wrapper. */
export const SpringSurface = forwardRef<HTMLDivElement, Props>(function SpringSurface(
  { children, className, motionTone = "menu", reveal, anchor, openingPointer, onMotionExit, ...props }, forwardedRef,
) {
  const nodeRef = useRef<HTMLDivElement | null>(null);
  const popup = useContext(SpringPopupContext);
  const source = useRef({ reveal, anchor });
  source.current = { reveal, anchor };
  const exit = useRef(onMotionExit ?? popup?.onExited);
  exit.current = onMotionExit ?? popup?.onExited;
  const setRef = useCallback((node: HTMLDivElement | null) => {
    nodeRef.current = node;
    if (typeof forwardedRef === "function") forwardedRef(node);
    else if (forwardedRef) forwardedRef.current = node;
  }, [forwardedRef]);

  useLayoutEffect(() => {
    const node = nodeRef.current;
    if (!node) return;
    let origin = source.current;
    const createMotion = ({ reveal, anchor }: typeof origin) => {
      // The trigger ref is attached by the time the portalled surface mounts.
      const iconMenu = reveal === "icon-menu" && anchor?.current?.matches("button.ui-icon-button");
      return anchor && (reveal === "liquid" || iconMenu) ? createLiquidMenuReveal(node, anchor) : createPopupReveal(node);
    };
    let motion = createMotion(origin);
    let previous: boolean | undefined;
    let frame = 0;
    const isOpen = () => node.dataset.state === "open" || node.hasAttribute("data-open");
    // Radix opens on pointerdown. A release over the popup must not choose a row.
    const release = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        if (openingPointer) openingPointer.current = false;
        node.removeAttribute("data-opening-pointer");
      });
    };
    const update = () => {
      const open = isOpen();
      if (open === previous) return;
      const first = previous === undefined;
      previous = open;
      // Context menus can clear their pointer anchor on the same render as
      // close. Retain that opening's controller until the next open or exit.
      if (open && (origin.reveal !== source.current.reveal || origin.anchor !== source.current.anchor)) {
        motion.stop();
        origin = source.current;
        motion = createMotion(origin);
      }
      const { reveal, anchor } = origin;
      const returnFocus = reveal && !open && node.contains(document.activeElement);
      node.inert = !open;
      // The retained exit is visual only. Keep Escape → Enter responsive.
      if (returnFocus) anchor?.current?.focus({ preventScroll: true });
      // Reopening a retained menu skips Radix's mount-time autofocus.
      if (reveal && open && !first && node.getAttribute("role") === "menu") node.focus({ preventScroll: true });
      node.toggleAttribute("data-opening-pointer", open && !!openingPointer?.current);
      if (first && !open) return;
      const finish = () => {
        if (!isOpen()) exit.current?.();
      };
      motion.play(open, finish);
    };
    const syncMotion = () => {
      if (!prefersReducedMotion()) return;
      motion.stop();
      // Cancelling a running exit also cancels its completion callback.
      if (previous === false && !isOpen()) exit.current?.();
    };
    window.addEventListener(INTERACTION_PREFERENCES_CHANGED, syncMotion);
    const observer = new MutationObserver(update);
    observer.observe(node, { attributes: true, attributeFilter: ["data-state", "data-open", "data-closed"] });
    if (openingPointer) {
      document.addEventListener("pointerup", release, true);
      document.addEventListener("pointercancel", release, true);
    }
    update();
    return () => {
      observer.disconnect();
      window.removeEventListener(INTERACTION_PREFERENCES_CHANGED, syncMotion);
      motion.stop();
      document.removeEventListener("pointerup", release, true);
      document.removeEventListener("pointercancel", release, true);
      cancelAnimationFrame(frame);
    };
  }, [openingPointer]);

  return <div {...props} ref={setRef} data-spring-shell="" data-spring-tone={motionTone}
    className={`spring-surface ui-menu-surface ${className ?? ""}`}>{children}</div>;
});
