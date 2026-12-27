import type { KeyboardEvent, ReactNode } from "react";
import { ArrowUp } from "lucide-react";
import { Dialog, DialogContent } from "../../../components/shadcn/dialog";
import { CanvasDialogHeader } from "./CanvasFields";

export function promptKeyHandler(onRun: () => void) {
  return (event: KeyboardEvent<HTMLTextAreaElement>) => {
    // Let the dialog handle Escape, but keep canvas shortcuts out of the editor.
    if (event.key === "Escape" && !event.nativeEvent.isComposing) return;
    event.stopPropagation();
    if (event.key !== "Enter" || event.shiftKey || event.nativeEvent.isComposing) return;
    event.preventDefault();
    if (event.currentTarget.value.trim()) onRun();
  };
}

interface CanvasPromptDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  value: string;
  placeholder?: string;
  onChange: (value: string) => void;
  onRun: () => void;
  children?: ReactNode;
}

export function CanvasPromptDialog({
  open, onOpenChange, value, placeholder = "描述你想要生成的内容，并在下方调整生成参数...", onChange, onRun, children,
}: CanvasPromptDialogProps) {
  const run = () => {
    onOpenChange(false);
    onRun();
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent backdropClassName="bg-black/[0.47]" className="w-[min(720px,calc(100vw-32px))] max-w-none rounded-[24px] border border-white/10 bg-[var(--wf-panel)] p-0 text-white shadow-[0_28px_80px_rgba(0,0,0,0.45)] backdrop-blur-2xl">
        <CanvasDialogHeader className="mx-5 px-0 pt-4 pb-3.5" title="编辑提示词" />
        <div className="min-h-0 overflow-auto px-5 py-3.5">
          <textarea
            autoFocus
            aria-label="提示词"
            value={value}
            placeholder={placeholder}
            onChange={(event) => onChange(event.target.value)}
            onKeyDown={promptKeyHandler(run)}
            className="block h-[228px] min-h-[96px] w-full resize-y border-0 bg-transparent text-sm leading-6 text-white/90 outline-none placeholder:text-white/40 focus:ring-0"
          />
        </div>
        <div className="mx-5 flex shrink-0 flex-wrap items-center justify-end gap-2 border-t border-white/[0.08] pt-3.5 pb-4">
          {children && <div className="mr-auto flex min-w-0 flex-wrap items-center gap-1.5">{children}</div>}
          <button
            type="button"
            onClick={run}
            disabled={!value.trim()}
            className="flex h-9 shrink-0 items-center gap-1.5 rounded-full bg-[var(--wf-accent)] px-3.5 text-[13px] text-white transition-opacity hover:opacity-90 disabled:cursor-not-allowed disabled:opacity-40"
          >
            <ArrowUp className="size-4" />
            执行节点
          </button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
