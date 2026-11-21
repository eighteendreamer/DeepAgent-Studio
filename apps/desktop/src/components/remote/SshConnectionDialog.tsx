import { ChevronDown, X } from "lucide-react";
import { useId, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { SshAdvancedOptions, SshHostKeyPolicy } from "../../api";
import { Button } from "../shadcn/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "../shadcn/collapsible";
import { Dialog, DialogCloseIcon, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "../shadcn/dialog";
import { Input } from "../shadcn/input";
import { Label } from "../shadcn/label";
import { SshAdvancedFields } from "./SshAdvancedFields";
import { canSaveSshConnection, SshAuthenticationFields, SshCertificateField } from "./SshAuthenticationFields";
import { SshConfigImporter, type SshConfigImportForm } from "./SshConfigImport";
import { SshHostTrustField } from "./SshHostTrustField";
import { SshJumpFields, sshJumpFromDto } from "./SshJumpFields";
import { SshProxyFields, sshProxyFromDto, type SshProxyForm } from "./SshProxyFields";
import { SshTimingFields, sshTimingFromDto, type SshTimingForm } from "./SshTimingFields";

export interface SshConnectionForm extends SshConfigImportForm {
  proxy: SshProxyForm;
  timing: SshTimingForm;
  advanced: SshAdvancedOptions;
  knownHostsPath: string;
  hostKeyPolicy: SshHostKeyPolicy;
}

export const emptySshConnectionForm: SshConnectionForm = {
  proxy: sshProxyFromDto(),
  jump: sshJumpFromDto(),
  timing: sshTimingFromDto(),
  advanced: { forward_agent: false, agent_provider: "auto", allow_legacy_algorithms: false, x11: null },
  authenticationFactors: [],
  name: "",
  host: "",
  port: "22",
  username: "",
  authType: "password",
  keyPath: "",
  keyContent: "",
  hasKeyContent: false,
  certificatePath: "",
  knownHostsPath: "",
  hostKeyPolicy: "strict",
  password: "",
};

export function SshDialog({ title, onClose, busy = false, children }: {
  title: string;
  onClose: () => void;
  busy?: boolean;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  const titleId = useId();
  return (
    <Dialog open onOpenChange={(open) => { if (!open && !busy) onClose(); }}>
      <DialogContent
        aria-labelledby={titleId}
        backdropClassName="bg-transparent"
        closeOnBackdrop={false}
        className="max-w-[460px] [&_input:focus]:border-text-secondary [&_input:focus]:ring-0 [&_textarea:focus]:border-text-secondary [&_textarea:focus]:ring-0"
      >
        <DialogHeader className="items-center px-6 pb-3 pt-4">
          <DialogTitle id={titleId} className="text-[17px]">{title}</DialogTitle>
          <DialogCloseIcon aria-label={t("settings.connections.cancel")} disabled={busy}>
            <X size={15} aria-hidden="true" />
          </DialogCloseIcon>
        </DialogHeader>
        {children}
      </DialogContent>
    </Dialog>
  );
}

interface EditorProps {
  value: SshConnectionForm;
  editing: boolean;
  onChange: (change: Partial<SshConnectionForm>) => void;
  onPickKeyFile: () => void;
  onPickCertificateFile: () => void;
  onSave: () => Promise<void>;
  onClose: () => void;
}

export function SshConnectionDialog({ value, editing, onChange, onPickKeyFile, onPickCertificateFile, onSave, onClose }: EditorProps) {
  const { t } = useTranslation();
  const id = useId();
  const [saving, setSaving] = useState(false);
  const label = (key: string) => t(`settings.connections.${key}`);
  const privateKey = value.authType === "file" || value.authType === "content";

  return (
    <SshDialog title={label(editing ? "editSsh" : "newSsh")} onClose={onClose} busy={saving}>
      <form className="flex min-h-0 flex-col" onSubmit={async (event) => {
        event.preventDefault();
        if (saving || !canSaveSshConnection(value)) return;
        setSaving(true);
        try {
          await onSave();
        } finally {
          setSaving(false);
        }
      }}>
        <div className="min-h-0 overflow-y-auto overscroll-contain px-6 pb-2 pt-1">
          <fieldset disabled={saving} className="min-w-0 space-y-3">
            <div className="space-y-1.5">
              <Label htmlFor={`${id}-name`}>{label("hostDisplayName")}</Label>
              <Input id={`${id}-name`} autoFocus required value={value.name} placeholder={label("hostDisplayNamePlaceholder")} onChange={(event) => onChange({ name: event.target.value })} />
            </div>
            <div className="grid grid-cols-[minmax(0,1fr)_5.5rem] gap-3">
              <div className="space-y-1.5">
                <Label htmlFor={`${id}-host`}>{label("hostAddress")}</Label>
                <Input id={`${id}-host`} required spellCheck={false} value={value.host} placeholder="server.example.com" onChange={(event) => onChange({ host: event.target.value })} />
              </div>
              <div className="space-y-1.5">
                <Label htmlFor={`${id}-port`}>{label("port")}</Label>
                <Input id={`${id}-port`} inputMode="numeric" placeholder="22" value={value.port} onChange={(event) => onChange({ port: event.target.value, importPortExplicit: true })} />
              </div>
            </div>
            <SshAuthenticationFields
              value={value}
              methodLeadingField={<div className="space-y-1.5">
                <Label htmlFor={`${id}-user`}>{label("username")}</Label>
                <Input id={`${id}-user`} required spellCheck={false} value={value.username} onChange={(event) => onChange({ username: event.target.value })} />
              </div>}
              showCertificate={false}
              onChange={(change) => onChange({ ...change, importAuthExplicit: true })}
              onPickKeyFile={onPickKeyFile}
              onPickCertificateFile={onPickCertificateFile}
            />
            <Collapsible>
              <CollapsibleTrigger render={<Button variant="ghost" className="group -ml-2 px-2" />}>
                <ChevronDown size={15} className="transition-transform group-data-[panel-open]:rotate-180" aria-hidden="true" />
                {label("advancedSettings")}
              </CollapsibleTrigger>
              <CollapsibleContent className="space-y-4 py-3">
                {privateKey && <SshCertificateField
                  value={value.certificatePath}
                  onChange={(certificatePath) => onChange({ certificatePath })}
                  onPick={onPickCertificateFile}
                />}
                <SshHostTrustField
                  id={`${id}-trust`}
                  host={value.host}
                  port={Number(value.port)}
                  value={value.knownHostsPath}
                  policy={value.hostKeyPolicy}
                  onPolicyChange={(hostKeyPolicy) => onChange({ hostKeyPolicy })}
                  onChange={(knownHostsPath) => onChange({ knownHostsPath })}
                />
                <SshProxyFields value={value.proxy} onChange={(proxy) => onChange({ proxy })} />
                <SshJumpFields value={value.jump} onChange={(jump) => onChange({ jump, importJumpExplicit: true })} />
                <SshTimingFields value={value.timing} onChange={(timing) => onChange({ timing })} />
                <SshAdvancedFields value={value.advanced} onChange={(advanced) => onChange({ advanced })} />
              </CollapsibleContent>
            </Collapsible>
          </fieldset>
        </div>
        <DialogFooter className="border-t border-border-theme px-6 py-3">
          <Button type="button" variant="outline" onClick={onClose} disabled={saving}>{label("cancel")}</Button>
          <Button type="submit" disabled={saving || !canSaveSshConnection(value)}>{label("save")}</Button>
        </DialogFooter>
      </form>
    </SshDialog>
  );
}

export function SshImportDialog({ onApply, onClose }: {
  onApply: (value: SshConnectionForm) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  return (
    <SshDialog title={t("settings.connections.configImport.title")} onClose={onClose}>
      <div className="min-h-0 overflow-y-auto px-6 pb-5">
        <SshConfigImporter value={emptySshConnectionForm} onApply={onApply} />
      </div>
    </SshDialog>
  );
}
