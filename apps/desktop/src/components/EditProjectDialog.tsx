import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { pickProjectFolder } from "../api";
import { Button } from "./shadcn/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "./shadcn/dialog";
import { Input } from "./shadcn/input";

export type EditingProject = { path: string; name: string };

export function EditProjectDialog({ open, project, onClose, onSave }: {
  open: boolean;
  project: EditingProject | null;
  onClose: () => void;
  onSave: (name: string, folder: string) => Promise<void>;
}) {
  const { t } = useTranslation();
  const [name, setName] = useState("");
  const [folder, setFolder] = useState("");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (!open || !project) return;
    setName(project.name);
    setFolder(project.path);
    setError("");
    setSaving(false);
  }, [open, project]);

  const folderChanged = Boolean(project) && folder !== project?.path;
  const canSave = Boolean(name.trim()) && Boolean(folder) && !saving;

  return <Dialog open={open} onOpenChange={(next) => { if (!next && !saving) onClose(); }}>
    <DialogContent className="max-w-md">
      <DialogHeader>
        <DialogTitle>{t("project.editTitle")}</DialogTitle>
        <DialogDescription className="break-all">{project?.path}</DialogDescription>
      </DialogHeader>
      <form onSubmit={async (event) => {
        event.preventDefault();
        if (!canSave) return;
        setSaving(true);
        setError("");
        try {
          await onSave(name.trim(), folder);
          onClose();
        } catch (cause) {
          setError(String(cause));
          setSaving(false);
        }
      }}>
        <label className="block text-[13px] text-text-secondary" htmlFor="edit-project-name">{t("project.name")}</label>
        <Input id="edit-project-name" className="mt-1.5" autoFocus maxLength={64} value={name}
          onChange={(event) => setName(event.target.value)} />
        <label className="mt-4 block text-[13px] text-text-secondary" htmlFor="edit-project-folder">{t("project.sourceFolder")}</label>
        <div className="mt-1.5 flex items-center gap-2">
          <Input id="edit-project-folder" readOnly value={folder}
            className="min-w-0 flex-1 cursor-default truncate" title={folder} />
          <Button type="button" variant="outline" disabled={saving} onClick={async () => {
            setError("");
            try {
              const picked = await pickProjectFolder();
              if (picked) setFolder(picked);
            } catch (cause) {
              setError(String(cause));
            }
          }}>{t("common.browse")}…</Button>
        </div>
        {folderChanged && <p className="mt-2 text-xs text-amber-600">
          {t("project.moveSessionsHint")}
        </p>}
        {error && <p className="mt-2 text-xs text-red-500">{error}</p>}
        <DialogFooter className="mt-5">
          <Button type="button" variant="ghost" disabled={saving} onClick={onClose}>{t("common.cancel")}</Button>
          <Button type="submit" disabled={!canSave}>{t("common.save")}</Button>
        </DialogFooter>
      </form>
    </DialogContent>
  </Dialog>;
}
