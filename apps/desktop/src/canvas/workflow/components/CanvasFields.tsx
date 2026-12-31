import type { ComponentProps, ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { DialogCloseIcon, DialogHeader, DialogTitle } from "../../../components/shadcn/dialog";
import { Check, ChevronDown, X } from "lucide-react";
import { Button } from "../../../components/shadcn/button";
import { Input } from "../../../components/shadcn/input";
import { Textarea } from "../../../components/shadcn/textarea";
import { Label } from "../../../components/shadcn/label";
import { cn } from "../../../components/shadcn/utils";
import { DropdownMenu, DropdownMenuTrigger, DropdownMenuContent, DropdownMenuItem } from "../../../components/shadcn/dropdown-menu";

export const CANVAS_MENU_CLASS = "!min-w-0 !max-h-72 overflow-y-auto !rounded-2xl !p-1 !text-[13px] !shadow-[0_8px_28px_rgba(0,0,0,0.45)] !border !border-white/[0.08] !bg-[rgba(24,24,27,0.96)] backdrop-blur-[40px]";
export const CANVAS_BUTTON_CLASS = "!text-white/75 !bg-white/[0.05] hover:!bg-white/[0.10] !border-white/10";
export const CANVAS_FIELD_ACTION = "!size-6 !rounded-lg !p-0 !border-0 !bg-transparent !text-[var(--wf-muted)] hover:!bg-white/[0.08] hover:!text-white data-[state=open]:!bg-[var(--wf-accent-soft)] data-[state=open]:!text-[var(--wf-accent-text)]";
const FIELD_CLASS = "canvas-field bg-transparent !rounded-[10px] !border !border-white/[0.08] !bg-[var(--wf-card)] !px-3 !text-[13px] !text-white/85 !shadow-none placeholder:!text-white/30 focus:!border-[var(--wf-accent)] focus:!ring-0 disabled:!opacity-40 [color-scheme:dark]";

export function CanvasDialogHeader({ title, description, className }: { title: string; description?: string; className?: string }) {
  const { t } = useTranslation();
  return (
    <DialogHeader className={cn("shrink-0 flex-row items-center justify-between gap-3 border-b border-white/[0.08] px-5", description ? "py-3.5" : "py-2.5", className)}>
      <div className="min-w-0">
        <DialogTitle className="truncate text-base font-semibold text-white">{title}</DialogTitle>
        {description && <p className="mt-[5px] truncate text-xs text-[var(--wf-muted)]">{description}</p>}
      </div>
      <DialogCloseIcon aria-label={t("canvas.common.close")} className="rounded-xl p-0 text-white/60 hover:bg-white/10 hover:text-white">
        <X size={16} strokeWidth={1.8} />
      </DialogCloseIcon>
    </DialogHeader>
  );
}

export function CanvasInput({ className, ...props }: ComponentProps<typeof Input>) {
  return <Input className={cn(FIELD_CLASS, "!h-8", className)} {...props} />;
}

export function CanvasTextarea({ className, style, ...props }: ComponentProps<typeof Textarea>) {
  return <Textarea className={cn(FIELD_CLASS, "!resize-none !py-2", className)} style={{ minHeight: 64, ...style }} {...props} />;
}

export function CanvasField({ label, htmlFor, children, action }: {
  label: string;
  htmlFor?: string;
  children: ReactNode;
  action?: ReactNode;
}) {
  return (
    <div className="wf-canvas-field flex min-w-0 flex-col gap-1.5">
      <div className="flex h-6 items-center justify-between gap-2">
        <Label htmlFor={htmlFor} className="!mb-0 !text-[13px] !font-medium !text-white/85">{label}</Label>
        {action}
      </div>
      {children}
    </div>
  );
}

export function CanvasSelect({ value, options, onChange, label, disabled, id }: {
  value: string;
  options: Array<{ value: string; label: string }>;
  onChange: (value: string) => void;
  label?: string;
  disabled?: boolean;
  id?: string;
}) {
  const { t } = useTranslation();
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button id={id} size="sm" variant="ghost" disabled={disabled} aria-label={label} className={cn(CANVAS_BUTTON_CLASS, "!h-9 w-full !justify-between !rounded-[10px] !text-[13px] !font-normal")}>
          <span className="truncate">{options.find((option) => option.value === value)?.label ?? (value || t("canvas.common.select"))}</span>
          <ChevronDown className="h-4 w-4 shrink-0 opacity-60" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" sideOffset={6} className={CANVAS_MENU_CLASS}>
        {options.map((option) => (
          <DropdownMenuItem key={option.value} onSelect={() => onChange(option.value)} className="!rounded-[10px] !px-2.5 !py-1.5 !text-[13px] !text-white/85 data-[highlighted]:!bg-white/10">
            <Check className={cn("mr-1.5 h-4 w-4 text-[var(--wf-accent-text)]", value !== option.value && "invisible")} />{option.label}
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
