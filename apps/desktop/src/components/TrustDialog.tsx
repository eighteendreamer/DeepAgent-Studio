import { useEffect, useState } from "react";
import { FolderOpen, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "./shadcn/button";
import { Dialog, DialogContent, DialogDescription, DialogTitle } from "./shadcn/dialog";
import { projectTrustStatus, setProjectTrust } from "../api";

/**
 * §6.2 per-project trust prompt. When trust enforcement is active
 * (`DEEPAGENT_PROJECT_TRUST` env or the "项目信任网关" setting) and the entered
 * project directory is NOT yet trusted, this dialog asks the user to trust it
 * before commands auto-run. Until trusted, the backend `TrustGuardHook`
 * escalates bash/shell to approval — this dialog is the grant UX for that gate.
 *
 * Trust applies to the directory and its descendants (the backend checks parent
 * directories), mirroring Claude Code's per-project trust.
 *
 * No-op (renders nothing) when enforcement is off or the project is already
 * trusted, so it never nags in the common case.
 */
export function TrustDialog({ projectPath }: { projectPath: string | null }) {
  const [open, setOpen] = useState(false);

  useEffect(() => {
    let cancelled = false;
    setOpen(false);
    if (!projectPath) return;
    projectTrustStatus(projectPath)
      .then((status) => {
        if (cancelled) return;
        // Only prompt when the gate is actually active AND the project is
        // untrusted — otherwise stay silent.
        setOpen(status.enforced && !status.trusted);
      })
      .catch(() => {
        if (!cancelled) setOpen(false);
      });
    return () => {
      cancelled = true;
    };
  }, [projectPath]);

  if (!open || !projectPath) return null;

  return <FolderTrustDialog key={projectPath} path={projectPath} onClose={() => setOpen(false)} />;
}

export function FolderTrustDialog({ path, onClose, onTrusted }: {
  path: string;
  onClose: () => void;
  onTrusted?: (path: string) => Promise<void>;
}) {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  async function grant() {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      const status = await projectTrustStatus(path);
      if (!status.trusted && !(await setProjectTrust(path, true)).trusted) {
        throw new Error(t("settings.env.trustFailed"));
      }
      await onTrusted?.(path);
      onClose();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
      setBusy(false);
    }
  }

  return <Dialog open onOpenChange={open => { if (!open && !busy) onClose(); }}>
    <DialogContent aria-labelledby="folder-trust-title" aria-describedby="folder-trust-desc"
      className="max-w-[432px] gap-4 overflow-y-auto rounded-[24px] p-6">
      <Button variant="ghost" size="icon" disabled={busy} className="absolute right-6 top-6 size-8"
        aria-label={t("settings.env.close")} onClick={onClose}><X size={16} /></Button>
      <DialogTitle id="folder-trust-title" className="pr-8 text-xl font-bold leading-8">{t("settings.env.trustTitle")}</DialogTitle>
      <p className="flex items-center gap-2.5 break-all rounded-xl bg-ui-tint p-3.5 font-mono text-sm leading-5"><FolderOpen size={18} className="shrink-0 text-text-secondary" />{path}</p>
      <DialogDescription id="folder-trust-desc" className="mt-0 text-[15px] leading-[22px] text-text-base">
        {t("settings.env.trustDescription")}
      </DialogDescription>
      {error && <p role="alert" className="break-words text-sm text-red-500">{error}</p>}
      <Button disabled={busy} className="rounded-full" onClick={grant}>{t("settings.env.trust")}</Button>
      <Button disabled={busy} className="-mt-1.5 rounded-full" variant="secondary" onClick={onClose}>{t("settings.env.cancel")}</Button>
    </DialogContent>
  </Dialog>;
}
