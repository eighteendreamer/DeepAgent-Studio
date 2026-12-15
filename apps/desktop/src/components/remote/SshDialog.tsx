import { Link, X } from "lucide-react";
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
        className={className ?? (editor ? styles.editor : "max-w-[540px]")}
      >
        <DialogHeader className={editor ? styles.header : "items-center px-6 pb-3 pt-4"}>
          <div className="flex min-w-0 items-center gap-2.5">
            {editor && <Link size={18} className="text-text-secondary" aria-hidden="true" />}
            <DialogTitle id={titleId} className="text-[17px]">{title}</DialogTitle>
          </div>
          {editor ? <Button variant="ghost" size="sm" aria-label={t("settings.connections.cancel")}
            disabled={busy} onClick={onClose}><X size={15} aria-hidden="true" /></Button>
            : <DialogCloseIcon aria-label={t("settings.connections.cancel")} disabled={busy}>
              <X size={15} aria-hidden="true" />
            </DialogCloseIcon>}
        </DialogHeader>
        {children}
      </DialogContent>
    </Dialog>
  );
}
