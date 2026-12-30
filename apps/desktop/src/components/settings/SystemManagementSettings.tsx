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
      message.error("备份列表加载失败");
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
      message.success(enabled ? "已启用" : "已关闭");
    } catch (error) {
      console.error(`system integration ${kind} failed:`, error);
      message.error("系统集成设置失败");
    } finally {
      setIntegrationBusy(undefined);
    }
  };

  const createBackup = async () => {
    setBackupBusy("create");
    try {
      await systemManagementBackupCreate();
      await refreshBackups();
      message.success("备份已创建");
    } catch (error) {
      console.error("system management backup create failed:", error);
      message.error("备份创建失败");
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
      message.error("备份校验失败");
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
      message.error("诊断失败");
    } finally {
      setDiagnosisBusy(false);
    }
  };

  const checkUpdate = async () => {
    try {
      const found = await checkForAvailableUpdateInfo();
      if (hasDownloadedUpdate()) {
        message.success("更新已下载，退出应用时自动安装");
        return;
      }
      message[found ? "success" : "info"](found ? `发现新版本 ${found.version}` : "当前没有可用更新");
    } catch {
      message.error("更新检查失败");
    }
  };

  const downloadUpdate = async () => {
    if (await downloadUpdateForNextShutdown()) message.success("更新已下载");
    else message.error("更新下载失败");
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
      message.success("备份已恢复");
    } catch (error) {
      console.error("system management backup restore failed:", error);
      message.error("备份恢复失败");
      setBackupBusy(undefined);
    }
  };

  const needsAttention = diagnosisFailed || diagnostics.some(result => result.status !== "ok");
  return (
    <div className="preference-block system-preferences">
      <header className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="text-2xl font-semibold text-text-base">系统管理</h1>
        {diagnosisBusy ? (
          <span role="status" className="preference-tag bg-hover-bg text-text-secondary">
            <LoaderCircle size={14} className="animate-spin" aria-hidden />诊断中
          </span>
        ) : needsAttention ? (
          <span role="status" className="preference-tag bg-amber-500/10 text-amber-700 dark:text-amber-400">
            <CircleAlert size={14} aria-hidden />{diagnosisFailed ? "诊断失败" : "需要检查"}
          </span>
        ) : integration && (
          <span className="preference-tag bg-green-500/10 text-green-600 dark:text-green-400">
            <CheckCircle2 size={14} aria-hidden />运行正常
          </span>
        )}
      </header>

      <Section title="系统集成">
        {integration?.supported === false ? (
          <div role="status" className="px-1 py-2 text-sm text-text-secondary">
            当前平台暂不提供登录启动和命令行 PATH 集成。
          </div>
        ) : (
          <>
            <Row icon={Power} title="登录后启动">
              <Switch aria-label="登录后启动" checked={integration?.startup_enabled ?? false}
                disabled={integrationBusy !== undefined}
                onCheckedChange={enabled => void toggleIntegration("startup", enabled)} />
            </Row>
            <Row icon={Terminal} title="命令行工具 PATH">
              <Switch aria-label="命令行工具 PATH" checked={integration?.path_enabled ?? false}
                disabled={integrationBusy !== undefined}
                onCheckedChange={enabled => void toggleIntegration("path", enabled)} />
            </Row>
          </>
        )}
      </Section>

      <Section title="环境诊断">
        <WorkspaceToolsSettings compact onOpenResources={onOpenResources} />
        <Row icon={Stethoscope} title="系统诊断">
          <Button className="preference-action" variant="secondary" size="sm" onClick={() => void runDiagnosis()} disabled={diagnosisBusy}>
            {diagnosisBusy ? <LoaderCircle className="size-3.5 animate-spin" aria-hidden="true" /> : null}
            运行诊断
          </Button>
        </Row>
      </Section>

      <Section title="资源维护">
        <Row icon={Package} title="按需下载资源">
          <Button className="preference-action" variant="secondary" size="sm" onClick={onOpenResources} disabled={!onOpenResources}>
            打开资源
          </Button>
        </Row>
      </Section>

      <Section title="软件更新">
        <Row icon={RefreshCw} title="DeepAgent Studio" status={update ? "可更新到 " + update.version : appVersion ? t("settings.about.project.version", { version: appVersion }) : "—"}>
          {downloadable ? (
            <Button className="preference-action" variant="secondary" size="sm" disabled={busy} onClick={() => void downloadUpdate()}>
              {snapshot.kind === "downloading" ? <LoaderCircle className="size-3.5 animate-spin" aria-hidden="true" /> : null}
              {snapshot.kind === "downloading" ? (downloadPercent == null ? "下载中…" : downloadPercent + "%") : "下载更新"}
            </Button>
          ) : (
            <Button className="preference-action" variant="secondary" size="sm" disabled={busy} onClick={() => void checkUpdate()}>
              {snapshot.kind === "checking" ? <LoaderCircle className="size-3.5 animate-spin" aria-hidden="true" /> : null}
              检查更新
            </Button>
          )}
        </Row>
      </Section>

      <Section title="备份与迁移">
        <Row icon={Archive} title="备份与恢复" status={backups.length ? `${backups.length} 个本机恢复点` : "暂无本机恢复点"}>
          <Button className="preference-action" variant="secondary" size="sm" disabled={backupBusy !== undefined} onClick={() => void createBackup()}>
            {backupBusy === "create" ? <LoaderCircle className="size-3.5 animate-spin" aria-hidden="true" /> : null}
            创建备份
          </Button>
          <Button className="preference-action" variant="secondary" size="sm" disabled={backupBusy !== undefined} onClick={() => { setValidatedBackupId(null); setValidation(null); setBackupDialogOpen(true); void refreshBackups(); }}>
            选择备份
          </Button>
        </Row>
      </Section>

      <Dialog open={backupDialogOpen && selectedBackup === null} onOpenChange={open => { if (!backupBusy || backupBusy === "list") setBackupDialogOpen(open); }}>
        <DialogContent className="max-w-[548px] rounded-3xl" closeOnBackdrop={backupBusy !== "restore"} closeOnEscape={backupBusy !== "restore"}>
          <DialogHeader className="items-center pt-6">
            <DialogTitle>本机备份</DialogTitle>
            <DialogCloseIcon aria-label="关闭本机备份" disabled={backupBusy === "validate"}><X size={16} aria-hidden /></DialogCloseIcon>
          </DialogHeader>
          <div className="mx-6 max-h-[45vh] divide-y divide-border-theme overflow-y-auto rounded-2xl border border-border-theme bg-ui-tint px-4 py-1">
            {backups.length === 0 ? (
              <div role="status" className="py-8 text-center text-sm text-text-secondary">暂无本机备份</div>
            ) : backups.map(backup => (
              <div key={backup.backup_id} className="flex min-h-[84px] flex-wrap items-center gap-3 py-3">
                {backup.scope === "global" ? <Archive size={18} aria-hidden className="text-text-secondary" /> : <FolderKey size={18} aria-hidden className="text-text-secondary"/>}
                <div className="min-w-[136px] flex-1 space-y-1">
                  <div className="text-[15px] font-medium tabular-nums">{formatBackupTime(backup.createdAt)}</div>
                  <div className="text-xs text-text-secondary">{backup.scope === "global" ? "全局设置与 MCP" : "当前项目 MCP"}</div>
                </div>
                <Button size="sm" variant="ghost" disabled={backupBusy !== undefined} onClick={() => void validateBackup(backup)}>校验</Button>
                <Button size="sm" variant="secondary" disabled={backupBusy !== undefined || (validatedBackupId === backup.backup_id && validation?.state !== "valid")}
                  onClick={() => {
                    if (validatedBackupId === backup.backup_id && validation?.state === "valid") setSelectedBackup(backup);
                    else void validateBackup(backup, true);
                  }}>恢复</Button>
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
                {backups.find(item => item.backup_id === validatedBackupId)?.scope === "global" ? "全局" : "项目"}
                {validation.state === "valid"
                  ? typeof validation.mcpCount === "number" ? `备份校验通过，包含 ${validation.mcpCount} 个 MCP 服务。` : "备份校验通过。"
                  : "备份校验失败，无法恢复。请选择其他恢复点。"}
              </span>
            </div>
          )}
          <DialogFooter className="pb-6">
            <Button variant="secondary" onClick={() => setBackupDialogOpen(false)} disabled={backupBusy === "restore" || backupBusy === "validate"}>关闭</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <Dialog open={diagnosticsOpen} onOpenChange={setDiagnosticsOpen}>
        <DialogContent className="max-w-[520px] rounded-3xl">
          <DialogHeader className="items-center pt-6">
            <DialogTitle>系统诊断</DialogTitle>
            <DialogCloseIcon aria-label="关闭系统诊断"><X size={16} aria-hidden /></DialogCloseIcon>
          </DialogHeader>
          <div className="mx-6 max-h-[50vh] divide-y divide-border-theme overflow-y-auto rounded-2xl border border-border-theme px-4 py-1">
            {diagnostics.map(result => (
              <div key={result.name} className="flex min-h-[72px] items-center gap-3 py-3">
                <span className={result.status === "ok" ? "text-green-600" : result.status === "warning" ? "text-amber-600" : "text-red-600"}>
                  {result.status === "ok" ? <CheckCircle2 size={18} aria-label="正常" /> : result.status === "warning" ? <CircleAlert size={18} aria-label="警告" /> : <CircleX size={18} aria-label="错误" />}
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
            <Button variant="secondary" onClick={() => setDiagnosticsOpen(false)}>关闭</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <Dialog open={selectedBackup !== null} onOpenChange={open => { if (!open && backupBusy !== "restore") setSelectedBackup(null); }}>
        <DialogContent className="max-w-[464px] rounded-3xl" closeOnBackdrop={backupBusy !== "restore"} closeOnEscape={backupBusy !== "restore"}>
          <DialogHeader className="items-center pt-6">
            <DialogTitle>确认恢复备份</DialogTitle>
            <DialogCloseIcon aria-label="关闭确认恢复备份" disabled={backupBusy === "restore"}><X size={16} aria-hidden /></DialogCloseIcon>
          </DialogHeader>
          {selectedBackup && <div className="space-y-5 px-6 text-sm">
            <div className="flex flex-wrap items-center gap-3 rounded-2xl bg-ui-tint p-4">
              <Archive size={18} aria-hidden />
              <div className="flex-1">
                <p className="font-medium">{formatBackupTime(selectedBackup.createdAt)}</p>
                <p className="text-xs text-text-secondary">{selectedBackup.scope === "global" ? "全局设置与 MCP" : "当前项目 MCP"}</p>
              </div>
              <span className="rounded-full bg-green-500/10 px-2 py-1 text-xs text-green-700 dark:text-green-400">校验通过</span>
            </div>
            <p className="text-[13px] leading-5 text-text-secondary">将用这份备份恢复{selectedBackup.scope === "global" ? "全局设置和 " : "当前项目的 "}{typeof validation?.mcpCount === "number" ? validation.mcpCount + " 个 " : ""}MCP 服务。请确认恢复点。</p>
          </div>}
          <DialogFooter className="pb-6">
            <Button variant="secondary" onClick={() => setSelectedBackup(null)} disabled={backupBusy === "restore"}>取消</Button>
            <Button onClick={() => void restoreBackup()} disabled={backupBusy === "restore"}>
              {backupBusy === "restore" && <LoaderCircle className="size-3.5 animate-spin" aria-hidden="true" />}
              恢复
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
