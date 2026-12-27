import {
  forwardRef,
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type HTMLAttributes,
  type MouseEvent,
  type MutableRefObject,
  type ReactNode,
  type Ref,
} from "react";
import { createPortal } from "react-dom";

import { cn } from "../shadcn/utils";
import {
  playAnchoredDialog,
  playModalOriginOpen,
  type ModalPose,
  type ModalTriggerOrigin,
} from "./modalFromOriginMotion";
import { Panel } from "./Panel";
import { SurfaceVisibility } from "./SurfaceVisibility";

export type { ModalTriggerOrigin } from "./modalFromOriginMotion";
export { modalOriginFromElement } from "./modalFromOriginMotion";

export interface GlobalModalProps {
  open: boolean;
  onClose: () => void;
  children: ReactNode;
  /** Retained for callers that pass the original trigger. */
  origin?: ModalTriggerOrigin | null;
  motionTrigger?: { current: HTMLElement | null };
  className?: string;
  panelClassName?: string;
  panelProps?: Omit<HTMLAttributes<HTMLDivElement>, "children" | "className">;
  panelRef?: Ref<HTMLDivElement>;
  backdropClassName?: string;
  closeOnBackdrop?: boolean;
  closeOnEscape?: boolean;
  zIndexClass?: string;
}

/**
 * Controlled modal: opening is synchronous; dismissal never waits for an animation.
 */
export function GlobalModal({
  open,
  onClose,
  children,
  origin = null,
  motionTrigger,
  className,
  panelClassName,
  panelProps,
  panelRef,
  backdropClassName,
  closeOnBackdrop = true,
  closeOnEscape = true,
  zIndexClass = "z-[200]",
}: GlobalModalProps) {
  const visible = useContext(SurfaceVisibility);
  const backdropRef = useRef<HTMLDivElement>(null);
  const panelElementRef = useRef<HTMLDivElement | null>(null);
  const [retained, setRetained] = useState(false);
  const pose = useRef<ModalPose | null>(null);

  useLayoutEffect(() => {
    const backdrop = backdropRef.current;
    const panel = panelElementRef.current;
    if (!visible) {
      setRetained(false);
      pose.current = null;
      return;
    }
    if (!backdrop || !panel) return;
    const trigger = motionTrigger?.current;
    if (!trigger) {
      if (!open) { setRetained(false); return; }
      const timeline = playModalOriginOpen(backdrop, panel, origin);
      return () => { timeline.kill(); };
    }

    // Release interaction immediately. Only an inert shell paints the exit.
    const root = trigger.closest<HTMLElement>(".app-workspace, #root");
    const lockRoot = open && root && !root.inert;
    if (open) {
      setRetained(true);
      if (lockRoot) root.inert = true;
      if (!panel.contains(document.activeElement)) {
        panel.querySelector<HTMLElement>("textarea:enabled,button:enabled")?.focus({ preventScroll: true });
      }
    } else if (document.activeElement === document.body || panel.contains(document.activeElement)) {
      trigger.focus({ preventScroll: true });
    }
    const stop = playAnchoredDialog(backdrop, panel, trigger, open, pose.current, () => setRetained(false));
    return () => {
      if (lockRoot) root.inert = false;
      pose.current = stop?.() ?? null;
    };
  }, [open, origin, visible, motionTrigger]);

  useEffect(() => {
    if (open && !visible) onClose();
  }, [open, visible, onClose]);

  useEffect(() => {
    if (!open || !visible || !closeOnEscape) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented || event.isComposing || event.repeat) return;
      // Nested dialogs are portalled into the same body. Dismiss only the top layer.
      const layers = document.querySelectorAll("[data-modal-layer]");
      if (layers[layers.length - 1] !== backdropRef.current?.parentElement) return;
      event.preventDefault();
      onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose, closeOnEscape, open, visible]);


  if ((!open && !retained) || !visible || typeof document === "undefined") return null;

  const handleShellMouseDown = (event: MouseEvent<HTMLDivElement>) => {
    if (!closeOnBackdrop) return;
    if (event.target === event.currentTarget || event.target === backdropRef.current) {
      if (motionTrigger) event.preventDefault();
      onClose();
    }
  };

  const { onMouseDown: onPanelMouseDown, ...restPanelProps } = panelProps ?? {};

  const setPanelRef = (element: HTMLDivElement | null) => {
    panelElementRef.current = element;
    if (typeof panelRef === "function") {
      panelRef(element);
    } else if (panelRef) {
      (panelRef as MutableRefObject<HTMLDivElement | null>).current = element;
    }
  };

  return createPortal(
    <div
      data-modal-layer={open ? "" : undefined}
      inert={!open || undefined}
      aria-hidden={!open || undefined}
      className={cn("app-modal-layer flex items-center justify-center px-4", zIndexClass, className)}
      onMouseDown={handleShellMouseDown}
    >
      <div
        ref={backdropRef}
        className={cn("absolute inset-0 bg-[#10121c]/[0.32]", backdropClassName)}
        aria-hidden="true"
      />
      <Panel
        ref={setPanelRef}
        menu={false}
        data-app-surface={open ? "dialog" : undefined}
        {...restPanelProps}
        className={cn(
          "relative flex max-h-[88vh] w-full max-w-[620px] flex-col overflow-hidden",
          panelClassName,
        )}
        onMouseDown={(event) => {
          event.stopPropagation();
          onPanelMouseDown?.(event);
        }}
      >
        {children}
      </Panel>
    </div>,
    document.body,
  );
}

export function GlobalModalHeader({ className, ...props }: HTMLAttributes<HTMLDivElement>) {
  return <div className={cn("flex items-start justify-between gap-4 px-6 py-5", className)} {...props} />;
}

export function GlobalModalFooter({ className, ...props }: HTMLAttributes<HTMLDivElement>) {
  return <div className={cn("flex justify-end gap-2 px-6 py-4", className)} {...props} />;
}

export const GlobalModalTitle = forwardRef<HTMLHeadingElement, HTMLAttributes<HTMLHeadingElement>>(
  function GlobalModalTitle({ className, ...props }, ref) {
    return <h2 ref={ref} className={cn("text-xl font-semibold text-text-base", className)} {...props} />;
  },
);

export const GlobalModalDescription = forwardRef<
  HTMLParagraphElement,
  HTMLAttributes<HTMLParagraphElement>
>(function GlobalModalDescription({ className, ...props }, ref) {
  return <p ref={ref} className={cn("mt-1 text-[13px] leading-5 text-text-secondary", className)} {...props} />;
});

export function GlobalModalBody({ className, ...props }: HTMLAttributes<HTMLDivElement>) {
  return <div className={cn("px-6 py-6", className)} {...props} />;
}
