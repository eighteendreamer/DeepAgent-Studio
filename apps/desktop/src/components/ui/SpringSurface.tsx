import {
  createContext, forwardRef, useCallback, useContext, useImperativeHandle,
  useLayoutEffect, useMemo, useRef, type HTMLAttributes, type Ref,
} from "react";
import { prefersReducedMotion } from "./springMotion";
import "./menuSurface.css";

type PopupActions = { unmount: () => void; close: () => void };
type PopupChange = { isCanceled: boolean; trigger?: Element | null; preventUnmountOnClose: () => void };
type MotionContext = { trigger: { current: HTMLElement | null }; onExited: () => void };
export const SpringPopupContext = createContext<MotionContext | null>(null);

// Base UI's documented external-animation lifecycle; business open state closes immediately.
export function usePopupMotionRoot(externalActions?: Ref<PopupActions | null>) {
  const actionsRef = useRef<PopupActions | null>(null);
  const trigger = useRef<HTMLElement | null>(null);
  useImperativeHandle(externalActions, () => ({
    unmount: () => actionsRef.current?.unmount(), close: () => actionsRef.current?.close(),
  }), []);
  const context = useMemo(() => ({ trigger, onExited: () => actionsRef.current?.unmount() }), []);
  const onChange = (open: boolean, details: PopupChange) => {
    if (details.isCanceled) return;
    if (open && details.trigger instanceof HTMLElement) trigger.current = details.trigger;
    if (!open && !prefersReducedMotion()) details.preventUnmountOnClose();
  };
  return { actionsRef, context, onChange };
}

type Props = HTMLAttributes<HTMLDivElement> & {
  motionTone?: "menu" | "hint" | "compact";
  anchor?: { current: HTMLElement | null };
  openingPointer?: { current: boolean };
  onMotionExit?: () => void;
};

/** Let Radix / Base UI position the real surface. The trigger never moves or disappears. */
export const SpringSurface = forwardRef<HTMLDivElement, Props>(function SpringSurface(
  { children, className, motionTone = "menu", anchor: _anchor, openingPointer, onMotionExit, ...props }, forwardedRef,
) {
  const nodeRef = useRef<HTMLDivElement | null>(null);
  const popup = useContext(SpringPopupContext);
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
    let previous: boolean | undefined;
    let fade: Animation | undefined;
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
      const opacity = fade && fade.playState === "running" ? Number(getComputedStyle(node).opacity) : open ? 0 : 1;
      fade?.cancel();
      node.inert = !open;
      node.toggleAttribute("data-opening-pointer", open && !!openingPointer?.current);
      if (first && !open) return;
      const finish = () => {
        if (!isOpen()) exit.current?.();
      };
      if (prefersReducedMotion()) {
        if (!open) finish();
        return;
      }
      const enterMs = motionTone === "compact" ? 90 : 120;
      fade = node.animate([{ opacity }, { opacity: open ? 1 : 0 }], {
        duration: open ? enterMs : 90, easing: "ease-out",
      });
      if (!open) fade.onfinish = finish;
    };
    const observer = new MutationObserver(update);
    observer.observe(node, { attributes: true, attributeFilter: ["data-state", "data-open", "data-closed"] });
    if (openingPointer) {
      document.addEventListener("pointerup", release, true);
      document.addEventListener("pointercancel", release, true);
    }
    update();
    return () => {
      observer.disconnect();
      document.removeEventListener("pointerup", release, true);
      document.removeEventListener("pointercancel", release, true);
      cancelAnimationFrame(frame);
      fade?.cancel();
    };
  }, [motionTone, openingPointer]);

  return <div {...props} ref={setRef} data-spring-shell="" data-spring-tone={motionTone}
    className={`spring-surface ui-menu-surface ${className ?? ""}`}>{children}</div>;
});
