import { useLayoutEffect, useRef, type ReactNode } from "react";
import { ChevronRight } from "lucide-react";
import { cn } from "../shadcn/utils";

/** Process layout is immediate; streaming content never chases a size tween. */
export function CollapseBlurPanel({
  open,
  className,
  innerClassName,
  children,
}: {
  open: boolean;
  className?: string;
  innerClassName?: string;
  children: ReactNode;
}) {
  const contentRef = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const content = contentRef.current;
    if (!content) return;
    if (!open && content.contains(document.activeElement)) {
      content.closest("[data-process-turn]")?.querySelector<HTMLButtonElement>("[data-process-toggle]")?.focus({ preventScroll: true });
    }
    content.inert = !open;
  }, [open]);
  return (
    <div ref={contentRef} hidden={!open} aria-hidden={!open}
      className={cn(className, innerClassName, open && "process-details-enter")}>
      {open ? children : null}
    </div>
  );
}

export function CollapseChevron({ open, className }: { open: boolean; className?: string }) {
  return (
    <ChevronRight
      size={12}
      className={cn(
        "shrink-0 opacity-40 transition-transform duration-[120ms] ease-out group-hover:opacity-70 motion-reduce:transition-none",
        open && "rotate-90",
        className,
      )}
    />
  );
}
