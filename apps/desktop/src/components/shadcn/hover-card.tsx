import type { RefObject } from "react";
import { PreviewCard as PreviewCardPrimitive } from "@base-ui/react/preview-card";

import { cn } from "./utils";
import { SpringPopupContext, SpringSurface, usePopupMotionRoot } from "../ui/SpringSurface";

function HoverCard<Payload = unknown>({ actionsRef, onOpenChange, ...props }: PreviewCardPrimitive.Root.Props<Payload>) {
  const motion = usePopupMotionRoot(actionsRef);
  return <SpringPopupContext.Provider value={motion.context}>
    <PreviewCardPrimitive.Root data-slot="hover-card" {...props} actionsRef={motion.actionsRef} onOpenChange={(open, details) => {
      onOpenChange?.(open, details);
      motion.onChange(open, details);
    }} />
  </SpringPopupContext.Provider>;
}

function HoverCardTrigger<Payload = unknown>(props: PreviewCardPrimitive.Trigger.Props<Payload>) {
  return <PreviewCardPrimitive.Trigger data-slot="hover-card-trigger" {...props} />;
}

function HoverCardContent({
  className,
  anchor,
  side = "bottom",
  align = "center",
  sideOffset = 6,
  alignOffset = 0,
  motionTone = "hint",
  liquidFrom,
  continuous = false,
  passive = false,
  ...props
}: PreviewCardPrimitive.Popup.Props & {
  motionTone?: "hint" | "menu"; continuous?: boolean; passive?: boolean; liquidFrom?: RefObject<HTMLElement | null>;
} &
  Pick<PreviewCardPrimitive.Positioner.Props, "anchor" | "side" | "align" | "sideOffset" | "alignOffset">) {
  const popup = <PreviewCardPrimitive.Popup
    render={<SpringSurface motionTone={motionTone} reveal={liquidFrom ? "liquid" : undefined} anchor={liquidFrom} />}
    data-slot="hover-card-content"
    data-hover-info-continuous={continuous || undefined}
    className={cn(
      "z-[20002] max-w-sm [overflow-wrap:anywhere] origin-(--transform-origin) rounded-xl border border-border-theme bg-elevated-bg px-3 py-2 text-[12px] leading-snug text-text-base shadow-[0_6px_24px_rgba(0,0,0,0.12)] outline-none",
      className,
    )}
    {...props}
  />;
  return (
    <PreviewCardPrimitive.Portal data-slot="hover-card-portal">
      <PreviewCardPrimitive.Positioner
        anchor={anchor}
        side={side}
        align={align}
        sideOffset={sideOffset}
        alignOffset={alignOffset}
        className={cn("isolate z-[20002]", passive && "pointer-events-none")}
      >
        {popup}
      </PreviewCardPrimitive.Positioner>
    </PreviewCardPrimitive.Portal>
  );
}

const createHoverCardHandle = PreviewCardPrimitive.createHandle;
type HoverCardHandle<Payload> = PreviewCardPrimitive.Handle<Payload>;
export { HoverCard, HoverCardTrigger, HoverCardContent, createHoverCardHandle, type HoverCardHandle };
