import { useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { ChevronRight, Copy, Download, LoaderCircle, RefreshCw, Search, Wrench } from "lucide-react";
import { useTranslation } from "react-i18next";
import { changeWorkspaceTools, runtimeCancel, runtimeProgressSubscribe, workspaceToolsReport, type WorkspaceToolsReport } from "../../api";
import { Button } from "../shadcn/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "../shadcn/dialog";
import { SurfaceVisibility } from "../ui/SurfaceVisibility";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { message } from "../message";

type Action = "repair" | "reinstall";
type Tool = WorkspaceToolsReport["tools"][number];
const mb = (bytes: number) => `${Math.ceil(bytes / 1048576)} MB`;

function Row({ title, detail, children, compact }: { title: string; detail: ReactNode; children: ReactNode; compact?: boolean }) {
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
  const noSpace = report?.free_bytes != null && report.free_bytes < bytes;
  const damaged = tools.some(item => item.managed === "damaged");
  const checkDetail = error
    ? <button className="underline" onClick={()=>void refresh(false)}>{text(error)}</button>
    : text(!report ? "checking" : damaged ? "health.damaged" : "checkHint");
  return <section data-workspace-tools className={`${compact ? "" : "mb-12 "}text-text-base`}>
    {!compact && <h2 className="mb-4 text-[15px] font-medium">{text("title")}</h2>}
    <div className={`divide-y divide-border-theme${compact ? "" : " border-y border-border-theme"}`}>
      <Row title={text("enable")} detail={text(report?.enabled === false ? "disabled" : "enableHint")} compact={compact}>
        <ToggleSwitch aria-label={text("enable")} className={report?.enabled ? "bg-blue-500" : undefined}
          checked={report?.enabled ?? false} disabled={!report || busy} onChange={toggle}/>
      </Row>
      <Row title={text("check")} detail={<span aria-live="polite">{checkDetail}</span>} compact={compact}>
        <Button variant="secondary" size="sm" disabled={!!working || refreshing} onClick={check}><Search size={14}/>{text("diagnose")}</Button>
      </Row>
      <Row title={text("reinstallTitle")} detail={text(externalDownload ? "installing" : "reinstallHint")} compact={compact}>
        <Button variant="ghost" size="sm" className="bg-red-500/10 text-red-500 hover:bg-red-500/15"
          disabled={busy || refreshing} onClick={openReinstall}>
          <Download size={14}/>{text("reinstall")}
        </Button>
      </Row>
    </div>
    <Dialog open={visible && !!dialog} onOpenChange={open => { if (!open && !locked) setDialog(undefined); }}>
      <DialogContent className="max-w-[510px]" closeOnBackdrop={!locked} closeOnEscape={!locked}>
        <DialogHeader className="flex-col gap-1 pb-4">
          <DialogTitle>{text(action ?? "report")}</DialogTitle>
          <DialogDescription>{text(action ? "confirm" : "reportHint")}</DialogDescription>
        </DialogHeader>
        <div className="max-h-[55vh] space-y-3 overflow-y-auto px-6 text-sm">
          {refreshing ? <div className="flex items-center gap-2" role="status"><LoaderCircle className="animate-spin" size={16}/>{text("checking")}</div>
          : error ? <p role="alert">{text(error)}</p>
          : action ? <>
            {targets.map(item => <div key={item.id} className="flex justify-between"><span>{item.name} {item.target}</span><span>{mb(item.size_bytes)}</span></div>)}
            <p className="text-xs text-text-secondary">{text("download")} {mb(bytes)}</p>
            {noSpace && <p role="alert">{text("space")}</p>}
            {locked && <div role="status" className="space-y-2">
              <div>{tools.find(item => item.id === progress?.id)?.name} · {text("installing")}</div>
              <progress className="w-full" max={progress?.total || 1} value={progress?.total ? progress.downloaded : undefined}/>
            </div>}
          </> : report && <>
            {tools.map(item => {
              return <div key={item.id} className="space-y-1 border-b border-border-theme pb-3">
                <div className="flex flex-wrap justify-between gap-2"><strong>{item.name} {item.requirement}</strong><span>{selected(item)}</span></div>
                <p className={item.managed === "damaged" ? "text-red-500" : "text-text-secondary"}>{text(`health.${item.managed}`)}{item.available && ` · ${item.target}`}</p>
                {item.path_conflict && <p className="text-xs text-text-secondary">{text("conflict")}</p>}
                {["plugins","skills","mcp"].map(group => {
                  const names = report.dependents?.[group === "plugins" ? item.capability : `${item.capability}_${group}`];
                  return names?.length ? <details key={group} className="text-xs text-text-secondary">
                    <summary className="cursor-pointer">{text(group)} · {names.length}</summary>
                    <p className="mt-1 break-all leading-5">{names.join(", ")}</p>
                  </details> : null;
                })}
              </div>;
            })}
            {Object.entries(report.companions).map(([name, version]) => <div className="flex justify-between" key={name}><span>{name}</span><span>{version ?? text("notFound")}</span></div>)}
            {!report.companions.pip && <p className="text-xs text-text-secondary">{text("pip")}</p>}
            <div className="flex flex-wrap justify-between gap-2"><span>{text("storage")}</span><span>{report.free_bytes == null ? "" : mb(report.free_bytes)} · {text(report.writable ? "writable" : "readonly")}</span></div>
            {!report.enabled && <p className="text-xs text-text-secondary">{text("disabled")}</p>}
          </>}
          {!action && !working && onOpenResources && <Button variant="ghost" size="sm" className="px-0"
            onClick={() => { setDialog(undefined); onOpenResources(); }}>
            {text("more")}<ChevronRight size={14}/>
          </Button>}
        </div>
        <DialogFooter className="flex-wrap gap-2">
          {locked ? <Button disabled={!progress} variant="outline" onClick={cancel}>{text("cancelDownload")}</Button> : <>
            <Button variant="ghost" onClick={()=>setDialog(undefined)}>{text(action ? "cancel" : "close")}</Button>
            {action ? <Button disabled={busy || !targets.length || noSpace || report?.writable === false} onClick={()=>void install(action)}><Download size={14}/>{text(action)}</Button>
            : <>
              <Button variant="outline" disabled={!report || !!working || refreshing} onClick={copy}><Copy size={14}/>{text("copy")}</Button>
              <Button variant="outline" disabled={!!working || refreshing} onClick={check}><RefreshCw size={14}/>{text("repeat")}</Button>
              {report?.enabled && targets.length > 0 && <Button disabled={busy || !report.writable} onClick={()=>setDialog("repair")}><Wrench size={14}/>{text("repair")}</Button>}
            </>}
          </>}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  </section>;
}
