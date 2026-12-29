import styles from "./SshConnectionDialog.module.css";
import { CircleHelp } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { sshAddAgentIdentity, sshPreviewAgentIdentity, sshProbeX11, type SshAdvancedOptions, type SshAgentIdentity, type SshAgentProvider } from "../../api";
import { Button } from "../shadcn/arc/button";
import { Switch } from "../shadcn/arc/switch";
import { Checkbox } from "../shadcn/checkbox";
import { PasswordField } from "./SshPasswordField";
import { SshFileInput } from "./SshFileInput";
import { HoverInfo } from "../ui/HoverInfo";
import { Input } from "../shadcn/arc/input";
import { Label } from "../shadcn/label";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "../shadcn/select";

export const defaultSshAdvanced: SshAdvancedOptions = { forward_agent: false, agent_provider: "auto", allow_legacy_algorithms: false, x11: null };

export function SshAdvancedFields({ section, value, onChange }: { section: "advanced" | "forwarding"; value?: SshAdvancedOptions; onChange: (value: SshAdvancedOptions) => void }) {
  const { t } = useTranslation();
  const id = useId();
  const current = value ?? defaultSshAdvanced;
  const probeRevision = useRef(0);
  const [probe, setProbe] = useState<string>("");
  const [probing, setProbing] = useState(false);
  const update = (change: Partial<SshAdvancedOptions>) => { ++probeRevision.current; setProbe(""); onChange({ ...current, ...change }); };
  const label = (key: string) => t(`settings.connections.advanced.${key}`);
  useEffect(() => { ++probeRevision.current; setProbe(""); }, [current.x11?.display, current.x11?.xauthority_path]);
  useEffect(() => () => { ++probeRevision.current; }, []);
  const help = (key: string) => <HoverInfo content={label(key)}>
    <Button variant="ghost" size="sm" aria-label={label(key)} className="!min-h-6 !px-1">
      <CircleHelp size={14} aria-hidden="true" />
    </Button>
  </HoverInfo>;
  if (section === "advanced") return <div className="flex items-center justify-between gap-2" data-ssh-advanced="true">
    <div className="flex items-center gap-1"><Label htmlFor={`${id}-legacy`}>{label("legacy")}</Label>{help("legacyHint")}</div>
    <Switch id={`${id}-legacy`} checked={current.allow_legacy_algorithms}
      onCheckedChange={allow_legacy_algorithms => update({ allow_legacy_algorithms })} />
  </div>;

  return <div className="space-y-2.5">
    <div className="flex items-center justify-between gap-2">
      <div className="flex items-center gap-1"><Label htmlFor={`${id}-agent`}>{label("forwardAgent")}</Label>{help("forwardAgentHint")}</div>
      <Switch id={`${id}-agent`} checked={current.forward_agent}
        onCheckedChange={forward_agent => update({ forward_agent })} />
    </div>
    {current.forward_agent && <AgentProviderSelect id={`${id}-provider`} provider={current.agent_provider}
      onChange={agent_provider => update({ agent_provider })} />}
    <div className="flex items-center justify-between gap-2 border-t border-border-theme pt-2">
      <Label htmlFor={`${id}-x11`}>{label("x11")}</Label>
      <Switch id={`${id}-x11`} checked={current.x11 != null}
        onCheckedChange={checked => update({ x11: checked ? { display: "127.0.0.1:0", xauthority_path: null } : null })} />
    </div>
    {current.x11 && <div className="space-y-2.5">
      <Input label={label("display")} value={current.x11.display}
        onChange={event => update({ x11: { ...current.x11!, display: event.target.value } })} />
      <div className="space-y-1">
        <Label htmlFor={`${id}-authority`}>{label("authority")}</Label>
        <SshFileInput id={`${id}-authority`} kind="xauthority" value={current.x11.xauthority_path ?? ""} placeholder={label("authority")}
          onChange={path => update({ x11: { ...current.x11!, xauthority_path: path || null } })} />
      </div>
      <Button type="button" variant="secondary" disabled={probing} onClick={async () => {
        setProbing(true); setProbe(""); const options = current.x11!; const round = ++probeRevision.current;
        try { const result = await sshProbeX11(options); if (round === probeRevision.current) setProbe(result.available ? label("available") : result.reason ?? label("unavailable")); }
        catch (error) { if (round === probeRevision.current) setProbe(String(error)); } finally { setProbing(false); }
      }}>{label("probe")}</Button>
      <div className="text-xs break-all" role="status">{probe}</div>
    </div>}
  </div>;
}

function AgentProviderSelect({ id, provider, onChange }: {
  id: string; provider: SshAgentProvider; onChange: (value: SshAgentProvider) => void;
}) {
  const { t } = useTranslation();
  return <div className="space-y-1">
    <Label htmlFor={id}>{t("settings.connections.agent.provider")}</Label>
    <Select value={provider} onValueChange={next => {
      if (next === "auto" || next === "open_ssh" || next === "pageant") onChange(next);
    }}>
      <SelectTrigger id={id}><SelectValue /></SelectTrigger>
      <SelectContent>
        <SelectItem value="auto">{t("settings.connections.agent.auto")}</SelectItem>
        <SelectItem value="open_ssh">OpenSSH</SelectItem>
        <SelectItem value="pageant">Pageant</SelectItem>
      </SelectContent>
    </Select>
  </div>;
}

export function AgentIdentityManager() {
  const [provider, setProvider] = useState<SshAgentProvider>("auto");
  const id = useId();
  return <div className="space-y-2.5">
    <AgentProviderSelect id={id} provider={provider} onChange={setProvider} />
    <AgentIdentityForm key={provider} provider={provider} />
  </div>;
}

function AgentIdentityForm({ provider }: { provider: SshAgentProvider }) {
  const { t } = useTranslation(); const id = useId();
  const label = (key: string) => t(`settings.connections.advanced.${key}`);
  const [path, setPath] = useState(""); const [passphrase, setPassphrase] = useState("");
  const [lifetime, setLifetime] = useState("3600"); const [identity, setIdentity] = useState<SshAgentIdentity | null>(null);
  const [authorized, setAuthorized] = useState(false); const [busy, setBusy] = useState(false); const [status, setStatus] = useState("");
  const reset = () => { setIdentity(null); setAuthorized(false); setStatus(""); };
  useEffect(() => { reset(); setPassphrase(""); }, [provider]);
  const request = () => ({ provider, key_path: path, key_content: null, passphrase: passphrase || null,
    lifetime_secs: Number(lifetime), expected_fingerprint: identity?.fingerprint ?? "", authorized });
  const validLifetime = /^\d+$/.test(lifetime) && Number(lifetime) >= 1 && Number(lifetime) <= 86400;
  return <div className="space-y-2 border-t border-border-theme pt-3">
    <div className="text-sm font-medium">{label("addTitle")}</div>
    <div className="space-y-1">
      <Label htmlFor={`${id}-key`}>{label("key")}</Label>
      <SshFileInput id={`${id}-key`} kind="identity" disabled={busy} value={path} placeholder={label("key")}
        onChange={next => { reset(); setPath(next); setPassphrase(""); }} />
    </div>
    <div className="grid grid-cols-2 gap-3">
      <PasswordField label={label("passphrase")} placeholder={t("settings.connections.editor.passphrasePlaceholder")} disabled={busy} autoComplete="new-password" value={passphrase}
        onChange={event => { reset(); setPassphrase(event.target.value); }} />
      <Input label={label("lifetime")} disabled={busy} type="number" min={1} max={86400} value={lifetime}
        onChange={event => { setAuthorized(false); setLifetime(event.target.value); }} />
    </div>
    <Button type="button" variant="secondary" size="sm" className={styles.outlineAction} disabled={busy || !path.trim() || !validLifetime} onClick={async () => {
      setBusy(true); setStatus(""); setAuthorized(false);
      try { setIdentity(await sshPreviewAgentIdentity(request())); } catch (error) { setIdentity(null); setStatus(String(error)); } finally { setBusy(false); }
    }}>{label("preview")}</Button>
    {identity && <><div className="font-mono text-xs break-all">{identity.algorithm} {identity.fingerprint}</div>
      <div className="flex items-center gap-2"><Checkbox id={`${id}-confirm`} disabled={busy} checked={authorized} onCheckedChange={checked => setAuthorized(checked === true)} />
        <Label htmlFor={`${id}-confirm`}>{label("authorize")}</Label></div>
      <Button type="button" disabled={busy || !authorized || !validLifetime} onClick={async () => {
        setBusy(true); setStatus("");
        try { const result = await sshAddAgentIdentity(request()); setStatus(result.already_present ? label("alreadyPresent") : label("added")); }
        catch (error) { setStatus(String(error)); } finally { setBusy(false); setPassphrase(""); setAuthorized(false); setIdentity(null); }
      }}>{label("add")}</Button></>}
    {status && <div className="text-xs break-all" role="status">{status}</div>}
  </div>;
}
