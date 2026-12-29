import { Monitor, RefreshCw, ShieldCheck, Square } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { computerAuthorize, computerRevoke, computerStatus, computerSubscribe, resolveApproval,
  runtimeCancel, runtimeInstall, runtimeProgressSubscribe, setPluginEnabled } from "../../api";
import type { ApprovalRequest, ComputerControlStatus, RuntimeProgress } from "../../types";
import { ApprovalDialog } from "../ApprovalDialog";
import { Button } from "../shadcn/button";
import { Input } from "../shadcn/input";
import { Label } from "../shadcn/label";
import { Textarea } from "../shadcn/textarea";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "../shadcn/select";

const DRIVER = "computer-control_builtin-135864abe389__cua-driver-0-69-0";
const PLUGIN = "computer-control@builtin";

function Section({ title, children }: { title: string; children: ReactNode }) {
  return <section data-app-surface="card" className="rounded-xl border border-border-theme p-4">
    <h2 className="mb-3 text-sm font-medium text-text-base">{title}</h2>{children}
  </section>;
}

export function ComputerSettings() {
  const { t } = useTranslation();
  const text = (key: string) => t(`settings.computer.${key}`);
  const [status, setStatus] = useState<ComputerControlStatus | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [installing, setInstalling] = useState(false);
  const [progress, setProgress] = useState<RuntimeProgress | null>(null);
  const [foreground, setForeground] = useState(false);
  const [browserPath, setBrowserPath] = useState("");
  const [origins, setOrigins] = useState("");
  const [browserAccess, setBrowserAccess] = useState("observe");
  const [approval, setApproval] = useState<ApprovalRequest | null>(null);
  const mounted = useRef(true);
  const request = useRef(0);
  const refreshPending = useRef(false);
  const declinedApproval = useRef(false);

  async function read(active = false) {
    const ticket = ++request.current;
    try {
      const value = await computerStatus(active);
      if (mounted.current && ticket === request.current) { setStatus(value); setError(""); }
    } catch (cause) { if (mounted.current && ticket === request.current) setError(String(cause)); }
  }
  useEffect(() => {
    mounted.current = true;
    let stop: (() => void) | undefined;
    void computerSubscribe(() => { void read(); }, req => { if (mounted.current) setApproval(req); })
      .then(unlisten => { if (!mounted.current) unlisten(); else { stop = unlisten; void read(); } })
      .catch(cause => { if (mounted.current) setError(String(cause)); });
    void read();
    return () => { mounted.current = false; request.current++; stop?.(); };
  }, []);

  async function act(action: () => Promise<unknown>) {
    declinedApproval.current = false;
    setBusy(true); setError("");
    try { await action(); await read(); }
    catch (cause) {
      const expectedDecline = declinedApproval.current;
      declinedApproval.current = false;
      if (mounted.current && !expectedDecline) setError(String(cause));
    }
    finally { if (mounted.current) { setBusy(false); setApproval(null); } }
  }
  async function refresh() {
    if (refreshPending.current) return;
    refreshPending.current = true;
    setRefreshing(true);
    try { await read(true); }
    finally {
      refreshPending.current = false;
      if (mounted.current) setRefreshing(false);
    }
  }
  async function install() {
    setInstalling(true); setProgress(null); setError("");
    let stop: (() => void) | undefined;
    try {
      stop = await runtimeProgressSubscribe(DRIVER, value => { if (mounted.current) setProgress(value); });
      await runtimeInstall(DRIVER); await read(true);
    } catch (cause) { if (mounted.current) setError(String(cause)); }
    finally { stop?.(); if (mounted.current) setInstalling(false); }
  }
  async function answer(approved: boolean) {
    if (!approval) return;
    if (!approved) declinedApproval.current = true;
    try { await resolveApproval(approval.call_id, approved, "single_call"); setApproval(null); }
    catch (cause) { declinedApproval.current = false; setError(String(cause)); }
  }
  const systemBackend = !!status?.capabilities?.system_backend;
  const readOnly = !!status?.capabilities?.observation_only;
  const platform = status?.capabilities?.platform;
  const desktopGrant = status?.grant;
  const canForeground = !!status?.capabilities?.foreground_input;
  const requestForeground = canForeground && foreground;
  const now = Date.now();
  const desktopAuthorized = desktopGrant && (desktopGrant.expires_at === null || desktopGrant.expires_at > now);
  const browserAuthorized = status?.browser_grant && status.browser_grant.expires_at > now;
  const stateLabel = !status ? text("loading") : !status.supported ? text(systemBackend ? "noDesktop" : "unsupported")
    : !status.plugin_enabled ? text("pluginDisabled") : !status.driver_verified ? text(systemBackend ? "nativeUnavailable" : "notInstalled")
    : !status.policy_allowed ? text("policyBlocked") : !desktopAuthorized && !browserAuthorized ? text("notAuthorized")
    : status.stopped ? text("stopped") : status.active_runs.length ? text("controlling") : text("ready");
  const diagnostic = error || status?.error;

  return <div className="space-y-4 pb-8">
    <h1 className="text-2xl font-semibold text-text-base">{text("title")}</h1>
    {diagnostic && <div role="alert" className="rounded-lg border border-red-200 p-3 text-sm text-red-600">{diagnostic}</div>}
    <Section title={text("component")}>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex min-w-0 items-center gap-3"><Monitor className="h-6 w-6 shrink-0 text-primary" />
          <div className="min-w-0"><p className="break-words text-sm font-medium">{systemBackend ? text(!status?.supported ? "systemBackend" : platform === "macos-ax" ? "macBackend" : readOnly ? "waylandBackend" : "x11Backend") : `Cua Driver ${status?.driver_version ?? "0.69.0"}`}</p>
            <p role="status" className="text-sm text-text-secondary">{stateLabel}</p></div></div>
        <div className="flex flex-wrap gap-2">
          <Button size="sm" variant="outline" disabled={busy || installing || refreshing} aria-busy={refreshing} onClick={() => void refresh()}><RefreshCw className={`mr-1 h-4 w-4 ${refreshing ? "animate-spin" : ""}`} />{text("refresh")}</Button>
          <Button size="sm" variant="secondary" disabled={!status?.supported || busy} onClick={() => void act(() => setPluginEnabled(PLUGIN, !status?.plugin_enabled))}>{status?.plugin_enabled ? text("disablePlugin") : text("enablePlugin")}</Button>
          {!systemBackend && <Button size="sm" disabled={!status?.supported || busy || installing} onClick={() => void install()}>{installing ? text("installing") : status?.driver_verified ? text("repair") : text("download")}</Button>}
          {installing && <Button size="sm" variant="outline" onClick={() => void runtimeCancel(DRIVER).catch(cause => setError(String(cause)))}>{text("cancelDownload")}</Button>}
        </div>
      </div>
      {systemBackend && status?.supported && <p className="mt-2 text-sm text-text-secondary">{text(platform === "macos-ax" ? "macInfo" : readOnly ? "waylandInfo" : "x11Info")}</p>}
      {installing && progress && <p className="mt-2 text-xs text-text-secondary">{progress.total ? `${Math.round(progress.downloaded / progress.total * 100)}%` : `${Math.round(progress.downloaded / 1024)} KB`}</p>}
    </Section>
    <Section title={text("application")}>
      <div className="flex flex-wrap items-end gap-3">
        <div className="min-w-0 flex-1 space-y-1.5">
          <Label htmlFor="computer-delivery">{text("allApplications")}</Label>
          {readOnly ? <p id="computer-delivery" className="text-sm text-text-secondary">{text("observe")}</p> : <Select value={requestForeground ? "foreground" : "background"} onValueChange={value => setForeground(value === "foreground")}>
            <SelectTrigger id="computer-delivery" aria-label={text("application")} className="h-10 w-full" disabled={busy || !canForeground}>
              <SelectValue placeholder={requestForeground ? text("foreground") : text("observeAndControl")} />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="background">{text("observeAndControl")}</SelectItem>
              <SelectItem value="foreground">{text("foreground")}</SelectItem>
            </SelectContent>
          </Select>}
        </div>
        <Button className="h-10" disabled={busy || !status?.plugin_enabled || !status.driver_verified || !status.policy_allowed}
          onClick={() => void act(() => computerAuthorize("", !readOnly, undefined, requestForeground ? "all_applications_foreground" : "all_applications"))}>
          <ShieldCheck className="h-4 w-4" />{text("authorize")}
        </Button>
      </div>
      {(requestForeground || desktopGrant?.foreground) && <p className="mt-2 text-sm text-text-secondary">{text(systemBackend ? "nativeForeground" : "foregroundInfo")}</p>}
      {desktopGrant && <div className="mt-4 flex flex-wrap items-center justify-between gap-3 border-t border-border-theme pt-3 text-sm">
        <div className="min-w-0 space-y-1">
          <p className={desktopGrant.all_applications ? "font-medium" : "break-all font-mono"}>{desktopGrant.all_applications ? text("allApplications") : desktopGrant.executable}</p>
          <p className="text-text-secondary">{desktopGrant.foreground ? text("foreground") : desktopGrant.control ? text("observeAndControl") : text("observe")} · {desktopGrant.expires_at === null
            ? text("untilRevoked") : desktopGrant.expires_at > now ? text("legacyAuthorization") : text("legacyAuthorizationExpired")}</p>
        </div>
        <Button size="sm" variant="outline" disabled={busy} onClick={() => void act(() => computerRevoke("desktop"))}>{text("revoke")}</Button>
      </div>}
    </Section>
    {!systemBackend && <Section title={text("browser")}>
      <div className="space-y-1.5">
        <Label htmlFor="computer-browser-executable">{text("browserExecutable")}</Label>
        <Input id="computer-browser-executable" value={browserPath} onChange={event => setBrowserPath(event.target.value)}
          placeholder="C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe" disabled={busy} />
      </div>
      <div className="mt-3 flex flex-wrap items-end gap-3">
        <div className="min-w-0 flex-[1_1_18rem] space-y-1.5">
          <Label htmlFor="computer-browser-origins">{text("origins")}</Label>
          <Textarea id="computer-browser-origins" value={origins} onChange={event => setOrigins(event.target.value)}
            placeholder={"https://example.com\nhttp://localhost:8023"} className="min-h-24 font-mono text-sm" disabled={busy} />
        </div>
        <div className="w-48 max-w-full space-y-2">
          <div className="space-y-1.5">
            <Label htmlFor="computer-browser-access">{text("browserAccess")}</Label>
            <Select value={browserAccess} onValueChange={value => { if (value) setBrowserAccess(value); }}>
              <SelectTrigger id="computer-browser-access" aria-label={text("browserAccess")} className="h-10 w-full" disabled={busy}><SelectValue placeholder={browserAccess === "control" ? text("observeAndControl") : text("observe")} /></SelectTrigger>
              <SelectContent><SelectItem value="observe">{text("observe")}</SelectItem><SelectItem value="control">{text("observeAndControl")}</SelectItem></SelectContent>
            </Select>
          </div>
          <Button className="h-10 w-full" disabled={busy || !browserPath.trim() || !origins.trim() || !status?.plugin_enabled || !status.driver_verified || !status.policy_allowed}
            onClick={() => void act(() => computerAuthorize(browserPath.trim(), browserAccess === "control", origins.split(/\r?\n/).map(value => value.trim()).filter(Boolean)))}>
            <ShieldCheck className="h-4 w-4" />{text("authorizeBrowser")}
          </Button>
        </div>
      </div>
      {status?.browser_grant && <div className="mt-4 flex flex-wrap items-start justify-between gap-3 border-t border-border-theme pt-3 text-sm">
        <div className="min-w-0 flex-1 space-y-1">
          <p className="break-all font-mono">{status.browser_grant.executable}</p>
          <p className="text-text-secondary">{text("isolatedProfile")} · {status.browser_grant.control ? text("observeAndControl") : text("observe")}</p>
          <ul className="space-y-1">{status.browser_grant.origins.map(origin => <li key={origin} className="break-all font-mono">{origin}</li>)}</ul>
          <p className="text-text-secondary">{text("expires")} {new Date(status.browser_grant.expires_at).toLocaleString()}</p>
        </div>
        <Button size="sm" variant="outline" disabled={busy} onClick={() => void act(() => computerRevoke("browser"))}>{text("revokeBrowser")}</Button>
      </div>}
    </Section>}
    <div className="flex flex-wrap items-center justify-between gap-3 border-t border-border-theme pt-4">
      <p role="status" className="text-sm text-text-secondary">{status?.active_runs.length ? `${text("activeRuns")} ${status.active_runs.length}` : text("noControl")}</p>
      <Button variant="destructive" size="sm" onClick={() => void act(() => computerRevoke())}><Square className="h-3 w-3" />{text("stopAll")}</Button>
    </div>
    {approval && <ApprovalDialog presentation="modal" request={approval} onApprove={() => void answer(true)} onReject={() => void answer(false)} />}
  </div>;
}
