import * as React from "react";

import { cn } from "./utils";
import { useSpringPress } from "../ui/useSpringPress";

type ButtonVariant = "default" | "secondary" | "outline" | "ghost" | "destructive";
type ButtonSize = "default" | "sm" | "icon";

export interface ButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
}

const variantClasses: Record<ButtonVariant, string> = {
    // Foreground-token pair follows the active theme in both directions; a
  // hard-coded text-white / hover:bg-black renders an unreadable white pill
  // on light-on-dark foreground tokens.
  default: "bg-text-base text-[color:var(--theme-bg)] shadow-sm hover:opacity-90 focus-visible:opacity-90",
  secondary: "bg-hover-bg text-text-base hover:bg-ui-tint-strong focus-visible:bg-ui-tint-strong",
  outline: "border border-border-theme bg-bg-base text-text-base shadow-sm hover:bg-hover-bg focus-visible:bg-hover-bg",
  ghost: "text-text-base hover:bg-hover-bg focus-visible:bg-ui-tint-strong",
  destructive: "bg-red-600 text-white shadow-sm hover:bg-red-700 focus-visible:bg-red-700",
};

const sizeClasses: Record<ButtonSize, string> = {
  default: "h-9 px-3.5 py-2 text-[13px]",
  sm: "h-8 px-3 text-[12px]",
  icon: "h-9 w-9 p-0",
};

const Button = React.forwardRef<HTMLButtonElement, ButtonProps>(
  ({ className, variant = "default", size = "default", type = "button", ...props }, ref) => {
    const pressRef = useSpringPress(ref);
    return (
    <button
      ref={pressRef}
      type={type}
      className={cn(
        "inline-flex shrink-0 items-center justify-center gap-2 rounded-lg font-medium outline-none transition-colors disabled:pointer-events-none disabled:opacity-45",
        variantClasses[variant],
        sizeClasses[size],
        variant === "ghost" && size === "icon" && "text-text-secondary hover:text-text-base focus-visible:text-text-base",
        className,
      )}
      {...props}
    />
    );
  },
);
Button.displayName = "Button";

export { Button };
