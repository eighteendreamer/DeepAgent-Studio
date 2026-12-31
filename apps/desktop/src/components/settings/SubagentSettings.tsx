import { useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Bot, RefreshCw, Search } from "lucide-react";
import type { AgentCliEntry, AgentCliManagementRequest } from "../../agentCliTypes";
import {agentCliManagement} from "../../agentCliManagement";
import {AgentCliManagementDialog} from "./AgentCliManagementDialog";
import { agentCliController, useAgentCliCatalog } from "../../hooks/useAgentCliCatalog";
import { message } from "../message";
import { Button } from "../shadcn/button";
import { Input } from "../shadcn/input";
import { Switch } from "../shadcn/arc/switch";
import { Tabs, TabsList, TabsTrigger } from "../shadcn/arc/tabs";
import { HoverInfo } from "../ui/HoverInfo";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "../shadcn/select";
import { openExternalUrl } from "../../api";

type Filter = "all" | "enabled" | "installed" | "missing";

const logos: Record<string, string> = {
  "claude-code": "claude-code.svg",
  codex: "codex.svg",
  gemini: "gemini.png",
  "grok-build": "grok-build.png",
  "qwen-code": "qwen-code.ico",
  "kimi-code": "kimi-code.ico",
  "mimo-code": "mimo-code.ico",
};

export function filterAgentClis(entries: AgentCliEntry[], query: string, filter: Filter, category = "all") {
  const text = query.trim().toLocaleLowerCase();
  return entries.filter(entry => {
    if (category !== "all" && (entry.category ?? "coding") !== category) return false;
    if (filter === "enabled" && !entry.enabled) return false;
    if (filter === "installed" && !entry.installations.length) return false;
    if (filter === "missing" && entry.installations.length) return false;
    return !text || [entry.name, entry.command, entry.description, ...entry.keywords].join(" ").toLocaleLowerCase().includes(text);
  });
}

export function SubagentSettings() {
  const { status, error } = useAgentCliCatalog();
  const { t } = useTranslation();
  const filters: [Filter, string][] = [["all", t("settings.agentCli.all")], ["enabled", t("settings.agentCli.enabled")], ["installed", t("settings.agentCli.installed")], ["missing", t("settings.agentCli.missing")]];
  const categories = [["all", t("settings.agentCli.allCategories")], ["coding", t("settings.agentCli.coding")], ["modeling", t("settings.agentCli.modeling")], ["mail", t("settings.agentCli.mail")], ["documents", t("settings.agentCli.documents")], ["games", t("settings.agentCli.games")], ["media", t("settings.agentCli.media")], ["development", t("settings.agentCli.development")], ["cloud", t("settings.agentCli.cloud")]];
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const [category, setCategory] = useState("all");
  const [refreshing, setRefreshing] = useState(false);
  const saving = useRef(false);
  const [optimisticEnabled, setOptimisticEnabled] = useState<Record<string, boolean>>({});
  const [management,setManagement]=useState<{entry:AgentCliEntry;operation:AgentCliManagementRequest["operation"]}|null>(null);
  const localizedEntries = useMemo(() => (status?.entries ?? []).map(entry => ({
    ...entry,
    description: t(`settings.agentCli.descriptions.${entry.id}`, { defaultValue: entry.description }),
    keywords: [...entry.keywords, entry.description],
  })), [status?.entries, t]);
  const entries = useMemo(() => filterAgentClis(localizedEntries, query, filter, category), [localizedEntries, query, filter, category]);
  const refresh = async () => {
    setRefreshing(true);
    try { await agentCliController.refresh(); }
    catch (error) { message.error(String(error instanceof Error ? error.message : error)); }
    finally { setRefreshing(false); }
  };
  const toggle = async (entry: AgentCliEntry, enabled: boolean) => {
    if (saving.current) return;
    saving.current = true;
    setOptimisticEnabled(current => ({ ...current, [entry.id]: enabled }));
    try { await agentCliController.setEnabled(entry.id, enabled); }
    catch (error) { message.error(String(error instanceof Error ? error.message : error)); }
    finally {
      setOptimisticEnabled(current => {
        const next = { ...current };
        delete next[entry.id];
        return next;
      });
      saving.current = false;
    }
  };
  if (!status?.plugin_enabled) return <h1 className="text-2xl font-semibold">{t("settings.agentCli.notEnabled")}</h1>;
  return <div className="space-y-5" data-agent-cli-settings>
    <div className="flex items-center justify-between gap-4">
      <h1 className="text-2xl font-semibold">{t("settings.agentCli.title")}</h1>
      <Button variant="outline" disabled={refreshing || status.refreshing} onClick={() => void refresh()}>
        <RefreshCw className={`h-4 w-4 ${refreshing || status.refreshing ? "animate-spin" : ""}`} />
        {refreshing || status.refreshing ? t("settings.agentCli.probing") : t("settings.agentCli.refresh")}
      </Button>
    </div>
    {error && <div role="alert" className="rounded-lg border border-border-theme p-3 text-sm text-text-base">{error}</div>}
    <div className="flex flex-wrap items-center gap-3">
      <div className="relative min-w-48 flex-1"><Search className="pointer-events-none absolute left-3 top-3 h-4 w-4 text-text-secondary" /><Input aria-label={t("settings.agentCli.search")} className="pl-9" value={query} onChange={event => setQuery(event.target.value)} placeholder={t("settings.agentCli.searchPlaceholder")} /></div>
      <Select value={category} onValueChange={setCategory}><SelectTrigger className="w-36" aria-label={t("settings.agentCli.category")}><SelectValue placeholder={categories.find(([id]) => id === category)?.[1]} /></SelectTrigger><SelectContent>{categories.map(([id, label]) => <SelectItem key={id} value={id}>{label}</SelectItem>)}</SelectContent></Select>
      <Tabs value={filter} onValueChange={value => setFilter(value as Filter)}><TabsList>{filters.map(([value, label]) => <TabsTrigger key={value} value={value}>{label}</TabsTrigger>)}</TabsList></Tabs>
    </div>
    <div className="preference-pair gap-4">
      {entries.map(entry => {
        const installed = entry.installations.length > 0;
        const managed = entry.installations.some(row => row.source === "managed");
        const busy = !!status.operations?.some(op => op.cli_id === entry.id);
        const enabled = optimisticEnabled[entry.id] ?? entry.enabled;
        const versions = [...new Set(entry.installations.flatMap(row => row.version ? [`v${row.version}`] : []))];
        const logo = entry.logo && /^[a-z0-9-]+\.(png|svg|ico)$/.test(entry.logo) ? entry.logo : logos[entry.id];
        return <article key={entry.id} data-agent-cli={entry.id} className="flex min-w-0 flex-col rounded-3xl border border-border-theme bg-elevated-bg p-5">
        <div className="flex items-center gap-3">
          {logo
            ? <img src={`/agent-clis/${logo}`} alt="" className="h-9 w-9 shrink-0 rounded-lg object-contain" />
            : <Bot className="h-9 w-9 shrink-0 text-text-secondary" />}
          <h2 className="min-w-0 flex-1 text-base font-semibold text-text-base">{entry.name}</h2>
        </div>
        <p className="mt-3 text-[13px] leading-[18px] text-text-secondary">{entry.description}</p>
        <div className="mt-3 flex flex-wrap gap-2 text-xs font-medium text-text-secondary">
          <span className="preference-tag bg-hover-bg">{enabled ? t("settings.agentCli.statusEnabled") : t("settings.agentCli.statusDisabled")}</span>
          <span className="preference-tag bg-hover-bg">{entry.installations.some(row => row.probe_status === "detected") ? t("settings.agentCli.statusDetected") : entry.installations.length ? t("settings.agentCli.statusProbeFailed") : status.checked_at ? t("settings.agentCli.statusMissing") : t("settings.agentCli.statusNotChecked")}</span>
          <span className="preference-tag bg-hover-bg">{entry.protocol === "command" ? t("settings.agentCli.protocolCommand") : entry.protocol === "acp" ? "ACP" : entry.protocol === "claude-sdk" ? "Agent SDK" : "App Server"}</span>
        </div>
        <div className="mt-auto flex flex-wrap items-center justify-between gap-3 pt-4">
          <div className="min-w-0 flex-1 text-xs text-text-secondary">
            {installed && <span className="break-words">{versions.join(" / ") || t("settings.agentCli.versionUnknown")}{entry.installations.length > 1 ? ` · ${t("settings.agentCli.instances", { count: entry.installations.length })}` : ""}</span>}
          </div>
          <div data-agent-cli-actions className="flex shrink-0 items-center gap-3">
            {!installed && status.management_available && <Button variant="outline" size="sm" disabled={busy} onClick={() => {
              if (entry.install_mode === "official_site") void openExternalUrl(entry.website).catch(error => message.error(String(error)));
              else setManagement({entry, operation: "install"});
            }}>{entry.install_mode === "official_site" ? t("settings.agentCli.officialInstall") : t("settings.agentCli.install")}</Button>}
            {installed && <>
              {status.management_available && <>
                {managed && <HoverInfo content={t("settings.agentCli.update")}><Button variant="ghost" size="icon" aria-label={`${t("settings.agentCli.update")} ${entry.name}`} disabled={busy} onClick={() => setManagement({entry, operation: "update"})}><RefreshCw className="h-4 w-4" /></Button></HoverInfo>}
                <Button variant="outline" size="sm" disabled={busy} onClick={() => setManagement({entry, operation: "uninstall"})}>{t("settings.agentCli.uninstall")}</Button>
              </>}
              <Switch aria-label={`${t("settings.agentCli.enabled")} ${entry.name}`} checked={enabled} disabled={busy} onCheckedChange={value => void toggle(entry, value)} />
            </>}
          </div>
        </div>
        {status.operations?.filter(op=>op.cli_id===entry.id).map(op=><div key={op.cli_id} className="mt-3 flex items-center gap-3 text-sm" role="status"><span>{({waiting_for_tasks:t("settings.agentCli.waiting_for_tasks"),downloading:t("settings.agentCli.downloading"),verifying_version:t("settings.agentCli.verifying_version"),verifying_protocol:t("settings.agentCli.verifying_protocol"),verifying_command:t("settings.agentCli.verifying_command"),publishing:t("settings.agentCli.publishing"),removing:t("settings.agentCli.removing")} as Record<string,string>)[op.phase]??op.phase}{op.downloaded>0?` · ${(op.downloaded/1048576).toFixed(1)} MB`:""}</span><Button variant="ghost" onClick={()=>void agentCliManagement.cancel(entry.id).catch(error=>message.error(String(error)))}>{t("settings.agentCli.cancel")}</Button></div>)}
      </article>;
      })}
    </div>
    {!entries.length && <div className="py-8 text-center text-sm text-text-base">{t("settings.agentCli.noMatches")}</div>}
    {management&&<AgentCliManagementDialog key={`${management.entry.id}:${management.operation}`} {...management} onClose={()=>setManagement(null)}/>}
  </div>;
}
