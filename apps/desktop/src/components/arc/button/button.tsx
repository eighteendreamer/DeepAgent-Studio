// Adapted from https://uiarc.dev/r/button.json (MIT).
"use client";

import { forwardRef, type ButtonHTMLAttributes } from "react";
import styles from "./button.module.css";

export type ButtonVariant = "primary" | "secondary" | "ghost" | "danger";
export type ButtonSize = "sm" | "md" | "lg";

export interface ButtonProps extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "onDrag" | "onDragEnd" | "onDragStart" | "onAnimationStart"> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  loading?: boolean;
  /** Keep complex or externally animated content in normal layout without label measurement. */
  animateLabel?: boolean;
}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { className, variant = "primary", size = "md", loading = false, animateLabel = true, disabled, children, onClick, ...props },
  ref,
) {
  const classes = [styles.button, styles[variant], styles[size], className].filter(Boolean).join(" ");

  return (
    <button
      ref={ref}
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
      {!animateLabel && !loading ? children : <span className={[styles.labelSlot, loading ? styles.loadingLabel : ""].filter(Boolean).join(" ")}>
        <span className={styles.labelContent}><span className={styles.labelPhase}>{children}</span></span>
      </span>}
    </button>
  );
});

Button.displayName = "Button";

export default Button;
