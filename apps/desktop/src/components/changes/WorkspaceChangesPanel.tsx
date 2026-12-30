import { memo, useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronRight, ChevronsDownUp, Copy, Ellipsis, ExternalLink, FileCode2, History, RefreshCw } from "lucide-react";
import { gitDiff, workspaceChangeDiff } from "../../api";
import { useGitStatus } from "../../hooks/useGitStatus";
import type { WorkspaceChangeDiff, WorkspaceChangeFile, WorkspaceChangeTurn } from "../../types";
import { Button } from "../shadcn/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "../shadcn/dropdown-menu";
import { HoverInfo } from "../ui/HoverInfo";
import { message } from "../message";
import { ChangeDiffView } from "./ChangeDiffView";
import { cachedTurns, loadChangeTurns } from "./changeQueries";
import "./workspace-changes.css";

type ViewState = { scope: string; expanded: string[]; wrap: boolean };
type FileEntry = WorkspaceChangeFile & { oldPath?: string | null };
type Props = {
  sessionId?: string | null;
  projectPath?: string | null;
  revision?: string;
  runActive?: boolean;
  active?: boolean;
  remote?: boolean;
  onOpenFile?: (path: string) => void;
  target?: { runId: string; request: number };
};
function readView(key: string): ViewState {
  try {
    const saved = JSON.parse(localStorage.getItem(key) ?? "null");
    if (typeof saved?.scope === "string" && Array.isArray(saved.expanded)) {
      return { scope: saved.scope, expanded: saved.expanded.filter((p: unknown) => typeof p === "string").slice(0, 256), wrap: saved.wrap === true };
    }
  } catch { /* Optional view preference; actual changes live in checkpoints. */ }
  return { scope: "latest", expanded: [], wrap: false };
}
const scopeDate = (turn: WorkspaceChangeTurn) => new Date(turn.created_at).toLocaleString(undefined, {
  month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit", second: "2-digit",
});

export const WorkspaceChangesPanel = memo(function WorkspaceChangesPanel({ sessionId, projectPath, revision = "", runActive = false, active = true, remote = false, onOpenFile, target }: Props) {
  const { t } = useTranslation();
  const viewKey = `deepagent:changes-view:${sessionId ?? "new"}:${projectPath ?? ""}`;
  const [view, setView] = useState(() => readView(viewKey));
  const [turns, setTurns] = useState(() => sessionId ? cachedTurns(sessionId) : []);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [refresh, setRefresh] = useState(0);
  const [limit, setLimit] = useState(100);
  useEffect(() => {
    if (target) { setView(v => ({ ...v, scope: target.runId ? `run:${target.runId}` : "latest", expanded: [] })); setLimit(100); }
  }, [target]);
  const git = useGitStatus(remote ? null : projectPath, undefined, { automatic: false, cacheScope: sessionId ? `chat:${sessionId}` : null });

  useEffect(() => {
    try { localStorage.setItem(viewKey, JSON.stringify(view)); } catch { /* View preferences are best effort. */ }
  }, [viewKey, view]);
  useEffect(() => {
    if (!active || remote || !sessionId) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      setLoading(true); setError(null);
      void loadChangeTurns(sessionId, `${revision}:${refresh}`).then(next => {
        if (!cancelled) setTurns(next);
      }).catch(err => { if (!cancelled) setError(String(err)); })
        .finally(() => { if (!cancelled) setLoading(false); });
    }, 150);
    return () => { cancelled = true; window.clearTimeout(timer); };
  }, [active, remote, sessionId, revision, refresh]);
  const refreshWorkspace = git.refreshChanges;
  const liveCurrent = runActive && view.scope === "latest";
  useEffect(() => {
    if (active && !remote && (view.scope === "workspace" || liveCurrent)) void refreshWorkspace();
  }, [active, liveCurrent, remote, refreshWorkspace, revision, view.scope]);
  const selected = view.scope === "latest" ? turns[0] : turns.find(t =>
    view.scope.startsWith("run:") ? t.run_id === view.scope.slice(4) : t.checkpoint_id === view.scope);
  const isWorkspace = view.scope === "workspace" || liveCurrent;
  const root = isWorkspace ? git.changes?.repo_root ?? projectPath : selected?.workspace_root;
  const files = useMemo<FileEntry[]>(() => {
    const list: FileEntry[] = isWorkspace ? (git.changes?.files ?? []).map(f => ({
      path: f.path, oldPath: f.old_path, kind: f.status.includes("D") ? "deleted" as const : "modified" as const,
      additions: f.line_stats_available ? f.additions : null, deletions: f.line_stats_available ? f.deletions : null,
      revision: String(git.cachedAt), truncated: false, unavailable_reason: null,
    })) : selected?.files ?? [];
    return [...list].sort((a, b) => a.path.localeCompare(b.path));
  }, [isWorkspace, selected, git.changes, git.cachedAt]);
  const additions = files.reduce((n, f) => n + (f.additions ?? 0), 0);
  const deletions = files.reduce((n, f) => n + (f.deletions ?? 0), 0);
  const knownStats = files.some(f => f.additions !== null);
  const scopeLabel = liveCurrent ? t("changes.currentTurn") : isWorkspace ? t("changes.workspace") : view.scope === "latest" ? selected?.running ? t("changes.currentTurn") : t("changes.previousTurn") : selected ? scopeDate(selected) : t("changes.history");
  const expanded = new Set(view.expanded);
  const changeScope = (scope: string) => { setView(v => ({ ...v, scope, expanded: [] })); setLimit(100); };
  const toggleFile = (path: string) => setView(v => ({ ...v, expanded: v.expanded.includes(path)
    ? v.expanded.filter(p => p !== path) : [...v.expanded, path] }));
  const refreshAll = () => { setRefresh(v => v + 1); if (isWorkspace) void refreshWorkspace(); };
  const openFile = useCallback((file: FileEntry) => {
    if (root && file.kind !== "deleted") onOpenFile?.(`${root.replace(/[\\/]+$/, "")}/${file.path}`);
  }, [root, onOpenFile]);
  const copy = async (text: string) => {
    try { await navigator.clipboard.writeText(text); message.success(t("changes.copied")); }
    catch (err) { message.error(t("changes.copyFailed", { error: String(err) })); }
  };
  const visibleError = isWorkspace ? git.error : error;
  const busy = isWorkspace ? git.loading : loading;
  if (remote) return <div className="p-4 text-xs text-text-secondary">{t("changes.localOnly")}</div>;
  return <div className="workspace-changes" data-workspace-changes>
    <div className="flex h-12 shrink-0 items-center gap-1.5 px-4">
      <DropdownMenu modal={false}>
        <DropdownMenuTrigger asChild><Button variant="ghost" size="sm" className="h-8 min-w-0 shrink gap-1.5 rounded-[10px] bg-ui-tint px-2.5 text-[13px]" aria-label={t("changes.selectScope")}>
          <History size={16} className="shrink-0 text-text-secondary" /><span className="truncate">{scopeLabel}</span><ChevronDown size={14} className="shrink-0" />
        </Button></DropdownMenuTrigger>
        <DropdownMenuContent reveal="liquid" align="start" className="max-h-[min(420px,70vh)] overflow-y-auto">
          <DropdownMenuItem onSelect={() => changeScope("latest")}>{turns[0]?.running ? t("changes.currentTurn") : t("changes.previousTurn")}</DropdownMenuItem>
          {turns.slice(1).map(turn => <DropdownMenuItem key={turn.checkpoint_id} onSelect={() => changeScope(turn.checkpoint_id)}>{scopeDate(turn)}</DropdownMenuItem>)}
          <DropdownMenuSeparator /><DropdownMenuItem onSelect={() => changeScope("workspace")}>{t("changes.workspace")}</DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      <div className="flex-1" />
      <HoverInfo content={t("changes.collapseAll")}><Button variant="ghost" size="icon" className="size-[30px] rounded-lg" aria-label={t("changes.collapseAll")} onClick={() => setView(v => ({ ...v, expanded: [] }))}><ChevronsDownUp size={16} /></Button></HoverInfo>
      <HoverInfo content={t("changes.refresh")}><Button variant="ghost" size="icon" className="size-[30px] rounded-lg" aria-label={t("changes.refresh")} disabled={busy} onClick={refreshAll}><RefreshCw size={16} className={busy ? "animate-spin" : ""} /></Button></HoverInfo>
      <DropdownMenu modal={false}><DropdownMenuTrigger asChild><Button variant="ghost" size="icon" className="size-[30px] rounded-lg" aria-label={t("changes.options")}><Ellipsis size={16} /></Button></DropdownMenuTrigger>
        <DropdownMenuContent reveal="liquid" align="end"><DropdownMenuItem onSelect={() => setView(v => ({ ...v, expanded: files.slice(0, 100).map(f => f.path) }))}>{t("changes.expandFiles", { count: Math.min(files.length, 100) })}</DropdownMenuItem>
          <DropdownMenuItem onSelect={() => setView(v => ({ ...v, wrap: !v.wrap }))}>{view.wrap ? t("changes.disableWrap") : t("changes.enableWrap")}</DropdownMenuItem>
          <DropdownMenuItem onSelect={() => { void copy(files.map(f => `${f.path} ${f.additions === null ? t("changes.untrackedStats") : `+${f.additions} -${f.deletions}`}`).join("\n")); }}>{t("changes.copySummary")}</DropdownMenuItem>
        </DropdownMenuContent></DropdownMenu>
    </div>
    <div className="changes-file-list" tabIndex={0} role="region" aria-label={t("changes.fileList")} aria-busy={busy}>
      {files.length > 0 && (
        <div className="mb-3 flex min-h-7 items-center gap-2.5 text-sm font-medium">
          <span>{t("changes.fileCount", { count: files.length })}</span>
          {knownStats && <span className="changes-stats">
            <span className="changes-added theme-diff-added">+{additions}</span>
            <span className="changes-removed theme-diff-removed">−{deletions}</span>
          </span>}
        </div>
      )}
      {visibleError && <div className="px-4 py-3 text-xs text-red-600" role="alert">{visibleError}<Button variant="ghost" size="sm" onClick={refreshAll}>{t("changes.retry")}</Button></div>}
      {!isWorkspace && selected && !selected.available && <div className="p-4 text-xs text-text-secondary">{t("changes.noSnapshot")}</div>}
      {!visibleError && !busy && !files.length && (!selected || selected.available || isWorkspace) && <div className="p-4 text-xs text-text-secondary">{isWorkspace ? git.changes?.is_repo ? (liveCurrent ? t("changes.noCurrentChanges") : t("changes.noChanges")) : t("changes.notGitRepo") : t("changes.noRecordedChanges")}</div>}
      {files.slice(0, limit).map(file => <ChangeFile key={`${isWorkspace ? "workspace" : selected?.checkpoint_id}:${file.path}`}
        file={file} open={expanded.has(file.path)} onToggle={() => toggleFile(file.path)} onOpen={() => openFile(file)}
        onCopy={() => { void copy(file.path); }} wrap={view.wrap} sessionId={sessionId ?? ""}
        checkpointId={isWorkspace ? null : selected?.checkpoint_id ?? null} projectPath={root ?? projectPath ?? ""}
        refreshRevision={`${isWorkspace ? git.cachedAt : file.revision}:${refresh}`} />)}
      {files.length > limit && <Button variant="ghost" size="sm" className="w-full" onClick={() => setLimit(v => v + 100)}>{t("changes.showMoreFiles", { count: files.length - limit })}</Button>}
    </div>
  </div>;
});

function ChangeFile({ file, open, onToggle, onOpen, onCopy, wrap, sessionId, checkpointId, projectPath, refreshRevision }: {
  file: FileEntry; open: boolean; onToggle: () => void; onOpen: () => void; onCopy: () => void; wrap: boolean;
  sessionId: string; checkpointId: string | null; projectPath: string; refreshRevision: string;
}) {
  const { t } = useTranslation();
  const name = file.path.split(/[\\/]/).pop() ?? file.path;
  const directory = file.path.slice(0, -name.length);
  const load = useCallback(async (): Promise<WorkspaceChangeDiff> => {
    if (checkpointId) return workspaceChangeDiff(sessionId, checkpointId, file.path);
    const diff = await gitDiff(projectPath, file.path, false, true);
    return { version: 1, text: diff.text, truncated: diff.truncated, unavailable_reason: null };
  }, [sessionId, checkpointId, projectPath, file.path]);
  const cacheKey = JSON.stringify([sessionId, checkpointId, projectPath, file.path, refreshRevision]);
  return <section className="changes-file" data-expanded={open}>
    <div className="changes-file-header">
      <HoverInfo content={file.oldPath ? `${file.oldPath} → ${file.path}` : file.path}><Button variant="ghost" className="changes-file-toggle" onClick={onToggle} aria-expanded={open}>
        {open ? <ChevronDown size={16} className="shrink-0 text-text-secondary" /> : <ChevronRight size={16} className="shrink-0 text-text-secondary" />}
        <FileCode2 size={16} className="shrink-0 text-text-secondary" />
        <span className="changes-file-path"><span className="changes-directory"><bdi dir="ltr">{directory}</bdi></span><span className="changes-basename">{name}</span></span>
      </Button></HoverInfo>
      <span className="changes-stats">{file.additions === null ? <span className="text-text-secondary">{t("changes.untrackedStats")}</span> : <><span className="changes-added theme-diff-added">+{file.additions}</span><span className="changes-removed theme-diff-removed">−{file.deletions}</span></>}</span>
      <div className="changes-file-actions">
        <Button variant="ghost" size="icon" aria-label={t("changes.openNamed", { name })} onClick={onOpen} disabled={file.kind === "deleted"}><ExternalLink size={16} /></Button>
        <DropdownMenu modal={false}><DropdownMenuTrigger asChild><Button variant="ghost" size="icon" aria-label={t("changes.moreNamed", { name })}><Ellipsis size={16} /></Button></DropdownMenuTrigger>
          <DropdownMenuContent align="end"><DropdownMenuItem onSelect={onOpen} disabled={file.kind === "deleted"}><ExternalLink size={16} className="mr-2" />{t("changes.openFile")}</DropdownMenuItem>
            <DropdownMenuItem onSelect={onCopy}><Copy size={16} className="mr-2" />{t("changes.copyPath")}</DropdownMenuItem>
            <DropdownMenuItem onSelect={onToggle}>{open ? t("changes.collapseDiff") : t("changes.expandDiff")}</DropdownMenuItem>
          </DropdownMenuContent></DropdownMenu>
      </div>
    </div>
    {open && <ChangeDiffView key={cacheKey} cacheKey={cacheKey} load={load} wrap={wrap} />}
  </section>;
}
