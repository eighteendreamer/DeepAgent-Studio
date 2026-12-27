import { LoaderCircle, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Button } from "../shadcn/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogFooter } from "../shadcn/dialog";
import { Input } from "../shadcn/input";
import { useTranslation } from "react-i18next";

interface Props {
  open: boolean;
  title: string;
  label: string;
  initialValue: string;
  confirmLabel: string;
  loading?: boolean;
  error?: string | null;
  onClose: () => void;
  onConfirm: (name: string) => void | Promise<void>;
}

export function GitCreateBranchDialog({
  open,
  title,
  label,
  initialValue,
  confirmLabel,
  loading = false,
  error = null,
  onClose,
  onConfirm,
}: Props) {
  const { t } = useTranslation();
  const [value, setValue] = useState(initialValue);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!open) return;
    setValue(initialValue);
  }, [initialValue, open]);

  useEffect(() => {
    if (!open) return;
    const frame = window.requestAnimationFrame(() => {
      inputRef.current?.focus();
      inputRef.current?.select();
    });
    return () => window.cancelAnimationFrame(frame);
  }, [open]);

  const trimmed = value.trim();

  return (
    <Dialog open={open} onOpenChange={next => { if (!next && !loading) onClose(); }}>
      <DialogContent className="max-w-[460px] overflow-y-auto rounded-3xl p-6" aria-labelledby="git-create-branch-title">
        <DialogHeader className="items-center border-0 p-0">
          <DialogTitle id="git-create-branch-title" className="text-xl font-bold">{title}</DialogTitle>
          <Button variant="ghost" size="icon" onClick={onClose} disabled={loading} aria-label={t("git.createBranchDialog.cancel")}>
            <X aria-hidden size={16} />
          </Button>
        </DialogHeader>
        <form
          className="mt-[22px] space-y-[22px]"
          onSubmit={event => {
            event.preventDefault();
            if (!trimmed || loading) return;
            void onConfirm(trimmed);
          }}
        >
          <label className="block space-y-2 text-sm font-medium text-text-base">
            <span>{label}</span>
            <Input
              ref={inputRef}
              value={value}
              onChange={event => setValue(event.target.value)}
              disabled={loading}
              placeholder={t("git.createBranchDialog.placeholder")}
              className="h-[42px] rounded-xl text-sm shadow-none"
            />
          </label>
          {error && <p role="alert" className="break-words text-sm text-red-600">{error}</p>}
          <DialogFooter className="gap-2.5 p-0">
            <Button variant="secondary" onClick={onClose} disabled={loading}>{t("git.createBranchDialog.cancel")}</Button>
            <Button type="submit" disabled={!trimmed || loading}>
              {loading && <LoaderCircle aria-hidden size={16} className="motion-safe:animate-spin" />}
              {confirmLabel}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
