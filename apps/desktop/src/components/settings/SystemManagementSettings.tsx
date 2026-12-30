import { Archive, FolderKey, X, CheckCircle2, CircleAlert, CircleX, LoaderCircle, Terminal, Power, Package, RefreshCw, Stethoscope, type LucideIcon } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useEffect, useState, type ReactNode } from "react";
import {
  systemManagementBackupCreate,
  systemManagementBackupList,
  systemManagementBackupRestore,
  systemManagementBackupValidate,
  runDoctor,
  setSystemIntegrationPath,
  setSystemIntegrationStartup,
  systemIntegrationStatus,
  type SystemIntegrationStatus,
  type SystemManagementBackup,
} from "../../api";
import type { DiagnosticResult } from "../../types";
import { Button } from "../shadcn/arc/button";
import { Switch } from "../shadcn/arc/switch";
import { Dialog, DialogCloseIcon, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "../shadcn/dialog";
import { message } from "../message";
import { WorkspaceToolsSettings } from "./WorkspaceToolsSettings";
import { getVersion } from "@tauri-apps/api/app";
import { checkForAvailableUpdateInfo, downloadUpdateForNextShutdown, useUpdateState, hasDownloadedUpdate } from "../../update";

const formatBackupTime = (createdAt: SystemManagementBackup["createdAt"]) => new Date(createdAt).toLocaleString("sv-SE", {
  year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit",
});

type Props = {
  onOpenResources?: () => void;
};

function Section({
  title,
  children,
}: {
  title: string;
  children: ReactNode;
}) {
  return (
    <section>
      <h2 className="preference-heading mb-2">{title}</h2>
      <div data-app-surface="card" className="preference-card">{children}</div>
    </section>
  );
}

function Row({
  icon: Icon,
  title,
  status,
  children,
}: {
  icon: LucideIcon;
  title: string;
  status?: string;
  children: ReactNode;
}) {
  return (
    <div className="preference-row">
      <Icon className="size-[18px] shrink-0 text-text-secondary" aria-hidden="true" />
      <span className="font-medium">{title}</span>
      {status && <span className="preference-detail">{status}</span>}
      <div className={status ? "flex flex-wrap items-center gap-3" : "ml-auto flex flex-wrap items-center gap-3"}>{children}</div>
    </div>
  );
}

export function SystemManagementSettings({ onOpenResources }: Props) {
  const { t } = useTranslation();
  const [backups, setBackups] = useState<SystemManagementBackup[]>([]);
  const [backupDialogOpen, setBackupDialogOpen] = useState(false);
  const [selectedBackup, setSelectedBackup] = useState<SystemManagementBackup | null>(null);
  const [backupBusy, setBackupBusy] = useState<"list" | "create" | "validate" | "restore">();
  const [validation, setValidation] = useState<Record<string, unknown> | null>(null);
  const [validatedBackupId, setValidatedBackupId] = useState<string | null>(null);
  const [diagnostics, setDiagnostics] = useState<DiagnosticResult[]>([]);
  const [diagnosticsOpen, setDiagnosticsOpen] = useState(false);
  const [diagnosisBusy, setDiagnosisBusy] = useState(false);
  const [diagnosisFailed, setDiagnosisFailed] = useState(false);
  const [appVersion, setAppVersion] = useState<string | null>(null);
  useEffect(() => { getVersion().then(setAppVersion).catch(() => setAppVersion(null)); }, []);
  const { snapshot, busy, downloadable } = useUpdateState();
  const update = snapshot.kind === "available" || snapshot.kind === "downloading" ? snapshot.info : null;
  const downloadPercent = snapshot.kind === "downloading" ? snapshot.progress.percent : undefined;
  const [integration, setIntegration] = useState<SystemIntegrationStatus>();
  const [integrationBusy, setIntegrationBusy] = useState<"startup" | "path">();

  const refreshBackups = async () => {
    setBackupBusy("list");
    try {
      const result = await systemManagementBackupList();
      setBackups(result.backups);
    } catch (error) {
      console.error("system management backups failed:", error);
      message.error(t("settings.systemManagement.backupListFailed"));
    } finally {
      setBackupBusy(undefined);
    }
  };

  useEffect(() => {
    void refreshBackups();
    void systemIntegrationStatus().then(setIntegration).catch(error => {
      console.error("system integration status failed:", error);
    });
  }, []);

  const toggleIntegration = async (kind: "startup" | "path", enabled: boolean) => {
    setIntegrationBusy(kind);
    try {
      const next = kind === "startup"
        ? await setSystemIntegrationStartup(enabled)
        : await setSystemIntegrationPath(enabled);
      setIntegration(next);
      message.success(enabled ? t("settings.systemManagement.enabled") : t("settings.systemManagement.disabled"));
    } catch (error) {
      console.error(`system integration ${kind} failed:`, error);
      message.error(t("settings.systemManagement.integrationFailed"));
    } finally {
      setIntegrationBusy(undefined);
    }
  };

  const createBackup = async () => {
    setBackupBusy("create");
    try {
      await systemManagementBackupCreate();
      await refreshBackups();
      message.success(t("settings.systemManagement.backupCreated"));
    } catch (error) {
      console.error("system management backup create failed:", error);
      message.error(t("settings.systemManagement.backupCreateFailed"));
      setBackupBusy(undefined);
    }
  };

  const validateBackup = async (backup: SystemManagementBackup, restore = false) => {
    setValidation(null);
    setValidatedBackupId(null);
    setBackupBusy("validate");
    try {
      const result = await systemManagementBackupValidate(backup.backup_id);
      setValidation(result);
      setValidatedBackupId(backup.backup_id);
      if (result.state === "valid") {
        if (restore) setSelectedBackup(backup);
      }
    } catch (error) {
      console.error("system management backup validate failed:", error);
      message.error(t("settings.systemManagement.backupValidateFailed"));
    } finally {
      setBackupBusy(undefined);
    }
  };

  const runDiagnosis = async () => {
    setDiagnosisBusy(true);
    try {
      setDiagnostics(await runDoctor());
      setDiagnosticsOpen(true);
      setDiagnosisFailed(false);
    } catch (error) {
      setDiagnosisFailed(true);
      console.error("system management diagnosis failed:", error);
      message.error(t("settings.systemManagement.diagnosisFailed"));
    } finally {
      setDiagnosisBusy(false);
    }
  };

  const checkUpdate = async () => {
    try {
      const found = await checkForAvailableUpdateInfo();
      if (hasDownloadedUpdate()) {
        message.success(t("settings.systemManagement.updateDownloadedOnExit"));
        return;
      }
      message[found ? "success" : "info"](found ? t("settings.systemManagement.updateAvailable", { version: found.version }) : t("settings.systemManagement.noUpdate"));
    } catch {
      message.error(t("settings.systemManagement.updateCheckFailed"));
    }
  };

  const downloadUpdate = async () => {
    if (await downloadUpdateForNextShutdown()) message.success(t("settings.systemManagement.updateDownloaded"));
    else message.error(t("settings.systemManagement.updateDownloadFailed"));
  };

  const restoreBackup = async () => {
    if (!selectedBackup) return;
    if (validation?.state !== "valid" || validatedBackupId !== selectedBackup.backup_id) {
      await validateBackup(selectedBackup);
      return;
    }
    setBackupBusy("restore");
    try {
      await systemManagementBackupRestore(selectedBackup.backup_id);
      await refreshBackups();
      setSelectedBackup(null);
      setBackupDialogOpen(false);
      message.success(t("settings.systemManagement.backupRestored"));
    } catch (error) {
      console.error("system management backup restore failed:", error);
      message.error(t("settings.systemManagement.backupRestoreFailed"));
      setBackupBusy(undefined);
    }
  };

  const needsAttention = diagnosisFailed || diagnostics.some(result => result.status !== "ok");
  return (
    <div className="preference-block system-preferences">
      <header className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="text-2xl font-semibold text-text-base">{t("settings.systemManagement.title")}</h1>
        {diagnosisBusy ? (
          <span role="status" className="preference-tag bg-hover-bg text-text-secondary">
            <LoaderCircle size={14} className="animate-spin" aria-hidden />{t("settings.systemManagement.diagnosing")}
          </span>
        ) : needsAttention ? (
          <span role="status" className="preference-tag bg-amber-500/10 text-amber-700 dark:text-amber-400">
            <CircleAlert size={14} aria-hidden />{diagnosisFailed ? t("settings.systemManagement.diagnosisFailed") : t("settings.systemManagement.needsCheck")}
          </span>
        ) : integration && (
          <span className="preference-tag bg-green-500/10 text-green-600 dark:text-green-400">
            <CheckCircle2 size={14} aria-hidden />{t("settings.systemManagement.runningNormally")}
          </span>
        )}
      </header>

      <Section title={t("settings.systemManagement.integration")}>
        {integration?.supported === false ? (
          <div role="status" className="px-1 py-2 text-sm text-text-secondary">
            {t("settings.systemManagement.integrationUnsupported")}
          </div>
        ) : (
          <>
            <Row icon={Power} title={t("settings.systemManagement.startOnLogin")}>
              <Switch aria-label={t("settings.systemManagement.startOnLogin")} checked={integration?.startup_enabled ?? false}
                disabled={integrationBusy !== undefined}
                onCheckedChange={enabled => void toggleIntegration("startup", enabled)} />
            </Row>
            <Row icon={Terminal} title={t("settings.systemManagement.commandPath")}>
              <Switch aria-label={t("settings.systemManagement.commandPath")} checked={integration?.path_enabled ?? false}
                disabled={integrationBusy !== undefined}
                onCheckedChange={enabled => void toggleIntegration("path", enabled)} />
            </Row>
          </>
        )}
      </Section>

      <Section title={t("settings.systemManagement.environmentDiagnosis")}>
        <WorkspaceToolsSettings compact onOpenResources={onOpenResources} />
        <Row icon={Stethoscope} title={t("settings.systemManagement.systemDiagnosis")}>
          <Button className="preference-action" variant="secondary" size="sm" onClick={() => void runDiagnosis()} disabled={diagnosisBusy}>
            {diagnosisBusy ? <LoaderCircle className="size-3.5 animate-spin" aria-hidden="true" /> : null}
            {t("settings.systemManagement.runDiagnosis")}
          </Button>
        </Row>
      </Section>

      <Section title={t("settings.systemManagement.resourceMaintenance")}>
        <Row icon={Package} title={t("settings.systemManagement.onDemandResources")}>
          <Button className="preference-action" variant="secondary" size="sm" onClick={onOpenResources} disabled={!onOpenResources}>
            {t("settings.systemManagement.openResources")}
          </Button>
        </Row>
      </Section>

      <Section title={t("settings.systemManagement.softwareUpdate")}>
        <Row icon={RefreshCw} title="DeepAgent Studio" status={update ? t("settings.systemManagement.updateTo", { version: update.version }) : appVersion ? t("settings.about.project.version", { version: appVersion }) : "—"}>
          {downloadable ? (
            <Button className="preference-action" variant="secondary" size="sm" disabled={busy} onClick={() => void downloadUpdate()}>
              {snapshot.kind === "downloading" ? <LoaderCircle className="size-3.5 animate-spin" aria-hidden="true" /> : null}
              {snapshot.kind === "downloading" ? (downloadPercent == null ? t("settings.systemManagement.downloading") : downloadPercent + "%") : t("settings.systemManagement.downloadUpdate")}
            </Button>
          ) : (
            <Button className="preference-action" variant="secondary" size="sm" disabled={busy} onClick={() => void checkUpdate()}>
              {snapshot.kind === "checking" ? <LoaderCircle className="size-3.5 animate-spin" aria-hidden="true" /> : null}
              {t("settings.systemManagement.checkUpdate")}
            </Button>
          )}
        </Row>
      </Section>

      <Section title={t("settings.systemManagement.backupMigration")}>
        <Row icon={Archive} title={t("settings.systemManagement.backupRestore")} status={backups.length ? t("settings.systemManagement.restorePoints", { count: backups.length }) : t("settings.systemManagement.noRestorePoints")}>
          <Button className="preference-action" variant="secondary" size="sm" disabled={backupBusy !== undefined} onClick={() => void createBackup()}>
            {backupBusy === "create" ? <LoaderCircle className="size-3.5 animate-spin" aria-hidden="true" /> : null}
            {t("settings.systemManagement.createBackup")}
          </Button>
          <Button className="preference-action" variant="secondary" size="sm" disabled={backupBusy !== undefined} onClick={() => { setValidatedBackupId(null); setValidation(null); setBackupDialogOpen(true); void refreshBackups(); }}>
            {t("settings.systemManagement.selectBackup")}
          </Button>
        </Row>
      </Section>

      <Dialog open={backupDialogOpen && selectedBackup === null} onOpenChange={open => { if (!backupBusy || backupBusy === "list") setBackupDialogOpen(open); }}>
        <DialogContent className="max-w-[548px] rounded-3xl" closeOnBackdrop={backupBusy !== "restore"} closeOnEscape={backupBusy !== "restore"}>
          <DialogHeader className="items-center pt-6">
            <DialogTitle>{t("settings.systemManagement.localBackups")}</DialogTitle>
            <DialogCloseIcon aria-label={t("settings.systemManagement.closeLocalBackups")} disabled={backupBusy === "validate"}><X size={16} aria-hidden /></DialogCloseIcon>
          </DialogHeader>
          <div className="mx-6 max-h-[45vh] divide-y divide-border-theme overflow-y-auto rounded-2xl border border-border-theme bg-ui-tint px-4 py-1">
            {backups.length === 0 ? (
              <div role="status" className="py-8 text-center text-sm text-text-secondary">{t("settings.systemManagement.noBackups")}</div>
            ) : backups.map(backup => (
              <div key={backup.backup_id} className="flex min-h-[84px] flex-wrap items-center gap-3 py-3">
                {backup.scope === "global" ? <Archive size={18} aria-hidden className="text-text-secondary" /> : <FolderKey size={18} aria-hidden className="text-text-secondary"/>}
                <div className="min-w-[136px] flex-1 space-y-1">
                  <div className="text-[15px] font-medium tabular-nums">{formatBackupTime(backup.createdAt)}</div>
                  <div className="text-xs text-text-secondary">{backup.scope === "global" ? t("settings.systemManagement.globalMcp") : t("settings.systemManagement.projectMcp")}</div>
                </div>
                <Button size="sm" variant="ghost" disabled={backupBusy !== undefined} onClick={() => void validateBackup(backup)}>{t("settings.systemManagement.validate")}</Button>
                <Button size="sm" variant="secondary" disabled={backupBusy !== undefined || (validatedBackupId === backup.backup_id && validation?.state !== "valid")}
                  onClick={() => {
                    if (validatedBackupId === backup.backup_id && validation?.state === "valid") setSelectedBackup(backup);
                    else void validateBackup(backup, true);
                  }}>{t("settings.systemManagement.restore")}</Button>
              </div>
            ))}
          </div>
          {validation && (
            <div role="status" className={`mx-6 mt-5 flex items-center gap-2 rounded-xl px-3 py-2.5 text-[13px] ${validation.state === "valid"
              ? "bg-green-500/10 text-green-700 dark:text-green-400" : "bg-red-500/10 text-red-700 dark:text-red-400"}`}>
              {validation.state === "valid"
                ? <CheckCircle2 className="size-4 shrink-0" aria-hidden />
                : <CircleAlert className="size-4 shrink-0" aria-hidden />}
              <span>
                {backups.find(item => item.backup_id === validatedBackupId)?.scope === "global" ? t("settings.systemManagement.global") : t("settings.systemManagement.project")}
                {validation.state === "valid"
                  ? typeof validation.mcpCount === "number" ? t("settings.systemManagement.validationPassedWithCount", { count: validation.mcpCount }) : t("settings.systemManagement.validationPassed")
                  : t("settings.systemManagement.validationFailed")}
              </span>
            </div>
          )}
          <DialogFooter className="pb-6">
            <Button variant="secondary" onClick={() => setBackupDialogOpen(false)} disabled={backupBusy === "restore" || backupBusy === "validate"}>{t("settings.systemManagement.close")}</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <Dialog open={diagnosticsOpen} onOpenChange={setDiagnosticsOpen}>
        <DialogContent className="max-w-[520px] rounded-3xl">
          <DialogHeader className="items-center pt-6">
            <DialogTitle>{t("settings.systemManagement.systemDiagnosis")}</DialogTitle>
            <DialogCloseIcon aria-label={t("settings.systemManagement.closeDiagnosis")}><X size={16} aria-hidden /></DialogCloseIcon>
          </DialogHeader>
          <div className="mx-6 max-h-[50vh] divide-y divide-border-theme overflow-y-auto rounded-2xl border border-border-theme px-4 py-1">
            {diagnostics.map(result => (
              <div key={result.name} className="flex min-h-[72px] items-center gap-3 py-3">
                <span className={result.status === "ok" ? "text-green-600" : result.status === "warning" ? "text-amber-600" : "text-red-600"}>
                  {result.status === "ok" ? <CheckCircle2 size={18} aria-label={t("settings.systemManagement.ok")} /> : result.status === "warning" ? <CircleAlert size={18} aria-label={t("settings.systemManagement.warning")} /> : <CircleX size={18} aria-label={t("settings.systemManagement.error")} />}
                </span>
                <div className="min-w-0">
                  <div className="text-sm font-medium">{result.name}</div>
                  <div className="break-words text-[13px] text-text-secondary">{result.detail}</div>
                  {result.fix_hint && <div className="text-xs text-text-secondary">{result.fix_hint}</div>}
                </div>
              </div>
            ))}
          </div>
          <DialogFooter className="pb-6">
            <Button variant="secondary" onClick={() => setDiagnosticsOpen(false)}>{t("settings.systemManagement.close")}</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <Dialog open={selectedBackup !== null} onOpenChange={open => { if (!open && backupBusy !== "restore") setSelectedBackup(null); }}>
        <DialogContent className="max-w-[464px] rounded-3xl" closeOnBackdrop={backupBusy !== "restore"} closeOnEscape={backupBusy !== "restore"}>
          <DialogHeader className="items-center pt-6">
            <DialogTitle>{t("settings.systemManagement.confirmRestore")}</DialogTitle>
            <DialogCloseIcon aria-label={t("settings.systemManagement.closeConfirmRestore")} disabled={backupBusy === "restore"}><X size={16} aria-hidden /></DialogCloseIcon>
          </DialogHeader>
          {selectedBackup && <div className="space-y-5 px-6 text-sm">
            <div className="flex flex-wrap items-center gap-3 rounded-2xl bg-ui-tint p-4">
              <Archive size={18} aria-hidden />
              <div className="flex-1">
                <p className="font-medium">{formatBackupTime(selectedBackup.createdAt)}</p>
                <p className="text-xs text-text-secondary">{selectedBackup.scope === "global" ? t("settings.systemManagement.globalMcp") : t("settings.systemManagement.projectMcp")}</p>
              </div>
              <span className="rounded-full bg-green-500/10 px-2 py-1 text-xs text-green-700 dark:text-green-400">{t("settings.systemManagement.validationPassedShort")}</span>
            </div>
            <p className="text-[13px] leading-5 text-text-secondary">{t("settings.systemManagement.restoreDescription", { scope: selectedBackup.scope === "global" ? t("settings.systemManagement.globalSettings") : t("settings.systemManagement.currentProject"), count: typeof validation?.mcpCount === "number" ? validation.mcpCount : "" })}</p>
          </div>}
          <DialogFooter className="pb-6">
            <Button variant="secondary" onClick={() => setSelectedBackup(null)} disabled={backupBusy === "restore"}>{t("settings.systemManagement.cancel")}</Button>
            <Button onClick={() => void restoreBackup()} disabled={backupBusy === "restore"}>
              {backupBusy === "restore" && <LoaderCircle className="size-3.5 animate-spin" aria-hidden="true" />}
              {t("settings.systemManagement.restore")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
