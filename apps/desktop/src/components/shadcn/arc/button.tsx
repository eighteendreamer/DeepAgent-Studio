"use client";

// Adapted from https://uiarc.dev/r/button.json (MIT; see ./LICENSE).

import { forwardRef, type ButtonHTMLAttributes } from "react";
import styles from "./button.module.css";
import tokens from "./control-tokens.module.css";

export type ButtonVariant = "primary" | "secondary" | "ghost" | "danger";
export type ButtonSize = "sm" | "md" | "lg";

export interface ButtonProps extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "onDrag" | "onDragEnd" | "onDragStart" | "onAnimationStart"> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  loading?: boolean;
}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { className, variant = "primary", size = "md", loading = false, type = "button", disabled, children, onClick, ...props },
  ref,
) {
  const classes = [tokens.tokens, styles.button, styles[variant], styles[size], className].filter(Boolean).join(" ");

  return (
    <button
      ref={ref}
      type={type}
      tabIndex={props.tabIndex ?? 0}
      className={classes}
      disabled={disabled}
      aria-busy={loading || undefined}
      {...props}
      // Loading keeps the button focusable (a disabled button would drop keyboard focus mid-action) and swallows presses instead.
      aria-disabled={loading || props["aria-disabled"] || undefined}
      onClick={loading ? event => event.preventDefault() : onClick}
    >
      {loading && <span className={styles.loader} aria-hidden="true"><span className={styles.spinner} /></span>}
      <span className={[styles.labelSlot, loading ? styles.loadingLabel : ""].filter(Boolean).join(" ")}>
        <span className={styles.labelContent}><span className={styles.labelPhase}>{children}</span></span>
      </span>
    </button>
  );
});

Button.displayName = "Button";

export default Button;
