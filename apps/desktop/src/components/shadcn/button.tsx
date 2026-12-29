import * as React from "react";

import { cn } from "./utils";

type ButtonVariant = "default" | "secondary" | "outline" | "ghost" | "destructive";
type ButtonSize = "default" | "sm" | "icon";

export interface ButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
}

const variantClasses: Record<ButtonVariant, string> = {
  default: "bg-[var(--theme-accent)] text-[color:var(--theme-on-accent)] hover:opacity-90 focus-visible:opacity-90",
  secondary: "bg-hover-bg text-text-base hover:bg-ui-tint-strong focus-visible:bg-ui-tint-strong",
  outline: "border border-border-theme bg-bg-base text-text-base shadow-sm hover:bg-hover-bg focus-visible:bg-hover-bg",
  ghost: "text-text-base hover:bg-hover-bg focus-visible:bg-ui-tint-strong",
  destructive: "bg-red-600 text-white shadow-sm hover:bg-red-700 focus-visible:bg-red-700",
};

const sizeClasses: Record<ButtonSize, string> = {
  default: "h-9 rounded-[24px] px-4 py-2 text-sm",
  sm: "ui-button-sm h-8 px-3 text-sm",
  icon: "ui-icon-button size-8 p-0",
};

const Button = React.forwardRef<HTMLButtonElement, ButtonProps>(
  ({ className, variant = "default", size = "default", type = "button", ...props }, ref) => {
    return (
    <button
      ref={ref}
      type={type}
      className={cn(
        "inline-flex shrink-0 items-center justify-center gap-2 align-middle font-medium outline-none transition-colors duration-100 ease-out focus-visible:ring-2 focus-visible:ring-[var(--theme-accent)] focus-visible:ring-offset-1 motion-reduce:transition-none disabled:pointer-events-none disabled:opacity-50",
        variant === "ghost" && size === "icon"
          ? "text-text-secondary enabled:hover:text-text-base focus-visible:text-text-base"
          : variantClasses[variant],
        sizeClasses[size],
        variant === "ghost" && size === "default" && "rounded-xl",
        size === "icon" && variant !== "ghost" && "ui-icon-filled",
        className,
      )}
      {...props}
    />
    );
  },
);
Button.displayName = "Button";

export { Button };
