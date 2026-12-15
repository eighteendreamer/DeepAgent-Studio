import { Loader2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { deferredPage } from "../DeferredPage";
import { SshDialog } from "./SshDialog";

function PendingDialog({ titleKey, onClose }: { titleKey: string; onClose: () => void }) {
  const { t } = useTranslation();
  return <SshDialog title={t(titleKey)} onClose={onClose}>
    <div role="status" aria-busy="true" className="grid h-32 place-items-center text-text-secondary">
      <Loader2 className="size-5 animate-spin" />
    </div>
  </SshDialog>;
}

export const SshConnectionDialog = deferredPage<React.ComponentProps<typeof import("./SshConnectionDialog").SshConnectionDialog>>(
  () => import("./SshConnectionDialog").then(m => ({ default: m.SshConnectionDialog })),
  "settings.connections.newSsh",
  props => <PendingDialog titleKey={props.editing ? "settings.connections.editSsh" : "settings.connections.newSsh"} onClose={props.onClose} />,
);

export const SshImportDialog = deferredPage<React.ComponentProps<typeof import("./SshImportDialog").SshImportDialog>>(
  () => import("./SshImportDialog").then(m => ({ default: m.SshImportDialog })),
  "settings.connections.configImport.title",
  props => <PendingDialog titleKey="settings.connections.configImport.title" onClose={props.onClose} />,
);

export const SshHostTrustManager = deferredPage<React.ComponentProps<typeof import("./SshHostTrustManager").SshHostTrustManager>>(
  () => import("./SshHostTrustManager").then(m => ({ default: m.SshHostTrustManager })),
  "settings.connections.trustManager.title",
  props => <PendingDialog titleKey="settings.connections.trustManager.title" onClose={props.onClose} />,
);
