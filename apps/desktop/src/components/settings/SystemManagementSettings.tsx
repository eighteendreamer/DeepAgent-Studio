import { Archive, CheckCircle2, Download, ExternalLink, LoaderCircle, MonitorCog, Package, PlayCircle, RefreshCw, Stethoscope, type LucideIcon } from "lucide-react";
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
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "../shadcn/dialog";
import { message } from "../message";
import { WorkspaceToolsSettings } from "./WorkspaceToolsSettings";
import { checkForAvailableUpdateInfo, downloadUpdateForNextShutdown, type AvailableUpdateInfo } from "../../update";

type Props = {
  onOpenResources?: () => void;
  onOpenOnboarding?: () => void;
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
      <h2 className="mb-3 text-[15px] font-semibold text-text-base">{title}</h2>
      <div className="divide-y divide-border-theme border-y border-border-theme">{children}</div>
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
    <div className="flex min-h-[62px] items-center gap-3 py-3">
      <Icon className="size-[18px] shrink-0 text-text-secondary" aria-hidden="true" />
      <div className="min-w-0 flex-1">
        <div className="text-sm font-medium text-text-base">{title}</div>
        {status && <div className="mt-0.5 text-xs text-text-secondary">{status}</div>}
      </div>
      <div className="flex shrink-0 items-center gap-2">{children}</div>
    </div>
  );
}

export function SystemManagementSettings({ onOpenResources, onOpenOnboarding }: Props) {
  const [backups, setBackups] = useState<SystemManagementBackup[]>([]);
  const [backupDialogOpen, setBackupDialogOpen] = useState(false);
  const [selectedBackup, setSelectedBackup] = useState<SystemManagementBackup | null>(null);
  const [backupBusy, setBackupBusy] = useState<"list" | "create" | "validate" | "restore">();
  const [validation, setValidation] = useState<Record<string, unknown> | null>(null);
  const [validatedBackupId, setValidatedBackupId] = useState<string | null>(null);
  const [diagnostics, setDiagnostics] = useState<DiagnosticResult[] | null>(null);
  const [diagnosisBusy, setDiagnosisBusy] = useState(false);
  const [update, setUpdate] = useState<AvailableUpdateInfo | null>(null);
  const [updateBusy, setUpdateBusy] = useState<"check" | "download">();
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

  const validateBackup = async (backup: SystemManagementBackup) => {
    setBackupBusy("validate");
    try {
      const result = await systemManagementBackupValidate(backup.backup_id);
      setValidation(result);
      setValidatedBackupId(backup.backup_id);
      message.success("备份校验通过");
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
    } catch (error) {
      console.error("system management diagnosis failed:", error);
      message.error("诊断失败");
    } finally {
      setDiagnosisBusy(false);
    }
  };

  const checkUpdate = async () => {
    setUpdateBusy("check");
    try {
      const found = await checkForAvailableUpdateInfo();
      setUpdate(found);
      message[found ? "success" : "info"](found ? `发现新版本 ${found.version}` : "当前没有可用更新");
    } catch {
      message.error("更新检查失败");
    } finally {
      setUpdateBusy(undefined);
    }
  };

  const downloadUpdate = async () => {
    setUpdateBusy("download");
    try {
      const downloaded = await downloadUpdateForNextShutdown();
      if (downloaded) {
        setUpdate(null);
        message.success("更新已下载");
      } else {
        message.error("更新下载失败");
      }
    } finally {
      setUpdateBusy(undefined);
    }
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

  return (
    <div className="w-full space-y-6">
      <header className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="text-2xl font-semibold text-text-base">系统管理</h1>
        <span className="inline-flex items-center gap-1.5 rounded-full bg-green-500/10 px-2.5 py-1 text-xs font-medium text-green-600 dark:text-green-400">
          <CheckCircle2 className="size-3.5" aria-hidden="true" />
          运行正常
        </span>
      </header>

      <Section title="系统集成">
        <Row icon={MonitorCog} title="登录后启动" status={integration?.startup_enabled ? "已启用" : "未启用"}>
          <Switch aria-label="登录后启动" checked={integration?.startup_enabled ?? false}
            disabled={integration?.supported === false || integrationBusy !== undefined}
            onCheckedChange={enabled => void toggleIntegration("startup", enabled)} />
        </Row>
        <Row icon={ExternalLink} title="命令行工具 PATH" status={integration?.path_enabled ? "已启用" : "未启用"}>
          <Switch aria-label="命令行工具 PATH" checked={integration?.path_enabled ?? false}
            disabled={integration?.supported === false || integrationBusy !== undefined}
            onCheckedChange={enabled => void toggleIntegration("path", enabled)} />
        </Row>
      </Section>

      <Section title="初始化">
        <Row icon={PlayCircle} title="安装与初始化导航">
          <Button variant="secondary" size="sm" onClick={onOpenOnboarding} disabled={!onOpenOnboarding}>
            <PlayCircle size={14} aria-hidden="true" />
            打开导航
          </Button>
        </Row>
      </Section>

      <Section title="环境诊断">
        <WorkspaceToolsSettings compact onOpenResources={onOpenResources} />
        <Row icon={Stethoscope} title="系统诊断">
          <Button variant="secondary" size="sm" onClick={() => void runDiagnosis()} disabled={diagnosisBusy}>
            {diagnosisBusy ? <LoaderCircle className="size-3.5 animate-spin" aria-hidden="true" /> : <Stethoscope size={14} aria-hidden="true" />}
            运行诊断
          </Button>
        </Row>
      </Section>

      <Section title="资源维护">
        <Row icon={Package} title="按需下载资源">
          <Button variant="secondary" size="sm" onClick={onOpenResources} disabled={!onOpenResources}>
            <Download size={14} aria-hidden="true" />
            打开资源
          </Button>
        </Row>
      </Section>

      <Section title="软件更新">
        <Row icon={RefreshCw} title="DeepAgent Studio">
          {update ? (
            <Button variant="secondary" size="sm" disabled={updateBusy !== undefined} onClick={() => void downloadUpdate()}>
              {updateBusy === "download" ? <LoaderCircle className="size-3.5 animate-spin" aria-hidden="true" /> : <Download size={14} aria-hidden="true" />}
              下载更新
            </Button>
          ) : (
            <Button variant="secondary" size="sm" disabled={updateBusy !== undefined} onClick={() => void checkUpdate()}>
              {updateBusy === "check" ? <LoaderCircle className="size-3.5 animate-spin" aria-hidden="true" /> : <RefreshCw size={14} aria-hidden="true" />}
              检查更新
            </Button>
          )}
        </Row>
      </Section>

      <Section title="备份与迁移">
        <Row icon={Archive} title="备份与恢复" status={backups.length ? `${backups.length} 个本机恢复点` : "暂无本机恢复点"}>
          <Button variant="secondary" size="sm" disabled={backupBusy !== undefined} onClick={() => void createBackup()}>
            {backupBusy === "create" ? <LoaderCircle className="size-3.5 animate-spin" aria-hidden="true" /> : <Archive size={14} aria-hidden="true" />}
            创建备份
          </Button>
          <Button variant="secondary" size="sm" disabled={backupBusy === "list"} onClick={() => { setBackupDialogOpen(true); void refreshBackups(); }}>
            选择备份
          </Button>
        </Row>
      </Section>

      <Dialog open={backupDialogOpen} onOpenChange={open => { if (!backupBusy || backupBusy === "list") setBackupDialogOpen(open); }}>
        <DialogContent className="max-w-lg" closeOnBackdrop={backupBusy !== "restore"} closeOnEscape={backupBusy !== "restore"}>
          <DialogHeader>
            <DialogTitle>本机备份</DialogTitle>
          </DialogHeader>
          <div className="max-h-[45vh] space-y-2 overflow-y-auto px-6">
            {backups.length === 0 ? (
              <div role="status" className="py-8 text-center text-sm text-text-secondary">暂无本机备份</div>
            ) : backups.map(backup => (
              <div key={backup.backup_id} className="flex items-center gap-3 rounded-lg border border-border-theme px-3 py-2">
                <div className="min-w-0 flex-1">
                  <div className="truncate text-sm font-medium">{new Date(backup.createdAt).toLocaleString()}</div>
                  <div className="text-xs text-text-secondary">{backup.scope === "global" ? "全局设置与 MCP" : "当前项目 MCP"}</div>
                </div>
                <Button size="sm" variant="ghost" disabled={backupBusy !== undefined} onClick={() => void validateBackup(backup)}>校验</Button>
                <Button size="sm" variant="secondary" disabled={backupBusy !== undefined} onClick={() => { setValidation(null); setValidatedBackupId(null); setSelectedBackup(backup); void validateBackup(backup); }}>恢复</Button>
              </div>
            ))}
            {validation && (
              <div role="status" className="rounded-lg border border-border-theme px-3 py-2 text-sm">
                {validation.state === "valid" ? "备份校验通过" : "备份不可用"}
                {typeof validation.mcpCount === "number" && ` · ${validation.mcpCount} 个 MCP`}
              </div>
            )}
          </div>
          <DialogFooter>
            <Button variant="secondary" onClick={() => setBackupDialogOpen(false)} disabled={backupBusy === "restore"}>关闭</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <Dialog open={diagnostics !== null} onOpenChange={open => { if (!open) setDiagnostics(null); }}>
        <DialogContent className="max-w-lg">
          <DialogHeader>
            <DialogTitle>系统诊断</DialogTitle>
          </DialogHeader>
          <div className="max-h-[50vh] space-y-2 overflow-y-auto px-6">
            {diagnostics?.map(result => (
              <div key={result.name} className="flex items-start gap-3 rounded-lg border border-border-theme px-3 py-2">
                <span className={result.status === "ok" ? "text-green-600" : result.status === "warning" ? "text-amber-600" : "text-red-600"}>
                  {result.status === "ok" ? "✓" : result.status === "warning" ? "!" : "×"}
                </span>
                <div className="min-w-0">
                  <div className="text-sm font-medium">{result.name}</div>
                  <div className="text-sm text-text-secondary">{result.detail}</div>
                </div>
              </div>
            ))}
          </div>
          <DialogFooter>
            <Button variant="secondary" onClick={() => setDiagnostics(null)}>关闭</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <Dialog open={selectedBackup !== null} onOpenChange={open => { if (!open && backupBusy !== "restore") setSelectedBackup(null); }}>
        <DialogContent className="max-w-sm" closeOnBackdrop={backupBusy !== "restore"} closeOnEscape={backupBusy !== "restore"}>
          <DialogHeader>
            <DialogTitle>确认恢复备份</DialogTitle>
          </DialogHeader>
          <div className="px-6 text-sm">{selectedBackup && new Date(selectedBackup.createdAt).toLocaleString()}</div>
          <DialogFooter>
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
