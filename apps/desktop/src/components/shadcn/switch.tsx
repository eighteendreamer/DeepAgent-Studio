import * as React from "react";
import { Switch as SwitchPrimitive } from "radix-ui";
import { cn } from "./utils";

export const Switch = React.forwardRef<React.ElementRef<typeof SwitchPrimitive.Root>, React.ComponentPropsWithoutRef<typeof SwitchPrimitive.Root>>(
  ({ className, ...props }, ref) => (
    <SwitchPrimitive.Root ref={ref} className={cn("relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full bg-gray-300 transition-colors data-[state=checked]:bg-blue-500 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-text-secondary disabled:cursor-not-allowed disabled:opacity-50", className)} {...props}>
      <SwitchPrimitive.Thumb className="pointer-events-none block h-3.5 w-3.5 translate-x-[3px] rounded-full bg-white transition-transform data-[state=checked]:translate-x-[19px]" />
    </SwitchPrimitive.Root>
  ),
);
Switch.displayName = "Switch";
