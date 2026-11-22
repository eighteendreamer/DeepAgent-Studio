import { useEffect, useId, useMemo, useRef, useState } from "react";
import { Bell, CircleDot, History, LayoutPanelLeft, Lock, MoreHorizontal, PanelBottom, PanelLeft, PanelRight, PanelTop, Plus, Radio, RotateCcw, Settings2, Unlock, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { sshStatus, type TerminalTarget } from "../../api";
import { TerminalPlugin } from "../plugins/TerminalPlugin";
import { Button } from "../shadcn/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "../shadcn/dropdown-menu";
import { Checkbox } from "../shadcn/checkbox";
import { Input } from "../shadcn/input";
import { Dialog, DialogCloseIcon, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "../shadcn/dialog";
import { GlobalModalBody } from "../ui/GlobalModal";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "../shadcn/select";
import { collectPanes, initialLayout, moveTab, removeTab, setSplitRatio, splitPane, updatePane, validateLayout, type SplitDirection, type TerminalLayout } from "./terminalLayout";
import { inspectPaste } from "./terminalInputPolicy";
import { dispatchTerminalInput } from "./terminalInputDispatch";
import { readTerminalPreferences, updateHistory, type TerminalPreferences } from "./terminalPreferences";
import { downloadArtifact, parseCast, type TerminalCast } from "./terminalRecording";
import type { TerminalMetadataEvent } from "./terminalMetadata";
import type { IntegrationShell } from "./terminalShellIntegration";
import type { TerminalViewHandle, TerminalViewStatus } from "./terminalViewTypes";
import { TerminalPlayback } from "./TerminalPlayback";
import { TerminalPreferencesPanel } from "./TerminalPreferencesPanel";

type Tab = { id: string; name: string; endpoint: TerminalTarget; cwd?: string };
type SavedLayout = { version: 1; layout: TerminalLayout; tabs: Tab[] };
type Meta = { title?: string; cwd?: string; bell?: boolean; integration?: string; command?: string; exitCode?: number | null };
type Rect = { x: number; y: number; w: number; h: number };
type DialogMode = "layout" | "history" | "quick" | "highlight" | "lock" | "integration" | "broadcast" | "record" | "close" | "restoreLayout" | null;
type InputDecision = { text: string; targets: { tab: Tab; handle: TerminalViewHandle | undefined }[]; execute: boolean; reasons: string[] };
export type TerminalOpenIntent = { token: string; endpoint: TerminalTarget; cwd?: string };
const DIALOG_PRIMARY_CLASS = "text-bg-base hover:bg-text-base hover:opacity-90";
const SPLIT_ICONS = { left: PanelLeft, right: PanelRight, top: PanelTop, bottom: PanelBottom };
const DRAG_TYPE = "application/x-deepagent-terminal-tab";
const scopeOf = (endpoint: TerminalTarget) => endpoint.kind === "ssh" ? `ssh:${endpoint.connectionId}` : "local";
function createTab(endpoint: TerminalTarget, name: string, cwd?: string): Tab { return { id: crypto.randomUUID(), endpoint, name, cwd }; }
function readSaved(key: string): SavedLayout | null {
  try {
    const raw = localStorage.getItem(key); if (!raw || raw.length > 64 * 1024) return null;
    const value = JSON.parse(raw), layout = validateLayout(value.layout);
    if (value.version !== 1 || !layout || !Array.isArray(value.tabs) || value.tabs.length > 24) return null;
    const tabs = value.tabs as Tab[];
    if (tabs.some(tab => typeof tab.id !== "string" || typeof tab.name !== "string" || tab.name.length > 160 || !tab.endpoint || !["ssh", "local"].includes(tab.endpoint.kind) || tab.endpoint.kind === "ssh" && typeof tab.endpoint.connectionId !== "string" || tab.cwd != null && (typeof tab.cwd !== "string" || /[\x00-\x1f]/.test(tab.cwd)))) return null;
    const ids = collectPanes(layout).flatMap(pane => pane.tabs);
    if (ids.length !== tabs.length || new Set(tabs.map(tab => tab.id)).size !== tabs.length || ids.some(id => !tabs.some(tab => tab.id === id))) return null;
    return { version: 1, layout, tabs };
  } catch { return null; }
}
function geometry(layout: TerminalLayout, rect: Rect = { x: 0, y: 0, w: 100, h: 100 }): { panes: Map<string, Rect>; splits: { id: string; axis: "horizontal" | "vertical"; ratio: number; rect: Rect }[] } {
  if (layout.kind === "pane") return { panes: new Map([[layout.id, rect]]), splits: [] };
  const horizontal = layout.axis === "horizontal", ratio = layout.ratio;
  const first = geometry(layout.first, { ...rect, w: horizontal ? rect.w * ratio : rect.w, h: horizontal ? rect.h : rect.h * ratio });
  const second = geometry(layout.second, { x: horizontal ? rect.x + rect.w * ratio : rect.x, y: horizontal ? rect.y : rect.y + rect.h * ratio, w: horizontal ? rect.w * (1 - ratio) : rect.w, h: horizontal ? rect.h : rect.h * (1 - ratio) });
  return { panes: new Map([...first.panes, ...second.panes]), splits: [...first.splits, ...second.splits, { id: layout.id, axis: layout.axis, ratio, rect }] };
}

type TerminalWorkspaceProps = { mode?: "local" | "remote"; connectionId?: string | null; connectionName?: string; active?: boolean; highContrastText?: boolean; openIntent?: TerminalOpenIntent; onDirectoryChange?: (endpoint: TerminalTarget, path: string) => void };

export function TerminalWorkspace(props: TerminalWorkspaceProps) {
  const { t } = useTranslation();
  if (props.mode === "remote" && !props.connectionId) {
    return <div className="flex h-full items-center justify-center text-text-secondary">{t("remote.emptyTitle")}</div>;
  }
  return <TerminalWorkspaceSession key={`${props.mode ?? "local"}:${props.connectionId ?? "local"}`} {...props} />;
}

function TerminalWorkspaceSession({ mode = "local", connectionId = null, connectionName, active = true, highContrastText, openIntent, onDirectoryChange }: TerminalWorkspaceProps) {
  const { t } = useTranslation(); const endpoint: TerminalTarget = mode === "remote" && connectionId ? { kind: "ssh", connectionId } : { kind: "local" };
  const layoutKey = `deepagent.terminal.layout.v1:${scopeOf(endpoint)}`;
  const [first] = useState(() => createTab(endpoint, t("terminalWorkbench.terminal")));
  const [tabs, setTabs] = useState<Tab[]>([first]), [layout, setLayout] = useState(() => initialLayout(first.id)), [focused, setFocused] = useState(first.id);
  const [saved, setSaved] = useState(() => readSaved(layoutKey));
  const [statuses, setStatuses] = useState<Record<string, TerminalViewStatus>>({}), [metadata, setMetadata] = useState<Record<string, Meta>>({});
  const [endpointLabels, setEndpointLabels] = useState<Record<string, { name: string; address: string }>>({});
  const [preferences, setPreferences] = useState(() => readTerminalPreferences(localStorage));
  const [dialog, setDialog] = useState<DialogMode>(null), [error, setError] = useState(""), [password, setPassword] = useState(""), [confirmation, setConfirmation] = useState("");
  const [lockAll, setLockAll] = useState(false), [hideOutput, setHideOutput] = useState(true), [shell, setShell] = useState<IntegrationShell>("bash");
  const [broadcast, setBroadcast] = useState<string[]>([]), [decision, setDecision] = useState<InputDecision | null>(null), [cast, setCast] = useState<TerminalCast | null>(null);
  const handles = useRef(new Map<string, TerminalViewHandle>()), surface = useRef<HTMLDivElement>(null), fileInput = useRef<HTMLInputElement>(null), castInput = useRef<HTMLInputElement>(null);
  const lastIntent = useRef(""), saveTimer = useRef<ReturnType<typeof setTimeout> | null>(null), bellTimes = useRef(new Map<string, number>());
  const tab = tabs.find(row => row.id === focused) ?? tabs[0], handle = handles.current.get(tab.id), status = statuses[tab.id];
  const panes = collectPanes(layout), positions = useMemo(() => geometry(layout), [layout]);
  const isReady = status?.state === "running";
  const shellTitle = (row: Tab) => metadata[row.id]?.title || row.name;
  const tabTitle = (row: Tab) => {
    if (row.endpoint.kind === "local") return shellTitle(row);
    const selectedName = row.endpoint.connectionId === connectionId ? connectionName?.trim() : undefined;
    return selectedName || endpointLabels[scopeOf(row.endpoint)]?.name || row.name;
  };
  const label = (row: Tab) => `${shellTitle(row)} · ${endpointLabels[scopeOf(row.endpoint)]?.address ?? scopeOf(row.endpoint)}`;
  const toolDialogTitle = useId();
  const showError = (e: unknown) => setError(String(e));
  useEffect(() => {
    let current = true;
    const ids = [...new Set(tabs.flatMap(row => row.endpoint.kind === "ssh" ? [row.endpoint.connectionId] : []))];
    void Promise.allSettled(ids.map(async id => {
      const value = await sshStatus(id);
      if (current && value) setEndpointLabels(labels => ({ ...labels, [`ssh:${id}`]: { name: value.name.trim(), address: `${value.username}@${value.host}:${value.port}` } }));
    }));
    return () => { current = false; };
  }, [tabs]);
  useEffect(() => {
    try { localStorage.setItem("deepagent.terminal.preferences.v1", JSON.stringify(preferences)); } catch (e) { showError(e); }
  }, [preferences]);
  useEffect(() => {
    saveTimer.current = setTimeout(() => { try { localStorage.setItem(layoutKey, JSON.stringify({ version: 1, layout, tabs })); } catch (e) { showError(e); } }, 500);
    return () => { if (saveTimer.current) clearTimeout(saveTimer.current); };
  }, [layout, tabs, layoutKey]);
  function addTab(direction?: SplitDirection, target: TerminalTarget = tab.endpoint, cwd?: string) {
    if (tabs.length >= 24) { showError(t("terminalWorkbench.tabLimit")); return; }
    const next = createTab(target, t("terminalWorkbench.terminal"), cwd); const pane = panes.find(p => p.tabs.includes(focused)) ?? panes[0];
    try {
      const nextLayout = direction ? splitPane(layout, pane.id, direction, next.id) : updatePane(layout, pane.id, p => ({ ...p, tabs: [...p.tabs, next.id], active: next.id }));
      setLayout(nextLayout); setTabs(rows => [...rows, next]); setFocused(next.id);
    } catch (e) { showError(e); }
  }
  useEffect(() => {
    if (openIntent && openIntent.token !== lastIntent.current) { lastIntent.current = openIntent.token; addTab(undefined, openIntent.endpoint, openIntent.cwd); }
  }, [openIntent]);
  function focus(id: string, paneId?: string) {
    setFocused(id); setMetadata(rows => ({ ...rows, [id]: { ...rows[id], bell: false } }));
    if (paneId) setLayout(current => updatePane(current, paneId, p => ({ ...p, active: id })));
    handles.current.get(id)?.focus();
    const row = tabs.find(value => value.id === id), cwd = metadata[id]?.cwd;
    if (row && cwd) onDirectoryChange?.(row.endpoint, cwd);
  }
  function metadataEvent(row: Tab, event: TerminalMetadataEvent) {
    if (event.kind === "directory") { setMetadata(rows => ({ ...rows, [row.id]: { ...rows[row.id], cwd: event.path } })); if (row.id === focused) onDirectoryChange?.(row.endpoint, event.path); }
    else if (event.kind === "title") setMetadata(rows => ({ ...rows, [row.id]: { ...rows[row.id], title: event.title } }));
    else if (event.kind === "bell") {
      const now = Date.now(); if (now - (bellTimes.current.get(row.id) ?? 0) < 1000) return; bellTimes.current.set(row.id, now);
      setMetadata(rows => ({ ...rows, [row.id]: { ...rows[row.id], bell: true } }));
    } else if (event.kind === "integration") setMetadata(rows => ({ ...rows, [row.id]: { ...rows[row.id], integration: event.status } }));
    else if (event.kind === "commandStart") setMetadata(rows => ({ ...rows, [row.id]: { ...rows[row.id], command: event.command, exitCode: undefined } }));
    else if (event.kind === "commandEnd") {
      setMetadata(rows => ({ ...rows, [row.id]: { ...rows[row.id], command: event.command, exitCode: event.exitCode } }));
      setPreferences(current => current.historyEnabled ? { ...current, history: updateHistory(current.history, event, scopeOf(row.endpoint)) } : current);
    }
  }
  async function dispatch(input: InputDecision, keys = false) {
    const failures = await dispatchTerminalInput(input.targets.map(target => ({ id: target.tab.id, label: label(target.tab), handle: target.handle })), id => handles.current.get(id), input.text, keys, input.execute);
    if (failures.length) setError(failures.join("\n"));
  }
  function requestInput(id: string, text: string, source: "keys" | "paste" | "direct", execute = false) {
    const sourceTab = tabs.find(row => row.id === id); if (!sourceTab) return;
    const ids = source !== "direct" && broadcast.includes(id) ? broadcast : [id];
    const targets = ids.map(target => tabs.find(row => row.id === target)).filter((row): row is Tab => !!row).map(row => ({ tab: row, handle: handles.current.get(row.id) }));
    try {
      const paste = source === "paste" ? inspectPaste(text) : { text, confirm: false, reasons: [] };
      const input = { text: paste.text, targets, execute, reasons: paste.reasons };
      if (paste.confirm || execute) setDecision(input); else void dispatch(input, source !== "paste");
    } catch (e) { showError(e); }
  }
  function closeTab() {
    const next = removeTab(layout, tab.id); if (!next) return;
    setLayout(next); setTabs(rows => rows.filter(row => row.id !== tab.id)); setFocused(collectPanes(next)[0].active); setBroadcast(ids => ids.filter(id => id !== tab.id));
    setStatuses(rows => { const result = { ...rows }; delete result[tab.id]; return result; }); setMetadata(rows => { const result = { ...rows }; delete result[tab.id]; return result; }); bellTimes.current.delete(tab.id); setDialog(null);
  }
  async function applyLock() {
    if (!status?.locked && (!password || password !== confirmation)) { showError(t("terminalWorkbench.passwordMismatch")); return; }
    const targets = lockAll ? tabs : [tab]; const unlocking = !!status?.locked;
    const results = await Promise.allSettled(targets.map(async row => {
      const current = handles.current.get(row.id); if (!current) throw new Error(`${label(row)}: ${t("terminalWorkbench.unavailable")}`);
      if (unlocking) { if (statuses[row.id]?.locked) await current.unlock(password); }
      else if (!statuses[row.id]?.locked) await current.lock(password, hideOutput);
    }));
    setPassword(""); setConfirmation("");
    const failed = results.flatMap((result, i) => result.status === "rejected" ? [`${label(targets[i])}: ${String(result.reason)}`] : []);
    if (failed.length) setError(failed.join("\n")); else { setError(""); setDialog(null); }
  }
  function restoreLayout() {
    if (!saved || tabs.some(row => statuses[row.id]?.locked)) return;
    const map = new Map(saved.tabs.map(row => [row.id, crypto.randomUUID()]));
    const remap = (node: TerminalLayout): TerminalLayout => node.kind === "pane"
      ? { ...node, id: crypto.randomUUID(), tabs: node.tabs.map(id => map.get(id)!), active: map.get(node.active)! }
      : { ...node, id: crypto.randomUUID(), first: remap(node.first), second: remap(node.second) };
    setLayout(remap(saved.layout)); setTabs(saved.tabs.map(row => ({ ...row, id: map.get(row.id)! })));
    setFocused(map.get(saved.tabs[0].id)!); setSaved(null); setBroadcast([]);
    setStatuses({}); setMetadata({}); setDialog(null);
  }
  function exportRecording(log = false) {
    const data = handle?.recording(); if (!data) return;
    const name = `terminal-${new Date().toISOString().replace(/[:.]/g, "-")}`;
    if (log) { const text = parseCast(data).events.filter(e => e[1] === "o").map(e => e[2]).join("").replace(/\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07]*(?:\x07|\x1b\\))/g, ""); downloadArtifact(`${name}.log`, text, "text/plain;charset=utf-8"); }
    else downloadArtifact(`${name}.cast`, data, "application/x-asciicast");
  }
  return <div className="flex h-full min-h-0 flex-col bg-bg-base">
    {status?.zmodem && <div className="flex flex-wrap items-center gap-2 border-b border-border-theme px-3 py-1 text-xs"><strong>ZMODEM</strong><span>{status.zmodem.name ?? status.zmodem.role} {status.zmodem.bytes ?? 0} / {status.zmodem.size ?? "?"}</span>
      {status.zmodem.phase === "detected" && <Button size="sm" onClick={() => handle?.confirmTransfer()}>{t("terminalWorkbench.confirmTransfer")}</Button>}
      {status.zmodem.phase === "offer" && <><Button size="sm" onClick={() => void handle?.acceptTransfer().catch(showError)}>{t("terminalWorkbench.receive")}</Button><Button size="sm" variant="ghost" onClick={() => handle?.skipTransfer()}>{t("terminalWorkbench.skip")}</Button></>}
      {status.zmodem.role === "send" && status.zmodem.phase === "waiting" && <Button size="sm" onClick={() => fileInput.current?.click()}>{t("terminalWorkbench.chooseFiles")}</Button>}
      <Button size="sm" variant="outline" onClick={() => handle?.cancelTransfer()}>{t("terminalWorkbench.cancel")}</Button>
    </div>}
    {error && <div role="alert" className="flex shrink-0 items-start justify-between gap-2 whitespace-pre-wrap border-b border-border-theme bg-red-500/10 px-3 py-1 text-xs text-red-500"><span>{error}</span><Button size="sm" variant="ghost" onClick={() => setError("")}>×</Button></div>}
    <div ref={surface} className="relative min-h-0 flex-1 overflow-hidden">
      {panes.map((pane, index) => {
        const rect = positions.panes.get(pane.id)!;
        return <div key={pane.id} className="absolute z-10 flex h-7 items-center border-b border-border-theme bg-elevated-bg px-1" style={{ left: `${rect.x}%`, top: `${rect.y}%`, width: `${rect.w}%` }}
          onDragOver={e => { if (e.dataTransfer.types.includes(DRAG_TYPE)) e.preventDefault(); }}
          onDrop={e => { const id = e.dataTransfer.getData(DRAG_TYPE); if (tabs.some(row => row.id === id)) { e.preventDefault(); setLayout(current => moveTab(current, id, pane.id)); focus(id); } }}>
          <div className="flex h-full min-w-0 flex-1 items-center gap-1 overflow-x-auto [scrollbar-width:none]">
            {pane.tabs.map(id => {
              const row = tabs.find(value => value.id === id)!;
              const selected = pane.active === id;
              return <div key={id} className={`flex h-6 shrink-0 items-center rounded-full ${selected ? "bg-ui-tint text-text-base" : "text-text-secondary hover:bg-hover-bg"}`}>
                <Button size="sm" variant="ghost" aria-current={selected ? "page" : undefined} className="h-6 gap-1 rounded-full px-2 text-xs text-inherit hover:bg-transparent"
                  title={row.endpoint.kind === "ssh" ? label(row) : undefined}
                  draggable onDragStart={e => { e.dataTransfer.setData(DRAG_TYPE, id); e.dataTransfer.effectAllowed = "move"; }} onClick={() => focus(id, pane.id)}>
                  <span className="max-w-36 truncate">{tabTitle(row)}</span>
                  {metadata[id]?.bell && <Bell className="h-3 w-3" aria-label={t("terminalWorkbench.bell")} />}
                  {statuses[id]?.locked && <Lock className="h-3 w-3" aria-label={t("terminalWorkbench.locked")} />}
                  {statuses[id]?.recording && <span className="h-1.5 w-1.5 rounded-full bg-red-500" aria-label={t("terminalWorkbench.recording")} />}
                </Button>
                {tabs.length > 1 && <Button variant="ghost" size="icon" aria-label={t("terminalWorkbench.close")} className="mr-0.5 h-5 w-5 rounded-full" onClick={() => { focus(id, pane.id); setDialog("close"); }}><X className="h-3 w-3" /></Button>}
              </div>;
            })}
          </div>
          {index === 0 && <div className="flex shrink-0 items-center gap-0.5 pl-1">
            <Button size="icon" variant="ghost" className="h-6 w-6" disabled={tabs.length >= 24} onClick={() => addTab()} aria-label={t("terminalWorkbench.newTab")}><Plus className="h-3.5 w-3.5" /></Button>
            <DropdownMenu>
              <DropdownMenuTrigger asChild><Button size="icon" variant="ghost" className="relative h-6 w-6" aria-label={broadcast.length > 1 ? `${t("terminalWorkbench.more")} · ${t("terminalWorkbench.broadcast")}` : t("terminalWorkbench.more")}>
                <MoreHorizontal className="h-4 w-4" />
                {broadcast.length > 1 && <span className="absolute right-0.5 top-0.5 h-1.5 w-1.5 rounded-full bg-primary" aria-hidden="true" />}
              </Button></DropdownMenuTrigger>
              <DropdownMenuContent align="end" className="min-w-44">
                <DropdownMenuItem className="gap-2" onSelect={() => setDialog("layout")}><LayoutPanelLeft className="h-3.5 w-3.5" />{t("terminalWorkbench.layout")}</DropdownMenuItem>
                {tabs.some(row => row.endpoint.kind === "ssh") && <DropdownMenuItem className="gap-2" onSelect={() => setDialog("broadcast")}><Radio className="h-3.5 w-3.5" />{t("terminalWorkbench.broadcast")}{broadcast.length > 0 && <span className="ml-auto text-xs text-text-secondary">{broadcast.length}</span>}</DropdownMenuItem>}
                <DropdownMenuItem className="gap-2" onSelect={() => setDialog("history")}><History className="h-3.5 w-3.5" />{t("terminalWorkbench.history")}</DropdownMenuItem>
                <DropdownMenuItem className="gap-2" onSelect={() => setDialog("quick")}><RotateCcw className="h-3.5 w-3.5" />{t("terminalWorkbench.quick")}</DropdownMenuItem>
                <DropdownMenuItem className="gap-2" onSelect={() => setDialog("highlight")}><Settings2 className="h-3.5 w-3.5" />{t("terminalWorkbench.highlight")}</DropdownMenuItem>
                <DropdownMenuSeparator />
                <DropdownMenuItem className="gap-2" disabled={!isReady || status?.locked} onSelect={() => setDialog("integration")}><PanelLeft className="h-3.5 w-3.5" />{t("terminalWorkbench.integration")}</DropdownMenuItem>
                <DropdownMenuItem className="gap-2" onSelect={() => setDialog("record")}><CircleDot className={`h-3.5 w-3.5 ${status?.recording ? "text-red-500" : ""}`} />{t("terminalWorkbench.record")}</DropdownMenuItem>
                <DropdownMenuItem className="gap-2" disabled={!isReady} onSelect={() => setDialog("lock")}>{status?.locked ? <Unlock className="h-3.5 w-3.5" /> : <Lock className="h-3.5 w-3.5" />}{t(`terminalWorkbench.${status?.locked ? "unlock" : "lock"}`)}</DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
          </div>}
        </div>;
      })}
      {/* Stable sibling roots: splitting, dragging and resizing only change geometry. */}
      {tabs.map(row => { const pane = panes.find(p => p.tabs.includes(row.id))!, rect = positions.panes.get(pane.id)!; const visible = pane.active === row.id; return <div key={row.id} data-terminal-tab={row.id} className="absolute border border-border-theme" onFocusCapture={() => { if (focused !== row.id) focus(row.id); }} style={{ left: `${rect.x}%`, top: `calc(${rect.y}% + 28px)`, width: `${rect.w}%`, height: `calc(${rect.h}% - 28px)`, display: visible ? undefined : "none" }}>
        <TerminalPlugin highContrastText={highContrastText} mode={row.endpoint.kind === "ssh" ? "remote" : "local"} connectionId={row.endpoint.kind === "ssh" ? row.endpoint.connectionId : null} initialCwd={row.cwd} active={active && visible && focused === row.id} highlights={preferences.highlights} onControls={controls => { if (controls) handles.current.set(row.id, controls); else handles.current.delete(row.id); }} onStatus={value => setStatuses(current => ({ ...current, [row.id]: value }))} onMetadata={event => metadataEvent(row, event)} onUserInput={(text, source) => requestInput(row.id, text, source)} onUnlockRequest={() => { focus(row.id); setDialog("lock"); }} />
      </div>; })}
      {positions.splits.map(split => { const horizontal = split.axis === "horizontal", rect = split.rect; const style = horizontal ? { left: `calc(${rect.x + rect.w * split.ratio}% - 3px)`, top: `${rect.y}%`, width: 6, height: `${rect.h}%`, cursor: "col-resize" } : { left: `${rect.x}%`, top: `calc(${rect.y + rect.h * split.ratio}% - 3px)`, height: 6, width: `${rect.w}%`, cursor: "row-resize" }; return <div key={split.id} role="separator" tabIndex={0} aria-label={t("terminalWorkbench.resize")} aria-orientation={horizontal ? "vertical" : "horizontal"} aria-valuenow={Math.round(split.ratio * 100)} className="absolute z-20 hover:bg-primary/30 focus:bg-primary/30" style={style} onKeyDown={e => { if (["ArrowLeft", "ArrowUp", "ArrowRight", "ArrowDown"].includes(e.key)) { e.preventDefault(); setLayout(current => setSplitRatio(current, split.id, split.ratio + (["ArrowLeft", "ArrowUp"].includes(e.key) ? -.05 : .05))); } }} onPointerDown={e => { e.preventDefault(); e.currentTarget.setPointerCapture(e.pointerId); }} onPointerMove={e => { if (!(e.buttons & 1) || !surface.current) return; const box = surface.current.getBoundingClientRect(); const percent = horizontal ? (e.clientX - box.left) / box.width * 100 : (e.clientY - box.top) / box.height * 100; setLayout(current => setSplitRatio(current, split.id, (percent - (horizontal ? rect.x : rect.y)) / (horizontal ? rect.w : rect.h))); }} />; })}
    </div>
    <input className="hidden" ref={fileInput} type="file" multiple onChange={e => { const files = Array.from(e.target.files ?? []); e.target.value = ""; if (files.length) void handle?.sendFiles(files).catch(showError); }} />
    <input className="hidden" ref={castInput} type="file" accept=".cast,.jsonl" onChange={e => { const file = e.target.files?.[0]; e.target.value = ""; if (!file) return; if (file.size > 16 * 1024 * 1024) { showError(t("terminalWorkbench.recordLimit")); return; } void file.text().then(text => { const recording = parseCast(text); setDialog(null); setCast(recording); }).catch(showError); }} />
    <Dialog open={dialog !== null} onOpenChange={value => { if (!value) { setDialog(null); setPassword(""); setConfirmation(""); } }}><DialogContent className={(dialog === "broadcast" || dialog === "layout") ? "max-w-sm" : dialog === "record" ? "max-w-md" : "max-w-xl"} aria-labelledby={toolDialogTitle}>
      <DialogHeader className="items-center py-3"><DialogTitle id={toolDialogTitle} className="text-base">{t(`terminalWorkbench.${dialog === "lock" && status?.locked ? "unlock" : dialog ?? "terminal"}`)}</DialogTitle>{dialog !== "close" && <DialogCloseIcon aria-label={t("remote.tabClose")}><X className="h-4 w-4" /></DialogCloseIcon>}</DialogHeader>
      {(dialog === "history" || dialog === "quick" || dialog === "highlight") && <GlobalModalBody className="min-h-0 overflow-y-auto py-0 pb-5"><TerminalPreferencesPanel mode={dialog} scope={scopeOf(tab.endpoint)} preferences={preferences} change={(value: TerminalPreferences) => setPreferences(value)} send={(command, execute) => { setDialog(null); requestInput(tab.id, command, "paste", execute); }} /></GlobalModalBody>}
      {dialog === "layout" && <>
        <GlobalModalBody className="grid grid-cols-2 gap-2 py-0 pb-4">
          {(["left", "right", "top", "bottom"] as const).map(direction => {
            const Icon = SPLIT_ICONS[direction];
            return <Button key={direction} size="sm" variant="outline" disabled={panes.length >= 8 || tabs.length >= 24} onClick={() => { addTab(direction, tab.endpoint, metadata[tab.id]?.cwd); setDialog(null); }}><Icon className="h-3.5 w-3.5" />{t(`terminalWorkbench.split.${direction}`)}</Button>;
          })}
        </GlobalModalBody>
        {saved && <DialogFooter className="pt-0"><Button variant="ghost" size="sm" disabled={tabs.some(row => statuses[row.id]?.locked)} onClick={() => setDialog("restoreLayout")}>{t("terminalWorkbench.restoreLayout")}</Button></DialogFooter>}
      </>}
      {dialog === "broadcast" && <>
        <GlobalModalBody className="space-y-2 py-0 pb-3">
          <DialogDescription className="mt-0">{t("terminalWorkbench.broadcastHint")}</DialogDescription>
          <div className="max-h-52 space-y-1 overflow-y-auto">
            {tabs.filter(row => row.endpoint.kind === "ssh").map((row, index) => (
              <label key={row.id} className="flex min-h-8 items-center gap-2 rounded-md px-2 text-sm text-text-base hover:bg-hover-bg">
                <Checkbox checked={broadcast.includes(row.id)} disabled={statuses[row.id]?.locked || statuses[row.id]?.state !== "running"} onCheckedChange={checked => setBroadcast(ids => checked === true ? [...new Set([...ids, row.id])] : ids.filter(id => id !== row.id))} />
                <span className="min-w-0 break-words">{index + 1}. {label(row)}</span>
              </label>
            ))}
          </div>
        </GlobalModalBody>
        {broadcast.length > 0 && <DialogFooter className="pt-0"><Button size="sm" variant="ghost" onClick={() => { setBroadcast([]); setDialog(null); }}>{t("terminalWorkbench.stopBroadcast")}</Button></DialogFooter>}
      </>}
      {dialog === "lock" && <><GlobalModalBody className="space-y-3 py-0"><Input type="password" autoComplete="off" maxLength={1024} value={password} onChange={e => setPassword(e.target.value)} placeholder={t("terminalWorkbench.password")} />{!status?.locked && <Input type="password" autoComplete="off" maxLength={1024} value={confirmation} onChange={e => setConfirmation(e.target.value)} placeholder={t("terminalWorkbench.confirmPassword")} />}<label className="flex items-center gap-2 text-sm"><Checkbox checked={lockAll} onCheckedChange={v => setLockAll(v === true)} />{t("terminalWorkbench.lockAll")}</label>{!status?.locked && <label className="flex items-center gap-2 text-sm"><Checkbox checked={hideOutput} onCheckedChange={v => setHideOutput(v === true)} />{t("terminalWorkbench.hideOutput")}</label>}</GlobalModalBody><DialogFooter><Button className={DIALOG_PRIMARY_CLASS} onClick={() => void applyLock()} disabled={!password}>{t(`terminalWorkbench.${status?.locked ? "unlock" : "lock"}`)}</Button></DialogFooter></>}
      {dialog === "integration" && <><GlobalModalBody className="space-y-3 py-0"><DialogDescription>{t("terminalWorkbench.integrationHint")}</DialogDescription><Select value={shell} onValueChange={value => setShell(value as IntegrationShell)}><SelectTrigger><SelectValue /></SelectTrigger><SelectContent>{["bash", "zsh", "powershell"].map(value => <SelectItem key={value} value={value}>{value}</SelectItem>)}</SelectContent></Select></GlobalModalBody><DialogFooter><Button className={DIALOG_PRIMARY_CLASS} onClick={() => { setDialog(null); void handle?.integrate(shell).catch(showError); }}>{t("terminalWorkbench.enableIntegration")}</Button></DialogFooter></>}
      {dialog === "record" && <>
        <GlobalModalBody className="space-y-2 py-0">
          <DialogDescription>{t(`terminalWorkbench.${status?.recording ? "recording" : "recordHint"}`)}</DialogDescription>
          {status?.hasRecording && <div className="flex flex-wrap gap-1">
            <Button size="sm" variant="ghost" onClick={() => exportRecording()}>{t("terminalWorkbench.exportCast")}</Button>
            <Button size="sm" variant="ghost" onClick={() => exportRecording(true)}>{t("terminalWorkbench.exportLog")}</Button>
            {!status.recording && <Button size="sm" variant="ghost" onClick={() => handle?.discardRecording()}>{t("terminalWorkbench.discardRecording")}</Button>}
          </div>}
        </GlobalModalBody>
        <DialogFooter>
          <Button size="sm" variant="ghost" onClick={() => castInput.current?.click()}>{t("terminalWorkbench.replay")}</Button>
          <Button className={DIALOG_PRIMARY_CLASS} size="sm" disabled={!isReady || status?.locked} onClick={() => { try { handle?.record(!status?.recording); } catch (e) { showError(e); } }}>{t(`terminalWorkbench.${status?.recording ? "stopRecording" : "startRecording"}`)}</Button>
        </DialogFooter>
      </>}
      {dialog === "restoreLayout" && <><GlobalModalBody className="py-0"><DialogDescription>{t("terminalWorkbench.restoreHint")}</DialogDescription></GlobalModalBody><DialogFooter><Button className={DIALOG_PRIMARY_CLASS} onClick={restoreLayout}>{t("terminalWorkbench.confirm")}</Button></DialogFooter></>}
      {dialog === "close" && <><GlobalModalBody className="py-0"><DialogDescription>{t("terminalWorkbench.closeHint")}</DialogDescription></GlobalModalBody><DialogFooter><Button variant="outline" onClick={() => setDialog(null)}>{t("terminalWorkbench.cancel")}</Button><Button variant="destructive" onClick={closeTab}>{t("terminalWorkbench.close")}</Button></DialogFooter></>}
    </DialogContent></Dialog>
    <Dialog open={!!decision} onOpenChange={value => { if (!value) setDecision(null); }}><DialogContent><DialogHeader><DialogTitle>{t("terminalWorkbench.confirmPaste")}</DialogTitle><DialogDescription>{t("terminalWorkbench.pasteHint")}</DialogDescription></DialogHeader><div className="max-h-28 overflow-auto text-xs">{decision?.targets.map(target => <p key={target.tab.id}>{label(target.tab)}</p>)}</div><pre className="max-h-48 overflow-auto whitespace-pre-wrap break-all rounded bg-ui-tint p-3 text-xs">{decision?.text.slice(0, 4096)}</pre>{decision?.reasons.map(reason => <p key={reason} className="text-xs text-amber-600">{t(`terminalWorkbench.pasteReasons.${reason}`)}</p>)}{decision?.execute && <p className="text-sm text-amber-600">{t("terminalWorkbench.willExecute")}</p>}<DialogFooter><Button variant="outline" onClick={() => setDecision(null)}>{t("terminalWorkbench.cancel")}</Button><Button className={DIALOG_PRIMARY_CLASS} onClick={() => { const input = decision; setDecision(null); if (input) void dispatch(input); }}>{t("terminalWorkbench.confirm")}</Button></DialogFooter></DialogContent></Dialog>
    <Dialog open={!!cast} onOpenChange={value => { if (!value) setCast(null); }}><DialogContent className="max-w-5xl"><DialogHeader><DialogTitle>{t("terminalWorkbench.replay")}</DialogTitle></DialogHeader>{cast && <TerminalPlayback cast={cast} highContrastText={highContrastText} />}</DialogContent></Dialog>
  </div>;
}
