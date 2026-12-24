import { useState } from "react";
import { gitLocalIdentity, gitIdentitySync, type GitIdentity, type LocalGitIdentity } from "../../api";
import { Button } from "../shadcn/button";
import { Input } from "../shadcn/input";
import { Label } from "../shadcn/label";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogDescription, DialogFooter } from "../shadcn/dialog";
import { message } from "../message";

export function GitIdentitySettings({ value, onChange, dirty }: { value: GitIdentity; onChange: (next: GitIdentity) => void; dirty: boolean }) {
  const [preview, setPreview] = useState<LocalGitIdentity | null>(null);
  const [busy, setBusy] = useState(false);
  const execute = async (work: () => Promise<void>) => {
    setBusy(true); try { await work(); } catch (e) { message.error(String(e)); } finally { setBusy(false); }
  };
  return <section aria-label="Git 默认身份" className="space-y-4">
    <div className="grid gap-3 sm:grid-cols-2">
      <Label>用户名称<Input aria-label="Git 用户名称" value={value.name} onChange={e => onChange({ ...value, name: e.target.value })} /></Label>
      <Label>邮箱<Input data-sensitive-value aria-label="Git 邮箱" value={value.email} onChange={e => onChange({ ...value, email: e.target.value })} /></Label>
    </div>
    <div className="flex flex-wrap gap-2">
      <Button variant="outline" disabled={busy} onClick={() => void execute(async () => onChange((await gitLocalIdentity()).identity))}>读取本机配置</Button>
      <Button variant="outline" disabled={busy || dirty || !value.name || !value.email} onClick={() => void execute(async () => setPreview(await gitLocalIdentity()))}>同步到本机 Git</Button>
    </div>
    <Dialog open={Boolean(preview)} onOpenChange={open => { if (!open && !busy) setPreview(null); }}><DialogContent aria-label="同步 Git 身份">
      <DialogHeader><DialogTitle>同步 Git 身份</DialogTitle><DialogDescription className="break-all">{preview?.target}</DialogDescription></DialogHeader>
      <div className="space-y-2 px-6 text-sm"><div>用户名：{preview?.global.name || "未设置"} → {value.name}</div><div data-sensitive-value>邮箱：{preview?.global.email || "未设置"} → {value.email}</div></div>
      <DialogFooter><Button variant="outline" disabled={busy} onClick={() => setPreview(null)}>取消</Button><Button disabled={busy} onClick={() => void execute(async () => { await gitIdentitySync(preview!, value); setPreview(null); message.success("Git 身份已同步"); })}>确认同步</Button></DialogFooter>
    </DialogContent></Dialog>
  </section>;
}
