import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { X } from "lucide-react";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogFooter } from "./shadcn/dialog";
import { Input } from "./shadcn/input";
import { Button } from "./shadcn/button";

export function SidebarSectionDialog({ open, onClose, onCreate, initialName = "", title, confirmLabel }: {
  open: boolean; onClose: () => void; onCreate: (name: string) => Promise<void>;
  initialName?: string; title?: string; confirmLabel?: string;
}) {
  const { t } = useTranslation();
  const resolvedTitle = title ?? t("sidebar.section.createTitle");
  const resolvedConfirmLabel = confirmLabel ?? t("sidebar.section.create");
  const [name, setName] = useState("");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  useEffect(() => { if (open) { setName(initialName); setError(""); } }, [open, initialName]);
  return <Dialog open={open} onOpenChange={(next) => { if (!next && !saving) onClose(); }}>
    <DialogContent aria-label={resolvedTitle} className="max-w-[440px] rounded-[24px] p-6">
      <DialogHeader className="h-8 items-center p-0">
        <DialogTitle>{resolvedTitle}</DialogTitle>
        <Button variant="ghost" size="icon" className="size-8" aria-label={t("common.close")} disabled={saving} onClick={onClose}>
          <X size={16} strokeWidth={1.8} />
        </Button>
      </DialogHeader>
      <form className="mt-5" onSubmit={async (event) => {
        event.preventDefault();
        if (!name.trim() || saving) return;
        setSaving(true); setError("");
        try { await onCreate(name.trim()); onClose(); }
        catch (e) { setError(String(e)); }
        finally { setSaving(false); }
      }}>
        <Input autoFocus className="rounded-xl text-sm shadow-none" aria-label={t("sidebar.section.name")} placeholder={t("sidebar.section.namePlaceholder")} maxLength={64} value={name} onChange={(e) => setName(e.target.value)}/>
        {error && <p className="mt-2 text-xs text-red-500">{error}</p>}
        <DialogFooter className="mt-5 gap-2.5 p-0"><Button type="button" variant="secondary" disabled={saving} onClick={onClose}>{t("common.cancel")}</Button>
          <Button type="submit" disabled={saving || !name.trim()}>{resolvedConfirmLabel}</Button></DialogFooter>
      </form>
    </DialogContent>
  </Dialog>;
}
