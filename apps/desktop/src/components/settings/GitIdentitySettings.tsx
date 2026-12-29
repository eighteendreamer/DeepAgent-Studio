import { UserRound } from "lucide-react";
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
  return <section aria-label="Git 默认身份" className="rounded-xl border border-border-theme p-5 space-y-[18px]">
    <h2 className="preference-heading flex items-center gap-3"><UserRound size={18} aria-hidden className="text-text-secondary" />提交身份</h2>
    <div className="preference-pair gap-[18px]">
      <Label className="grid gap-2 text-[13px] leading-[18px]">用户名称<Input placeholder="输入名称" className="h-10 rounded-xl" aria-label="Git 用户名称" value={value.name} onChange={e => onChange({ ...value, name: e.target.value })} /></Label>
      <Label className="grid gap-2 text-[13px] leading-[18px]">邮箱<Input placeholder="name@example.com" className="h-10 rounded-xl" data-sensitive-value aria-label="Git 邮箱" value={value.email} onChange={e => onChange({ ...value, email: e.target.value })} /></Label>
    </div>
    <div className="flex flex-wrap gap-3 justify-end">
      <Button size="sm" variant="outline" className="preference-action" disabled={busy} onClick={() => void execute(async () => onChange((await gitLocalIdentity()).identity))}>读取本机配置</Button>
      <Button size="sm" variant="outline" className="preference-action" disabled={busy || dirty || !value.name || !value.email} onClick={() => void execute(async () => setPreview(await gitLocalIdentity()))}>同步到本机 Git</Button>
    </div>
    <Dialog open={Boolean(preview)} onOpenChange={open => { if (!open && !busy) setPreview(null); }}><DialogContent aria-label="同步 Git 身份">
      <DialogHeader className="flex-col gap-0"><DialogTitle>同步 Git 身份</DialogTitle><DialogDescription className="break-all">{preview?.target}</DialogDescription></DialogHeader>
      <div className="space-y-2 px-6 text-sm"><div>用户名：{preview?.global.name || "未设置"} → {value.name}</div><div data-sensitive-value>邮箱：{preview?.global.email || "未设置"} → {value.email}</div></div>
      <DialogFooter><Button variant="outline" disabled={busy} onClick={() => setPreview(null)}>取消</Button><Button disabled={busy} onClick={() => void execute(async () => { await gitIdentitySync(preview!, value); setPreview(null); message.success("Git 身份已同步"); })}>确认同步</Button></DialogFooter>
    </DialogContent></Dialog>
  </section>;
}
