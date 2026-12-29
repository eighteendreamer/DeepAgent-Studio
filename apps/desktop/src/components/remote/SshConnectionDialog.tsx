import { HoverInfo } from "../ui/HoverInfo";
import { ArrowRightLeft, ArrowUpRight, BookKey, KeyRound, Network, Server, ShieldCheck, SlidersHorizontal, Timer } from "lucide-react";
import { useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { SshConnectionForm } from "./SshConnectionForm";
import { Button } from "../shadcn/arc/button";
import { DialogFooter } from "../shadcn/dialog";
import { Input } from "../shadcn/arc/input";
import { SlidingPill, useSlidingIndicator } from "../ui/SlidingPill";
import styles from "./SshConnectionDialog.module.css";
import { AgentIdentityManager, SshAdvancedFields } from "./SshAdvancedFields";
import { authenticationFactorRequests, canSaveSshConnection, SshAuthenticationFields } from "./SshAuthenticationFields";
import { SshDialog } from "./SshDialog";
import { SshHostTrustField } from "./SshHostTrustField";
import { SshJumpFields, sshJumpRequest } from "./SshJumpFields";
import { SshProxyFields, sshProxyRequest } from "./SshProxyFields";
import { SshTimingFields } from "./SshTimingFields";

const sections = [
  { id: "general", icon: Server },
  { id: "authentication", icon: KeyRound },
  { id: "identities", icon: BookKey },
  { id: "network", icon: Network },
  { id: "security", icon: ShieldCheck },
  { id: "timing", icon: Timer },
  { id: "forwarding", icon: ArrowRightLeft },
  { id: "advanced", icon: SlidersHorizontal },
] as const;
type Section = typeof sections[number]["id"];

// Import overrides and credential presence flags can change even when the
// user restores every field. Only compare settings that affect the connection.
function editableSettings(form: SshConnectionForm) {
  const { authType, advanced } = form;
  const privateKey = authType === "file" || authType === "content";
  return {
    name: form.name.trim() || form.host.trim(),
    host: form.host,
    port: form.port.trim() || "22",
    username: form.username,
    authType,
    password: authType === "password" || privateKey ? form.password : undefined,
    keyPath: authType === "file" ? form.keyPath : undefined,
    keyContent: authType === "content" ? form.keyContent : undefined,
    certificatePath: privateKey ? form.certificatePath : undefined,
    agentFingerprint: form.agentFingerprint ?? "",
    authenticationFactors: authType === "chain" ? authenticationFactorRequests(form.authenticationFactors) : undefined,
    knownHostsPath: form.knownHostsPath,
    hostKeyPolicy: form.hostKeyPolicy,
    proxy: sshProxyRequest(form.proxy),
    jump: sshJumpRequest(form.jump),
    timing: form.timing,
    advanced,
  };
}

interface EditorProps {
  value: SshConnectionForm;
  editing: boolean;
  onChange: (change: Partial<SshConnectionForm>) => void;
  onSave: (connect: boolean) => Promise<void>;
  onClose: () => void;
}

export function SshConnectionDialog({ value, editing, onChange, onSave, onClose }: EditorProps) {
  const { t } = useTranslation();
  const id = useId();
  const [section, setSection] = useState<Section>("general");
  const { containerRef, containerProps, indicatorStyle } = useSlidingIndicator({
    hoverSelector: "[data-ssh-section]",
    activeSelector: `[data-ssh-section="${section}"]`,
  });
  const [saving, setSaving] = useState(false);
  const [discarding, setDiscarding] = useState(false);
  const initial = useRef(value);
  const scroll = useRef<HTMLDivElement>(null);
  const label = (key: string) => t(`settings.connections.${key}`);
  const port = value.port.trim();
  const validPort = port === "" || (/^\d+$/.test(port) && Number(port) >= 1 && Number(port) <= 65535);
  const displayHost = value.host.trim();
  const displayPort = port && Number(port) !== 22 ? `:${port}` : "";
  const preview = displayHost && `${value.username.trim() ? `${value.username.trim()}@` : ""}${displayPort && displayHost.includes(":") && !displayHost.startsWith("[") ? `[${displayHost}]` : displayHost}${displayPort}`;
  const canSave = validPort && canSaveSshConnection(value);

  const goTo = (next: Section) => {
    setSection(next);
    if (scroll.current) scroll.current.scrollTop = 0;
  };
  const close = () => {
    if (saving) return;
    if (discarding) setDiscarding(false);
    else if (JSON.stringify(editableSettings(initial.current)) !== JSON.stringify(editableSettings(value))) setDiscarding(true);
    else onClose();
  };
  const submit = async (connect: boolean) => {
    if (saving || discarding || !canSave) return;
    setSaving(true);
    try {
      await onSave(connect);
    } finally {
      setSaving(false);
    }
  };
  const authentication = <SshAuthenticationFields value={value} showCertificate={section === "authentication"}
    onChange={(change) => onChange({ ...change, importAuthExplicit: true })} />;

  return (
    <SshDialog title={label(editing ? "editSsh" : "newSsh")} onClose={close} busy={saving} editor>
      <form className="flex min-h-0 flex-1 flex-col" noValidate onSubmit={(event) => {
        event.preventDefault();
        void submit(false);
      }}>
        <div className={styles.shell}>
          <nav aria-label={label("editor.navigation")} className={styles.navigation}>
            <div ref={containerRef} {...containerProps} className={styles.navList}>
              {sections.map(({ id: key, icon: Icon }) => (
                <Button key={key} data-ssh-section={key} size="sm" variant="ghost"
                  aria-current={section === key ? "page" : undefined}
                  aria-controls={`${id}-section`} disabled={saving || discarding}
                  className={styles.navButton} onClick={() => goTo(key)}>
                  <Icon size={16} className="text-text-secondary" aria-hidden="true" />{label(`editor.sections.${key}`)}
                </Button>
              ))}
              <SlidingPill style={indicatorStyle} className="left-0 right-0 rounded-xl bg-ui-tint-strong max-[670px]:hidden" />
            </div>
          </nav>
          <div className={styles.scroll} ref={scroll} id={`${id}-section`}>
            <fieldset disabled={saving || discarding} className="min-w-0 space-y-7">
              {section === "general" && <>
                <section className={styles.card} aria-labelledby={`${id}-target`}>
                  <div className={styles.cardHeader}>
                    <h3 id={`${id}-target`}><Server size={15} aria-hidden="true" />{label("editor.target")}</h3>
                    {preview && <HoverInfo content={preview}><span className={styles.endpoint}>{preview}</span></HoverInfo>}
                  </div>
                  <div className="grid grid-cols-[minmax(0,1fr)_4.25rem] gap-3 min-[500px]:grid-cols-[minmax(0,1fr)_6rem]">
                    <Input id={`${id}-host`} label={label("hostAddress")} autoFocus required spellCheck={false} autoComplete="off"
                      value={value.host} placeholder="server.example.com" onChange={(event) => onChange({ host: event.target.value })} />
                    <Input label={label("port")} inputMode="numeric" placeholder="22" value={value.port}
                      error={!validPort ? label("editor.invalidPort") : undefined}
                      onChange={(event) => onChange({ port: event.target.value, importPortExplicit: true })} />
                  </div>
                  <div className="grid grid-cols-2 gap-3">
                    <Input label={label("username")} required spellCheck={false} autoComplete="off" placeholder="deploy"
                      value={value.username} onChange={(event) => onChange({ username: event.target.value })} />
                    <Input label={<>{label("editor.name")} <span className={styles.optional}>{label("optional")}</span></>}
                      value={value.name} placeholder={displayHost || label("editor.namePlaceholder")}
                      onChange={(event) => onChange({ name: event.target.value })} />
                  </div>
                </section>
                <section className={styles.card} aria-labelledby={`${id}-auth`}>
                  <div className={styles.cardHeader}>
                    <h3 id={`${id}-auth`}><ShieldCheck size={15} aria-hidden="true" />{label("agent.authentication")}</h3>
                    <Button variant="ghost" size="sm" className={styles.inlineAction}
                      onClick={() => goTo("authentication")}><SlidersHorizontal size={13} aria-hidden="true" />{label("editor.authOptions")}</Button>
                  </div>
                  {authentication}
                </section>
              </>}
              {section !== "general" && <section className={styles.card} aria-labelledby={`${id}-details`}>
                <div className={styles.cardHeader}>
                  <h3 id={`${id}-details`}>{label(`editor.sections.${section}`)}</h3>
                </div>
                {section === "authentication" && authentication}
                {section === "network" && <>
                  <SshProxyFields value={value.proxy} onChange={(proxy) => onChange({ proxy })} />
                  <SshJumpFields value={value.jump} onChange={(jump) => onChange({ jump, importJumpExplicit: true })} />
                </>}
                {section === "security" && <SshHostTrustField
                  id={`${id}-trust`}
                  host={value.host}
                  port={Number(value.port)}
                  value={value.knownHostsPath}
                  policy={value.hostKeyPolicy}
                  onPolicyChange={(hostKeyPolicy) => onChange({ hostKeyPolicy })}
                  onChange={(knownHostsPath) => onChange({ knownHostsPath })}
                />}
                {section === "timing" && <SshTimingFields value={value.timing} onChange={(timing) => onChange({ timing })} />}
                {(section === "forwarding" || section === "advanced") && <SshAdvancedFields section={section}
                  value={value.advanced} onChange={(advanced) => onChange({ advanced })} />}
                {section === "identities" && <AgentIdentityManager />}
              </section>}
            </fieldset>
          </div>
        </div>
        <DialogFooter className={styles.footer}>
          {discarding ? <>
            <span className="mr-auto text-xs" role="alert">{label("editor.discardPrompt")}</span>
            <Button variant="ghost" size="sm" autoFocus onClick={() => setDiscarding(false)}>{label("editor.keepEditing")}</Button>
            <Button variant="danger" size="sm" onClick={onClose}>{label("editor.discard")}</Button>
          </> : <>
            <Button variant="ghost" size="sm" disabled={saving} onClick={close}>{label("cancel")}</Button>
            <Button variant={editing ? "primary" : "secondary"} size="sm" type="submit" className={editing ? undefined : styles.outlineAction}
              disabled={saving || !canSave}>{label(editing ? "editor.saveChanges" : "save")}</Button>
            {!editing && <Button size="sm" onClick={() => void submit(true)} disabled={saving || !canSave}>
              <ArrowUpRight size={16} aria-hidden="true" />{label("editor.saveConnect")}
            </Button>}
          </>}
        </DialogFooter>
      </form>
    </SshDialog>
  );
}
