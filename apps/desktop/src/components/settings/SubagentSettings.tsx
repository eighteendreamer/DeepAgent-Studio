import { useMemo, useState } from "react";
import { Bot, RefreshCw, Search } from "lucide-react";
import type { AgentCliEntry } from "../../agentCliTypes";
import { agentCliController, useAgentCliCatalog } from "../../hooks/useAgentCliCatalog";
import { message } from "../message";
import { Button } from "../shadcn/button";
import { Input } from "../shadcn/input";
import { Switch } from "../shadcn/arc/switch";
import { Tabs, TabsList, TabsTrigger } from "../shadcn/arc/tabs";

type Filter = "all" | "enabled" | "installed" | "missing";
const filters: [Filter, string][] = [["all", "全部"], ["enabled", "已启用"], ["installed", "已安装"], ["missing", "未发现"]];

export function filterAgentClis(entries: AgentCliEntry[], query: string, filter: Filter) {
  const text = query.trim().toLocaleLowerCase();
  return entries.filter(entry => {
    if (filter === "enabled" && !entry.enabled) return false;
    if (filter === "installed" && !entry.installations.length) return false;
    if (filter === "missing" && entry.installations.length) return false;
    return !text || [entry.name, entry.command, entry.description, ...entry.keywords].join(" ").toLocaleLowerCase().includes(text);
  });
}

export function SubagentSettings() {
  const { status, error } = useAgentCliCatalog();
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const [refreshing, setRefreshing] = useState(false);
  const [saving, setSaving] = useState<string | null>(null);
  const entries = useMemo(() => filterAgentClis(status?.entries ?? [], query, filter), [status, query, filter]);
  const refresh = async () => {
    setRefreshing(true);
    try { await agentCliController.refresh(); }
    catch (error) { message.error(String(error instanceof Error ? error.message : error)); }
    finally { setRefreshing(false); }
  };
  const toggle = async (entry: AgentCliEntry, enabled: boolean) => {
    setSaving(entry.id);
    try { await agentCliController.setEnabled(entry.id, enabled); }
    catch (error) { message.error(String(error instanceof Error ? error.message : error)); }
    finally { setSaving(null); }
  };
  if (!status?.plugin_enabled) return <h1 className="text-2xl font-semibold">子代理管理未启用</h1>;
  return <div className="space-y-5" data-agent-cli-settings>
    <div className="flex items-center justify-between gap-4">
      <h1 className="text-2xl font-semibold">子代理</h1>
      <Button variant="outline" disabled={refreshing || status.refreshing} onClick={() => void refresh()}>
        <RefreshCw className={`mr-2 h-4 w-4 ${refreshing || status.refreshing ? "animate-spin" : ""}`} />
        {refreshing || status.refreshing ? "探测中" : "刷新状态"}
      </Button>
    </div>
    {error && <div role="alert" className="rounded-lg border border-border-theme p-3 text-sm text-text-base">{error}</div>}
    <div className="flex flex-wrap items-center gap-3">
      <div className="relative min-w-48 flex-1"><Search className="pointer-events-none absolute left-3 top-3 h-4 w-4 text-text-secondary" /><Input aria-label="搜索子代理" className="pl-9" value={query} onChange={event => setQuery(event.target.value)} placeholder="搜索名称或能力" /></div>
      <Tabs value={filter} onValueChange={value => setFilter(value as Filter)}><TabsList>{filters.map(([value, label]) => <TabsTrigger key={value} value={value}>{label}</TabsTrigger>)}</TabsList></Tabs>
    </div>
    {status.checked_at && <div className="text-sm text-text-secondary">上次探测：{new Date(status.checked_at).toLocaleString()}</div>}
    <div className="grid grid-cols-1 gap-4 min-[1100px]:grid-cols-2">
      {entries.map(entry => <article key={entry.id} data-agent-cli={entry.id} className="min-w-0 rounded-xl border border-border-theme p-5">
        <div className="flex items-center gap-3">
          <Bot className="h-8 w-8 shrink-0 text-text-secondary" />
          <h2 className="min-w-0 flex-1 text-base font-semibold text-text-base">{entry.name}</h2>
          <Switch aria-label={`启用 ${entry.name}`} checked={entry.enabled} disabled={saving !== null} onCheckedChange={value => void toggle(entry, value)} />
        </div>
        <p className="mt-3 text-sm leading-6 text-text-base">{entry.description}</p>
        <div className="mt-3 flex flex-wrap gap-2 text-xs font-medium text-text-secondary">
          <span className="rounded-md bg-hover-bg px-2 py-1">{entry.enabled ? "已启用" : "未启用"}</span>
          <span className="rounded-md bg-hover-bg px-2 py-1">{entry.installations.some(row => row.probe_status === "detected") ? "已发现" : entry.installations.length ? "版本探测失败" : status.checked_at ? "未发现 CLI" : "尚未探测"}</span>
          <span className="rounded-md bg-hover-bg px-2 py-1">{entry.protocol === "acp" ? "ACP" : entry.protocol === "claude-sdk" ? "Agent SDK" : "App Server"}</span>
        </div>
        {entry.installations.map(row => <div key={row.path} className="mt-3 space-y-1 rounded-lg bg-hover-bg p-3 text-sm text-text-base">
          <div>{row.version ? `v${row.version}` : "版本未知"} · {row.source === "path" ? "PATH" : "常见安装目录"}</div>
          <div className="select-text break-all font-mono text-xs">{row.path}</div>
        </div>)}
      </article>)}
    </div>
    {!entries.length && <div className="py-8 text-center text-sm text-text-base">没有匹配的子代理</div>}
  </div>;
}
