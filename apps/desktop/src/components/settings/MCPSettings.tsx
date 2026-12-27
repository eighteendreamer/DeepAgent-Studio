import { Info, Minus, Plus, RefreshCw, Server, Settings } from "lucide-react";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { HoverInfo } from "../ui/HoverInfo";
import { message } from "../message";
import { FontAwesomeIcon } from "@fortawesome/react-fontawesome";
import type { IconProp } from "@fortawesome/fontawesome-svg-core";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../shadcn/button";
import { NumberedTextarea } from "./NumberedTextarea";
import { Input } from "../shadcn/input";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "../shadcn/arc/tabs";
import { McpConfigImportError, parseMcpConfigImport, serializeMcpConfigDraft } from "./mcpConfigImport";
import type { McpServer, McpConnectionStatus } from "../../types";
import {
  listMcpServers,
  saveMcpServer,
  removeMcpServer,
  setMcpServerEnabled,
  testMcpServer,
  mcpConnectionStatus,
  mcpStatusCheckedSubscribe,
} from "../../api";

function StatusBadge({ status, phase }: { status: McpConnectionStatus["status"]; phase?: string }) {
  const { t } = useTranslation();
  const cfg: Record<McpConnectionStatus["status"], { cls: string; icon: IconProp; label: string }> = {
    connected: {
      cls: "bg-green-100 text-green-700",
      icon: ["fas", "circle-check"],
      label: t("settings.mcp.statusConnected"),
    },
    failed: {
      cls: "bg-red-100 text-red-600",
      icon: ["fas", "circle-exclamation"],
      label: t("settings.mcp.statusFailed"),
    },
    disabled: {
      cls: "bg-gray-100 text-gray-500",
      icon: ["fas", "minus"],
      label: t("settings.mcp.statusDisabled"),
    },
    preparing: {
      cls: "bg-blue-50 text-blue-600",
      icon: ["fas", "circle-notch"],
      label: t("settings.mcp.statusPreparing"),
    },
  };
  const c = cfg[status];
  return (
    <span className={`inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-medium ${c.cls}`}>
      <FontAwesomeIcon icon={c.icon} spin={status === "preparing"} className="mr-1 text-[10px]" />
      {status === "preparing" && phase ? t(`settings.mcp.phases.${phase}`, c.label) : c.label}
    </span>
  );
}

function emptyDraft(): McpServer {
  return {
    name: "",
    transport: "stdio",
    enabled: true,
    command: "",
    args: [],
    env: {},
    url: "",
    headers: {},
    source: "user",
    source_plugin_id: null,
    source_plugin_name: null,
    declared_name: null,
    source_path: null,
    read_only: false,
    conflict: null,
  };
}

function sourceLabel(server: McpServer): string {
  if (server.source !== "plugin") return "用户配置";
  return `插件：${server.source_plugin_name || server.source_plugin_id || "unknown"}`;
}

export function MCPSettings() {
  const { t } = useTranslation();
  const [view, setView] = useState<"list" | "add">("list");
  const [servers, setServers] = useState<McpServer[]>([]);
  const [draft, setDraft] = useState<McpServer>(emptyDraft());
  const [error, setError] = useState<string | null>(null);
  const [envPairs, setEnvPairs] = useState<{ key: string; value: string }[]>([]);
  const [statuses, setStatuses] = useState<Record<string, McpConnectionStatus>>({});
  const [checking, setChecking] = useState(false);
  const [loading, setLoading] = useState(true);
  const [listError, setListError] = useState(false);
  const [statusError, setStatusError] = useState(false);
  const request = useRef(0);
  const manualPending = useRef(false);
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  // Add-view "test connection" state.
  const [testing, setTesting] = useState(false);
  const [configMode, setConfigMode] = useState("form");
  const [importText, setImportText] = useState("");
  const [importError, setImportError] = useState<string | null>(null);
  const [importCandidates, setImportCandidates] = useState<McpServer[]>([]);
  const [selectedImport, setSelectedImport] = useState("");
  const [jsonDirty, setJsonDirty] = useState(false);
  const [saving, setSaving] = useState(false);
  const editorRevision = useRef(0);
  const actionPending = useRef(false);

  function resetJson() {
    setConfigMode("form");
    setImportText("");
    setImportError(null);
    setImportCandidates([]);
    setSelectedImport("");
    setJsonDirty(false);
    editorRevision.current++;
  }

  function invalidateTest() {
    editorRevision.current++;
    setError(null);
  }

  function updateDraft(server: McpServer) {
    setDraft(server);
    setJsonDirty(false);
    setImportError(null);
    setImportCandidates([]);
    invalidateTest();
  }

  function updateEnv(pairs: typeof envPairs) {
    setEnvPairs(pairs);
    setJsonDirty(false);
    setImportError(null);
    setImportCandidates([]);
    invalidateTest();
  }

  function applyImported(server: McpServer) {
    setDraft(server);
    setEnvPairs(Object.entries(server.env).map(([key, value]) => ({ key, value })));
    setSelectedImport(server.name);
    invalidateTest();
  }

  function onJsonChange(text: string) {
    setImportText(text);
    setJsonDirty(true);
    invalidateTest();
    try {
      const candidates = parseMcpConfigImport(text, draft.name);
      setImportError(null);
      setImportCandidates(candidates);
      const candidate = candidates.length === 1 ? candidates[0] : candidates.find(server => server.name === selectedImport);
      if (candidate) applyImported(candidate);
      else setSelectedImport("");
    } catch (cause) {
      setImportError(t(`settings.mcp.importErrors.${cause instanceof McpConfigImportError ? cause.reason : "invalidShape"}`));
      setImportCandidates([]);
      setSelectedImport("");
    }
  }

  function switchConfigMode(mode: string) {
    if (mode === "json" && !jsonDirty) setImportText(serializeMcpConfigDraft(draftPayload()));
    setConfigMode(mode);
  }

  const canSave = !saving && !testing && (!jsonDirty || (!importError && importCandidates.some(server => server.name === selectedImport))) &&
    draft.name.trim() !== "" && (draft.transport === "stdio" ? (draft.command ?? "").trim() !== "" : (draft.url ?? "").trim() !== "");

  async function refresh() {
    try {
      setServers(await listMcpServers());
      setListError(false);
    } catch {
      setListError(true);
    } finally {
      setLoading(false);
    }
  }

  async function refreshStatuses(activeCheck = false) {
    if (activeCheck && manualPending.current) return;
    const ticket = ++request.current;
    if (activeCheck) { manualPending.current = true; setChecking(true); }
    try {
      const list = await mcpConnectionStatus(activeCheck);
      if (request.current !== ticket) return;
      setStatuses(Object.fromEntries(list.map(status => [status.name, status])));
      setStatusError(false);
    } catch {
      if (request.current === ticket) setStatusError(true);
    } finally {
      if (activeCheck) { manualPending.current = false; setChecking(false); }
    }
  }

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void refresh();
    void mcpStatusCheckedSubscribe(() => { if (!disposed) void refreshStatuses(); })
      .then(stop => {
        if (disposed) stop();
        else { unlisten = stop; void refreshStatuses(); }
      }).catch(() => { if (!disposed) setStatusError(true); });
    // A read on mount plus completion events. No timer or online polling.
    void refreshStatuses();
    return () => { disposed = true; unlisten?.(); request.current++; };
  }, []);

  function toggleExpanded(name: string) {
    setExpanded((prev) => {
      const next = new Set(prev);
      if (next.has(name)) next.delete(name);
      else next.add(name);
      return next;
    });
  }

  function openAdd(existing?: McpServer) {
    if (existing?.read_only) return;
    const d = existing ? { ...existing } : emptyDraft();
    setDraft(d);
    setEnvPairs(Object.entries(d.env).map(([key, value]) => ({ key, value })));
    setError(null);
    resetJson();
    setView("add");
  }

  async function onToggle(s: McpServer) {
    if (s.read_only) return;
    await setMcpServerEnabled(s.name, !s.enabled).catch(() => {});
    await refresh();
    refreshStatuses();
  }

  async function onRemove(server: McpServer) {
    if (server.read_only) return;
    const name = server.name;
    await removeMcpServer(name).catch(() => {});
    await refresh();
    refreshStatuses();
  }

  function draftPayload(): McpServer {
    const env = Object.fromEntries(envPairs.filter(pair => pair.key.trim()).map(({ key, value }) => [key.trim(), value]));
    return {
      ...draft,
      source: "user",
      source_plugin_id: null,
      source_plugin_name: null,
      declared_name: null,
      source_path: null,
      read_only: false,
      conflict: null,
      env,
      args: draft.args,
      command: draft.transport === "stdio" ? draft.command : null,
      url: draft.transport !== "stdio" ? draft.url : null,
    };
  }

  async function onTest() {
    if (!canSave || actionPending.current) return;
    actionPending.current = true;
    const revision = editorRevision.current;
    const payload = draftPayload();
    setTesting(true);
    try {
      const result = await testMcpServer(payload);
      if (revision !== editorRevision.current) return;
      if (result.status === "connected") {
        message.success(t("settings.mcp.testConnected", { count: result.tools.length }));
      } else {
        message.error(result.error || t("settings.mcp.statusFailed"));
      }
    } catch (e) {
      if (revision === editorRevision.current) message.error(String(e));
    } finally {
      setTesting(false);
      actionPending.current = false;
    }
  }

  async function onSave() {
    if (!canSave || actionPending.current) return;
    actionPending.current = true;
    setSaving(true);
    setError(null);
    try {
      await saveMcpServer(draftPayload());
      await refresh();
      refreshStatuses();
      setView("list");
    } catch (e) {
      setError(String(e));
    } finally {
      setSaving(false);
      actionPending.current = false;
    }
  }

  if (view === "add") {
    const isStdio = draft.transport === "stdio";
    return (
      <div className="w-full min-w-0">
        <Button variant="ghost"
          className="flex items-center text-[13px] text-text-secondary hover:text-text-base transition-colors mb-3 -ml-3"
          disabled={saving} onClick={() => { resetJson(); setView("list"); }}
        >
          <FontAwesomeIcon icon={["fas", "arrow-left"]} className="mr-2 text-[12px]" /> {t("settings.mcp.back")}
        </Button>

        <div className="space-y-5">
          <Tabs value={configMode} onValueChange={switchConfigMode}>
            <header className="flex flex-wrap items-center justify-between gap-3">
              <h1 className="text-2xl font-semibold text-text-base">{t("settings.mcp.connectCustom")}</h1>
              <TabsList aria-label={t("settings.mcp.configMode")}>
                <TabsTrigger value="form" disabled={saving}>{t("settings.mcp.formConfig")}</TabsTrigger>
                <TabsTrigger value="json" disabled={saving}>{t("settings.mcp.jsonConfig")}</TabsTrigger>
              </TabsList>
            </header>
            <TabsContent value="form">
              <fieldset disabled={saving} className="min-w-0 space-y-[18px] rounded-[24px] border border-border-theme p-4 sm:p-6">
                {/* 名称 */}
                <div>
                  <div className="text-[13px] font-medium text-text-base mb-2">{t("settings.mcp.name")}</div>
                  <Input
                    type="text"
                    placeholder="MCP server name"
                    value={draft.name}
                    onChange={(e) => updateDraft({ ...draft, name: e.target.value })}
                    className="w-full border border-border-theme rounded-[12px] py-2 px-3 text-[13px] focus:outline-none focus:border-text-secondary bg-elevated-bg"
                  />
                </div>

                {/* 传输协议 */}
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="text-[13px] font-medium text-text-base">{t("onboarding.protocol")}</span>
                  <div className="flex gap-0.5 rounded-[14px] bg-ui-tint p-1">
                    <Button variant="ghost"
                      className={`h-8 px-3 rounded-[10px] text-[13px] font-medium transition-colors ${
                        isStdio ? "bg-elevated-bg text-text-base shadow-sm" : "text-text-secondary hover:bg-ui-tint"
                      }`}
                      aria-pressed={isStdio}
                      onClick={() => updateDraft({ ...draft, transport: "stdio" })}
                    >
                      STDIO
                    </Button>
                    <Button variant="ghost"
                      className={`h-8 px-3 rounded-[10px] text-[13px] font-medium transition-colors ${
                        draft.transport === "http"
                          ? "bg-elevated-bg text-text-base shadow-sm"
                          : "text-text-secondary hover:bg-ui-tint"
                      }`}
                      aria-pressed={!isStdio}
                      onClick={() => updateDraft({ ...draft, transport: "http" })}
                    >
                      {t("settings.mcp.streamingHttp")}
                    </Button>
                  </div>
                </div>

                {isStdio ? (
                  <>
                    {/* 启动命令 */}
                    <div>
                      <div className="text-[13px] font-medium text-text-base mb-2">{t("settings.mcp.startCommand")}</div>
                      <Input
                        type="text"
                        placeholder="npx -y server-filesystem"
                        value={draft.command ?? ""}
                        onChange={(e) => updateDraft({ ...draft, command: e.target.value })}
                        className="w-full border border-border-theme rounded-[12px] py-2 px-3 text-[13px] focus:outline-none focus:border-text-secondary bg-elevated-bg"
                      />
                    </div>

                    {/* 参数 */}
                    <div>
                      <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border-theme pt-[18px]">
                        <span className="text-sm font-medium text-text-base">{t("settings.mcp.args")}</span>
                        <Button variant="secondary" size="sm"
                          className="preference-action"
                          onClick={() => updateDraft({ ...draft, args: [...draft.args, ""] })}
                        >
                          {t("settings.mcp.addArg")}
                        </Button>
                      </div>
                      {draft.args.map((arg, i) => (
                        <div key={i} className="flex items-center gap-2 mt-3">
                          <Input
                            type="text"
                            value={arg}
                            onChange={(e) => {
                              const args = [...draft.args];
                              args[i] = e.target.value;
                              updateDraft({ ...draft, args });
                            }}
                            className="flex-1 border border-border-theme rounded-[12px] py-2 px-3 text-[13px] focus:outline-none focus:border-text-secondary bg-elevated-bg"
                          />
                          <Button variant="ghost"
                            className="text-gray-400 hover:text-red-500 transition-colors px-2"
                            onClick={() =>
                              updateDraft({ ...draft, args: draft.args.filter((_, j) => j !== i) })
                            }
                          >
                            <FontAwesomeIcon icon={["fas", "minus"]} className="text-[12px]" />
                          </Button>
                        </div>
                      ))}
                    </div>
                  </>
                ) : (
                  /* URL */
                  <div>
                    <div className="text-[13px] font-medium text-text-base mb-2">{t("settings.mcp.serverUrl")}</div>
                    <Input
                      type="text"
                      placeholder="https://mcp.example.com/mcp"
                      value={draft.url ?? ""}
                      onChange={(e) => updateDraft({ ...draft, url: e.target.value })}
                      className="w-full border border-border-theme rounded-[12px] py-2 px-3 text-[13px] focus:outline-none focus:border-text-secondary bg-elevated-bg"
                    />
                    <div className="text-[11px] text-text-secondary mt-1">
                      {t("settings.mcp.urlDesc")}
                    </div>
                  </div>
                )}

                {/* 环境变量 */}
                <div>
                  <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border-theme pt-[18px]">
                    <span className="text-sm font-medium text-text-base">{t("settings.mcp.envVars")}</span>
                    <Button variant="secondary" size="sm"
                      className="preference-action"
                      onClick={() => updateEnv([...envPairs, { key: "", value: "" }])}
                    >
                      {t("settings.mcp.addEnvVar")}
                    </Button>
                  </div>
                  {envPairs.map((pair, i) => (
                    <div key={i} className="flex items-center gap-2 mt-3">
                      <Input
                        type="text"
                        placeholder={t("settings.mcp.key")}
                        value={pair.key}
                        onChange={(e) => {
                          const next = [...envPairs];
                          next[i] = { ...next[i], key: e.target.value };
                          updateEnv(next);
                        }}
                        className="flex-1 border border-border-theme rounded-[12px] py-2 px-3 text-[13px] focus:outline-none focus:border-text-secondary bg-elevated-bg"
                      />
                      <Input
                        type="text"
                        placeholder={t("settings.mcp.value")}
                        value={pair.value}
                        onChange={(e) => {
                          const next = [...envPairs];
                          next[i] = { ...next[i], value: e.target.value };
                          updateEnv(next);
                        }}
                        className="flex-1 border border-border-theme rounded-[12px] py-2 px-3 text-[13px] focus:outline-none focus:border-text-secondary bg-elevated-bg"
                      />
                      <Button variant="ghost"
                        className="text-gray-400 hover:text-red-500 transition-colors px-2"
                        onClick={() => updateEnv(envPairs.filter((_, j) => j !== i))}
                      >
                        <FontAwesomeIcon icon={["fas", "minus"]} className="text-[12px]" />
                      </Button>
                    </div>
                  ))}
                </div>

              </fieldset>
            </TabsContent>
            <TabsContent value="json">
              <NumberedTextarea variant="json" id="mcp-import-json" rows={13} spellCheck={false} autoComplete="off" disabled={saving}
                aria-label={t("settings.mcp.jsonConfig")} value={importText} aria-invalid={!!importError}
                aria-describedby={importError ? "mcp-import-error" : undefined}
                placeholder={'{\n  "mcpServers": {\n    "mysql": { "command": "node", "args": ["server.js"] }\n  }\n}'}
                className="h-[360px] rounded-2xl text-text-base"
                onChange={event => onJsonChange(event.target.value)} />
            </TabsContent>
          </Tabs>
          {importError && <div id="mcp-import-error" role="alert" className="text-[12px] text-red-500">{importError}</div>}
          {jsonDirty && importCandidates.length > 1 && <div className="space-y-2">
            <div className="text-[12px] text-text-secondary">{t("settings.mcp.selectImport")}</div>
            <div className="flex flex-wrap gap-2">{importCandidates.map(server => <Button key={server.name}
              variant={selectedImport === server.name ? "secondary" : "outline"} size="sm" aria-pressed={selectedImport === server.name}
              disabled={saving} onClick={() => applyImported(server)}>{server.name}</Button>)}</div>
          </div>}
          {error && <div className="text-[12px] text-red-500">{error}</div>}

          <div className="flex items-center justify-end gap-2 pb-8">
            <Button variant={configMode === "form" ? "ghost" : "outline"} disabled={!canSave} onClick={onTest}>
              {testing && <FontAwesomeIcon icon={["fas", "circle-notch"]} spin className="mr-1.5 text-[12px]" />}
              {t("settings.mcp.testConnection")}
            </Button>
            <Button disabled={!canSave} onClick={onSave}>
              {saving && <FontAwesomeIcon icon={["fas", "circle-notch"]} spin className="mr-1.5 text-[12px]" />}
              {t("settings.mcp.save")}
            </Button>
          </div>
        </div>
      </div>
    );
  }

  // --- List View ---
  return (
    <>
      <header className="preference-heading-row mb-5">
        <h1 className="mr-auto">{t("settings.mcp.title")}</h1>
        <HoverInfo content={t("settings.mcp.desc")}>
          <Button variant="ghost" size="sm">{t("settings.mcp.learnMore")} <Info size={16} aria-hidden /></Button>
        </HoverInfo>
        {servers.length > 0 && (
          <Button variant="secondary" className="preference-action h-9" disabled={checking}
            onClick={() => { void refresh(); void refreshStatuses(true); }}>
            <RefreshCw size={16} className={checking ? "animate-spin" : ""} aria-hidden />
            {t("settings.mcp.refreshStatus")}
          </Button>
        )}
        <Button className="h-9 rounded-full px-4" onClick={() => openAdd()}>
          <Plus size={16} aria-hidden /> {t("settings.mcp.addServer")}
        </Button>
      </header>

      <div>
        {(listError || statusError) && <div role="alert" className="mb-3 text-[12px] text-red-600">
          {t(listError ? "settings.mcp.loadFailed" : "settings.mcp.statusFailedToLoad")}
          <Button variant="ghost" size="sm" onClick={() => { void refresh(); void refreshStatuses(); }}>{t("settings.mcp.retry")}</Button>
        </div>}
        <h2 className="preference-heading mb-3">{t("settings.mcp.servers")} · {servers.length}</h2>
        {servers.length === 0 ? (
          <div className="border border-dashed border-border-theme rounded-xl p-8 text-center text-[13px] text-text-secondary">
            {loading ? t("settings.mcp.loading") : listError ? t("settings.mcp.loadFailed") : t("settings.mcp.noServers")}
          </div>
        ) : (
          <div className="preference-card">
            {servers.map((s) => {
              const st = statuses[s.name];
              const isOpen = expanded.has(s.name);
              const toolCount = st?.tools.length ?? 0;
              const canExpand = st?.status === "connected" && toolCount > 0;
              return (
                <div key={s.name}>
                  <div className="flex items-center justify-between gap-3.5 py-3.5">
                    <span className="grid size-10 shrink-0 place-items-center rounded-[14px] bg-hover-bg text-text-secondary">
                      <Server size={18} aria-hidden />
                    </span>
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center space-x-2">
                        <span className="text-[15px] leading-[22px] text-text-base font-medium truncate">
                          {s.name}
                        </span>
                        {st && <StatusBadge status={st.status} phase={st.lifecycle?.phase} />}
                        <HoverInfo content={s.source_path ?? undefined}><span
                          className={`inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-medium ${
                            s.source === "plugin"
                              ? "bg-blue-50 text-blue-600"
                              : "bg-gray-100 text-gray-500"
                          }`}

                        >
                          {sourceLabel(s)}
                        </span></HoverInfo>
                      </div>
                      <div className="text-[13px] leading-[18px] text-text-secondary truncate mt-1">
                        {s.transport} · {s.transport === "stdio" ? s.command : s.url}
                        {s.source === "plugin" && s.declared_name && s.declared_name !== s.name && (
                          <span className="ml-2">declared: {s.declared_name}</span>
                        )}
                        {canExpand && (
                          <button
                            className="ml-2 text-blue-500 hover:underline"
                            onClick={() => toggleExpanded(s.name)}
                          >
                            <FontAwesomeIcon
                              icon={["fas", isOpen ? "chevron-down" : "chevron-right"]}
                              className="mr-1 text-[9px]"
                            />
                            {t("settings.mcp.toolsFound", { count: toolCount })}
                          </button>
                        )}
                      </div>
                      {st?.lifecycle?.checked_at && <div className="mt-1 text-[11px] text-text-secondary">
                        {t(st.lifecycle.stale ? "settings.mcp.previousCheck" : "settings.mcp.lastCheck", { time: new Date(st.lifecycle.checked_at).toLocaleString() })}
                        {st.lifecycle.stale && st.lifecycle.last_status && <span className="ml-2">{t(`settings.mcp.previous.${st.lifecycle.last_status}`)}</span>}
                      </div>}
                      {st?.status === "failed" && st.error && (
                        <HoverInfo content={st.error}><div className="text-[11px] text-red-500 truncate mt-0.5" >
                          {st.error}
                        </div></HoverInfo>
                      )}
                      {s.conflict && (
                        <HoverInfo content={s.conflict}><div className="text-[11px] text-amber-600 truncate mt-0.5" >
                          {s.conflict}
                        </div></HoverInfo>
                      )}
                    </div>
                    <div className="flex shrink-0 items-center gap-1.5">
                      {!s.read_only && (
                        <>
                          <HoverInfo content={t("settings.mcp.edit")}>
                            <Button variant="ghost" size="icon" aria-label={t("settings.mcp.edit")} onClick={() => openAdd(s)}>
                              <Settings size={16} />
                            </Button>
                          </HoverInfo>
                          <HoverInfo content={t("settings.mcp.delete")}>
                            <Button variant="ghost" size="icon" className="hover:text-red-500" aria-label={t("settings.mcp.delete")} onClick={() => onRemove(s)}>
                              <Minus size={16} />
                            </Button>
                          </HoverInfo>
                          <ToggleSwitch aria-label={s.name} checked={s.enabled} onChange={() => onToggle(s)} />
                        </>
                      )}
                      {s.read_only && <span className="text-[11px] text-text-secondary">在插件页管理</span>}
                    </div>
                  </div>
                  {isOpen && canExpand && (
                    <div className="px-4 pb-4 -mt-1">
                      <ul data-app-surface="card" className="rounded-lg bg-gray-50 border border-border-theme divide-y divide-border-theme">
                        {st!.tools.map((tool) => (
                          <li key={tool.name} className="p-2.5">
                            <div className="text-[12px] font-mono text-text-base">{tool.name}</div>
                            {tool.description && (
                              <div className="text-[11px] text-text-secondary mt-0.5">{tool.description}</div>
                            )}
                          </li>
                        ))}
                      </ul>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </div>
    </>
  );
}
