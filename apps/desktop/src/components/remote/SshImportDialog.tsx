import { useTranslation } from "react-i18next";
import { SshDialog } from "./SshDialog";
import { SshConfigImporter } from "./SshConfigImport";
import { emptySshConnectionForm, type SshConnectionForm } from "./SshConnectionForm";
import styles from "./SshConnectionDialog.module.css";

export function SshImportDialog({ onApply, onClose }: {
  onApply: (value: SshConnectionForm) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  return (
    <SshDialog title={t("settings.connections.configImport.title")} onClose={onClose} editor className={styles.importDialog}>
      <SshConfigImporter value={emptySshConnectionForm} onApply={onApply} onClose={onClose} />
    </SshDialog>
  );
}
