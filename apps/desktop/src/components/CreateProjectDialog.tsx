import { useEffect, useState } from "react";
import { pickProjectFolder } from "../api";
import { Button } from "./shadcn/button";
import { Input } from "./shadcn/input";
import { Label } from "./shadcn/label";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogFooter } from "./shadcn/dialog";

export function CreateProjectDialog({ open, onClose, onCreate }: {
  open: boolean; onClose: () => void; onCreate: (parent: string, name: string) => Promise<void>;
}) {
  const [name, setName] = useState("");
  const [parent, setParent] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => { if (open) { setName(""); setParent(""); setError(""); } }, [open]);
  return <Dialog open={open} onOpenChange={next => { if (!next && !busy) onClose(); }}><DialogContent aria-label="新建空白项目">
    <DialogHeader><DialogTitle>新建空白项目</DialogTitle></DialogHeader>
    <form className="space-y-4 px-6 pb-6" onSubmit={async e => {
      e.preventDefault(); if (busy || !name.trim() || !parent) return;
      setBusy(true); setError("");
      try { await onCreate(parent, name.trim()); onClose(); } catch (e) { setError(String(e)); } finally { setBusy(false); }
    }}>
      <Label>项目名称<Input autoFocus aria-label="项目名称" maxLength={128} value={name} disabled={busy} onChange={e => setName(e.target.value)} /></Label>
      <div className="flex min-w-0 items-center gap-3"><span className="min-w-0 flex-1 truncate text-sm">{parent || "选择项目保存位置"}</span><Button type="button" variant="outline" disabled={busy} onClick={async () => {
        try { const value = await pickProjectFolder(); if (value) setParent(value); } catch (e) { setError(String(e)); }
      }}>选择文件夹</Button></div>
      {error && <p role="alert" className="break-words text-sm text-red-600">{error}</p>}
      <DialogFooter className="p-0"><Button type="button" variant="outline" disabled={busy} onClick={onClose}>取消</Button><Button type="submit" disabled={busy || !name.trim() || !parent}>创建项目</Button></DialogFooter>
    </form>
  </DialogContent></Dialog>;
}
