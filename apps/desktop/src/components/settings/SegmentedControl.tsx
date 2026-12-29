import type { ReactNode } from "react";
import { Button } from "../shadcn/button";

export function SegmentedControl<T extends string>({
  options, value, onChange, label, disabled, indicatorLayoutId, children,
}: {
  options: { label: ReactNode; value: T }[];
  value: T | undefined;
  onChange: (value: T, control: HTMLButtonElement) => void;
  label: string;
  disabled?: boolean;
  indicatorLayoutId?: string;
  children?: ReactNode;
}) {
  return (
    <div role="group" aria-label={label} data-sweep-keep={indicatorLayoutId}
      className="inline-flex max-w-full flex-wrap items-center gap-0.5 rounded-[14px] bg-hover-bg p-1">
      {options.map(option => (
        <Button key={option.value} variant="ghost" size="sm"
          aria-pressed={value === option.value}
          disabled={disabled}
          onClick={event => onChange(option.value, event.currentTarget)}
          className="h-[30px] rounded-[10px] px-3.5 text-[13px] leading-[18px] text-text-secondary hover:text-text-base aria-pressed:bg-elevated-bg aria-pressed:text-text-base aria-pressed:shadow-sm">
          {option.label}
        </Button>
      ))}
      {children}
    </div>
  );
}
