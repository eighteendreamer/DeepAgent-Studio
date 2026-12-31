import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { CheckCircle2, ChevronDown, ChevronUp, Loader2, Terminal, TriangleAlert } from "lucide-react";
import type { AgentCliEntry, AgentCliManagementLog, AgentCliManagementOutcome, AgentCliManagementPreview, AgentCliManagementRequest } from "../../agentCliTypes";
import { agentCliManagement } from "../../agentCliManagement";
import { agentCliController, useAgentCliCatalog } from "../../hooks/useAgentCliCatalog";
import { Button } from "../shadcn/button";
import { Checkbox } from "../shadcn/checkbox";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "../shadcn/collapsible";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogFooter } from "../shadcn/dialog";
import { Progress } from "../shadcn/progress";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "../shadcn/select";
import { Tabs, TabsList, TabsTrigger } from "../shadcn/arc/tabs";
import { message } from "../message";



function InstallLog({ logs, label }: { logs: AgentCliManagementLog[]; label: string }) {
  const { i18n } = useTranslation();
  const viewport = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  useEffect(() => {
    if (follow.current && viewport.current) viewport.current.scrollTop = viewport.current.scrollHeight;
  }, [logs]);
  return <div className="overflow-hidden rounded-xl border border-border-theme bg-sidebar-bg">
    <div className="flex items-center gap-2 border-b border-border-theme px-3 py-2 text-xs font-medium"><Terminal className="size-3.5" />{label}</div>
    <div ref={viewport} role="log" aria-label={label} aria-live="polite" aria-relevant="additions" tabIndex={0}
      onScroll={event => { const node = event.currentTarget; follow.current = node.scrollHeight - node.scrollTop - node.clientHeight < 32; }}
      className="h-52 select-text overflow-y-auto px-3 py-2 font-mono text-xs leading-6 text-text-base">
      {logs.map(line => <div key={line.sequence} className="flex items-start gap-3"><span className="shrink-0 text-text-secondary">{new Date(line.timestamp_ms).toLocaleTimeString(i18n.language, { hour12: false })}</span><span className="min-w-0 whitespace-pre-wrap break-all">{line.message}</span></div>)}
    </div>
  </div>;
}

export function AgentCliManagementDialog({ entry, operation, onClose }: {
  entry: AgentCliEntry; operation: AgentCliManagementRequest["operation"]; onClose: () => void;
}) {
  const { status } = useAgentCliCatalog();
  const { t } = useTranslation();
  const names = { install: t("settings.agentCli.install"), update: t("settings.agentCli.update"), uninstall: t("settings.agentCli.uninstall") };
  const phases: Record<string, string> = Object.fromEntries(["waiting_for_tasks", "downloading", "verifying_version", "verifying_protocol", "verifying_command", "publishing", "removing"].map(key => [key, t(`settings.agentCli.${key}`)]));
  const progress = status?.operations?.find(op => op.cli_id === entry.id);
  const [scope, setScope] = useState<"keep_data" | "full">("keep_data");
  const [shared, setShared] = useState(false);
  const [instance, setInstance] = useState(entry.installations.find(row => row.source === "managed")?.path ?? entry.installations[0]?.path ?? "");
  const [preview, setPreview] = useState<AgentCliManagementPreview | null>(null);
  const [loading, setLoading] = useState(false);
  const [applying, setApplying] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [outcome, setOutcome] = useState<AgentCliManagementOutcome | null>(null);
  const [revision, setRevision] = useState(0);
  const [details, setDetails] = useState(false);
  const [logs, setLogs] = useState<AgentCliManagementLog[]>([]);
  const serial = useRef(0);
  const busy = applying || !!progress;
  useEffect(() => {
    if (progress?.logs?.length) setLogs(progress.logs.slice(-128));
  }, [progress]);
  useEffect(() => {
    const token = ++serial.current;
    setPreview(null); setError(null); setLoading(true);
    const request: AgentCliManagementRequest = { cli_id: entry.id, operation };
    if (operation === "uninstall") Object.assign(request, { installation_id: instance, remove_scope: scope, include_shared_data: scope === "full" && shared });
    void agentCliManagement.preview(request).then(plan => { if (token === serial.current) setPreview(plan); })
      .catch(error => { if (token === serial.current) setError(String(error)); })
      .finally(() => { if (token === serial.current) setLoading(false); });
    return () => { serial.current++; };
  }, [entry.id, operation, scope, shared, instance, revision]);
  const apply = async () => {
    if (!preview || busy) return;
    setApplying(true); setError(null); setDetails(false);
    setLogs([{ sequence: 0, timestamp_ms: Date.now(), message: `${t("settings.agentCli.startOperation", { operation: names[operation], name: entry.name })}` }]);
    try {
      const result = await agentCliManagement.apply(preview.id);
      setOutcome(result);
      if (result.logs?.length) setLogs(result.logs.slice(-128));
      if (result.failed.length) message.error(t("settings.agentCli.operationIncomplete"));
    } catch (failure) {
      const reason = String(failure);
      setError(reason); setPreview(null);
      setLogs(previous => [...previous, { sequence: (previous[previous.length - 1]?.sequence ?? 0) + 1, timestamp_ms: Date.now(), message: reason }].slice(-128));
    } finally {
      setApplying(false);
      await agentCliController.reload().catch(() => {});
    }
  };
  const partial = !!outcome?.failed.length;
  const version = outcome?.installed[0]?.version ?? preview?.version;
  const notes = [...new Set([...(preview?.warnings ?? []), ...(outcome?.notes ?? [])])];
  const percent = progress?.total ? Math.min(100, progress.downloaded / progress.total * 100) : undefined;
  return <Dialog open onOpenChange={open => { if (!open && !busy) onClose(); }}>
    <DialogContent className="max-w-xl" closeOnBackdrop={!busy} closeOnEscape={!busy}>
      <DialogHeader className="pb-4"><DialogTitle>{outcome ? `${entry.name} ${partial ? t("settings.agentCli.partial") : `${names[operation]} ${t("settings.agentCli.complete")}`}` : `${names[operation]} ${entry.name}`}</DialogTitle></DialogHeader>
      <div className="max-h-[65vh] space-y-4 overflow-y-auto px-6 pb-2 text-sm text-text-base">
        {outcome ? <div data-cli-management-result className="flex items-center gap-3 rounded-xl bg-hover-bg p-4">
          {partial ? <TriangleAlert className="size-6 shrink-0 text-amber-600" /> : <CheckCircle2 className="size-6 shrink-0 text-emerald-600" />}
          <div><p className="font-medium">{partial ? t("settings.agentCli.partialContent") : t("settings.agentCli.success", { operation: names[operation] })}</p>{version && <p className="mt-1 text-xs text-text-secondary">v{version}</p>}</div>
        </div> : <>
          {loading && <div role="status" className="flex items-center gap-2 py-2"><Loader2 className="size-4 animate-spin" />{t("settings.agentCli.loadingVersion")}</div>}
          {version && <div className="flex items-center justify-between gap-3"><span className="font-medium">{t("settings.agentCli.version", { version })}</span>{busy && <span role="status" className="flex items-center gap-2 text-xs"><Loader2 className="size-3.5 animate-spin" />{phases[progress?.phase ?? ""] ?? t("settings.agentCli.preparing")}</span>}</div>}
          {operation === "uninstall" && !busy && <>
            {entry.installations.length > 1 && <Select value={instance} onValueChange={setInstance}><SelectTrigger aria-label={t("settings.agentCli.chooseInstance")}><SelectValue placeholder={instance} /></SelectTrigger><SelectContent>{entry.installations.map(row => <SelectItem key={row.path} value={row.path}>{row.source === "managed" ? t("settings.agentCli.managed") : t("settings.agentCli.external")} · {row.path}</SelectItem>)}</SelectContent></Select>}
            <Tabs value={scope} onValueChange={value => setScope(value as typeof scope)}><TabsList><TabsTrigger value="keep_data">{t("settings.agentCli.keepData")}</TabsTrigger>{entry.protocol !== "command" && <TabsTrigger value="full">{t("settings.agentCli.full")}</TabsTrigger>}</TabsList></Tabs>
            {scope === "full" && <label className="flex items-center gap-2"><Checkbox checked={shared} onCheckedChange={value => setShared(value === true)} />{t("settings.agentCli.removeShared")}</label>}
          </>}
          {preview?.blockers.map(blocker => <p key={blocker} role="alert" className="rounded-lg bg-hover-bg p-3">{blocker}</p>)}
        </>}
        {busy && <>
          {percent !== undefined && <div className="space-y-2"><Progress value={percent} aria-label={t("settings.agentCli.downloadProgress")} className="h-1.5 [&>div]:transition-none" /><div className="flex justify-between text-xs text-text-secondary"><span>{((progress?.downloaded ?? 0) / 1048576).toFixed(1)} / {((progress?.total ?? 0) / 1048576).toFixed(1)} MB</span><span>{Math.floor(percent)}%</span></div></div>}
          <InstallLog label={t("settings.agentCli.installLog")} logs={logs.length ? logs : [{ sequence: 0, timestamp_ms: Date.now(), message: phases[progress?.phase ?? ""] ?? t("settings.agentCli.preparing") }]} />
        </>}
        {error && <div role="alert" className="select-text break-all rounded-lg bg-hover-bg p-3">{error}</div>}
        {!busy && (preview || outcome || logs.length > 0) && <Collapsible open={details} onOpenChange={setDetails}>
          <CollapsibleTrigger render={<Button variant="ghost" size="sm" className="-ml-3 gap-1.5" />}>
            {details ? <ChevronUp className="size-3.5" /> : <ChevronDown className="size-3.5" />}{details ? t("settings.agentCli.collapseDetails") : t("settings.agentCli.viewDetails")}
          </CollapsibleTrigger>
          <CollapsibleContent className="space-y-3 pt-2">
            {logs.length > 0 && <InstallLog label={t("settings.agentCli.installLog")} logs={logs} />}
            {preview?.source && <div className="break-all text-xs">{t("settings.agentCli.source")}: {preview.source}</div>}
            {!outcome && preview?.items.map(item => <div key={item.path} className="space-y-1 rounded-lg border border-border-theme p-3 text-xs"><div>{item.selected ? operation === "uninstall" ? t("settings.agentCli.willDelete") : t("settings.agentCli.installLocation") : t("settings.agentCli.keep")}{item.shared ? ` · ${t("settings.agentCli.sharedData")}` : ""}</div><div className="select-text break-all font-mono">{item.path}</div></div>)}
            {outcome?.installed.map(row => <p key={row.path} className="select-text break-all font-mono text-xs">{row.path}</p>)}
            {outcome?.removed.map(path => <p key={path} className="select-text break-all text-xs">{t("settings.agentCli.deleted", { path })}</p>)}
            {outcome?.preserved.map(path => <p key={path} className="select-text break-all text-xs">{t("settings.agentCli.preserved", { path })}</p>)}
            {outcome?.failed.map(path => <p key={path} role="alert" className="select-text break-all text-xs">{t("settings.agentCli.notCompleted", { path })}</p>)}
            {notes.map(note => <p key={note} className="text-xs leading-5">{note}</p>)}
          </CollapsibleContent>
        </Collapsible>}
      </div>
      <DialogFooter>
        {busy ? <Button variant="outline" onClick={() => void agentCliManagement.cancel(entry.id).then(() => message.success(t("settings.agentCli.cancelOperation"))).catch(error => message.error(String(error)))}>{t("settings.agentCli.cancelOperation")}</Button> : <Button variant={outcome ? "default" : "outline"} onClick={onClose}>{outcome ? t("settings.agentCli.complete") : t("settings.agentCli.close")}</Button>}
        {!outcome && !busy && <Button disabled={loading || !preview || !!preview.blockers.length} onClick={() => void apply()}>{t("settings.agentCli.confirmOperation", { operation: names[operation] })}</Button>}
        {!outcome && error && !preview && !loading && !busy && <Button variant="outline" onClick={() => setRevision(value => value + 1)}>{t("settings.agentCli.retryPreview")}</Button>}
      </DialogFooter>
    </DialogContent>
  </Dialog>;
}
