import * as React from "react";

import { cn } from "./utils";

export interface InputProps extends React.InputHTMLAttributes<HTMLInputElement> {}

const Input = React.forwardRef<HTMLInputElement, InputProps>(({ className, ...props }, ref) => (
  <input
    ref={ref}
    className={cn(
      "flex h-10 w-full rounded-[var(--ui-field-radius)] border border-border-theme bg-bg-base px-3 py-2 text-[13px] text-text-base shadow-sm outline-none transition-colors duration-100 ease-out placeholder:text-text-tertiary focus:border-text-secondary disabled:cursor-not-allowed disabled:opacity-50",
      className,
    )}
    {...props}
  />
));
Input.displayName = "Input";

export { Input };
