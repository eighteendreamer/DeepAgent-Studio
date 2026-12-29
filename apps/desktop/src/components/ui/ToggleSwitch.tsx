import type { ButtonHTMLAttributes } from "react";
import { cn } from "../shadcn/utils";
import { HoverInfo } from "./HoverInfo";
import { MOTION } from "./motion";

type ToggleSwitchSize = "sm" | "md";
type ToggleSwitchTone = "primary" | "success";

// Keep focus outlines out of the track and thumb transitions on blur.
const switchTiming = "duration-300 ease-out motion-reduce:transition-none";

const SIZE: Record<
  ToggleSwitchSize,
  { track: string; thumb: string; thumbOn: string; thumbOff: string }
> = {
  sm: {
    track: "h-5 w-10",
    thumb: "w-[22px]",
    thumbOff: "translate-x-[2px]",
    thumbOn: "translate-x-4",
  },
  md: {
    track: "h-7 w-12",
    thumb: "w-6",
    thumbOff: "translate-x-[2px]",
    thumbOn: "translate-x-[22px]",
  },
};

export function ToggleSwitch({
  checked,
  onChange,
  size = "sm",
  tone = "primary",
  className,
  disabled,
  title,
  ...rest
}: {
  checked: boolean;
  onChange: () => void;
  size?: ToggleSwitchSize;
  tone?: ToggleSwitchTone;
} & Omit<ButtonHTMLAttributes<HTMLButtonElement>, "onChange">) {
  const s = SIZE[size];

  return (
    <HoverInfo content={title}><button
      type="button"
      role="switch"
      aria-checked={checked}
      disabled={disabled}
      onClick={(event) => {
        event.stopPropagation();
        onChange();
      }}
      className={cn(
        "relative inline-flex shrink-0 items-center rounded-full align-middle border-0 p-0 outline-none",
        s.track,
        "transition-[background-color]",
        switchTiming,
        "focus-visible:opacity-70",
        checked
          ? tone === "success"
            ? "bg-green-500"
            : "bg-[var(--theme-accent)]"
          : "bg-hover-bg",
        disabled && "cursor-not-allowed opacity-50",
        className,
      )}
      {...rest}
    >
      <span
        aria-hidden
        className={cn(
          "ui-switch-thumb shrink-0",
          s.thumb,
          "transition-transform",
          switchTiming,
          checked ? s.thumbOn : s.thumbOff,
        )}
      />
    </button></HoverInfo>
  );
}

export function ToggleSwitchRow({
  checked,
  onChange,
  label,
  hint,
  size = "md",
  tone = "success",
}: {
  checked: boolean;
  onChange: () => void;
  label: string;
  hint?: string;
  size?: ToggleSwitchSize;
  tone?: ToggleSwitchTone;
}) {
  return (
    <HoverInfo content={hint}><label
      onClick={(e) => {
        e.preventDefault();
        onChange();
      }}
      className={cn(
        "flex cursor-pointer select-none items-center",
        size === "sm" ? "gap-2" : "gap-3",
        MOTION.fast,
      )}
    >
      <ToggleSwitch checked={checked} onChange={onChange} size={size} tone={tone} />
      <span
        className={cn(
          "shrink-0 whitespace-nowrap text-[13px] leading-snug",
          checked ? "text-text-base" : "text-text-secondary",
        )}
      >
        {label}
      </span>
    </label></HoverInfo>
  );
}
