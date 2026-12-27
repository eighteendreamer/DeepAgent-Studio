import { X } from "lucide-react";
import { useId, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../shadcn/arc/button";
import { Dialog, DialogCloseIcon, DialogContent, DialogHeader, DialogTitle } from "../shadcn/dialog";
import styles from "./SshConnectionDialog.module.css";

export function SshDialog({ title, onClose, busy = false, editor = false, className, children }: {
  title: string;
  onClose: () => void;
  busy?: boolean;
  editor?: boolean;
  className?: string;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  const titleId = useId();
  return (
    <Dialog open onOpenChange={(open) => { if (!open && !busy) onClose(); }}>
      <DialogContent
        aria-labelledby={titleId}
        backdropClassName={editor ? undefined : "bg-transparent"}
        closeOnBackdrop={false}
        className={className ?? (editor ? styles.editor : "max-w-[540px] rounded-3xl")}
      >
        <DialogHeader className={editor ? styles.header : "items-center border-0 px-[22px] pb-0 pt-[22px]"}>
          <div className="flex min-w-0 items-center gap-2.5">
            <DialogTitle id={titleId} className="text-xl font-bold leading-7">{title}</DialogTitle>
          </div>
          {editor ? <Button variant="ghost" className="size-8 rounded-xl p-0" size="sm" aria-label={t("settings.connections.trustManager.close")}
            disabled={busy} onClick={onClose}><X size={16} aria-hidden="true" /></Button>
            : <DialogCloseIcon aria-label={t("settings.connections.trustManager.close")} disabled={busy}>
              <X size={16} aria-hidden="true" />
            </DialogCloseIcon>}
        </DialogHeader>
        {children}
      </DialogContent>
    </Dialog>
  );
}
