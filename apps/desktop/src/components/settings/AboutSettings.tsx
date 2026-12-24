import {
  CircleUser,
  Code2,
  ExternalLink,
  LoaderCircle,
  RefreshCw,
  Star,
  X,
} from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { getVersion } from "@tauri-apps/api/app";
import { openExternalUrl } from "../../api";
import { useUpdateState, hasDownloadedUpdate, checkForAvailableUpdateInfo, downloadUpdateForNextShutdown } from "../../update";
import { message } from "../message";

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
  { name: "React + TypeScript", version: "18.3 + 5.x", logo: new URL("../../runtime-logos/react.svg", import.meta.url).href },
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
  const [appVersion, setAppVersion] = useState<string | null>(null);
  useEffect(() => { getVersion().then(setAppVersion).catch(() => setAppVersion(null)); }, []);
  const { snapshot, busy } = useUpdateState();
  const checkUpdate = async () => {
    if (busy) return;
    try {
      const found = await checkForAvailableUpdateInfo();
      if (hasDownloadedUpdate()) {
        message.success("更新已下载，退出应用时自动安装");
        return;
      }
      if (!found) {
        message.info("当前已是最新版本");
        return;
      }
      message.success(`发现新版本 ${found.version}，正在下载`);
      const downloaded = await downloadUpdateForNextShutdown();
      if (downloaded) {
        message.success("更新已下载，退出应用时自动安装");
      } else {
        message.error("更新下载失败，请稍后重试");
      }
    } catch {
      message.error("更新检查失败，请稍后重试");
    }
  };

  return (
    <div className="pb-20">
      <section className="border-b border-border-theme pb-10">
        <div className="flex items-baseline justify-between gap-4">
          <h1 className="text-2xl font-semibold text-text-base">DeepAgent Studio</h1>
          <div className="flex items-center gap-2">
            <span className="text-xs text-text-secondary">{appVersion ? t("settings.about.project.version", { version: appVersion }) : "—"}</span>
            <Button size="sm" variant="outline" className="h-8 gap-1.5" disabled={busy} onClick={() => void checkUpdate()}>
              {busy ? <LoaderCircle className="size-3.5 animate-spin" aria-hidden="true" /> : <RefreshCw className="size-3.5" aria-hidden="true" />}
              {snapshot.kind === "downloading" ? "下载中" : "检查更新"}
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
            {STACK.map((item) => (
              <div key={item.name} className="flex min-w-0 items-center gap-3 py-1">
                <img src={item.logo} alt="" className={`size-[18px] shrink-0 object-contain ${item.invertDark ? "dark:invert" : ""}`} />
                <span className="truncate text-sm font-medium">{item.name}</span>
                <span className="ml-auto shrink-0 text-xs text-text-secondary">{item.version}</span>
              </div>
            ))}
          </div>
        </div>
      </section>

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
