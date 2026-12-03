import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { sshCreateDir, sshCreateFile, sshRemovePath, sshRenamePath } from "../../api";
import { Button } from "../shadcn/button";
import { Input } from "../shadcn/input";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "../shadcn/dialog";
import { joinEndpointPath, type FilePanelEntry } from "./filePanelModel";

export type RemoteFileAction = { kind: "dir" | "file"; directory: string } |
  { kind: "rename" | "remove"; directory: string; entry: FilePanelEntry };

/** Restore the existing SSH mutations; deletion still needs an explicit confirmation. */
export function RemoteFileActionDialog({ connectionId, action, onClose, onDone }: {
  connectionId: string; action: RemoteFileAction; onClose: () => void; onDone: () => void;
}) {
  const { t } = useTranslation();
  const [name, setName] = useState(action.kind === "rename" ? action.entry.name : "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const active = useRef(true), pending = useRef(false);
  useEffect(() => { active.current = true; return () => { active.current = false; }; }, []);
  const label = t(action.kind === "dir" ? "remote.treeNewFolder" : action.kind === "file" ? "remote.treeNewFile" : action.kind === "rename" ? "remote.treeRename" : "remote.treeDelete");
  const path = "entry" in action ? action.entry.path : action.directory;
  const submit = async () => {
    if (pending.current) return;
    pending.current = true; setBusy(true); setError("");
    try {
      if (action.kind === "remove") await sshRemovePath(connectionId, action.entry.path);
      else {
        const target = joinEndpointPath({ kind: "ssh", connectionId }, action.directory, name.trim());
        if (action.kind === "rename") await sshRenamePath(connectionId, action.entry.path, target);
        else if (action.kind === "dir") await sshCreateDir(connectionId, target);
        else await sshCreateFile(connectionId, target);
      }
      if (active.current) onDone();
    } catch (error) { if (active.current) setError(String(error)); }
    finally { pending.current = false; if (active.current) setBusy(false); }
  };
  return <Dialog open onOpenChange={open => { if (!open && !pending.current) onClose(); }}>
    <DialogContent aria-label={label} closeOnBackdrop={!busy} closeOnEscape={!busy}>
      <form onSubmit={event => { event.preventDefault(); void submit(); }}>
        <DialogHeader><DialogTitle>{label}</DialogTitle><DialogDescription className="break-all">{path}</DialogDescription></DialogHeader>
        <div className="px-6 pb-4">
          {action.kind !== "remove" && <Input autoFocus aria-label={label} placeholder={t("remote.treeNamePlaceholder")} value={name} disabled={busy} onChange={event => setName(event.target.value)} />}
          {error && <p role="alert" className="mt-2 break-all text-sm text-red-500">{t("remote.treeOpFailed")}: {error}</p>}
        </div>
        <DialogFooter>
          <Button variant="ghost" disabled={busy} onClick={onClose}>{t("remote.files.close")}</Button>
          <Button type="submit" variant={action.kind === "remove" ? "destructive" : "default"} disabled={busy || (action.kind !== "remove" && !name.trim())}>
            {action.kind === "remove" ? t(action.entry.isDir && !action.entry.isSymlink ? "remote.treeConfirmDeleteDir" : "remote.treeConfirmDelete") : label}
          </Button>
        </DialogFooter>
      </form>
    </DialogContent>
  </Dialog>;
}
