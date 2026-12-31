import { AlertTriangle, ChevronRight, Info, RefreshCw, ShieldCheck, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { matchesSshRoute, SshRouteLabel } from "./SshProxyFields";
import { useTranslation } from "react-i18next";
import {
  sshImportHostTrust, sshInspectHostTrust, sshListHostKeys, sshRevokeHostKey,
  sshPreviewKnownHostsImport, sshImportKnownHosts,
  type SshKnownHostsImportPreview, type SshKnownHostsImportResult,
  type SshConnection, type SshHostKeyRecord, type SshHostTrustInspection,
} from "../../api";
import { KnownHostsImportReport } from "./KnownHostsImportReport";
import { SshHostKeyRotationDialog } from "./SshHostKeyRotationDialog";
import { SshHostTrustAuditDialog } from "./SshHostTrustAuditDialog";
import { Button } from "../shadcn/button";
import { Checkbox } from "../shadcn/checkbox";
import { Label } from "../shadcn/label";
import {
  Dialog, DialogCloseIcon, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle,
} from "../shadcn/dialog";

interface Props {
  connection: SshConnection | null;
  onClose: () => void;
  onChanged: () => void;
}

export function SshHostTrustManager({ connection, onClose, onChanged }: Props) {
  if (!connection) return null;
  // A new endpoint/source gets a new owner; never show another host's first frame.
  const scope = JSON.stringify([connection.id, connection.host, connection.port, connection.known_hosts_path, connection.proxy?.mode, connection.proxy?.host, connection.proxy?.port, connection.jump?.host, connection.jump?.port, connection.jump?.username]);
  return <HostTrustPanel key={scope} connection={connection} onClose={onClose} onChanged={onChanged} />;
}

function HostTrustPanel({ connection, onClose, onChanged }: Props & { connection: SshConnection }) {
  const { t, i18n } = useTranslation();
  const [records, setRecords] = useState<SshHostKeyRecord[]>([]);
  const [preview, setPreview] = useState<SshHostTrustInspection | null>(null);
  const [filePreview, setFilePreview] = useState<SshKnownHostsImportPreview | null>(null);
  const [fileResult, setFileResult] = useState<SshKnownHostsImportResult | null>(null);
  const [acknowledged, setAcknowledged] = useState(false);
  const [revoking, setRevoking] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [surface, setSurface] = useState<"trust" | "rotation" | "audit">("trust");
  const generation = useRef(0);
  const pending = useRef(false);
  const label = (key: string) => t(`settings.connections.trustManager.${key}`);

  async function run(action: "load" | "preview" | "import" | "revoke" | "preview_file" | "import_file") {
    if (pending.current || (action === "import" && (!preview || !acknowledged)) || (action === "revoke" && !revoking) || (action === "import_file" && (!filePreview || !acknowledged || filePreview.importable === 0))) return;
    pending.current = true;
    const request = ++generation.current;
    setBusy(true);
    setError("");
    try {
      if (action === "preview_file") {
        const inspected = await sshPreviewKnownHostsImport(connection.id);
        if (request !== generation.current) return;
        if (inspected.connection_id !== connection.id || inspected.host !== connection.host || inspected.port !== connection.port || !matchesSshRoute(connection, inspected)) {
          throw new Error(t("settings.connections.trustAudit.unexpected"));
        }
        setFilePreview(inspected); setFileResult(null); setPreview(null); setRevoking(null); setAcknowledged(false);
      } else if (action === "import_file") {
        const result = await sshImportKnownHosts(connection.id, filePreview!);
        if (request !== generation.current) return;
        // Keep the committed receipt visible even if the subsequent list fails.
        setFileResult(result); setFilePreview(null); setAcknowledged(false); onChanged();
        const next = await sshListHostKeys(connection.id);
        if (request === generation.current) setRecords(next);
      } else
      if (action === "preview") {
        const inspected = await sshInspectHostTrust(connection.host, connection.port, connection.known_hosts_path, connection.id);
        if (request !== generation.current) return;
        if (inspected.host !== connection.host || inspected.port !== connection.port || !matchesSshRoute(connection, inspected)) {
          throw new Error(t("settings.connections.trustAudit.unexpected"));
        }
        setPreview(inspected);
        setFilePreview(null); setFileResult(null);
        setAcknowledged(false);
        setRevoking(null);
      } else {
        let next: SshHostKeyRecord[];
        if (action === "import") {
          next = await sshImportHostTrust(connection.id, preview!);
        } else if (action === "revoke") {
          await sshRevokeHostKey(connection.id, revoking!);
          next = await sshListHostKeys(connection.id);
        } else {
          next = await sshListHostKeys(connection.id);
        }
        if (request !== generation.current) return;
        setRecords(next);
        setPreview(null);
        setRevoking(null);
        setAcknowledged(false);
        if (action !== "load") onChanged();
      }
    } catch (failure) {
      if (request === generation.current) {
        setError(failure instanceof Error ? failure.message : String(failure));
        if (action === "import_file") { setFilePreview(null); setAcknowledged(false); }
      }
    } finally {
      if (request === generation.current) {
        pending.current = false;
        setBusy(false);
      }
    }
  }

  useEffect(() => {
    void run("load");
    return () => { generation.current++; pending.current = false; };
  }, []);

  const acknowledgementId = `ssh-trust-ack-${connection.id}`;
  const backToTrust = () => { setSurface("trust"); void run("load"); };
  if (surface === "rotation") return <SshHostKeyRotationDialog connection={connection} onCommitted={onChanged} onBack={backToTrust} />;
  if (surface === "audit") return <SshHostTrustAuditDialog connection={connection} onBack={backToTrust} />;
  return (
    <Dialog open onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogContent className="max-w-[586px] gap-5 p-6 max-sm:p-4" aria-label={label("title")}>
        <DialogHeader className="items-center p-0">
          <DialogTitle>{label("title")}</DialogTitle>
          <DialogCloseIcon aria-label={label("close")}><X size={16} aria-hidden /></DialogCloseIcon>
        </DialogHeader>
        <div className="min-h-0 space-y-5 overflow-y-auto text-[13px] leading-5">
          <div className="flex items-center gap-3">
            <span className="grid size-10 shrink-0 place-items-center rounded-[14px] bg-[color-mix(in_srgb,var(--theme-accent)_14%,transparent)] text-[color:var(--theme-accent)]">
              <ShieldCheck size={18} strokeWidth={1.8} aria-hidden />
            </span>
            <div className="min-w-0 flex-1">
              <div className="break-all text-sm font-medium">{connection.host}:{connection.port}</div>
              <DialogDescription className="m-0 break-all"><SshRouteLabel proxy={connection.proxy} jump={connection.jump} /></DialogDescription>
            </div>
            <Button size="icon" variant="ghost" aria-label={label("refresh")} disabled={busy} onClick={() => run("load")}><RefreshCw size={16} aria-hidden /></Button>
          </div>
          {busy && <p role="status" aria-live="polite">{label("busy")}</p>}
          {error && <p role="alert" className="break-all rounded-lg bg-red-50 p-3 text-red-600">{error}</p>}
          {!busy && records.length === 0 && <p className="flex gap-2 rounded-[14px] bg-[color-mix(in_srgb,var(--theme-accent)_14%,transparent)] px-3 py-2.5"><Info size={16} className="mt-0.5 shrink-0" aria-hidden />{label("empty")}</p>}
          {records.map((record) => (
            <section key={record.fingerprint} className="space-y-1.5 rounded-xl border border-border-theme p-3">
              <div className="flex items-center justify-between gap-3">
                <span>{record.algorithm} · {label(record.revoked ? "revoked" : "trusted")}</span>
                <Button size="sm" variant="ghost" disabled={busy || record.revoked} onClick={() => { setRevoking(record.fingerprint); setPreview(null); setFilePreview(null); setError(""); }}>{label("revoke")}</Button>
              </div>
              <p className="break-all font-mono">{record.fingerprint}</p>
              <p className="break-all text-text-secondary">{record.source}</p>
              <p className="text-text-secondary">{new Date(record.trusted_at_ms).toLocaleString(i18n.language)}</p>
              <p className="text-text-secondary">{label("lastUsed")} {record.last_used_at_ms == null ? label("usageUnknown") : new Date(record.last_used_at_ms).toLocaleString(i18n.language)}</p>
            </section>
          ))}
          {preview && (
            <section className="space-y-3 rounded-xl border border-border-theme p-3">
              <h3 className="font-medium">{label("review")}</h3>
              <p className="break-all text-text-secondary">{preview.host}:{preview.port} · {preview.known_hosts_path}</p>
              {preview.keys.map((key) => <p key={`${key.line_number}:${key.fingerprint}`} className="break-all font-mono">{key.algorithm} · {key.fingerprint}</p>)}
              <div className="flex items-start gap-2">
                <Checkbox id={acknowledgementId} checked={acknowledged} disabled={busy} onCheckedChange={(value) => setAcknowledged(value === true)} />
                <Label htmlFor={acknowledgementId} className="text-[12px] leading-5">{label("acknowledge")}</Label>
              </div>
              <div className="flex flex-wrap gap-2">
                <Button size="sm" disabled={busy || !acknowledged} onClick={() => run("import")}>{label("confirmImport")}</Button>
                <Button size="sm" variant="outline" disabled={busy} onClick={() => { setPreview(null); setAcknowledged(false); }}>{label("cancel")}</Button>
              </div>
            </section>
          )}
          {filePreview && <section className="space-y-3 rounded-xl border border-border-theme p-3">
            <h3 className="font-medium">{label("fileReport")}</h3>
            <p className="text-text-secondary">{label("fileWarning")}</p>
            <KnownHostsImportReport key={filePreview.source_sha256} preview={filePreview} />
            <div className="flex items-start gap-2">
              <Checkbox id={acknowledgementId} checked={acknowledged} disabled={busy || filePreview.importable === 0} onCheckedChange={(value) => setAcknowledged(value === true)} />
              <Label htmlFor={acknowledgementId} className="text-[12px] leading-5">{label("acknowledgeFile")}</Label>
            </div>
            <div className="flex flex-wrap gap-2">
              <Button size="sm" disabled={busy || !acknowledged || filePreview.importable === 0} onClick={() => run("import_file")}>{label("confirmFileImport")}</Button>
              <Button size="sm" variant="outline" disabled={busy} onClick={() => { setFilePreview(null); setAcknowledged(false); }}>{label("cancel")}</Button>
            </div>
          </section>}
          {fileResult && <section className="space-y-3 rounded-xl border border-border-theme p-3">
            <p>{label("fileCommitted")}</p>
            <KnownHostsImportReport preview={fileResult.preview} imported={fileResult.imported} />
            {fileResult.disconnect_failed_ids.length > 0 && <p role="alert">{label("cleanupFailed")} {fileResult.disconnect_failed_ids.join(", ")}</p>}
          </section>}
          {revoking && (
            <section className="space-y-3 rounded-xl border border-red-200 bg-red-50 p-3">
              <p>{label("revokeWarning")}</p><p className="break-all font-mono">{revoking}</p>
              <div className="flex gap-2">
                <Button size="sm" variant="destructive" disabled={busy} onClick={() => run("revoke")}>{label("confirmRevoke")}</Button>
                <Button size="sm" variant="outline" disabled={busy} onClick={() => setRevoking(null)}>{label("cancel")}</Button>
              </div>
            </section>
          )}
          <div className="divide-y divide-border-theme">
            {([
              ["rotation", () => setSurface("rotation")],
              ["audit", () => setSurface("audit")],
              ["preview", () => run("preview")],
              ["previewFile", () => run("preview_file")],
            ] as const).map(([key, onClick]) => (
              <div key={key} className="py-1">
                <Button variant="ghost" disabled={busy} onClick={onClick} className="h-auto min-h-[42px] w-full justify-between px-2 text-left">
                  {label(key)}<ChevronRight size={16} className="shrink-0 text-text-secondary" aria-hidden />
                </Button>
              </div>
            ))}
          </div>
          <p className="flex gap-2 rounded-[14px] bg-amber-500/15 p-3 text-amber-800 dark:text-amber-300">
            <AlertTriangle size={16} aria-hidden className="mt-0.5 shrink-0" />{label("sessionWarning")}
          </p>
        </div>
        <DialogFooter className="p-0"><Button variant="secondary" onClick={onClose}>{label("close")}</Button></DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
