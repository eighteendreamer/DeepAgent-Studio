import { useEffect, useState } from "react";
import { gitConnectionSettings, gitCredentialSave, gitCredentialRemove, gitIdentitySave, gitSshHostInspect, type GitConnectionSettings as Settings, type GitEndpointSettings } from "../../api";
import { Button } from "../shadcn/button";
import { Input } from "../shadcn/input";
import { Label } from "../shadcn/label";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "../shadcn/select";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogDescription, DialogFooter } from "../shadcn/dialog";
import { message } from "../message";
import { useTranslation } from "react-i18next";

export function GitConnectionSettings({ path }: { path: string }) {
  const { t } = useTranslation();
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
  if (!settings) return <div className="mb-6 text-sm text-text-secondary">{error || t("gitConnection.loading")}</div>;
  return <section className="mx-auto mb-8 max-w-[760px] space-y-5" aria-label={t("gitConnection.title")}>
    <div className="flex h-9 items-center justify-between"><h2 className="text-base font-semibold leading-6 text-text-base">{t("gitConnection.title")}</h2><Button variant="ghost" size="sm" onClick={() => void load()}>{t("common.refresh")}</Button></div>
    {error && <p role="alert" className="text-sm text-red-600">{error}</p>}
    <div className="flex flex-col gap-5 rounded-2xl bg-ui-tint p-6">
      <Label className="flex flex-col gap-2 text-xs font-normal leading-4 text-text-secondary">{t("gitConnection.userName")}<Input className="rounded-xl shadow-none" aria-label={t("gitConnection.userName")} value={settings.name} onChange={e => setSettings({ ...settings, name: e.target.value })} /></Label>
      <Label className="flex flex-col gap-2 text-xs font-normal leading-4 text-text-secondary">{t("gitConnection.email")}<Input className="rounded-xl shadow-none" data-sensitive-value aria-label={t("gitConnection.email")} value={settings.email} onChange={e => setSettings({ ...settings, email: e.target.value })} /></Label>
      <Button className="self-end" disabled={busy} onClick={async () => { setBusy(true); try { await gitIdentitySave(settings.path, settings.name, settings.email); message.success(t("gitConnection.identitySaved")); } catch (e) { message.error(String(e)); } finally { setBusy(false); } }}>{t("gitConnection.saveIdentity")}</Button>
    </div>
    {settings.remotes.map(remote => <div key={remote.name} className="divide-y divide-border-theme border-y border-border-theme">
      <div className="py-2 text-sm font-medium">{remote.name}</div>
      {remote.endpoints.map(endpoint => <CredentialEditor key={`${remote.name}:${endpoint.direction}:${endpoint.endpoint}`} path={settings.path} remote={remote.name} endpoint={endpoint} reload={load} />)}
    </div>)}
  </section>;
}

function CredentialEditor({ path, remote, endpoint, reload }: { path: string; remote: string; endpoint: GitEndpointSettings; reload: () => Promise<void> }) {
  const { t } = useTranslation();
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
    <div className="flex min-w-0 items-center gap-3"><span className="shrink-0 text-text-secondary">{endpoint.direction === "fetch" ? t("gitConnection.fetch") : t("gitConnection.push")}</span><span className="min-w-0 flex-1 truncate">{endpoint.endpoint}</span><span className="shrink-0 text-text-secondary">{endpoint.configured ? t("gitConnection.configured") : t("gitConnection.notConfigured")}</span><Button variant="ghost" size="sm" onClick={() => { setSecret(""); setEditing(!editing); }}>{t("gitConnection.configure")}</Button></div>
    {editing && <div className="mt-3 grid grid-cols-2 gap-3">
      <Select value={kind} onValueChange={v => setKind(v as typeof kind)}><SelectTrigger aria-label={`${remote} ${endpoint.direction} ${t("gitConnection.authMethod")}`}><SelectValue /></SelectTrigger><SelectContent><SelectItem value="https">{t("gitConnection.httpsAuth")}</SelectItem><SelectItem value="ssh_key">{t("gitConnection.sshKey")}</SelectItem><SelectItem value="ssh_agent">{t("gitConnection.sshAgent")}</SelectItem></SelectContent></Select>
      <Input aria-label={t("gitConnection.authUser")} value={username} onChange={e => setUsername(e.target.value)} placeholder={t("gitConnection.userName")} />
      {kind === "ssh_key" && <Input className="col-span-2" aria-label={t("gitConnection.privateKeyPath")} value={key} onChange={e => setKey(e.target.value)} placeholder={t("gitConnection.privateKeyAbsolutePath")} />}
      {kind !== "ssh_agent" && <Input className="col-span-2" aria-label={kind === "https" ? t("gitConnection.tokenOrPassword") : t("gitConnection.privateKeyPassphrase")} type="password" autoComplete="new-password" value={secret} onChange={e => setSecret(e.target.value)} placeholder={endpoint.configured ? t("gitConnection.keepExistingCredential") : kind === "https" ? t("gitConnection.tokenOrPassword") : t("gitConnection.privateKeyPassphraseOptional")} />}
      {kind !== "https" && <div className="col-span-2 flex items-center gap-2"><Input aria-label={t("gitConnection.hostFingerprint")} value={fingerprint} onChange={e => setFingerprint(e.target.value)} placeholder={t("gitConnection.fingerprintPlaceholder")} /><Button variant="outline" disabled={busy} onClick={() => void execute(async () => { setObserved((await gitSshHostInspect(path, remote, endpoint.direction)).fingerprint); })}>{t("gitConnection.inspectHost")}</Button></div>}
      <div className="col-span-2 flex gap-2"><Button disabled={busy} size="sm" onClick={() => void execute(async () => { await gitCredentialSave(path, { remote, direction: endpoint.direction, kind, username, private_key: key || null, fingerprint: fingerprint || null, secret: secret || null }); setSecret(""); setEditing(false); await reload(); message.success(t("gitConnection.credentialSaved")); })}>{t("gitConnection.saveCredential")}</Button>{endpoint.configured && <Button variant="outline" size="sm" disabled={busy} onClick={() => void execute(async () => { await gitCredentialRemove(path, remote, endpoint.direction); setSecret(""); setEditing(false); await reload(); message.success(t("gitConnection.credentialRemoved")); })}>{t("gitConnection.removeCredential")}</Button>}</div>
    </div>}
    <Dialog open={Boolean(observed)} onOpenChange={open => { if (!open) setObserved(""); }}><DialogContent><DialogHeader className="flex-col gap-0"><DialogTitle>{t("gitConnection.confirmFingerprint")}</DialogTitle><DialogDescription>{t("gitConnection.verifyFingerprint")}</DialogDescription></DialogHeader><code className="break-all px-6 text-sm">{observed}</code><DialogFooter><Button variant="outline" onClick={() => setObserved("")}>{t("common.cancel")}</Button><Button onClick={() => { setFingerprint(observed); setObserved(""); }}>{t("gitConnection.confirmFingerprint")}</Button></DialogFooter></DialogContent></Dialog>
  </div>;
}
