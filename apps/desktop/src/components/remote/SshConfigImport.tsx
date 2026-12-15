import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { pickSshIdentityFile, sshPreviewConfigImport, type SshConfigImportedConnection, type SshConfigImportedEndpoint, type SshConfigOverrides } from "../../api";
import type { SshAuthenticationFactorForm, SshFormAuthType } from "./SshAuthenticationFields";
import type { SshJumpForm } from "./SshJumpFields";
import { Button } from "../shadcn/arc/button";
import { Input } from "../shadcn/arc/input";
import { DialogFooter } from "../shadcn/dialog";
import { Label } from "../shadcn/label";
import { useSlidingIndicator, SlidingPill } from "../ui/SlidingPill";
import styles from "./SshConnectionDialog.module.css";

export interface SshConfigImportForm {
  name: string;
  host: string;
  port: string;
  username: string;
  authType: SshFormAuthType;
  agentFingerprint?: string;
  keyPath: string;
  keyContent: string;
  hasKeyContent: boolean;
  certificatePath: string;
  password: string;
  hasPassword?: boolean;
  hasPassphrase?: boolean;
  clearPassphrase?: boolean;
  authenticationFactors: SshAuthenticationFactorForm[];
  jump: SshJumpForm;
  importPortExplicit?: boolean;
  importAuthExplicit?: boolean;
  importJumpExplicit?: boolean;
}

export function sshConfigOverridesFromForm(form: SshConfigImportForm): SshConfigOverrides {
  const explicitPort = form.importPortExplicit || form.port !== "22";
  const port = Number(form.port);
  if (explicitPort && (!/^\d+$/.test(form.port.trim()) || !Number.isInteger(port) || port < 1 || port > 65535)) {
    throw new Error("SSH port must be an integer between 1 and 65535.");
  }
  return {
    host: form.host.trim() || undefined,
    username: form.username.trim() || undefined,
    port: explicitPort ? port : undefined,
    identity_files: form.importAuthExplicit ? [] : undefined,
    proxy_jump: form.importJumpExplicit ? "none" : undefined,
  };
}

type Authentication = Pick<SshConfigImportForm, "authType" | "keyPath" | "keyContent" | "hasKeyContent" | "certificatePath" | "password" | "authenticationFactors" | "agentFingerprint">;

function importedAuthentication(endpoint: SshConfigImportedEndpoint): Authentication {
  const paths = endpoint.identity_files;
  return {
    authType: paths.length > 1 ? "chain" : paths.length === 1 ? "file" : endpoint.default_identities ? "auto_public_key" : "agent",
    agentFingerprint: "", keyPath: paths.length === 1 ? paths[0] : "",
    keyContent: "", hasKeyContent: false, certificatePath: "", password: "",
    authenticationFactors: paths.length > 1 ? paths.map((keyPath) => ({
      authType: "file", keyPath, keyContent: "", hasKeyContent: false, certificatePath: "", password: "",
    })) : [],
  };
}

function clearImportedSecrets<T extends Authentication>(value: T): T {
  return {
    ...value, password: "", hasPassword: false, hasPassphrase: false, clearPassphrase: false,
    keyContent: "", hasKeyContent: false, certificatePath: "",
    authenticationFactors: value.authenticationFactors.map((factor) => ({
      ...factor, id: undefined, password: "", hasPassword: false, hasPassphrase: false,
      clearPassphrase: false, keyContent: "", hasKeyContent: false, certificatePath: "",
    })),
  };
}

export function applySshConfigImport<T extends SshConfigImportForm>(form: T, connection: SshConfigImportedConnection): T {
  const target = connection.target;
  const sameTarget = form.host === target.host && Number(form.port) === target.port && form.username === target.username;
  const jump = form.importJumpExplicit ? form.jump : connection.jump ? {
    ...form.jump, ...importedAuthentication(connection.jump), enabled: true,
    host: connection.jump.host, port: String(connection.jump.port), username: connection.jump.username,
    hasPassword: false, hasPassphrase: false, clearPassphrase: false,
  } : { ...form.jump, enabled: false };
  const sameRoute = form.jump.enabled === jump.enabled && (!jump.enabled || (
    form.jump.host === jump.host && form.jump.port === jump.port && form.jump.username === jump.username
  ));
  const authentication = form.importAuthExplicit ? form : importedAuthentication(target);
  return {
    ...form,
    ...(sameTarget && sameRoute ? authentication : clearImportedSecrets(authentication)),
    name: form.name || connection.alias, host: target.host, port: String(target.port), username: target.username,
    jump, importPortExplicit: true,
  };
}

export function SshConfigImporter<T extends SshConfigImportForm>({ value, onApply, onClose }: {
  value: T;
  onApply: (value: T) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const label = (key: string) => t(`settings.connections.configImport.${key}`);
  const id = useId();
  const [path, setPath] = useState("");
  const [alias, setAlias] = useState("");
  const [aliases, setAliases] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [report, setReport] = useState<{ key: string; connection: SshConfigImportedConnection } | null>(null);
  const revision = useRef(0);
  const key = JSON.stringify(value);
  const latestKey = useRef(key);
  latestKey.current = key;
  useEffect(() => () => { revision.current += 1; }, []);
  const { containerRef, containerProps, indicatorStyle } = useSlidingIndicator({
    hoverSelector: "[data-ssh-alias]",
    activeSelector: `[data-index="${aliases.indexOf(alias)}"]`,
    followFocus: true,
  });

  const invalidate = () => {
    revision.current += 1;
    setBusy(false);
    setError("");
    setReport(null);
  };
  const preview = async (name = alias.trim(), browse = false) => {
    const request = ++revision.current;
    const isCurrent = () => request === revision.current && key === latestKey.current;
    setBusy(true);
    setError("");
    try {
      let source = path.trim();
      if (browse) {
        const selected = await pickSshIdentityFile("config");
        if (!selected || !isCurrent()) return;
        source = selected;
        setPath(source);
        setAliases([]);
      }
      setReport(null);
      setAlias(name);
      const overrides = sshConfigOverridesFromForm(value);
      let result = await sshPreviewConfigImport(source || undefined, name || undefined, overrides);
      if (!isCurrent()) return;
      setAliases(result.aliases);
      // A list-only request also makes the other hosts available if the first one fails.
      if (!name && !result.connection && result.aliases.length) {
        const first = result.aliases[0];
        setAlias(first);
        result = await sshPreviewConfigImport(source || undefined, first, overrides);
        if (!isCurrent()) return;
        setAliases(result.aliases);
      }
      if (result.connection) setReport({ key, connection: result.connection });
      else setError(label("noAliases"));
    } catch (error) {
      if (isCurrent()) setError(String(error));
    } finally {
      if (request === revision.current) setBusy(false);
    }
  };
  const candidate = report?.key === key ? applySshConfigImport(value, report.connection) : undefined;
  const renderedRevision = revision.current;
  const authLabel = (authType: SshFormAuthType) => authType === "openssh_agent" ? "OpenSSH Agent" : authType === "pageant" ? "Pageant" :
    t(`settings.connections.${authType === "auto_public_key" ? "agent.autoPublicKey" : authType === "agent" ? "agent.auto"
      : authType === "file" ? "identityFile" : authType === "content" ? "privateKeyContent" : authType === "chain" ? "authenticationChain" : "password"}`);
  return <>
    <div className={styles.importBody}>
      <div className={styles.importFields} onKeyDown={event => {
        if (event.key === "Enter" && !event.nativeEvent.isComposing && event.target instanceof HTMLInputElement) {
          event.preventDefault();
          if (!busy) void preview();
        }
      }}>
        <Label htmlFor={`${id}-alias`}>{label("alias")}</Label>
        <Input id={`${id}-alias`} value={alias} placeholder={label("automatic")}
          onChange={event => { invalidate(); setAlias(event.target.value); }} />
        <Label htmlFor={`${id}-path`}>{label("path")}</Label>
        <Input id={`${id}-path`} value={path} title={path} placeholder="~/.ssh/config"
          onChange={event => {
            invalidate();
            setPath(event.target.value);
            if (aliases.includes(alias)) setAlias("");
            setAliases([]);
          }} />
        <Button variant="secondary" disabled={busy} onClick={() => void preview(aliases.includes(alias) ? "" : alias.trim(), true)}>
          {label("browse")}
        </Button>
      </div>
      {(aliases.length > 0 || candidate || error) && <div className={styles.importResults}>
        {aliases.length > 0 && <nav className={styles.navigation} aria-label={label("chooseAlias")}>
          <h3>{label("chooseAlias")} <span>{aliases.length}</span></h3>
          <div className={styles.navList} ref={containerRef} {...containerProps}>
            {aliases.map((name, index) => <Button key={name} variant="ghost" size="sm" className={styles.navButton}
              data-ssh-alias={name} data-index={index} title={name} aria-current={name === alias ? "true" : undefined}
              onClick={() => void preview(name)}>
              <span className={styles.aliasName}>{name}</span>
            </Button>)}
            <SlidingPill style={indicatorStyle} className="bg-sidebar-highlight" />
          </div>
        </nav>}
        <div className={styles.scroll} aria-live="polite" aria-busy={busy}>
          {error && <p role="alert" className="text-destructive">{error}</p>}
          {candidate && <>
            <h3>{label("effective")}</h3>
            <dl className={styles.importDetails}>
              <div><dt>{t("settings.connections.hostname")}</dt><dd>{candidate.host}</dd></div>
              <div><dt>{t("settings.connections.sshPort")}</dt><dd>{candidate.port}</dd></div>
              <div><dt>{t("settings.connections.username")}</dt><dd>{candidate.username}</dd></div>
              <div><dt>{label("authentication")}</dt><dd>{authLabel(candidate.authType)}</dd></div>
              <div><dt>IdentityFile</dt><dd>{candidate.authType === "file" ? candidate.keyPath : candidate.authType === "chain" ? candidate.authenticationFactors.filter(factor => factor.authType === "file").map(factor => factor.keyPath).join(" · ") : "—"}</dd></div>
              <div><dt>ProxyJump</dt><dd>{candidate.jump.enabled ? <>{candidate.jump.username}@{candidate.jump.host}:{candidate.jump.port}
                <br />{authLabel(candidate.jump.authType)} {candidate.jump.authType === "chain" ? candidate.jump.authenticationFactors.map(factor => factor.keyPath).join(" · ") : candidate.jump.keyPath}</> : "—"}</dd></div>
            </dl>
          </>}
        </div>
      </div>}
    </div>
    <DialogFooter className={styles.footer}>
      <Button variant="ghost" onClick={onClose}>{t("settings.connections.cancel")}</Button>
      {candidate ? <Button disabled={busy} onClick={() => {
        if (renderedRevision === revision.current && report?.key === latestKey.current) onApply(candidate);
      }}>{label("apply")}</Button> :
        <Button disabled={busy} onClick={() => void preview()}>{label(busy ? "loading" : "preview")}</Button>}
    </DialogFooter>
  </>;
}
