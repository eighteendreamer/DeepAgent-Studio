import { LoaderCircle, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Button } from "./shadcn/button";
import {
  Dialog,
  DialogCloseIcon,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "./shadcn/dialog";
import { useTranslation } from "react-i18next";

interface Props {
  open: boolean;
  initialValue: string;
  loading?: boolean;
  error?: string | null;
  onClose: () => void;
  onConfirm: (title: string) => void | Promise<void>;
}

export function RenameSessionDialog({
  open,
  initialValue,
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
    <Dialog open={open} onOpenChange={(next) => { if (!next && !loading) onClose(); }}>
      <DialogContent
        className="max-w-[460px]"
        closeOnBackdrop={!loading}
        closeOnEscape={!loading}
        aria-labelledby="rename-session-title"
      >
        <DialogHeader className="border-b border-border-theme">
          <DialogTitle id="rename-session-title" className="text-[16px]">{t("renameSession.title")}</DialogTitle>
          <DialogCloseIcon
            aria-label={t("common.close")}
            disabled={loading}
            onClick={(event) => { if (loading) event.preventDefault(); }}
          >
            <X className="size-4" />
          </DialogCloseIcon>
        </DialogHeader>
        <form
          className="space-y-4 px-6 py-5"
          onSubmit={(event) => {
            event.preventDefault();
            if (!trimmed || loading) return;
            void onConfirm(trimmed);
          }}
        >
          <div>
            <label htmlFor="rename-session-name" className="mb-1.5 block text-[12px] font-medium text-text-base">{t("renameSession.name")}</label>
            <input
              id="rename-session-name"
              ref={inputRef}
              type="text"
              value={value}
              onChange={(event) => setValue(event.target.value)}
              className="w-full rounded-xl border border-border-theme px-3 py-2 text-[13px] text-text-base outline-none transition-colors focus:border-text-secondary"
              placeholder={t("renameSession.placeholder")}
            />
          </div>
          {error && <div className="rounded-xl bg-red-50 px-3 py-2 text-[12px] text-red-600">{error}</div>}
          <DialogFooter className="p-0 pt-1">
            <Button type="button" variant="ghost" onClick={onClose} disabled={loading}>{t("common.cancel")}</Button>
            <Button type="submit" className="min-w-[96px] rounded-full" disabled={!trimmed || loading}>
              {loading ? (
                <>
                  <LoaderCircle className="size-4 animate-spin" />
                  {t("common.saving")}
                </>
              ) : (
                t("common.confirm")
              )}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
