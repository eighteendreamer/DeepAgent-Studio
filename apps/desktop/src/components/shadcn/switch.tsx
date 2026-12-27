import * as React from "react";
import { Switch as SwitchPrimitive } from "radix-ui";
import { cn } from "./utils";

export const Switch = React.forwardRef<React.ElementRef<typeof SwitchPrimitive.Root>, React.ComponentPropsWithoutRef<typeof SwitchPrimitive.Root>>(
  ({ className, ...props }, ref) => (
    <SwitchPrimitive.Root ref={ref} className={cn("relative inline-flex h-5 w-10 shrink-0 cursor-pointer items-center rounded-full bg-hover-bg transition-colors data-[state=checked]:bg-[var(--theme-accent)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-text-secondary disabled:cursor-not-allowed disabled:opacity-50", className)} {...props}>
      <SwitchPrimitive.Thumb className="pointer-events-none block h-4 w-[22px] translate-x-0.5 rounded-full bg-white transition-transform data-[state=checked]:translate-x-4" />
    </SwitchPrimitive.Root>
  ),
);
Switch.displayName = "Switch";
