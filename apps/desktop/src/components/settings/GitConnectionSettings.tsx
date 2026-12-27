import { useEffect, useState } from "react";
import { gitConnectionSettings, gitCredentialSave, gitCredentialRemove, gitIdentitySave, gitSshHostInspect, type GitConnectionSettings as Settings, type GitEndpointSettings } from "../../api";
import { Button } from "../shadcn/button";
import { Input } from "../shadcn/input";
import { Label } from "../shadcn/label";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "../shadcn/select";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogDescription, DialogFooter } from "../shadcn/dialog";
import { message } from "../message";

export function GitConnectionSettings({ path }: { path: string }) {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const load = async () => {
    try {
      setSettings(await gitConnectionSettings(path)); setError("");
    }
    catch (e) { setError(String(e)); }
  };
  useEffect(() => { void load(); }, [path]);
  if (!settings) return <div className="mb-6 text-sm text-text-secondary">{error || "正在读取身份与凭据…"}</div>;
  return <section className="mx-auto mb-8 max-w-[760px] space-y-5" aria-label="Git 身份与认证">
    <div className="flex h-9 items-center justify-between"><h2 className="text-base font-semibold leading-6 text-text-base">身份与认证</h2><Button variant="ghost" size="sm" onClick={() => void load()}>刷新</Button></div>
    {error && <p role="alert" className="text-sm text-red-600">{error}</p>}
    <div className="flex flex-col gap-5 rounded-2xl bg-ui-tint p-6">
      <Label className="flex flex-col gap-2 text-xs font-normal leading-4 text-text-secondary">用户名称<Input className="rounded-xl shadow-none" aria-label="Git 用户名称" value={settings.name} onChange={e => setSettings({ ...settings, name: e.target.value })} /></Label>
      <Label className="flex flex-col gap-2 text-xs font-normal leading-4 text-text-secondary">邮箱<Input className="rounded-xl shadow-none" data-sensitive-value aria-label="Git 邮箱" value={settings.email} onChange={e => setSettings({ ...settings, email: e.target.value })} /></Label>
      <Button className="self-end" disabled={busy} onClick={async () => { setBusy(true); try { await gitIdentitySave(settings.path, settings.name, settings.email); message.success("仓库身份已保存"); } catch (e) { message.error(String(e)); } finally { setBusy(false); } }}>保存身份</Button>
    </div>
    {settings.remotes.map(remote => <div key={remote.name} className="divide-y divide-border-theme border-y border-border-theme">
      <div className="py-2 text-sm font-medium">{remote.name}</div>
      {remote.endpoints.map(endpoint => <CredentialEditor key={`${remote.name}:${endpoint.direction}:${endpoint.endpoint}`} path={settings.path} remote={remote.name} endpoint={endpoint} reload={load} />)}
    </div>)}
  </section>;
}

function CredentialEditor({ path, remote, endpoint, reload }: { path: string; remote: string; endpoint: GitEndpointSettings; reload: () => Promise<void> }) {
  const [editing, setEditing] = useState(false);
  const [kind, setKind] = useState(endpoint.kind);
  const [username, setUsername] = useState(endpoint.username);
  const [key, setKey] = useState(endpoint.private_key || "");
  const [secret, setSecret] = useState("");
  const [fingerprint, setFingerprint] = useState(endpoint.fingerprint || "");
  const [observed, setObserved] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (!editing) {
      setKind(endpoint.kind); setUsername(endpoint.username);
      setKey(endpoint.private_key || ""); setFingerprint(endpoint.fingerprint || ""); setSecret("");
    }
  }, [endpoint, editing]);
  const execute = async (work: () => Promise<void>) => { setBusy(true); try { await work(); } catch (e) { message.error(String(e)); } finally { setBusy(false); } };
  return <div className="py-3 text-sm">
    <div className="flex min-w-0 items-center gap-3"><span className="shrink-0 text-text-secondary">{endpoint.direction === "fetch" ? "拉取" : "推送"}</span><span className="min-w-0 flex-1 truncate">{endpoint.endpoint}</span><span className="shrink-0 text-text-secondary">{endpoint.configured ? "已配置" : "未配置"}</span><Button variant="ghost" size="sm" onClick={() => { setSecret(""); setEditing(!editing); }}>配置</Button></div>
    {editing && <div className="mt-3 grid grid-cols-2 gap-3">
      <Select value={kind} onValueChange={v => setKind(v as typeof kind)}><SelectTrigger aria-label={`${remote} ${endpoint.direction} 认证方式`}><SelectValue /></SelectTrigger><SelectContent><SelectItem value="https">HTTPS Token / 密码</SelectItem><SelectItem value="ssh_key">SSH 私钥</SelectItem><SelectItem value="ssh_agent">SSH Agent</SelectItem></SelectContent></Select>
      <Input aria-label="Git 认证用户名" value={username} onChange={e => setUsername(e.target.value)} placeholder="用户名" />
      {kind === "ssh_key" && <Input className="col-span-2" aria-label="SSH 私钥路径" value={key} onChange={e => setKey(e.target.value)} placeholder="私钥绝对路径" />}
      {kind !== "ssh_agent" && <Input className="col-span-2" aria-label={kind === "https" ? "Git Token 或密码" : "SSH 私钥口令"} type="password" autoComplete="new-password" value={secret} onChange={e => setSecret(e.target.value)} placeholder={endpoint.configured ? "留空保留已有凭据" : kind === "https" ? "Token 或密码" : "私钥口令（可为空）"} />}
      {kind !== "https" && <div className="col-span-2 flex items-center gap-2"><Input aria-label="SSH 主机指纹" value={fingerprint} onChange={e => setFingerprint(e.target.value)} placeholder="SHA256:…" /><Button variant="outline" disabled={busy} onClick={() => void execute(async () => { setObserved((await gitSshHostInspect(path, remote, endpoint.direction)).fingerprint); })}>检查主机</Button></div>}
      <div className="col-span-2 flex gap-2"><Button disabled={busy} size="sm" onClick={() => void execute(async () => { await gitCredentialSave(path, { remote, direction: endpoint.direction, kind, username, private_key: key || null, fingerprint: fingerprint || null, secret: secret || null }); setSecret(""); setEditing(false); await reload(); message.success("Git 凭据已保存"); })}>保存凭据</Button>{endpoint.configured && <Button variant="outline" size="sm" disabled={busy} onClick={() => void execute(async () => { await gitCredentialRemove(path, remote, endpoint.direction); setSecret(""); setEditing(false); await reload(); message.success("Git 凭据已移除"); })}>移除凭据</Button>}</div>
    </div>}
    <Dialog open={Boolean(observed)} onOpenChange={open => { if (!open) setObserved(""); }}><DialogContent><DialogHeader className="flex-col gap-0"><DialogTitle>确认 SSH 主机指纹</DialogTitle><DialogDescription>请通过可信渠道核对服务器指纹。</DialogDescription></DialogHeader><code className="break-all px-6 text-sm">{observed}</code><DialogFooter><Button variant="outline" onClick={() => setObserved("")}>取消</Button><Button onClick={() => { setFingerprint(observed); setObserved(""); }}>确认指纹</Button></DialogFooter></DialogContent></Dialog>
  </div>;
}
