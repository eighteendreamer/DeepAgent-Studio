import { UserRound } from "lucide-react";
import { useState } from "react";
import { gitLocalIdentity, gitIdentitySync, type GitIdentity, type LocalGitIdentity } from "../../api";
import { Button } from "../shadcn/button";
import { Input } from "../shadcn/input";
import { Label } from "../shadcn/label";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogDescription, DialogFooter } from "../shadcn/dialog";
import { message } from "../message";
import { useTranslation } from "react-i18next";

export function GitIdentitySettings({ value, onChange, dirty }: { value: GitIdentity; onChange: (next: GitIdentity) => void; dirty: boolean }) {
  const { t } = useTranslation();
  const [preview, setPreview] = useState<LocalGitIdentity | null>(null);
  const [busy, setBusy] = useState(false);
  const execute = async (work: () => Promise<void>) => {
    setBusy(true); try { await work(); } catch (e) { message.error(String(e)); } finally { setBusy(false); }
  };
  return <section aria-label={t("gitIdentity.defaultIdentity")} className="rounded-xl border border-border-theme p-5 space-y-[18px]">
    <h2 className="preference-heading flex items-center gap-3"><UserRound size={18} aria-hidden className="text-text-secondary" />{t("gitIdentity.commitIdentity")}</h2>
    <div className="preference-pair gap-[18px]">
      <Label className="grid gap-2 text-[13px] leading-[18px]">{t("gitConnection.userName")}<Input placeholder={t("gitIdentity.namePlaceholder")} className="h-10 rounded-xl" aria-label={t("gitConnection.userName")} value={value.name} onChange={e => onChange({ ...value, name: e.target.value })} /></Label>
      <Label className="grid gap-2 text-[13px] leading-[18px]">{t("gitConnection.email")}<Input placeholder="name@example.com" className="h-10 rounded-xl" data-sensitive-value aria-label={t("gitConnection.email")} value={value.email} onChange={e => onChange({ ...value, email: e.target.value })} /></Label>
    </div>
    <div className="flex flex-wrap gap-3 justify-end">
      <Button size="sm" variant="outline" className="preference-action" disabled={busy} onClick={() => void execute(async () => onChange((await gitLocalIdentity()).identity))}>{t("gitIdentity.readLocal")}</Button>
      <Button size="sm" variant="outline" className="preference-action" disabled={busy || dirty || !value.name || !value.email} onClick={() => void execute(async () => setPreview(await gitLocalIdentity()))}>{t("gitIdentity.syncLocal")}</Button>
    </div>
    <Dialog open={Boolean(preview)} onOpenChange={open => { if (!open && !busy) setPreview(null); }}><DialogContent aria-label={t("gitIdentity.syncTitle")}>
      <DialogHeader className="flex-col gap-0"><DialogTitle>{t("gitIdentity.syncTitle")}</DialogTitle><DialogDescription className="break-all">{preview?.target}</DialogDescription></DialogHeader>
      <div className="space-y-2 px-6 text-sm"><div>{t("gitConnection.userName")}：{preview?.global.name || t("gitIdentity.notSet")} → {value.name}</div><div data-sensitive-value>{t("gitConnection.email")}：{preview?.global.email || t("gitIdentity.notSet")} → {value.email}</div></div>
      <DialogFooter><Button variant="outline" disabled={busy} onClick={() => setPreview(null)}>{t("common.cancel")}</Button><Button disabled={busy} onClick={() => void execute(async () => { await gitIdentitySync(preview!, value); setPreview(null); message.success(t("gitIdentity.synced")); })}>{t("gitIdentity.confirmSync")}</Button></DialogFooter>
    </DialogContent></Dialog>
  </section>;
}
