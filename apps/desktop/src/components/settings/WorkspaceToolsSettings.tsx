import { useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { Boxes, type LucideIcon, ChevronRight, Hexagon, LoaderCircle, RefreshCw, Search, Terminal, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { changeWorkspaceTools, runtimeCancel, runtimeProgressSubscribe, workspaceToolsReport, type WorkspaceToolsReport } from "../../api";
import { Button } from "../shadcn/button";
import { Progress } from "../shadcn/progress";
import { Dialog, DialogCloseIcon, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "../shadcn/dialog";
import { SurfaceVisibility } from "../ui/SurfaceVisibility";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { message } from "../message";

type Action = "repair" | "reinstall";
type Tool = WorkspaceToolsReport["tools"][number];
const formatSize = (bytes: number) => bytes >= 1024 ** 3
  ? (bytes / 1024 ** 3).toFixed(1) + " GB" : (bytes / 1024 ** 2).toFixed(1) + " MB";

function Row({ icon: Icon, title, detail, children, compact }: { icon: LucideIcon; title: string; detail: ReactNode; children: ReactNode; compact?: boolean }) {
  if (compact) return <div className="preference-row">
    <Icon size={18} aria-hidden />
    <span className="mr-auto font-medium">{title}</span>
    {children}
  </div>;
  return <div className="flex flex-wrap items-center justify-between gap-3 py-4">
    <div className="min-w-0 flex-[1_1_220px]">
      <div className="text-sm font-medium">{title}</div>
      {!compact && <div className="mt-1 text-xs leading-5 text-text-secondary">{detail}</div>}
    </div>
    {children}
  </div>;
}

export function WorkspaceToolsSettings({ onOpenResources, compact = false }: { onOpenResources?: () => void; compact?: boolean }) {
  const { t } = useTranslation();
  const text = (key: string) => t(`settings.config.workspaceTools.${key}`);
  const visible = useContext(SurfaceVisibility);
  const [report, setReport] = useState<WorkspaceToolsReport>();
  const [dialog, setDialog] = useState<"diagnose" | Action>();
  const [working, setWorking] = useState<"save" | "install">();
  const [refreshing, setRefreshing] = useState(false);
  const [error, setError] = useState("");
  const [progress, setProgress] = useState<{ id: string; downloaded: number; total?: number | null }>();
  const sequence = useRef(0);
  const stop = useRef(false);
  const installing = useRef(false);
  const refreshInFlight = useRef<number | null>(null);
  const tools = report?.tools ?? [];
  const targets = tools.filter(item => item.available && (dialog === "reinstall" || item.managed !== "installed"));
  const bytes = targets.reduce((total, item) => total + item.size_bytes, 0);
  const externalDownload = tools.some(item => item.busy);
  const busy = !!working || externalDownload;

  async function refresh(deep: boolean, showBusy = true) {
    if (!showBusy && refreshInFlight.current !== null) return;
    const request = ++sequence.current;
    refreshInFlight.current = request;
    if (showBusy) setRefreshing(true);
    setError("");
    try {
      const result = await workspaceToolsReport(deep);
      if (sequence.current === request) setReport(result);
      return result;
    } catch {
      if (sequence.current === request) {
        setReport(undefined);
        setError("readFailed");
      }
    } finally {
      if (refreshInFlight.current === request) refreshInFlight.current = null;
      if (showBusy && sequence.current === request) setRefreshing(false);
    }
  }

  useEffect(() => {
    if (!visible || installing.current) return;
    setDialog(undefined);
    void refresh(false, false);
    return () => { sequence.current++; };
  }, [visible]);

  // The self-management tools can change the setting while this page remains
  // open. Refresh silently so the action buttons do not enter a visible
  // loading state every time the status converges.
  useEffect(() => {
    if (!visible || installing.current) return;
    const timer = window.setInterval(() => {
      if (!installing.current) void refresh(false, false);
    }, 2000);
    return () => window.clearInterval(timer);
  }, [visible]);

  useEffect(() => {
    if (!visible || !externalDownload || working) return;
    const timer = window.setTimeout(() => void refresh(dialog === "diagnose", false), 1800);
    return () => window.clearTimeout(timer);
  }, [visible, externalDownload, working, dialog]);

  async function toggle() {
    if (!report || busy) return;
    setWorking("save");
    try {
      await changeWorkspaceTools({ enabled: !report.enabled });
      await refresh(false);
    } catch {
      message.error(text("saveFailed"));
    } finally {
      setWorking(undefined);
    }
  }

  async function install(action: Action) {
    if (!report?.enabled || busy || installing.current || !targets.length) return;
    installing.current = true;
    stop.current = false;
    setError("");
    setWorking("install");
    let failure = "";
    let current = "";
    try {
      for (const item of targets) {
        if (stop.current) break;
        current = item.name;
        let active = true;
        const unlisten = await runtimeProgressSubscribe(item.id, event => {
          if (active) setProgress(event);
        });
        try {
          await changeWorkspaceTools({ action, id: item.id });
        } finally {
          active = false;
          unlisten();
          setProgress(undefined);
        }
      }
    } catch (reason) {
      const msg = String(reason);
      failure = msg.includes("workspace_tools_busy") ? "busy" : msg.includes("checksum mismatch") ? "checksum"
        : msg.includes("download failed") ? "downloadFailed" : msg.includes("disk space") ? "space" : "failed";
    } finally {
      installing.current = false;
      setDialog("diagnose");
      const result = await refresh(true);
      setWorking(undefined);
      if (stop.current) message.info(text("cancelled"));
      else if (failure) message.error(`${current} · ${text(failure)}`);
      else if (result && targets.every(item => result.tools.some(row => row.id === item.id && row.managed === "installed"))) {
        message.success(text("done"));
      } else if (result) message.error(text("failed"));
    }
  }

  async function cancel() {
    if (!progress) return;
    stop.current = true;
    try {
      if (!await runtimeCancel(progress.id)) {
        stop.current = false;
        message.info(text("committing"));
      }
    } catch {
      stop.current = false;
      message.error(text("failed"));
    }
  }

  function copy() {
    if (!report) return;
    const { dependents, ...safe } = report;
    const counts = dependents && Object.fromEntries(Object.entries(dependents).map(([key, ids]) => [key, ids.length]));
    void import("../../clipboard").then(({writeClipboardText}) => writeClipboardText(JSON.stringify({ ...safe, dependent_counts: counts }, null, 2)))
      .then(() => message.success(text("copied"))).catch(() => message.error(text("copyFailed")));
  }

  const check = () => { setDialog("diagnose"); void refresh(true); };
  const openReinstall = () => {
    if (!report) {
      setDialog("diagnose");
      void refresh(true);
      return;
    }
    if (!report.enabled) {
      setDialog("diagnose");
      message.warning(text("disabled"));
      return;
    }
    if (!tools.some(item => item.available)) {
      setDialog("diagnose");
      message.warning(text("noAvailable"));
      return;
    }
    setDialog("reinstall");
  };
  const action = dialog === "repair" || dialog === "reinstall" ? dialog : undefined;
  const selected = (item: Tool) => [item.version, text(`source.${item.source}`)].filter(Boolean).join(" · ");
  const locked = working === "install";
  const percent = progress?.total ? Math.max(0, Math.min(100, Math.round(progress.downloaded * 100 / progress.total))) : null;
  const noSpace = report?.free_bytes != null && report.free_bytes < bytes;
  const damaged = tools.some(item => item.managed === "damaged");
  const checkDetail = error
    ? <button className="underline" onClick={()=>void refresh(false)}>{text(error)}</button>
    : text(!report ? "checking" : damaged ? "health.damaged" : "checkHint");
  return <section data-workspace-tools className={`${compact ? "" : "mb-12 "}text-text-base`}>
    {!compact && <h2 className="mb-4 text-[15px] font-medium">{text("title")}</h2>}
    <div className={`divide-y divide-border-theme${compact ? "" : " border-y border-border-theme"}`}>
      <Row icon={Boxes} title={text("enable")} detail={text(report?.enabled === false ? "disabled" : "enableHint")} compact={compact}>
        <ToggleSwitch aria-label={text("enable")} className={report?.enabled ? "bg-blue-500" : undefined}
          checked={report?.enabled ?? false} disabled={!report || busy} onChange={toggle}/>
      </Row>
      <Row icon={Search} title={text("check")} detail={<span aria-live="polite">{checkDetail}</span>} compact={compact}>
        <Button className="preference-action" variant="secondary" size="sm" disabled={!!working || refreshing} onClick={check}>{text("diagnose")}</Button>
      </Row>
      <Row icon={RefreshCw} title={text("reinstallTitle")} detail={text(externalDownload ? "installing" : "reinstallHint")} compact={compact}>
        <Button variant="ghost" size="sm" className="preference-action" data-tone="danger"
          disabled={busy || refreshing} onClick={openReinstall}>
          {text("reinstall")}
        </Button>
      </Row>
    </div>
    <Dialog open={visible && !!dialog} onOpenChange={open => { if (!open && !locked) setDialog(undefined); }}>
      <DialogContent className={action ? "max-w-[520px] rounded-3xl" : "max-w-[568px] rounded-3xl"} closeOnBackdrop={!locked} closeOnEscape={!locked}>
        <DialogHeader className="flex-col gap-3 pb-4 pt-6">
          <div className="flex w-full items-center justify-between gap-3">
            <DialogTitle>{text(action === "reinstall" ? "reinstallTitle" : action ?? "report")}</DialogTitle>
            {!locked && <DialogCloseIcon aria-label={text("close") + " " + text("report")}><X size={16} /></DialogCloseIcon>}
          </div>
          {!refreshing && <DialogDescription>{text(action ? "confirm" : "reportHint")}</DialogDescription>}
        </DialogHeader>
        <div className="max-h-[55vh] min-h-0 space-y-4 overflow-y-auto px-6 text-sm">
          {refreshing ? <div className="flex items-center gap-2" role="status"><LoaderCircle className="animate-spin" size={16}/>{text("checking")}</div>
          : error ? <p role="alert">{text(error)}</p>
          : action ? <>
            <div className="divide-y divide-border-theme rounded-2xl border border-border-theme bg-ui-tint px-4">
              {targets.map(item => {
                const Icon = item.capability === "node" ? Hexagon : Terminal;
                return <div key={item.id} className="flex min-h-[62px] items-center gap-3 py-3">
                  <Icon size={16} className="text-text-secondary" aria-hidden />
                  <span className="flex-1 font-medium">{item.name} {item.target}</span>
                  <span className="text-[13px] tabular-nums text-text-secondary">{formatSize(item.size_bytes)}</span>
                </div>;
              })}
            </div>
            <div className="flex justify-between gap-2">
              <span className="text-text-secondary">{text("download")}</span>
              <span className="font-medium tabular-nums">{formatSize(bytes)}</span>
            </div>
            {noSpace && <p role="alert">{text("space")}</p>}
            {locked && <div role="status" className="space-y-2">
              <div className="flex items-center justify-between gap-3">
                <span>{tools.find(item => item.id === progress?.id)?.name} · {text("installing")}</span>
                {percent !== null && <span className="tabular-nums text-text-secondary">{percent}%</span>}
              </div>
              <Progress aria-label={text("installing")} className="h-1 bg-hover-bg [&>div]:bg-[var(--theme-accent)]" value={percent} />
            </div>}
          </> : report && <>
            <div className="divide-y divide-border-theme rounded-2xl border border-border-theme bg-ui-tint px-4 py-1">
              {tools.map(item => {
                const groups = ["plugins", "skills", "mcp"].map(group => ({
                  label: text(group),
                  names: report.dependents?.[group === "plugins" ? item.capability : `${item.capability}_${group}`] ?? [],
                })).filter(group => group.names.length);
                const health = item.managed === "installed" ? "bg-green-500/10 text-green-700 dark:text-green-400"
                  : item.managed === "damaged" ? "bg-red-500/10 text-red-700 dark:text-red-400" : "bg-hover-bg text-text-secondary";
                return <div key={item.id} className="space-y-2 py-4">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="font-medium">{item.name} {item.requirement}</span>
                    <span className="text-[13px] text-text-secondary">{selected(item)}</span>
                  </div>
                  <div className="flex items-center gap-3 text-xs text-text-secondary">
                    <span className={`rounded-full px-2 py-1 ${health}`}>{text(`health.${item.managed}`)}</span>
                    {item.available && <span>{item.target}</span>}
                  </div>
                  {item.path_conflict && <p className="text-xs text-text-secondary">{text("conflict")}</p>}
                  {!!groups.length && <details className="text-xs text-text-secondary">
                    <summary className="cursor-pointer">{groups.map(group => group.label + " " + group.names.length).join("　 ")}</summary>
                    <p className="mt-2 break-words leading-5">{groups.map(group => group.names.join(", ")).join(" · ")}</p>
                  </details>}
                </div>;
              })}
            </div>
            <div className="space-y-2">
              {Object.entries(report.companions).map(([name, version]) => <div className="flex justify-between gap-2" key={name}>
                <span className="text-text-secondary">{name}</span><span>{version ?? text("notFound")}</span>
              </div>)}
              {!report.companions.pip && <p className="text-xs text-text-secondary">{text("pip")}</p>}
              <div className="flex flex-wrap justify-between gap-2">
                <span className="text-text-secondary">{text("storage")}</span>
                <span>{report.free_bytes != null && formatSize(report.free_bytes) + " · "}{text(report.writable ? "writable" : "readonly")}</span>
              </div>
            </div>
            {!report.enabled && <p className="text-xs text-text-secondary">{text("disabled")}</p>}
          </>}
          {!action && !working && !refreshing && onOpenResources && <Button variant="ghost" size="sm" className="px-0"
            onClick={() => { setDialog(undefined); onOpenResources(); }}>
            {text("more")}<ChevronRight size={14}/>
          </Button>}
        </div>
        <DialogFooter className="flex-wrap gap-2 pb-6">
          {locked ? <Button disabled={!progress} variant="secondary" onClick={cancel}>{text("cancelDownload")}</Button> : <>
            <Button variant="ghost" onClick={()=>setDialog(undefined)}>{text(action ? "cancel" : "close")}</Button>
            {action ? <Button disabled={busy || !targets.length || noSpace || report?.writable === false} onClick={()=>void install(action)}>{text(action)}</Button>
            : <>
              <Button variant="outline" disabled={!report || !!working || refreshing} onClick={copy}>{text("copy")}</Button>
              <Button variant="outline" disabled={!!working || refreshing} onClick={check}>{text("repeat")}</Button>
              {report?.enabled && targets.length > 0 && <Button disabled={busy || !report.writable} onClick={()=>setDialog("repair")}>{text("repair")}</Button>}
            </>}
          </>}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  </section>;
}
