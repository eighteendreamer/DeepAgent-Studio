import { useEffect, useId, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { Plus, SquareMousePointer, Trash2, X } from "lucide-react";
import { BROWSER_SETTINGS_CHANGED_EVENT, getBrowserSettings, setBrowserSettings, type BrowserAccessRule, type WorkspaceBrowserSettings } from "../../api";
import { Dialog, DialogCloseIcon, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "../shadcn/dialog";
import { Button } from "../shadcn/button";
import { Input } from "../shadcn/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "../shadcn/select";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { BrowserData } from "./BrowserData";
import { BrowserProfile } from "./BrowserProfile";
import { BrowserTransfer } from "./BrowserTransfer";

function SettingsRow({ label, children }: { label: string; children: ReactNode }) {
  return <div className="flex min-h-[56px] flex-wrap items-center justify-between gap-3 py-2.5">
    <span className="text-sm font-medium text-text-base">{label}</span>
    {children}
  </div>;
}

function DomainList({ title, description, domains, busy, save }: {
  title: string;
  description: string;
  domains: string[];
  busy: boolean;
  save: (domains: string[]) => Promise<boolean>;
}) {
  const { t } = useTranslation();
  const [draft, setDraft] = useState("");
  return <section className="border-t border-border-theme py-4">
    <h2 className="text-sm font-medium text-text-base">{title}</h2>
    <p className="mt-1 text-sm text-text-secondary">{description}</p>
    <form className="mt-3 flex items-center gap-2" onSubmit={async event => {
      event.preventDefault();
      const domain = draft.trim();
      if (domain && await save([...domains, domain])) setDraft("");
    }}>
      <Input aria-label={title} placeholder="example.com" value={draft} disabled={busy}
        onChange={event => setDraft(event.target.value)} className="min-w-0 flex-1" />
      <Button variant="secondary" type="submit" disabled={busy || !draft.trim()}>{t("settings.browser.add")}</Button>
    </form>
    {domains.length > 0 && <ul className="mt-3 divide-y divide-border-theme">
      {domains.map(domain => <li key={domain} className="flex items-center justify-between gap-2 py-1.5 text-sm">
        <span className="min-w-0 break-all">{domain}</span>
        <Button type="button" size="sm" variant="ghost" disabled={busy}
          aria-label={`${t("settings.browser.remove")} ${domain}`}
          onClick={() => void save(domains.filter(value => value !== domain))}>{t("settings.browser.remove")}</Button>
      </li>)}
    </ul>}
  </section>;
}

function RuleSelect({ label, value, busy, change, reset }: {
  label: string; value: BrowserAccessRule; busy: boolean; change: (rule: BrowserAccessRule) => void;
  reset?: () => void;
}) {
  const { t } = useTranslation();
  return <Select value={value} onValueChange={v => v === "reset" ? reset?.() : change(v as BrowserAccessRule)}>
    <SelectTrigger disabled={busy} aria-label={label} className="w-36">
      <SelectValue placeholder={t(`settings.browser.${value}`)} />
    </SelectTrigger>
    <SelectContent>
      {reset && <SelectItem value="reset">{t("settings.browser.followDefault")}</SelectItem>}
      {(["ask", "allow", "block"] as const).map(rule =>
        <SelectItem key={rule} value={rule}>{t(`settings.browser.${rule}`)}</SelectItem>)}
    </SelectContent>
  </Select>;
}

const extraPermissions = ["downloads", "webmcp_sites", "cameras", "microphones"] as const;
const sitePermissions = ["origins", ...extraPermissions] as const;
type SitePermission = typeof sitePermissions[number];
type SiteRules = Partial<Record<SitePermission, BrowserAccessRule>>;
const ruleDots = {
  inherit: "before:bg-zinc-400",
  ask: "before:bg-zinc-400",
  allow: "before:bg-emerald-500",
  block: "before:bg-red-600",
};

function PermissionField({ label, value, disabled, onChange }: {
  label: string;
  value?: BrowserAccessRule;
  disabled: boolean;
  onChange: (value?: BrowserAccessRule) => void;
}) {
  const { t } = useTranslation();
  const id = useId();
  const text = (key: keyof typeof ruleDots) => t(`settings.browser.${key === "inherit" ? "defaultSetting" : key}`);
  return <div className="grid gap-1.5">
    <label htmlFor={id} className="text-[13px] font-medium leading-5">{label}</label>
    <Select value={value ?? "inherit"} onValueChange={v => onChange(v === "inherit" ? undefined : v as BrowserAccessRule)}>
      <SelectTrigger id={id} aria-label={label} disabled={disabled}
        className="h-9 rounded-lg border border-border-theme px-2.5 text-[13px]">
        <span className={value ? "text-text-base" : "text-text-secondary"}>{text(value ?? "inherit")}</span>
      </SelectTrigger>
      <SelectContent align="end" collisionPadding={12}
        className="max-h-[var(--radix-dropdown-menu-content-available-height)] min-w-[180px] overflow-y-auto rounded-2xl p-1.5">
        {(["inherit", "ask", "allow", "block"] as const).map(key =>
          <SelectItem key={key} value={key}
            className={`gap-2 py-1.5 pl-2 pr-8 before:size-2 before:shrink-0 before:rounded-full before:content-[''] ${ruleDots[key]} [&>span]:left-auto [&>span]:right-2`}>
            {text(key)}
          </SelectItem>)}
      </SelectContent>
    </Select>
  </div>;
}

function WebsiteRules({ settings, busy, save, error }: {
  settings: WorkspaceBrowserSettings; busy: boolean; error: string;
  save: (patch: Partial<WorkspaceBrowserSettings["policy"]>) => Promise<boolean>;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState("");
  const [rules, setRules] = useState<SiteRules>({});
  const [more, setMore] = useState(false);
  const dialogId = useId();
  const hasCustomRule = sitePermissions.some(key => rules[key] !== undefined);
  const [invalid, setInvalid] = useState("");
  const { origins, default_access, webmcp_enabled } = settings.policy;
  const [permitted, setPermitted] = useState<boolean | null>(null);
  useEffect(() => {
    if (!("__TAURI_INTERNALS__" in window)) { setPermitted(true); return; }
    const refresh = () => void invoke<boolean>("browser_webmcp_permitted").then(setPermitted).catch(() => setPermitted(false));
    refresh();
    window.addEventListener("focus", refresh);
    return () => window.removeEventListener("focus", refresh);
  }, []);
  type Devices = Record<"cameras" | "microphones", "allowed" | "denied" | "unknown">;
  const [devices, setDevices] = useState<Devices | null>(null);
  useEffect(() => {
    if (!("__TAURI_INTERNALS__" in window)) return;
    const refresh = () => void invoke<Devices | null>("browser_device_status").then(setDevices).catch(() => setDevices(null));
    refresh();
    window.addEventListener("focus", refresh);
    return () => window.removeEventListener("focus", refresh);
  }, []);
  const sites = Array.from(new Set(sitePermissions.flatMap(key => Object.keys(settings.policy[key] ?? {}))));
  const browse = t("settings.browser.browse");
  const permissionLabel = (key: SitePermission) => key === "origins" ? browse :
    t(`settings.browser.${key === "downloads" ? "downloadPermission" : key}`);
  const deviceHint = (key: SitePermission) => {
    if (key !== "cameras" && key !== "microphones") return null;
    const status = devices?.[key];
    if (!status || status === "allowed") return null;
    return <p className="mt-1 text-xs text-text-secondary">
      {t(status === "denied" ? "settings.browser.noDevice" : "settings.browser.deviceUnknown")}
    </p>;
  };
  const restricted = (site: string) => {
    const host = new URL(site).hostname;
    const matches = (domain: string) => host === domain || host.endsWith("." + domain);
    return settings.blocked_domains.some(matches) || (settings.allowed_domains.length > 0 && !settings.allowed_domains.some(matches));
  };
  async function add() {
    let origin: string;
    try {
      if (!/^https?:\/\/[^/?#@*\\\s%]+\/?$/i.test(draft.trim())) throw Error();
      origin = new URL(draft.trim()).origin;
    } catch { setInvalid(t("settings.browser.invalid")); return; }
    if (sites.includes(origin)) { setInvalid(t("settings.browser.duplicate")); return; }
    if (!hasCustomRule || busy) return;
    const patch: Partial<Pick<WorkspaceBrowserSettings["policy"], SitePermission>> = {};
    for (const key of sitePermissions) {
      const rule = rules[key];
      if (rule) patch[key] = { ...settings.policy[key], [origin]: rule };
    }
    if (await save(patch)) setOpen(false);
  }
  const columns = "grid grid-cols-[minmax(0,1fr)_minmax(7rem,9rem)_2rem] items-center gap-2 px-3 py-3";
  return <section className="my-12">
    <div className="mb-3 flex items-start justify-between gap-3">
      <div><h2 className="text-sm font-semibold">{t("settings.browser.sites")}</h2>
        <p className="mt-1 text-sm text-text-secondary">{t("settings.browser.sitesDesc")}</p></div>
      <Button variant="secondary" size="sm" disabled={busy} onClick={() => {
        setDraft(""); setRules({}); setMore(false); setInvalid(""); setOpen(true);
      }}><Plus size={15} />{t("settings.browser.add")}</Button>
    </div>
    <div className="mb-4 flex items-center gap-4 border-t border-border-theme pt-4 text-sm">
      <div className="flex-1">
        <h3 className="font-medium">{t("settings.browser.webmcp")}</h3>
        <p className="mt-1 text-xs text-text-secondary">{t(permitted === false ? "settings.browser.managed" : "settings.browser.toolsHint")}</p>
      </div>
      <ToggleSwitch aria-label={t("settings.browser.webmcp")} checked={!!permitted && !!webmcp_enabled}
        disabled={busy || !permitted || webmcp_enabled == null} onChange={() => void save({ webmcp_enabled: !webmcp_enabled })} />
    </div>
    <div className="divide-y divide-border-theme rounded-xl border border-border-theme text-sm">
      <div className={columns + " text-text-secondary"}><span>{t("settings.browser.site")}</span><span>{browse}</span></div>
      <div className={columns}><span>{t("settings.browser.default")}</span>
        <RuleSelect label={browse} busy={busy} value={default_access} change={v => void save({ default_access: v })} />
      </div>
      <div className={columns}><span>{t("settings.browser.defaultDownload")}</span>
        <RuleSelect label={t("settings.browser.defaultDownload")} busy={busy} value={settings.policy.default_download ?? "ask"} change={v => void save({ default_download: v })} />
      </div>
      {sites.map(site => <div key={site} className={columns}>
        <div className="break-all">{site}{restricted(site) && <p className="text-xs text-text-secondary">{t("settings.browser.restricted")}</p>}</div>
        <RuleSelect label={site} value={origins[site] ?? default_access} busy={busy} change={v => void save({ origins: { ...origins, [site]: v } })}
          reset={origins[site] ? () => {
            const updated = { ...origins };
            delete updated[site];
            void save({ origins: updated });
          } : undefined} />
        <Button variant="ghost" size="sm" disabled={busy || (!permitted && !!settings.policy.webmcp_sites?.[site])}
          title={t("settings.browser.remove")}
          aria-label={t("settings.browser.remove") + " " + site}
          onClick={() => {
            const patch = Object.fromEntries(sitePermissions.map(key => {
              const updated = { ...settings.policy[key] }; delete updated[site]; return [key, updated];
            }));
            void save(patch);
          }}><Trash2 size={15} /></Button>
        <details className="col-span-3">
          <summary className="cursor-pointer text-xs text-text-secondary">{t("settings.browser.morePermissions")}</summary>
          {extraPermissions.map(key => {
            const device = key === "cameras" || key === "microphones";
            if (device && !devices) return null;
            const rules = settings.policy[key] ?? {};
            const fallback = key === "downloads" ? settings.policy.default_download :
              key === "webmcp_sites" && !webmcp_enabled ? "block" : "ask";
            const title = permissionLabel(key);
            return <div key={key}>
              <SettingsRow label={title}>
                <RuleSelect label={title + " " + site} value={rules[site] ?? fallback ?? "ask"}
                  reset={rules[site] ? () => {
                    const updated = { ...rules };
                    delete updated[site];
                    void save({ [key]: updated });
                  } : undefined}
                  busy={busy || (key === "webmcp_sites" && !permitted)} change={v => void save({[key]:{...rules,[site]:v}})} />
              </SettingsRow>
              {deviceHint(key)}
            </div>;
          })}
        </details>
      </div>)}
    </div>
    <Dialog open={open} onOpenChange={next => { if (!busy) setOpen(next); }}>
      <DialogContent aria-labelledby={dialogId} aria-describedby={dialogId + "-desc"}
        backdropClassName="bg-black/15" className="max-w-[420px] rounded-[20px] text-text-base">
        <DialogHeader className="shrink-0 px-5 pb-3 pt-5">
          <div>
            <DialogTitle id={dialogId} className="text-lg leading-6">{t("settings.browser.newSite")}</DialogTitle>
            <DialogDescription id={dialogId + "-desc"} className="mt-1.5">{t("settings.browser.newSiteDesc")}</DialogDescription>
          </div>
          <DialogCloseIcon disabled={busy} aria-label={t("settings.browser.closeDialog")} className="-mr-2 -mt-2">
            <X size={14} />
          </DialogCloseIcon>
        </DialogHeader>
        <form className="flex min-h-0 flex-col" onSubmit={e => { e.preventDefault(); void add(); }}>
          <div className="grid min-h-0 gap-3 overflow-y-auto px-5">
            <div className="grid gap-1.5">
              <label htmlFor={dialogId + "-site"} className="text-[13px] font-medium leading-5">{t("settings.browser.site")}</label>
              <Input id={dialogId + "-site"} autoFocus placeholder="https://example.com" disabled={busy}
                className="h-9 px-2.5 shadow-none focus:border-text-tertiary" autoComplete="off" spellCheck={false}
                aria-invalid={!!invalid} value={draft} onChange={e => { setDraft(e.target.value); setInvalid(""); }} />
            </div>
            {sitePermissions.map(key => {
              if (key !== "origins" && !more) return null;
              const device = key === "cameras" || key === "microphones";
              if (device && !devices) return null;
              const managed = key === "webmcp_sites" && !permitted;
              return <div key={key}>
                <PermissionField label={permissionLabel(key)} value={rules[key]} disabled={busy || managed}
                  onChange={value => setRules(old => ({ ...old, [key]: value }))} />
                {managed && <p className="mt-1 text-xs text-text-secondary">{t("settings.browser.managed")}</p>}
                {deviceHint(key)}
              </div>;
            })}
            {(invalid || error) ? <p role="alert" className="break-words text-xs text-destructive">{invalid || error}</p>
              : draft.trim() && !hasCustomRule && <p className="text-xs text-text-secondary">{t("settings.browser.choosePermission")}</p>}
          </div>
          <DialogFooter className="shrink-0 flex-wrap items-center px-5 pb-4 pt-3">
            <Button variant="ghost" className="mr-auto text-text-secondary" aria-expanded={more}
              onClick={() => setMore(!more)}>{t(more ? "settings.browser.lessOptions" : "settings.browser.moreOptions")}</Button>
            <Button variant="secondary" disabled={busy} onClick={() => setOpen(false)}>{t("settings.browser.cancel")}</Button>
            <Button type="submit" disabled={busy || !draft.trim() || !hasCustomRule}>{t("settings.browser.add")}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  </section>;
}

export function BrowserSettings() {
  const { t } = useTranslation();
  const [settings, setSettings] = useState<WorkspaceBrowserSettings | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    let active = true;
    const refresh = () => void getBrowserSettings().then(value => {
      if (active) setSettings(old => old?.policy && old.policy.revision > value.policy?.revision ? old : value);
    })
      .catch(cause => { if (active) setError(String(cause)); });
    refresh();
    const stop = "__TAURI_INTERNALS__" in window ? listen(BROWSER_SETTINGS_CHANGED_EVENT, refresh).then(unlisten => {
      if (active) refresh();
      return unlisten;
    }) : null;
    return () => { active = false; void stop?.then(unlisten => unlisten()); };
  }, []);

  async function save(patch: Partial<WorkspaceBrowserSettings>): Promise<boolean> {
    if (!settings || busy) return false;
    setBusy(true);
    setError("");
    try {
      const saved = await setBrowserSettings({ ...settings, ...patch });
      setSettings(old => old && old.policy.revision > saved.policy.revision ? old : saved);
      return true;
    } catch (cause) {
      const reason = String(cause);
      setError(reason.includes("browser_settings_conflict") ? t("settings.browser.conflict")
        : reason.includes("browser_invalid_origin") ? t("settings.browser.invalid") : reason);
      await getBrowserSettings().then(value => {
        setSettings(old => old && old.policy.revision > value.policy.revision ? old : value);
      }).catch(() => {});
      return false;
    } finally {
      setBusy(false);
    }
  }

  const policy = settings?.policy;
  const savePolicy = (patch: Partial<WorkspaceBrowserSettings["policy"]>) =>
    policy ? save({ policy: { ...policy, ...patch } }) : Promise.resolve(false);
  return <div className="mx-auto max-w-[728px] pb-20 text-text-base [&_[role=switch][aria-checked=true]]:bg-[#1683fa]">
    <h1 className="text-[27px] font-semibold text-text-base">{t("settings.browser.title")}</h1>
    {error && <p role="alert" className="text-sm text-destructive">{error}</p>}
    {settings && !settings.policy && <p role="alert">{t("settings.browser.restart")}</p>}
    {settings && policy && <>
      <div className="mt-8 flex items-center gap-4">
        <SquareMousePointer size={34} strokeWidth={1.7} />
        <div className="flex-1 text-sm"><h2 className="font-semibold">{t("settings.browser.title")}</h2>
          <p className="mt-1 text-text-secondary">{t(!settings.enabled ? "settings.browser.disabled" :
            settings.policy.ai_enabled ? "settings.browser.ai" : "settings.browser.aiOff")}</p></div>
        <ToggleSwitch aria-label={t("settings.browser.ai")} checked={settings.enabled && settings.policy.ai_enabled}
          disabled={busy || !settings.enabled} onChange={() => void save({ policy: { ...settings.policy, ai_enabled: !settings.policy.ai_enabled } })} />
      </div>
      <section className="mt-12">
        <h2 className="mb-2 text-sm font-semibold">{t("settings.browser.general")}</h2>
        <div className="divide-y divide-border-theme border-t border-border-theme">
          {(["web_links", "local_links"] as const).map(key => {
            const label = t(`settings.browser.${key}`);
            return <SettingsRow label={label} key={key}>
              <Select value={policy[key] ?? "builtin"} onValueChange={v => void savePolicy({ [key]: v })}>
                <SelectTrigger className="w-44" aria-label={label} disabled={busy || !policy[key]}>
                  <SelectValue placeholder={t(`settings.browser.${policy[key] ?? "builtin"}`)} />
                </SelectTrigger>
                <SelectContent>
                  {(["builtin", "system"] as const).map(target =>
                    <SelectItem key={target} value={target}>{t(`settings.browser.${target}`)}</SelectItem>)}
                </SelectContent>
              </Select>
            </SettingsRow>;
          })}
          <SettingsRow label={t("settings.browser.full")}>
            <ToggleSwitch aria-label={t("settings.browser.full")} checked={policy.show_full_url ?? true}
              disabled={busy || policy.show_full_url == null} onChange={() => void savePolicy({ show_full_url: !policy.show_full_url })} />
          </SettingsRow>
        </div>
      </section>
      {policy.downloads && <BrowserData policy={policy} busy={busy} save={savePolicy}
        historyAccess={<RuleSelect label={t("settings.browser.historyAccess")} value={policy.history_access}
          busy={busy} change={history_access => void savePolicy({ history_access })} />} />}
      <BrowserTransfer policy={policy} busy={busy} save={savePolicy} />
      <BrowserProfile />
      <WebsiteRules settings={settings} busy={busy} error={error} save={savePolicy} />
      <div className="mb-10 flex items-center gap-4 border-t border-border-theme pt-4 text-sm">
        <div className="flex-1"><h2 className="font-medium">{t("settings.browser.developer")}</h2>
          <p className="mt-1 text-xs text-text-secondary">{t("settings.browser.devHint")}</p></div>
        <ToggleSwitch aria-label={t("settings.browser.developer")} checked={false} disabled onChange={() => {}} />
      </div>
      <h2 className="mb-3 text-sm font-semibold">{t("settings.browser.limits")}</h2>
      <div className="divide-y divide-border-theme border-t border-border-theme">
        <SettingsRow label={t("settings.browser.enabled")}>
          <ToggleSwitch aria-label={t("settings.browser.enabled")} checked={settings.enabled} disabled={busy}
            onChange={() => void save({ enabled: !settings.enabled })} />
        </SettingsRow>
        <SettingsRow label={t("settings.browser.screenshots")}>
          <ToggleSwitch aria-label={t("settings.browser.screenshots")} checked={settings.screenshots_enabled} disabled={busy}
            onChange={() => void save({ screenshots_enabled: !settings.screenshots_enabled })} />
        </SettingsRow>
        <SettingsRow label={t("settings.browser.approval")}>
          <Select value={settings.require_approval ? "ask" : "inherit"}
            onValueChange={value => void save({ require_approval: value === "ask" })}>
            <SelectTrigger className="w-48" disabled={busy} aria-label={t("settings.browser.approval")}>
              <SelectValue placeholder={t(settings.require_approval ? "settings.browser.alwaysAsk" : "settings.browser.inherit")} />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="inherit">{t("settings.browser.inherit")}</SelectItem>
              <SelectItem value="ask">{t("settings.browser.alwaysAsk")}</SelectItem>
            </SelectContent>
          </Select>
        </SettingsRow>
      </div>
      <DomainList title={t("settings.browser.blockedDomains")} description={t("settings.browser.blockedDesc")}
        domains={settings.blocked_domains} busy={busy} save={blocked_domains => save({ blocked_domains })} />
      <DomainList title={t("settings.browser.allowedDomains")} description={t("settings.browser.allowedDesc")}
        domains={settings.allowed_domains} busy={busy} save={allowed_domains => save({ allowed_domains })} />
    </>}
  </div>;
}
