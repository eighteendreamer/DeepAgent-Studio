import { useMemo, useRef, useState } from "react";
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
const filters: [Filter, string][] = [["all", "全部"], ["enabled", "已启用"], ["installed", "已安装"], ["missing", "未发现"]];
const categories = [["all", "全部领域"], ["coding", "编程代理"], ["modeling", "建模渲染"], ["mail", "邮件协作"], ["documents", "文档排版"], ["games", "游戏开发"], ["media", "图像影音"], ["development", "开发协作"], ["cloud", "云盘同步"]];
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
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const [category, setCategory] = useState("all");
  const [refreshing, setRefreshing] = useState(false);
  const saving = useRef(false);
  const [optimisticEnabled, setOptimisticEnabled] = useState<Record<string, boolean>>({});
  const [management,setManagement]=useState<{entry:AgentCliEntry;operation:AgentCliManagementRequest["operation"]}|null>(null);
  const entries = useMemo(() => filterAgentClis(status?.entries ?? [], query, filter, category), [status, query, filter, category]);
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
      <Select value={category} onValueChange={setCategory}><SelectTrigger className="w-36" aria-label="CLI 领域"><SelectValue placeholder={categories.find(([id]) => id === category)?.[1]} /></SelectTrigger><SelectContent>{categories.map(([id, label]) => <SelectItem key={id} value={id}>{label}</SelectItem>)}</SelectContent></Select>
      <Tabs value={filter} onValueChange={value => setFilter(value as Filter)}><TabsList>{filters.map(([value, label]) => <TabsTrigger key={value} value={value}>{label}</TabsTrigger>)}</TabsList></Tabs>
    </div>
    <div className="grid grid-cols-1 gap-4 min-[1100px]:grid-cols-2">
      {entries.map(entry => {
        const installed = entry.installations.length > 0;
        const managed = entry.installations.some(row => row.source === "managed");
        const busy = !!status.operations?.some(op => op.cli_id === entry.id);
        const enabled = optimisticEnabled[entry.id] ?? entry.enabled;
        const versions = [...new Set(entry.installations.flatMap(row => row.version ? [`v${row.version}`] : []))];
        const logo = entry.logo && /^[a-z0-9-]+\.(png|svg|ico)$/.test(entry.logo) ? entry.logo : logos[entry.id];
        return <article key={entry.id} data-agent-cli={entry.id} className="flex min-w-0 flex-col rounded-xl border border-border-theme p-5">
        <div className="flex items-center gap-3">
          {logo
            ? <img src={`/agent-clis/${logo}`} alt={`${entry.name} Logo`} className="h-9 w-9 shrink-0 rounded-lg object-contain" />
            : <Bot className="h-9 w-9 shrink-0 text-text-secondary" />}
          <h2 className="min-w-0 flex-1 text-base font-semibold text-text-base">{entry.name}</h2>
        </div>
        <p className="mt-3 text-sm leading-6 text-text-base">{entry.description}</p>
        <div className="mt-3 flex flex-wrap gap-2 text-xs font-medium text-text-secondary">
          <span className="rounded-md bg-hover-bg px-2 py-1">{enabled ? "已启用" : "未启用"}</span>
          <span className="rounded-md bg-hover-bg px-2 py-1">{entry.installations.some(row => row.probe_status === "detected") ? "已发现" : entry.installations.length ? "版本探测失败" : status.checked_at ? "未发现 CLI" : "尚未探测"}</span>
          <span className="rounded-md bg-hover-bg px-2 py-1">{entry.protocol === "command" ? "命令行" : entry.protocol === "acp" ? "ACP" : entry.protocol === "claude-sdk" ? "Agent SDK" : "App Server"}</span>
        </div>
        <div className="mt-auto flex flex-wrap items-center justify-between gap-3 pt-4">
          <div className="min-w-0 flex-1 text-xs text-text-secondary">
            {installed && <span className="break-words">{versions.join(" / ") || "版本未知"}{entry.installations.length > 1 ? ` · ${entry.installations.length} 个实例` : ""}</span>}
          </div>
          <div data-agent-cli-actions className="flex shrink-0 items-center gap-3">
            {!installed && status.management_available && <Button variant="outline" size="sm" disabled={busy} onClick={() => {
              if (entry.install_mode === "official_site") void openExternalUrl(entry.website).catch(error => message.error(String(error)));
              else setManagement({entry, operation: "install"});
            }}>{entry.install_mode === "official_site" ? "官网安装" : "安装"}</Button>}
            {installed && <>
              {status.management_available && <>
                {managed && <HoverInfo content="检查更新"><Button variant="ghost" size="icon" aria-label={`检查更新 ${entry.name}`} disabled={busy} onClick={() => setManagement({entry, operation: "update"})}><RefreshCw className="h-4 w-4" /></Button></HoverInfo>}
                <Button variant="outline" size="sm" disabled={busy} onClick={() => setManagement({entry, operation: "uninstall"})}>卸载</Button>
              </>}
              <Switch aria-label={`启用 ${entry.name}`} checked={enabled} disabled={busy} onCheckedChange={value => void toggle(entry, value)} />
            </>}
          </div>
        </div>
        {status.operations?.filter(op=>op.cli_id===entry.id).map(op=><div key={op.cli_id} className="mt-3 flex items-center gap-3 text-sm" role="status"><span>{({waiting_for_tasks:"等待任务退出",downloading:"下载依赖",verifying_version:"校验版本",verifying_protocol:"协议握手",verifying_command:"检查命令",publishing:"保存安装记录",removing:"卸载中"} as Record<string,string>)[op.phase]??op.phase}{op.downloaded>0?` · ${(op.downloaded/1048576).toFixed(1)} MB`:""}</span><Button variant="ghost" onClick={()=>void agentCliManagement.cancel(entry.id).catch(error=>message.error(String(error)))}>取消</Button></div>)}
      </article>;
      })}
    </div>
    {!entries.length && <div className="py-8 text-center text-sm text-text-base">没有匹配的子代理</div>}
    {management&&<AgentCliManagementDialog key={`${management.entry.id}:${management.operation}`} {...management} onClose={()=>setManagement(null)}/>}
  </div>;
}
