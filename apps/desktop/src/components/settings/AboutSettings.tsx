import {
  Atom,
  AlertCircle,
  Bot,
  CheckCircle2,
  CircleUser,
  Cog,
  Code2,
  Database,
  Download,
  ExternalLink,
  LoaderCircle,
  Monitor,
  RefreshCw,
  Star,
  X,
  Zap,
} from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { openExternalUrl } from "../../api";
import { checkForAvailableUpdateInfo, downloadUpdateForNextShutdown, getAvailableUpdateInfo, type AvailableUpdateInfo } from "../../update";

import {
  Dialog,
  DialogCloseIcon,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "../shadcn/dialog";
import { Avatar, AvatarFallback, AvatarImage } from "../ui/Avatar";
import { CopyContactField } from "../ui/CopyContactField";
import { Button } from "../shadcn/button";

const PROJECT_URL = "https://github.com/eighteendreamer/DeepAgent-Studio";

const STACK = [
  { name: "Tauri", version: "v2", icon: Monitor },
  { name: "React + TypeScript", version: "18.3 + 5.x", icon: Atom },
  { name: "Rust", version: "stable", icon: Cog },
  { name: "Vite", version: "v5", icon: Zap },
  { name: "DeepSeek API", version: "原生模型层", icon: Bot },
  { name: "SQLite + MCP", version: "持久化与工具扩展", icon: Database },
];

type DeveloperId = "eighteen" | "designer";

const DEVELOPER_ASSETS: Record<
  DeveloperId,
  { avatar: string; wechatQr: string; alipayQr: string; hasSupport: boolean }
> = {
  eighteen: {
    avatar: "/avatars/eighteen.png",
    wechatQr: "/support/eighteen-wechat.jpg",
    alipayQr: "/support/eighteen-alipay.jpg",
    hasSupport: true,
  },
  designer: {
    avatar: "/avatars/designer.png",
    wechatQr: "/support/designer-wechat.jpg",
    alipayQr: "/support/designer-alipay.jpg",
    hasSupport: true,
  },
};

function ContactDialog({ developer }: { developer: DeveloperId }) {
  const { t } = useTranslation();
  const prefix = `settings.about.developers.${developer}`;

  return (
    <Dialog>
      <DialogTrigger className="inline-flex items-center gap-2 rounded-md bg-black/5 px-3 py-2 text-xs font-medium text-text-base transition-colors hover:bg-black/10">
        <CircleUser className="h-4 w-4" />
        {t("settings.about.actions.contact")}
      </DialogTrigger>
      <DialogContent>
        <DialogHeader>
          <div>
            <DialogTitle>{t("settings.about.contactDialog.title")}</DialogTitle>
            <DialogDescription>{t(`${prefix}.name`)}</DialogDescription>
          </div>
          <DialogCloseIcon aria-label={t("settings.about.actions.close")}>
            <X className="h-3.5 w-3.5" />
          </DialogCloseIcon>
        </DialogHeader>
        <div className="grid gap-5 px-6 py-6">
          {(["email", "phone", "qq", "wechat"] as const).map((field) => {
            const inputId = `${developer}-${field}`;
            return (
              <CopyContactField
                key={field}
                id={inputId}
                label={t(`settings.about.contactDialog.${field}`)}
                value={t(`${prefix}.contact.${field}`)}
                copyLabel={t("settings.about.contactDialog.clickToCopy")}
                copiedLabel={t("settings.about.contactDialog.copied")}
              />
            );
          })}
        </div>
      </DialogContent>
    </Dialog>
  );
}

function SupportDialog({ developer }: { developer: DeveloperId }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const prefix = `settings.about.developers.${developer}`;

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger className="inline-flex items-center gap-2 rounded-md bg-black/5 px-3 py-2 text-xs font-medium text-text-base transition-colors hover:bg-black/10">
        <Star className="h-4 w-4" />
        {t("settings.about.actions.support")}
      </DialogTrigger>
      <DialogContent className="max-w-[520px]">
        <DialogHeader>
          <div>
            <DialogTitle>{t("settings.about.supportDialog.title")}</DialogTitle>
            <DialogDescription>{t(`${prefix}.name`)}</DialogDescription>
          </div>
          <DialogCloseIcon aria-label={t("settings.about.actions.close")}>
            <X className="h-3.5 w-3.5" />
          </DialogCloseIcon>
        </DialogHeader>
        <div className="flex flex-col items-center gap-4 px-6 py-7 text-center">
          <p className="text-sm font-medium">{t("settings.about.supportDialog.heading")}</p>
          {DEVELOPER_ASSETS[developer].hasSupport ? (
            <div className="grid w-full grid-cols-2 gap-4">
              <figure className="min-w-0">
                <div className="overflow-hidden rounded-md bg-hover-bg">
                  <img
                    src={DEVELOPER_ASSETS[developer].wechatQr}
                    alt={t("settings.about.supportDialog.wechat")}
                    className="block aspect-square h-auto w-full object-cover object-center"
                  />
                </div>
                <figcaption className="mt-2 text-xs text-text-secondary">{t("settings.about.supportDialog.wechat")}</figcaption>
              </figure>
              <figure className="min-w-0">
                <div className="overflow-hidden rounded-md bg-hover-bg">
                  <img
                    src={DEVELOPER_ASSETS[developer].alipayQr}
                    alt={t("settings.about.supportDialog.alipay")}
                    className="block aspect-square h-auto w-full object-cover object-center"
                  />
                </div>
                <figcaption className="mt-2 text-xs text-text-secondary">{t("settings.about.supportDialog.alipay")}</figcaption>
              </figure>
            </div>
          ) : (
            <div className="flex h-44 w-full items-center justify-center rounded-md bg-hover-bg text-sm text-text-secondary">
              {t("settings.about.supportDialog.notAvailable")}
            </div>
          )}
          <p className="max-w-sm text-xs leading-5 text-text-secondary">{t("settings.about.supportDialog.pending")}</p>
        </div>
      </DialogContent>
    </Dialog>
  );
}

function DeveloperAvatar({ developer }: { developer: DeveloperId }) {
  const assets = DEVELOPER_ASSETS[developer];
  const { t } = useTranslation();
  const name = t(`settings.about.developers.${developer}.name`);

  return (
    <Avatar className="h-12 w-12">
      <AvatarImage src={assets.avatar} alt={name} />
      <AvatarFallback>
        <CircleUser className="h-6 w-6" aria-hidden="true" />
      </AvatarFallback>
    </Avatar>
  );
}

function DeveloperBlock({ developer }: { developer: DeveloperId }) {
  const { t } = useTranslation();
  const prefix = `settings.about.developers.${developer}`;

  return (
    <section className="min-w-0 border-t border-border-theme pt-5">
      <div className="mb-4 flex items-start justify-between gap-4">
        <div>
          <h3 className="text-base font-semibold">{t(`${prefix}.name`)}</h3>
          <p className="mt-1 text-xs text-text-secondary">{t(`${prefix}.role`)}</p>
        </div>
        <DeveloperAvatar developer={developer} />
      </div>
      <p className="min-h-20 text-sm leading-6 text-text-secondary">{t(`${prefix}.bio`)}</p>
      <a
        href={t(`${prefix}.repository`)}
        onClick={(event) => {
          if ((window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__) {
            event.preventDefault();
            void openExternalUrl(t(`${prefix}.repository`));
          }
        }}
        className="mt-4 inline-flex max-w-full items-center gap-2 truncate text-xs text-text-secondary hover:text-text-base"
      >
        <Code2 className="h-3.5 w-3.5 shrink-0" />
        <span className="truncate">{t("settings.about.contact.repository")}</span>
        <ExternalLink className="h-3.5 w-3.5 shrink-0" />
      </a>
      <div className="mt-5 flex flex-wrap gap-2">
        <ContactDialog developer={developer} />
        <SupportDialog developer={developer} />
      </div>
    </section>
  );
}

export function AboutSettings() {
  const { t } = useTranslation();
  type UpdateStatus = "idle" | "checking" | "latest" | "available" | "unavailable" | "downloading" | "ready" | "downloadFailed";
  const [update, setUpdate] = useState<AvailableUpdateInfo | null>(() => getAvailableUpdateInfo());
  const [updateStatus, setUpdateStatus] = useState<UpdateStatus>(() => getAvailableUpdateInfo() ? "available" : "idle");
  const [downloadPercent, setDownloadPercent] = useState<number | null>(null);
  const [updateDialogOpen, setUpdateDialogOpen] = useState(false);
  const checkUpdate = async () => {
    setUpdateStatus("checking");
    setDownloadPercent(null);
    try {
      const found = await checkForAvailableUpdateInfo();
      setUpdate(found);
      setUpdateStatus(found ? "available" : "latest");
    } catch {
      setUpdate(null);
      setUpdateStatus("unavailable");
    }
  };
  const downloadUpdate = async () => {
    setUpdateStatus("downloading");
    setDownloadPercent(0);
    const ready = await downloadUpdateForNextShutdown(progress => {
      if (typeof progress.percent === "number") setDownloadPercent(progress.percent);
    });
    setUpdateStatus(ready ? "ready" : "downloadFailed");
    if (!ready) setDownloadPercent(null);
  };
  const openUpdateDialog = () => {
    setUpdateDialogOpen(true);
    if (updateStatus === "idle" || updateStatus === "unavailable" || updateStatus === "latest") void checkUpdate();
  };
  const statusContent = {
    idle: { title: "检查应用更新", description: "确认当前版本是否为最新版本。", icon: RefreshCw, tone: "text-text-secondary" },
    checking: { title: "正在检查更新", description: "正在连接更新服务。", icon: LoaderCircle, tone: "text-text-secondary" },
    latest: { title: "已是最新版本", description: "当前版本无需更新。", icon: CheckCircle2, tone: "text-green-600 dark:text-green-400" },
    available: { title: `发现新版本 ${update?.version ?? ""}`, description: `当前版本 ${update?.currentVersion ?? t("settings.about.project.version")}`, icon: Download, tone: "text-blue-600 dark:text-blue-400" },
    unavailable: { title: "无法连接更新服务", description: "请稍后重试。", icon: AlertCircle, tone: "text-amber-600 dark:text-amber-400" },
    downloading: { title: `正在下载 ${update?.version ?? "更新"}`, description: downloadPercent === null ? "准备下载。" : `下载进度 ${downloadPercent}%`, icon: LoaderCircle, tone: "text-blue-600 dark:text-blue-400" },
    ready: { title: "更新已准备好", description: "退出应用时自动安装。", icon: CheckCircle2, tone: "text-green-600 dark:text-green-400" },
    downloadFailed: { title: "更新下载失败", description: "请重新检查更新。", icon: AlertCircle, tone: "text-red-600 dark:text-red-400" },
  }[updateStatus];
  const StatusIcon = statusContent.icon;

  return (
    <div className="pb-20">
      <section className="border-b border-border-theme pb-10">
        <div className="flex items-baseline justify-between gap-4">
          <h1 className="text-2xl font-semibold text-text-base">DeepAgent Studio</h1>
          <div className="flex items-center gap-2">
            <span className="text-xs text-text-secondary">{t("settings.about.project.version")}</span>
            <Button size="sm" variant="outline" className="h-8 gap-1.5" disabled={updateStatus === "checking" || updateStatus === "downloading"} onClick={openUpdateDialog}>
              {updateStatus === "checking" ? <LoaderCircle className="size-3.5 animate-spin" aria-hidden="true" /> : update ? <Download className="size-3.5" aria-hidden="true" /> : <RefreshCw className="size-3.5" aria-hidden="true" />}
              {updateStatus === "checking" ? "检查中" : update ? "更新可用" : "检查更新"}
            </Button>
          </div>
        </div>
        <h2 className="mt-8 text-lg font-semibold">{t("settings.about.project.title")}</h2>
        <p className="mt-3 max-w-2xl text-sm leading-6 text-text-secondary">
          {t("settings.about.project.description")}
        </p>
        <div className="mt-8">
          <h2 className="mb-4 text-lg font-semibold">{t("settings.about.stack.title")}</h2>
          <div className="grid grid-cols-1 gap-x-8 gap-y-3 sm:grid-cols-2">
            {STACK.map((item) => {
              const Icon = item.icon;
              return (
                <div key={item.name} className="flex min-w-0 items-center gap-3 py-1">
                  <Icon className="h-4 w-4 shrink-0 text-text-secondary" />
                  <span className="truncate text-sm font-medium">{item.name}</span>
                  <span className="ml-auto shrink-0 text-xs text-text-secondary">{item.version}</span>
                </div>
              );
            })}
          </div>
        </div>
      </section>

      <Dialog open={updateDialogOpen} onOpenChange={setUpdateDialogOpen}>
        <DialogContent className="max-w-[300px] rounded-xl">
          <DialogHeader className="gap-3 px-5 py-4">
            <div>
              <DialogTitle className="text-lg">软件更新</DialogTitle>
              <DialogDescription>{t("settings.about.project.version")}</DialogDescription>
            </div>
            <DialogCloseIcon aria-label={t("settings.about.actions.close")}>
              <X className="h-3.5 w-3.5" />
            </DialogCloseIcon>
          </DialogHeader>
          <div className="px-5">
            <div className="flex items-start gap-2.5 rounded-lg border border-border-theme bg-hover-bg/40 p-3">
              <StatusIcon className={`mt-0.5 size-4 shrink-0 ${statusContent.tone} ${updateStatus === "checking" || updateStatus === "downloading" ? "animate-spin" : ""}`} aria-hidden="true" />
              <div className="min-w-0 break-words">
                <p className="text-sm font-medium text-text-base">{statusContent.title}</p>
                <p className="mt-1 text-xs text-text-secondary">{statusContent.description}</p>
              </div>
            </div>
            {updateStatus === "downloading" && (
              <div className="mt-4 h-1.5 overflow-hidden rounded-full bg-hover-bg" aria-label={`下载进度 ${downloadPercent ?? 0}%`} role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={downloadPercent ?? 0}>
                <div className="h-full rounded-full bg-text-base transition-[width] duration-200" style={{ width: `${downloadPercent ?? 0}%` }} />
              </div>
            )}
          </div>
          <DialogFooter className="px-5 py-4">
            {(updateStatus === "idle" || updateStatus === "latest" || updateStatus === "unavailable" || updateStatus === "downloadFailed") && (
              <Button variant="outline" onClick={() => void checkUpdate()}>
                {updateStatus === "idle" || updateStatus === "latest" ? "检查更新" : "重新检查"}
              </Button>
            )}
            {updateStatus === "available" && (
              <Button onClick={() => void downloadUpdate()}>
                <Download className="size-3.5" aria-hidden="true" />
                下载更新
              </Button>
            )}
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <section className="pt-10">
        <h2 className="mb-6 text-lg font-semibold">{t("settings.about.developer.title")}</h2>
        <div className="grid gap-10 sm:grid-cols-2 sm:gap-8">
          <DeveloperBlock developer="eighteen" />
          <DeveloperBlock developer="designer" />
        </div>
        <a
          href={PROJECT_URL}
          onClick={(event) => {
            if ((window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__) {
              event.preventDefault();
              void openExternalUrl(PROJECT_URL);
            }
          }}
          className="mt-10 inline-flex items-center gap-2 text-xs text-text-secondary hover:text-text-base"
        >
          <Code2 className="h-3.5 w-3.5" />
          {t("settings.about.contact.github")}
          <ExternalLink className="h-3.5 w-3.5" />
        </a>
      </section>
    </div>
  );
}
