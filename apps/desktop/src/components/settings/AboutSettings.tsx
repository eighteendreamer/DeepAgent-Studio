import {
  CircleUser,
  Code2,
  ExternalLink,
  RefreshCw,
  Star,
  X,
} from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { openExternalUrl } from "../../api";
import { getVersion } from "@tauri-apps/api/app";
import { useUpdateState, hasDownloadedUpdate, checkForAvailableUpdateInfo, downloadUpdateForNextShutdown } from "../../update";

import {
  Dialog,
  DialogCloseIcon,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "../shadcn/dialog";
import { Avatar, AvatarFallback, AvatarImage } from "../ui/Avatar";
import { CopyContactField } from "../ui/CopyContactField";
import { Button } from "../shadcn/button";

const PROJECT_URL = "https://github.com/eighteendreamer/DeepAgent-Studio";

const STACK = [
  { name: "Tauri", version: "v2", logo: new URL("../../runtime-logos/tauri.svg", import.meta.url).href },
  { name: "React + TypeScript", version: "19.3 + 5.x", logo: new URL("../../runtime-logos/react.svg", import.meta.url).href },
  { name: "Rust", version: "stable", logo: new URL("../../runtime-logos/rust.svg", import.meta.url).href, invertDark: true },
  { name: "Vite", version: "v5", logo: new URL("../../runtime-logos/vite.svg", import.meta.url).href },
  { name: "DeepSeek API", version: "原生模型层", logo: "/providers/deepseek.svg" },
  { name: "SQLite + MCP", version: "持久化与工具扩展", logo: new URL("../../runtime-logos/sqlite.gif", import.meta.url).href },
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
      <DialogTrigger className="preference-action inline-flex items-center">
        <CircleUser className="h-4 w-4" />
        {t("settings.about.actions.contact")}
      </DialogTrigger>
      <DialogContent>
        <DialogHeader className="items-center">
          <div className="min-w-0">
            <DialogTitle>{t("settings.about.contactDialog.title")}</DialogTitle>
            <DialogDescription>{t(`${prefix}.name`)}</DialogDescription>
          </div>
          <DialogCloseIcon aria-label={t("settings.about.actions.close")}>
            <X size={16} strokeWidth={1.8} aria-hidden />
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
      <DialogTrigger className="preference-action inline-flex items-center">
        <Star className="h-4 w-4" />
        {t("settings.about.actions.support")}
      </DialogTrigger>
      <DialogContent className="max-w-[520px]">
        <DialogHeader className="items-center pt-6">
          <DialogTitle>{t("settings.about.supportDialog.title")}</DialogTitle>
          <DialogCloseIcon aria-label={t("settings.about.actions.close")}>
            <X size={16} strokeWidth={1.8} aria-hidden />
          </DialogCloseIcon>
        </DialogHeader>
        <div className="flex flex-col items-center gap-5 px-6 pb-6 text-center">
          <div className="w-full text-left">
            <p className="text-[15px] font-medium leading-[22px]">{t(`${prefix}.name`)}</p>
            <DialogDescription className="leading-[18px]">{t("settings.about.supportDialog.heading")}</DialogDescription>
          </div>
          {DEVELOPER_ASSETS[developer].hasSupport ? (
            <div className="grid w-full grid-cols-2 gap-4">
              <figure className="min-w-0">
                <div className="overflow-hidden rounded-[16px] bg-hover-bg">
                  <img
                    src={DEVELOPER_ASSETS[developer].wechatQr}
                    alt={t("settings.about.supportDialog.wechat")}
                    className="block aspect-square h-auto w-full object-cover object-center"
                  />
                </div>
                <figcaption className="mt-2 text-xs text-text-secondary">{t("settings.about.supportDialog.wechat")}</figcaption>
              </figure>
              <figure className="min-w-0">
                <div className="overflow-hidden rounded-[16px] bg-hover-bg">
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
            <div className="flex h-44 w-full items-center justify-center rounded-[16px] bg-hover-bg text-sm text-text-secondary">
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
    <section className="min-w-0 rounded-xl border border-border-theme p-5 flex flex-col gap-4">
      <div className="flex items-center gap-3">
        <DeveloperAvatar developer={developer} />
        <div>
          <h3 className="text-base font-semibold">{t(`${prefix}.name`)}</h3>
          <p className="mt-1 text-xs text-text-secondary">{t(`${prefix}.role`)}</p>
        </div>
        <a
          href={t(`${prefix}.repository`)}
          onClick={(event) => {
            if ((window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__) {
              event.preventDefault();
              void openExternalUrl(t(`${prefix}.repository`));
            }
          }}
          className="ml-auto inline-flex shrink-0 items-center gap-2 truncate text-xs text-text-secondary hover:text-text-base"
        >
          <Code2 className="h-3.5 w-3.5 shrink-0" />
          <span className="truncate">{t("settings.about.contact.repository")}</span>
          <ExternalLink className="h-3.5 w-3.5 shrink-0" />
        </a>
      </div>
      <p className="text-[13px] leading-[18px] text-text-secondary">{t(`${prefix}.bio`)}</p>
      <div className="mt-auto flex flex-wrap gap-3">
        <ContactDialog developer={developer} />
        <SupportDialog developer={developer} />
      </div>
    </section>
  );
}

export function AboutSettings() {
  const { t } = useTranslation();
  const [appVersion, setAppVersion] = useState<string | null>(null);
  useEffect(() => { getVersion().then(setAppVersion).catch(() => setAppVersion(null)); }, []);
  const { snapshot, busy, downloadable } = useUpdateState();
  const update = snapshot.kind === "available" || snapshot.kind === "downloading" ? snapshot.info : null;
  const downloadPercent = snapshot.kind === "downloading" ? snapshot.progress.percent : undefined;
  const [messageText, setMessageText] = useState<string | null>(null);
  const checkUpdate = async () => {
    setMessageText(null);
    try {
      const found = await checkForAvailableUpdateInfo();
      setMessageText(hasDownloadedUpdate() ? "更新已下载，将在退出应用时安装"
        : found ? `发现新版本 ${found.version}` : "当前已是最新版本");
    } catch {
      setMessageText("更新检查失败，请稍后重试");
    }
  };
  const downloadUpdate = async () => {
    setMessageText(null);
    const downloaded = await downloadUpdateForNextShutdown();
    setMessageText(downloaded ? "更新已下载，将在退出应用时安装" : "更新下载失败，请重试");
  };

  return (
    <div className="preference-block">
      <h1>{t("settings.tabs.about")}</h1>
      <section aria-label={t("settings.about.project.title")} className="rounded-xl border border-border-theme px-6 py-5">
        <div className="flex flex-wrap items-center gap-[18px]">
          <img src="/logo.png" alt="" className="size-[58px]" />
          <div className="mr-auto">
            <h2 className="mb-[5px] text-2xl font-bold leading-8">DeepAgent Studio</h2>
            <span className="block text-sm text-text-secondary">{appVersion ? t("settings.about.project.version", { version: appVersion }) : "—"}</span>
          </div>
          <a
            href={PROJECT_URL}
            onClick={(event) => {
              if ((window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__) {
                event.preventDefault();
                void openExternalUrl(PROJECT_URL);
              }
            }}
            className="preference-action inline-flex items-center"
          >
            {t("settings.about.contact.github")}
            <ExternalLink className="h-3.5 w-3.5" />
          </a>
        </div>
        <p className="my-[13px] border-y border-border-theme py-[13px] text-sm text-text-secondary">
          {t("settings.about.project.description")}
        </p>
        <div className="flex flex-wrap items-center gap-2.5 text-sm">
          <RefreshCw size={18} className="text-text-secondary" aria-hidden />
          <span>{update ? `可更新到 ${update.version}` : "软件更新"}</span>
          <Button size="sm" variant="outline" className="preference-action ml-auto" disabled={busy} onClick={() => void checkUpdate()}>{snapshot.kind === "checking" ? "检查中…" : "检查更新"}</Button>
          {downloadable && <Button size="sm" className="h-8 rounded-full" disabled={busy} onClick={() => void downloadUpdate()}>{snapshot.kind === "downloading" ? (downloadPercent == null ? "下载中…" : downloadPercent + "%") : "下载更新"}</Button>}
          {messageText && <span role="status" className="basis-full text-sm text-text-secondary">{messageText}</span>}
        </div>
      </section>
      <section>
        <h2 className="preference-heading mb-3">{t("settings.about.stack.title")}</h2>
        <div className="preference-card">
          {STACK.map((_, index) => index % 2 === 0 && (
            <div key={index} className="preference-pair gap-x-8">
              {STACK.slice(index, index + 2).map((item) => (
                <div key={item.name} className="flex min-w-0 items-center gap-3 py-[15px]">
                  <img src={item.logo} alt="" className={`size-[18px] shrink-0 object-contain ${item.invertDark ? "dark:invert" : ""}`} />
                  <span className="truncate text-sm font-medium">{item.name}</span>
                  <span className="ml-auto shrink-0 text-xs text-text-secondary">{item.version}</span>
                </div>
              ))}
            </div>
          ))}
        </div>
      </section>
      <section>
        <h2 className="mb-5 preference-heading">{t("settings.about.developer.title")}</h2>
        <div className="preference-pair gap-[18px]">
          <DeveloperBlock developer="eighteen" />
          <DeveloperBlock developer="designer" />
        </div>
      </section>
    </div>
  );
}
