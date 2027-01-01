import { getVersion } from "@tauri-apps/api/app";
import { CircleUser, X } from "lucide-react";
import { useEffect, useRef, useState, type MouseEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { version as buildVersion } from "../../../package.json";
import { isTauri, openExternalUrl } from "../../api";
import {
  checkForAvailableUpdateInfo,
  downloadUpdateForNextShutdown,
  hasDownloadedUpdate,
  useUpdateState,
} from "../../update";
import { message } from "../message";
import { Button } from "../shadcn/button";
import { Dialog, DialogCloseIcon, DialogContent, DialogTitle, DialogTrigger } from "../shadcn/dialog";
import { Avatar, AvatarFallback, AvatarImage } from "../ui/Avatar";
import { CopyContactField } from "../ui/CopyContactField";
import { HoverInfo } from "../ui/HoverInfo";
import { SegmentedControl } from "./SegmentedControl";
import "./AboutSettings.css";

const PROJECT_URL = "https://github.com/eighteendreamer/DeepAgent-Studio";
const STACK = [
  { name: "Tauri", logo: new URL("../../runtime-logos/tauri.svg", import.meta.url).href },
  { name: "Rust", logo: new URL("../../runtime-logos/rust.svg", import.meta.url).href, mono: true },
  { name: "React", logo: new URL("../../runtime-logos/react.svg", import.meta.url).href },
  { name: "TypeScript", logo: new URL("../../runtime-logos/typescript.svg", import.meta.url).href },
  { name: "Vite", logo: new URL("../../runtime-logos/vite.svg", import.meta.url).href },
  { name: "DeepSeek API", logo: "/providers/deepseek.svg" },
  { name: "SQLite", logo: new URL("../../runtime-logos/sqlite.gif", import.meta.url).href },
  { name: "MCP", logo: new URL("../../runtime-logos/mcp.svg", import.meta.url).href, mono: true },
];

const OPEN_SOURCE_GROUPS = [
  {
    title: "coreArchitecture",
    items: [
      ["CC Switch", "farion1231/cc-switch", "https://github.com/farion1231/cc-switch"],
      ["Kun", "KunAgent/Kun", "https://github.com/KunAgent/Kun"],
      ["cockpit-tools", "jlcodes99/cockpit-tools", "https://github.com/jlcodes99/cockpit-tools"],
      ["CUA", "trycua/cua", "https://github.com/trycua/cua"],
      ["Codex", "openai/codex", "https://github.com/openai/codex"],
      ["Dify", "langgenius/dify", "https://github.com/langgenius/dify"],
      ["DeepSeek Harness", "deepseek-ai/deepseek-harness", "https://github.com/deepseek-ai/deepseek-harness"],
      ["Tianshu Harness", "Primordial-Order/Tianshu-harness", "https://github.com/Primordial-Order/Tianshu-harness"],
      ["NextCoWork", "AIDotNet/NextCoWork", "https://github.com/AIDotNet/NextCoWork"],
      ["OpenSkydive", "Mars-CRM-Agent/OpenSkydive", "https://github.com/Mars-CRM-Agent/OpenSkydive"],
      ["antigravity-computer-use", "CarlWilliam0112/antigravity-computer-use", "https://github.com/CarlWilliam0112/antigravity-computer-use"],
      ["claude-mem", "thedotmack/claude-mem", "https://github.com/thedotmack/claude-mem"],
      ["Navop", "feigeCode/navop", "https://github.com/feigeCode/navop"],
      ["AnySearch", "anysearch.com", "https://www.anysearch.com/"],
      ["Xboard", "mars-factory/Xboard", "https://github.com/mars-factory/Xboard"],
    ],
  },
  {
    title: "interfaceInteraction",
    items: [
      ["Warp", "warpdotdev/warp", "https://github.com/warpdotdev/warp"],
      ["file-viewer", "flyfish-dev/file-viewer", "https://github.com/flyfish-dev/file-viewer"],
      ["REA", "morluto/rea", "https://github.com/morluto/rea"],
      ["Penguin Magic", "leishifu666/Penguin-Magic", "https://github.com/leishifu666/Penguin-Magic"],
      ["shadcn/ui", "shadcn-ui/ui", "https://github.com/shadcn-ui/ui"],
      ["UIArc", "kuratlielia/uiarc", "https://github.com/kuratlielia/uiarc"],
    ],
  },
  {
    title: "codeGraphVisualization",
    items: [
      ["CodeGraph", "colbymchenry/codegraph", "https://github.com/colbymchenry/codegraph"],
      ["Gource", "acaudwell/gource", "https://github.com/acaudwell/gource"],
    ],
  },
  {
    title: "thirdPartyDependencies",
    items: [
      ["async-openai", "64bit/async-openai", "https://github.com/64bit/async-openai"],
      ["anthropic-sdk-rs", "Haleclipse/anthropic-sdk-rs", "https://github.com/Haleclipse/anthropic-sdk-rs"],
      ["ai-pet-7in1", "Houraiji9/ai-pet-7in1", "https://github.com/Houraiji9/ai-pet-7in1"],
      ["dbx", "t8y2/dbx", "https://github.com/t8y2/dbx"],
    ],
  },
] as const;

const CLAUDE_CODE_ORIGIN = {
  repository: "anthropics/claude-code",
  href: "https://github.com/anthropics/claude-code",
} as const;

const SOCIAL = [
  ["xiaohongshu", "xiaohongshu", "https://www.xiaohongshu.com/user/profile/6099461d000000000100a198"],
  ["douyin", "tiktok", "https://www.douyin.com/user/MS4wLjABAAAA52vL_DY6wZ88oy716GEdXpbu8vOxeaBaNoVaDokNC3E"],
  ["channels", "wechat-channels", "https://weixin.qq.com/sph/AYGvT3dlT"],
  ["bilibili", "bilibili", "https://space.bilibili.com/3537117812623519"],
  ["x", "twitter-x", "https://x.com/LeiShifu79071"],
] as const;

const SHORTCUTS = ["email", "wechat", "qq"] as const;
const CONTACTS = { eighteen: SHORTCUTS, designer: [...SHORTCUTS, "phone"] } as const;
type Developer = keyof typeof CONTACTS;
type Contact = typeof CONTACTS[Developer][number];
type Detail = "contact" | "support" | "account" | Contact;

function Mark({ name, size = 16 }: { name: string; size?: number }) {
  return (
    <svg aria-hidden="true" data-brand={name} width={size} height={size}>
      <use href={`/about/icons.svg#${name}`} />
    </svg>
  );
}

function ExternalLink({ href, label, className, children, hint = false }: {
  href: string; label: string; className: string; children: ReactNode; hint?: boolean;
}) {
  const { t } = useTranslation();
  function open(event: MouseEvent<HTMLAnchorElement>) {
    if (!isTauri()) return;
    event.preventDefault();
    void openExternalUrl(href).catch(() => message.error(t("settings.about.actions.openFailed")));
  }
  return (
    <HoverInfo content={hint ? label : null}>
      <a href={href} target="_blank" rel="noopener noreferrer" aria-label={label}
        className={className} onClick={open}>
        {children}
      </a>
    </HoverInfo>
  );
}

function ProjectVersion() {
  const { t } = useTranslation();
  const [version, setVersion] = useState(buildVersion);
  const { snapshot, busy, downloadable } = useUpdateState();
  const [status, setStatus] = useState("");
  useEffect(() => {
    if (isTauri()) void getVersion().then(setVersion).catch(() => setVersion(buildVersion));
  }, []);

  async function checkUpdate() {
    setStatus("");
    try {
      const found = await checkForAvailableUpdateInfo();
      if (hasDownloadedUpdate()) setStatus(t("titleBar.updateReady"));
      else if (!found) setStatus(t("settings.about.update.current"));
    } catch {
      setStatus(t("settings.about.update.failed"));
    }
  }

  async function downloadUpdate() {
    setStatus("");
    const downloaded = await downloadUpdateForNextShutdown();
    setStatus(t(downloaded ? "titleBar.updateReady" : "titleBar.updateDownloadFailed"));
  }

  const progress = snapshot.kind === "downloading" ? snapshot.progress.percent : undefined;
  const feedback = snapshot.kind === "available" || snapshot.kind === "downloading"
    ? t("settings.about.update.available", { version: snapshot.info.version }) : status;
  return (
    <section className="preference-card about-project" aria-label={t("settings.about.project.title")}>
      <img src="/logo.png" alt="" />
      <div>
        <h2>DeepAgent Studio</h2>
        <span>{t("settings.about.project.version", { version })}</span>
      </div>
      <nav aria-label={t("settings.about.project.title")}>
        <ExternalLink hint href={PROJECT_URL} label={t("settings.about.contact.github")} className="about-github">
          <Mark name="github" />
        </ExternalLink>
        <Button size="sm" variant="outline" className="preference-action" disabled={busy}
          onClick={downloadable ? downloadUpdate : checkUpdate}>
          {snapshot.kind === "checking" ? t("settings.about.update.checking")
            : snapshot.kind === "downloading" ? (progress == null ? t("titleBar.downloadingUpdate") : progress + "%")
            : downloadable ? t("titleBar.downloadUpdate") : t("settings.about.update.check")}
        </Button>
      </nav>
      {feedback && <p role="status">{feedback}</p>}
    </section>
  );
}

function DeveloperHeader({ developer, title, modal = false }: {
  developer: Developer; title: string; modal?: boolean;
}) {
  return (
    <>
      <img className="about-cover" src={`/about/${developer}.png`} alt="" />
      <Avatar className="about-face">
        <AvatarImage src={`/avatars/${developer}.png`} alt="" />
        <AvatarFallback><CircleUser size={24} aria-hidden /></AvatarFallback>
      </Avatar>
      {modal ? <DialogTitle>{title}</DialogTitle> : <h3>{title}</h3>}
    </>
  );
}

function Support({ developer }: { developer: Developer }) {
  const { t } = useTranslation();
  const [method, setMethod] = useState<"wechat" | "alipay">("wechat");
  const prefix = "settings.about.supportDialog";
  const label = t(`${prefix}.${method}`);
  return (
    <div className="about-support">
      <SegmentedControl label={t(`${prefix}.method`)} value={method} onChange={setMethod}
        options={[
          { value: "wechat", label: <><Mark name="wechat-pay" size={20} />{t(`${prefix}.wechat`)}</> },
          { value: "alipay", label: <><Mark name="alipay" size={20} />{t(`${prefix}.alipay`)}</> },
        ]} />
      <img key={method} src={`/support/${developer}-${method}.jpg`} alt={label} />
      <p aria-live="polite">{t(`${prefix}.scan`, { method: label })}</p>
    </div>
  );
}

function ContactMark({ field }: { field: Contact }) {
  return <Mark name={field === "email" ? "mail" : field} size={20} />;
}

function DeveloperCard({ developer }: { developer: Developer }) {
  const { t } = useTranslation();
  const prefix = `settings.about.developers.${developer}`;
  const name = t(`${prefix}.name`);
  const role = t(`${prefix}.role`);
  const github = t(`${prefix}.repository`);
  const handle = "@" + github.split("/").pop();
  const [{ detail, visit }, setView] = useState<{ detail: Detail; visit: number }>({ detail: "contact", visit: 0 });
  const origin = useRef<HTMLButtonElement>(null);
  const support = detail === "support";
  const account = detail === "account";
  const title = support ? t("settings.about.supportDialog.person", { name }) : name;

  function trigger(next: Detail) {
    return {
      "aria-haspopup": "dialog" as const,
      onClick(event: MouseEvent<HTMLButtonElement>) {
        origin.current = event.currentTarget;
        // A quick reopen can reuse the exiting dialog. Reset its content and initial focus.
        setView(view => ({ detail: next, visit: view.visit + 1 }));
      },
    };
  }

  return (
    <Dialog>
      <section className="rounded-xl border border-border-theme about-person" aria-label={name}>
        <DeveloperHeader developer={developer} title={name} />
        <p>{role}</p>
        {developer === "eighteen" ? (
          <div className="about-shortcuts">
            {SHORTCUTS.map(field => (
              <DialogTrigger key={field} {...trigger(field)}>
                <span><ContactMark field={field} /></span>
                {t(`settings.about.contactDialog.${field}`)}
              </DialogTrigger>
            ))}
          </div>
        ) : (
          <div className="about-social">
            {SOCIAL.map(([site, icon, url]) => {
              const label = t(`settings.about.social.${site}`);
              return (
                <ExternalLink key={site} href={url} className="about-platform" hint={site === "channels"}
                  label={site === "channels" ? t("settings.about.social.channelHint") : site === "x" ? "X " + label : label}>
                  <Mark name={icon} />{label}
                </ExternalLink>
              );
            })}
            <DialogTrigger {...trigger("account")} className="about-platform">
              <Mark name="wechat" />{t("settings.about.social.account")}
            </DialogTrigger>
          </div>
        )}
        <footer>
          <ExternalLink hint href={github} className="about-github" label={t("settings.about.contact.repository", { handle })}>
            <Mark name="github" /><span>{handle}</span>
          </ExternalLink>
          <DialogTrigger {...trigger("contact")} className="preference-action">{t("settings.about.actions.contact")}</DialogTrigger>
          <DialogTrigger {...trigger("support")} className="preference-action">{t("settings.about.actions.support")}</DialogTrigger>
        </footer>
      </section>
      <DialogContent motionTrigger={origin} className={account ? "about-modal about-account" : "about-modal"}
        aria-label={account ? t("settings.about.social.follow") : title}>
        <DialogCloseIcon className="ui-icon-filled" aria-label={t("settings.about.actions.close")}><X size={16} aria-hidden /></DialogCloseIcon>
        {account ? (
          <>
            <DialogTitle><Mark name="wechat" size={20} />{t("settings.about.social.follow")}</DialogTitle>
            <img width={172} height={172} src="/about/lsf-account.jpg" alt={t("settings.about.lsfDesignDaily")} />
            <p>{t("settings.about.lsfDesignDaily")}</p>
          </>
        ) : (
          <>
            <DeveloperHeader developer={developer} title={title} modal />
            {support ? <Support key={visit} developer={developer} /> : (
              <>
                <p>{role}</p>
                <div key={visit} className="about-contacts">
                  {CONTACTS[developer].map(field => (
                    <CopyContactField key={field} autoFocus={detail === field} icon={<ContactMark field={field} />}
                      label={t(`settings.about.contactDialog.${field}`)} value={t(`${prefix}.contact.${field}`)} />
                  ))}
                </div>
              </>
            )}
          </>
        )}
      </DialogContent>
    </Dialog>
  );
}

function OpenSourceAcknowledgements() {
  const { t } = useTranslation();
  return (
    <section className="about-acknowledgements" aria-labelledby="about-acknowledgements-title">
      <div className="about-acknowledgements-heading">
        <div>
          <h2 id="about-acknowledgements-title" className="preference-heading">{t("settings.about.acknowledgements.title")}</h2>
          <p>{t("settings.about.acknowledgements.description")}</p>
        </div>
        <span className="about-acknowledgements-count">{t("settings.about.acknowledgements.count", { count: OPEN_SOURCE_GROUPS.reduce((total, group) => total + group.items.length, 0) })}</span>
      </div>
      <div className="about-origin">
        <div className="about-origin-copy">
          <span className="about-origin-icon"><Mark name="github" size={17} /></span>
          <div>
            <strong>{t("settings.about.acknowledgements.origin")}</strong>
          </div>
        </div>
        <ExternalLink href={CLAUDE_CODE_ORIGIN.href} label={t("settings.about.acknowledgements.openOrigin")} className="about-origin-link">
          {t("settings.about.acknowledgements.viewOrigin")}
        </ExternalLink>
      </div>
      <div className="about-acknowledgements-groups">
        {OPEN_SOURCE_GROUPS.map(group => (
          <section key={group.title} className="about-acknowledgements-group" aria-labelledby={`about-ack-${group.title}`}>
            <h3 id={`about-ack-${group.title}`}>{t(`settings.about.acknowledgements.groups.${group.title}`)}</h3>
            <div className="about-acknowledgements-grid">
              {group.items.map(([name, repository, href]) => (
                <ExternalLink key={href} href={href} label={t("settings.about.acknowledgements.openRepository", { name })} className="about-acknowledgement">
                  <span className="about-acknowledgement-icon"><Mark name="github" size={16} /></span>
                  <span className="about-acknowledgement-copy">
                    <strong>{name}</strong>
                    <small>{repository}</small>
                  </span>
                </ExternalLink>
              ))}
            </div>
          </section>
        ))}
      </div>
      <p className="about-acknowledgements-note">{t("settings.about.acknowledgements.note")}</p>
    </section>
  );
}

export function AboutSettings() {
  const { t } = useTranslation();
  return (
    <div className="preference-block about-settings">
      <h1>{t("settings.tabs.about")}</h1>
      <ProjectVersion />
      <section>
        <h2 className="preference-heading mb-3">{t("settings.about.stack.title")}</h2>
        <ul className="rounded-xl border border-border-theme about-stack">
          {STACK.map(item => (
            <li key={item.name}>
              <img src={item.logo} alt="" className={item.mono ? "dark:invert" : undefined} />
              {item.name}
            </li>
          ))}
        </ul>
      </section>
      <section>
        <h2 className="preference-heading mb-3">{t("settings.about.developer.title")}</h2>
        <div className="preference-pair about-team">
          <DeveloperCard developer="eighteen" />
          <DeveloperCard developer="designer" />
        </div>
      </section>
      <OpenSourceAcknowledgements />
    </div>
  );
}
