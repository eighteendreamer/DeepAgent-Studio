import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { HoverInfo } from "../ui/HoverInfo";
import { useCallback, useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { Box, ChevronRight, Code2, FileText, Maximize, Network, RotateCw, Search, ZoomIn, ZoomOut } from "lucide-react";
import { Button } from "../shadcn/button";
import { mixHex } from "../../theme/colorUtils";
import {
  projectMapGraph,
  projectMapNeighbors,
  projectMapOverview,
  projectMapRefreshDeep,
  projectMapSearch,
} from "../../api";
import type {
  ProjectMapHit,
  ProjectMapGraph,
  ProjectMapNeighbors,
  ProjectMapOverview,
  ProjectMapStatus,
} from "../../types";
import { layoutForceAtlas2 } from "./forceAtlas2Layout";
import {
  ProjectMapDebugToggle,
  ProjectMapDebugView,
  readProjectMapDebugButtonVisible,
  readProjectMapDebugEnabled,
  writeProjectMapDebugEnabled,
} from "./ProjectMapDebugView";

interface Props {
  projectPath?: string | null;
  onStatusChange?: (status: ProjectMapStatus) => void;
}

function formatTime(ms: number | null, t: TFunction, language: string): string {
  if (!ms) return t("projectMap.never");
  const diff = Date.now() - ms;
  const minutes = Math.floor(diff / 60000);
  if (minutes < 1) return t("projectMap.justNow");
  const relative = new Intl.RelativeTimeFormat(language);
  if (minutes < 60) return relative.format(-minutes, "minute");
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return relative.format(-hours, "hour");
  return new Date(ms).toLocaleString(language);
}

function statusClass(status: string): string {
  if (status === "ready") return "bg-green-500";
  if (status === "updating") return "bg-blue-500 animate-pulse";
  if (status === "stale") return "bg-amber-500";
  if (status === "failed") return "bg-red-500";
  return "bg-gray-400";
}

function statusLabel(status: string, t: TFunction): string {
  switch (status) {
    case "missing": return t("projectMap.missing");
    case "ready": return t("projectMap.ready");
    case "stale": return t("projectMap.stale");
    case "updating": return t("projectMap.updating");
    case "failed": return t("projectMap.failed");
    default: return status;
  }
}

async function loadProjectGraph(status: string, projectPath?: string | null) {
  if (status === "missing" || status === "failed") return null;
  return projectMapGraph(0, projectPath).catch(() => null);
}

function complexityClass(complexity: string): string {
  if (complexity === "complex") return "text-red-700 dark:text-red-300 bg-red-500/10 border-red-500/25";
  if (complexity === "moderate") return "text-amber-700 dark:text-amber-300 bg-amber-500/10 border-amber-500/25";
  return "text-text-secondary bg-sidebar-bg border-border-theme";
}

type PanelMode = "graph" | "list";

const MIN_GRAPH_ZOOM = 0.05;
const MAX_GRAPH_ZOOM = 3;
const GRAPH_ZOOM_STEP = 1.25;

type ProjectMapPanelCache = {
  version: 2;
  projectPath: string | null;
  cachedAt: number;
  overview: ProjectMapOverview;
  graph: ProjectMapGraph | null;
};

const PROJECT_MAP_PANEL_CACHE_PREFIX = "deepagent:project-map-panel:";

function projectMapCacheKey(projectPath?: string | null): string {
  return `${PROJECT_MAP_PANEL_CACHE_PREFIX}${encodeURIComponent(projectPath?.trim() || "__default__")}`;
}

function readProjectMapPanelCache(projectPath?: string | null): ProjectMapPanelCache | null {
  if (typeof window === "undefined") return null;
  try {
    const raw = window.localStorage.getItem(projectMapCacheKey(projectPath));
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<ProjectMapPanelCache>;
    if (parsed.version !== 2 || !parsed.overview) return null;
    return parsed as ProjectMapPanelCache;
  } catch {
    return null;
  }
}

function writeProjectMapPanelCache(
  projectPath: string | null | undefined,
  overview: ProjectMapOverview,
  graph: ProjectMapGraph | null,
) {
  if (typeof window === "undefined") return;
  try {
    const cache: ProjectMapPanelCache = {
      version: 2,
      projectPath: projectPath ?? null,
      cachedAt: Date.now(),
      overview,
      graph,
    };
    window.localStorage.setItem(projectMapCacheKey(projectPath), JSON.stringify(cache));
  } catch {
    // Best-effort cache only; quota/private-mode failures should not block the panel.
  }
}

export function ProjectMapStatusBadge({
  status,
  onClick,
}: {
  status: ProjectMapStatus | null;
  onClick?: () => void;
}) {
  const { t } = useTranslation();
  const label = status
    ? t("projectMap.summary", { status: statusLabel(status.status, t), nodes: status.nodes, edges: status.edges })
    : t("projectMap.loadingMap");
  return (
    <HoverInfo content={label}><button
      type="button"
      className="w-7 h-7 rounded-md flex items-center justify-center hover:bg-hover-bg transition-colors"

      onClick={onClick}
    >
      <span className={`w-2.5 h-2.5 rounded-full ${statusClass(status?.status ?? "loading")}`} />
    </button></HoverInfo>
  );
}

export function ProjectMapPanel({ projectPath, onStatusChange }: Props) {
  const { t, i18n } = useTranslation();
  const [overview, setOverview] = useState<ProjectMapOverview | null>(null);
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<ProjectMapHit[]>([]);
  const [selected, setSelected] = useState<ProjectMapHit | null>(null);
  const [neighbors, setNeighbors] = useState<ProjectMapNeighbors | null>(null);
  const [graph, setGraph] = useState<ProjectMapGraph | null>(null);
  const [mode, setMode] = useState<PanelMode>("graph");
  const [loading, setLoading] = useState(true);
  const [loadFailed, setLoadFailed] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [debugEnabled, setDebugEnabled] = useState(() => readProjectMapDebugEnabled());
  const [debugButtonVisible, setDebugButtonVisible] = useState(() => readProjectMapDebugButtonVisible());

  const updateDebugEnabled = (enabled: boolean) => {
    setDebugEnabled(enabled);
    writeProjectMapDebugEnabled(enabled);
  };
  const stats = overview?.status;
  const status = loadFailed ? "failed" : stats?.status ?? "missing";

  useEffect(() => {
    let cancelled = false;

    setSelected(null);
    setNeighbors(null);
    setLoadFailed(false);

    const cached = readProjectMapPanelCache(projectPath);
    if (cached) {
      setOverview(cached.overview);
      setGraph(cached.graph);
      setHits(cached.overview.complex_nodes);
      onStatusChange?.(cached.overview.status);
      setLoading(false);
      return () => {
        cancelled = true;
      };
    }

    const load = async () => {
      setLoading(true);
      try {
        const next = await projectMapOverview(projectPath);
        if (cancelled) return;
        setOverview(next);
        onStatusChange?.(next.status);
        setHits(next.complex_nodes);

        const graphNext = await loadProjectGraph(next.status.status, projectPath);
        if (cancelled) return;
        setGraph(graphNext);
        writeProjectMapPanelCache(projectPath, next, graphNext);
      } catch (err) {
        if (cancelled) return;
        console.error("Project map overview failed:", err);
        setOverview(null);
        setGraph(null);
        setLoadFailed(true);
      } finally {
        if (!cancelled) setLoading(false);
      }
    };

    void load();
    return () => {
      cancelled = true;
    };
  }, [onStatusChange, projectPath]);

  useEffect(() => {
    const onDebugChanged = (event: Event) => {
      setDebugEnabled(Boolean((event as CustomEvent<boolean>).detail));
    };
    const onDebugButtonVisibleChanged = (event: Event) => {
      setDebugButtonVisible(Boolean((event as CustomEvent<boolean>).detail));
    };
    window.addEventListener("deepagent:project-map-debug-changed", onDebugChanged);
    window.addEventListener("deepagent:project-map-debug-button-visible-changed", onDebugButtonVisibleChanged);
    return () => {
      window.removeEventListener("deepagent:project-map-debug-changed", onDebugChanged);
      window.removeEventListener("deepagent:project-map-debug-button-visible-changed", onDebugButtonVisibleChanged);
    };
  }, []);

  useEffect(() => {
    const q = query.trim();
    if (!q) {
      setHits(overview?.complex_nodes ?? []);
      return;
    }
    let cancelled = false;
    const handle = window.setTimeout(() => {
      projectMapSearch(q, 30, projectPath).then((items) => {
        if (!cancelled) setHits(items);
      });
    }, 180);
    return () => {
      cancelled = true;
      window.clearTimeout(handle);
    };
  }, [overview?.complex_nodes, projectPath, query]);

  useEffect(() => {
    if (!selected) {
      setNeighbors(null);
      return;
    }
    let cancelled = false;
    projectMapNeighbors(selected.node_id, projectPath).then((next) => {
      if (!cancelled) setNeighbors(next);
    });
    return () => {
      cancelled = true;
    };
  }, [projectPath, selected]);

  const relationCount = useMemo(() => {
    if (!neighbors) return 0;
    return (
      neighbors.imports.length +
      neighbors.imported_by.length +
      neighbors.calls.length +
      neighbors.called_by.length +
      neighbors.related.length
    );
  }, [neighbors]);
  const hasComplexNodes = useMemo(
    () => (overview?.complex_nodes ?? []).some(
      (node) => node.complexity === "complex" || node.complexity === "moderate"
    ),
    [overview?.complex_nodes]
  );
  const listTitle = query.trim() ? t("projectMap.results") : hasComplexNodes ? t("projectMap.complexModules") : t("projectMap.nodeList");
  const showDebugPanel = debugButtonVisible && debugEnabled;

  const handleRefresh = async () => {
    setRefreshing(true);
    try {
      await projectMapRefreshDeep(projectPath);
      const next = await projectMapOverview(projectPath);
      const graphNext = await loadProjectGraph(next.status.status, projectPath);
      setLoadFailed(false);
      setOverview(next);
      setGraph(graphNext);
      writeProjectMapPanelCache(projectPath, next, graphNext);
      onStatusChange?.(next.status);
      setHits(next.complex_nodes);
      setSelected(null);
    } catch (err) {
      console.error('Project map refresh failed:', err);
      if (status === "missing") setLoadFailed(true);
    } finally {
      setRefreshing(false);
    }
  };

  return (
    <div data-app-surface="workspace" className="h-full min-h-0 flex flex-col bg-bg-base text-text-base">
      <div data-app-surface="caption" className="px-4 py-3 flex-shrink-0 [&_svg]:size-4 [&_svg]:stroke-[1.8]">
        <div className="flex flex-wrap items-center gap-2">
          <div className="flex shrink-0 items-center whitespace-nowrap">
            <Network className="mr-2 h-4 w-4 text-text-secondary" aria-hidden="true" />
            <div className="text-[15px] font-medium text-text-base">{t("chatView.tools.project_map")}</div>

            {status !== "missing" && status !== "failed" && !showDebugPanel && (
              <div className="ml-3 inline-flex h-7 shrink-0 rounded-lg border border-border-theme bg-sidebar-bg p-0.5 text-[12px]">
                <button
                  type="button"
                  className={`px-2.5 rounded-md transition-colors ${mode === "graph" ? "bg-elevated-bg text-text-base shadow-sm" : "text-text-secondary hover:text-text-base"}`}
                  onClick={() => setMode("graph")}
                >
                  {t("projectMap.graph")}
                </button>
                <button
                  type="button"
                  className={`px-2.5 rounded-md transition-colors ${mode === "list" ? "bg-elevated-bg text-text-base shadow-sm" : "text-text-secondary hover:text-text-base"}`}
                  onClick={() => setMode("list")}
                >
                  {t("projectMap.list")}
                </button>
              </div>
            )}
          </div>
          <div className="ml-auto flex shrink-0 items-center gap-2 text-[12px] text-text-secondary">
            {debugButtonVisible && (
              <ProjectMapDebugToggle enabled={debugEnabled} onChange={updateDebugEnabled} />
            )}
            <HoverInfo content={t("projectMap.refreshHint")}><button
              type="button"
              className="flex h-8 shrink-0 items-center gap-1.5 whitespace-nowrap ui-button-sm bg-ui-tint-strong px-3 text-text-base transition-colors duration-100 ease-out hover:bg-hover-bg disabled:opacity-50"
              onClick={handleRefresh}
              disabled={loading || refreshing}

            >
              <RotateCw className={`h-3.5 w-3.5 ${refreshing ? "animate-spin" : "text-text-secondary"}`} aria-hidden="true" />
              <span className="text-[13px] font-medium">{t("projectMap.refresh")}</span>
            </button></HoverInfo>
          </div>
        </div>

        <div className="mt-3 flex min-h-6 flex-wrap items-center gap-x-3 gap-y-1 text-[13px] text-text-secondary">
          <span className="flex shrink-0 items-center whitespace-nowrap">
            <span className={`mr-1.5 h-2 w-2 rounded-full ${statusClass(refreshing ? "updating" : status)}`} />
            {refreshing ? t("projectMap.generating") : loading ? t("projectMap.loading") : statusLabel(status, t)}
          </span>
          <span className="whitespace-nowrap"><span className="font-medium text-text-base">{stats?.nodes ?? 0}</span> {t("projectMap.nodes")}</span>
          {mode === "graph" && graph && <span className="whitespace-nowrap">{t("projectMap.inGraph", { nodes: graph.nodes.length })}</span>}
          <span className="whitespace-nowrap"><span className="font-medium text-text-base">{stats?.edges ?? 0}</span> {t("projectMap.edges")}</span>
          <span className="whitespace-nowrap"><span className="font-medium text-text-base">{stats?.files ?? 0}</span> {t("projectMap.files")}</span>
          <span className="whitespace-nowrap">{t("projectMap.updated", { time: formatTime(stats?.updated_at ?? null, t, i18n.language) })}</span>
        </div>

        {/* notice 提示已隐藏 */}
      </div>

      {showDebugPanel ? (
        <div className="flex-1 min-h-0 overflow-y-auto custom-scrollbar p-4">
          <ProjectMapDebugView projectPath={projectPath} compact />
        </div>
      ) : status === "missing" ? (
        <div className="min-h-0 flex-1 overflow-y-auto">
          {!loading && (
            <div className="flex min-h-full flex-col items-center justify-center gap-[18px] p-4">
              <Network className="size-8 shrink-0 text-text-secondary" strokeWidth={1.8} aria-hidden="true" />
              <h2 aria-live="polite" className="text-base font-medium leading-6 text-text-base">
                {refreshing ? t("projectMap.creating") : t("projectMap.notFound")}
              </h2>
              <Button disabled={refreshing} aria-busy={refreshing} onClick={handleRefresh}>
                {refreshing ? `${t("projectMap.generating")}…` : t("projectMap.generate")}
              </Button>
            </div>
          )}
        </div>
      ) : status === "failed" ? (
        <div className="flex-1 min-h-0 overflow-y-auto p-5 text-[13px] text-text-secondary leading-6">
          <div className="rounded-xl border border-border-theme bg-sidebar-bg p-4">
            {stats?.last_error ?? t("projectMap.loadError")}
          </div>
        </div>
      ) : (
        <>
          {mode === "graph" ? (
            <div className="project-map-view flex-1 min-h-0 flex flex-col">
              <ProjectMapGraphView
                graph={graph}
                selected={selected}
                onSelect={setSelected}
              />
            </div>
          ) : (
            <div data-app-surface="copy" className="project-map-view flex-1 min-h-0 grid grid-cols-[min(45%,260px)_minmax(0,1fr)]">
              <div className="border-r border-border-theme min-h-0 flex flex-col">
                <div className="p-3 flex-shrink-0">
                  <div className="relative">
                    <Search className="absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-text-secondary" aria-hidden="true" />
                    <input
                      value={query}
                      onChange={(e) => setQuery(e.target.value)}
                      placeholder={t("projectMap.search")}
                      className="w-full h-9 rounded-lg border border-border-theme pl-8 pr-3 text-[13px] outline-none focus:border-text-secondary"
                    />
                  </div>
                </div>
                <div className="px-3 pb-2 text-[12px] font-medium text-text-secondary">
                  {listTitle}
                </div>
                <div className="flex-1 min-h-0 overflow-y-auto custom-scrollbar px-2 pb-3">
                  {hits.map((hit) => (
                    <button
                      key={hit.node_id}
                      className={`w-full text-left rounded-lg px-3 py-2 mb-1 transition-colors ${
                        selected?.node_id === hit.node_id
                          ? "bg-hover-bg text-text-base"
                          : "hover:bg-hover-bg text-text-secondary"
                      }`}
                      onClick={() => setSelected(hit)}
                    >
                      <div className="flex items-start justify-between gap-2">
                        <div className="flex items-center gap-2 min-w-0 pt-0.5">
                          {hit.node_type === "function" ? (
                            <Code2 className="h-3.5 w-3.5 flex-shrink-0" aria-hidden="true" />
                          ) : hit.node_type === "class" ? (
                            <Box className="h-3.5 w-3.5 flex-shrink-0" aria-hidden="true" />
                          ) : (
                            <FileText className="h-3.5 w-3.5 flex-shrink-0" aria-hidden="true" />
                          )}
                          <span className="text-[13px] font-medium text-text-base truncate">{hit.name}</span>
                        </div>
                        <span className={`text-[10px] border rounded px-1.5 py-0.5 whitespace-nowrap flex-shrink-0 ${complexityClass(hit.complexity)}`}>
                          {translateComplexity(hit.complexity, t)}
                        </span>
                      </div>
                      <div className="mt-1 text-[11px] truncate text-text-secondary">
                        {hit.file_path ?? translateNodeType(hit.node_type, t)}
                      </div>
                    </button>
                  ))}
                  {hits.length === 0 && (
                    <div className="px-3 py-8 text-center text-[13px] text-text-secondary">
                      {query.trim() ? t("projectMap.noMatches") : t("projectMap.noNodes")}
                    </div>
                  )}
                </div>
              </div>

              <div className="min-h-0 overflow-y-auto custom-scrollbar p-4">
                {selected ? (
                  <div>
                    <div className="flex items-start justify-between gap-3">
                      <div className="min-w-0">
                        <div className="text-[16px] font-medium text-text-base truncate">{selected.name}</div>
                        <div className="mt-1 text-[12px] text-text-secondary truncate">
                          {selected.file_path ?? selected.node_id}
                        </div>
                      </div>
                      <span className={`text-[11px] border rounded px-2 py-1 whitespace-nowrap flex-shrink-0 ${complexityClass(selected.complexity)}`}>
                        {translateComplexity(selected.complexity, t)}
                      </span>
                    </div>

                    {selected.summary && (
                      <div className="mt-4 text-[13px] leading-6 text-text-base rounded-xl border border-border-theme bg-sidebar-bg px-3 py-2">
                        {selected.summary}
                      </div>
                    )}

                    <div className="mt-4 text-[12px] text-text-secondary">
                      {t("projectMap.relations", { total: relationCount })}
                    </div>

                    <RelationBlock title={t("projectMap.imports")} items={neighbors?.imports ?? []} onSelect={setSelected} />
                    <RelationBlock title={t("projectMap.importedBy")} items={neighbors?.imported_by ?? []} onSelect={setSelected} />
                    <RelationBlock title={t("projectMap.calls")} items={neighbors?.calls ?? []} onSelect={setSelected} />
                    <RelationBlock title={t("projectMap.calledBy")} items={neighbors?.called_by ?? []} onSelect={setSelected} />
                    <RelationBlock title={t("projectMap.related")} items={neighbors?.related ?? []} onSelect={setSelected} />
                  </div>
                ) : (
                  <div className="h-full flex items-center justify-center text-[13px] text-text-secondary">
                    {t("projectMap.select")}
                  </div>
                )}
              </div>
            </div>
          )}
        </>
      )}
    </div>
  );
}

function ProjectMapGraphView({
  graph,
  selected,
  onSelect,
}: {
  graph: ProjectMapGraph | null;
  selected: ProjectMapHit | null;
  onSelect: (hit: ProjectMapHit | null) => void;
}) {
  const { t } = useTranslation();
  const viewportRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const frameRef = useRef<number | null>(null);
  const paletteRef = useRef<ReturnType<typeof graphPalette> | null>(null);
  const viewportSizeRef = useRef({ width: 0, height: 0 });
  const viewRef = useRef({ x: 0, y: 0, k: 1 });
  const [zoomPercent, setZoomPercent] = useState(100);
  const panRef = useRef<{ pointerId: number; startX: number; startY: number; x: number; y: number; moved: boolean } | null>(null);
  const layout = useMemo(() => {
    const nodes = graph?.nodes ?? [];
    const edges = graph?.edges ?? [];
    const placed = layoutForceAtlas2(nodes, edges);
    return { nodes, edges, positions: placed.positions, width: placed.width, height: placed.height };
  }, [graph]);

  const draw = useCallback(() => {
    const canvas = canvasRef.current;
    const { width, height } = viewportSizeRef.current;
    if (!canvas || width <= 0 || height <= 0) return;
    const dpr = window.devicePixelRatio || 1;
    const bitmapWidth = Math.round(width * dpr);
    const bitmapHeight = Math.round(height * dpr);
    if (canvas.width !== bitmapWidth || canvas.height !== bitmapHeight) {
      canvas.width = bitmapWidth;
      canvas.height = bitmapHeight;
    }
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const palette = paletteRef.current ??= graphPalette(canvas);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, height);

    const view = viewRef.current;
    const left = -view.x / view.k - 150;
    const top = -view.y / view.k - 150;
    const right = (width - view.x) / view.k + 150;
    const bottom = (height - view.y) / view.k + 150;
    const detailed = view.k >= 0.6;
    ctx.save();
    ctx.translate(view.x, view.y);
    ctx.scale(view.k, view.k);

    for (const edge of layout.edges) {
      const source = layout.positions.get(edge.source);
      const target = layout.positions.get(edge.target);
      if (!source || !target) continue;
      if (Math.max(source.x, target.x) < left || Math.min(source.x, target.x) > right
        || Math.max(source.y, target.y) < top || Math.min(source.y, target.y) > bottom) continue;
      ctx.strokeStyle = palette.edges.get(edge.edge_type) ?? palette.secondary;
      ctx.globalAlpha = selected && edge.source !== selected.node_id && edge.target !== selected.node_id
        ? 0.12 : detailed ? 0.58 : 0.3;
      ctx.lineWidth = edge.edge_type === "calls" ? 1.8 : 1.2;
      ctx.beginPath();
      ctx.moveTo(source.x, source.y);
      ctx.lineTo(target.x, target.y);
      ctx.stroke();
    }
    ctx.globalAlpha = 1;

    for (const node of layout.nodes) {
      const position = layout.positions.get(node.node_id);
      if (!position || position.x < left || position.x > right || position.y < top || position.y > bottom) continue;
      const isSelected = selected?.node_id === node.node_id;
      const accent = palette.nodes.get(node.node_type) ?? palette.secondary;
      if (!detailed && !isSelected) {
        ctx.fillStyle = accent;
        ctx.beginPath();
        ctx.arc(position.x, position.y, Math.max(9, 2.5 / view.k), 0, Math.PI * 2);
        ctx.fill();
        continue;
      }

      const nodeWidth = node.node_type === "function" ? 118 : 136;
      const x = position.x - nodeWidth / 2;
      const y = position.y - 22;
      ctx.beginPath();
      ctx.roundRect(x, y, nodeWidth, 44, 8);
      ctx.fillStyle = isSelected ? palette.selected : palette.surface;
      ctx.fill();
      ctx.strokeStyle = isSelected ? palette.accent : palette.border;
      ctx.lineWidth = isSelected ? 2 : 1;
      ctx.stroke();
      ctx.beginPath();
      ctx.arc(x + 17, y + 22, 5, 0, Math.PI * 2);
      ctx.fillStyle = isSelected ? palette.accent : accent;
      ctx.fill();
      ctx.font = `${isSelected ? 700 : 600} 12px sans-serif`;
      ctx.fillStyle = palette.text;
      ctx.fillText(shortLabel(node.name, node.node_type === "function" ? 12 : 15), x + 30, y + 19);
      ctx.font = "9px sans-serif";
      ctx.fillStyle = isSelected ? palette.text : palette.secondary;
      ctx.fillText(translateNodeType(node.node_type, t), x + 30, y + 34);
    }
    ctx.restore();
  }, [layout, selected, t]);
  const drawRef = useRef(draw);
  drawRef.current = draw;
  const scheduleDraw = useCallback(() => {
    if (frameRef.current !== null) return;
    frameRef.current = window.requestAnimationFrame(() => {
      frameRef.current = null;
      drawRef.current();
    });
  }, []);

  useEffect(() => {
    const observer = new MutationObserver(() => {
      paletteRef.current = null;
      scheduleDraw();
    });
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ["style", "class"] });
    return () => observer.disconnect();
  }, [scheduleDraw]);

  useEffect(() => {
    const viewport = viewportRef.current;
    if (!viewport) return;
    const measure = () => {
      const { width, height } = viewport.getBoundingClientRect();
      const previous = viewportSizeRef.current;
      if (width === previous.width && height === previous.height) return;
      viewportSizeRef.current = { width, height };
      const view = viewRef.current;
      viewRef.current = previous.width === 0 && previous.height === 0
        ? { ...view, x: (width - layout.width * view.k) / 2, y: (height - layout.height * view.k) / 2 }
        : { ...view, x: view.x + (width - previous.width) / 2, y: view.y + (height - previous.height) / 2 };
      scheduleDraw();
    };
    measure();
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    observer?.observe(viewport);
    window.addEventListener("resize", measure);
    return () => {
      observer?.disconnect();
      window.removeEventListener("resize", measure);
    };
  }, [graph, layout.width, layout.height, scheduleDraw]);

  useEffect(() => {
    if (!graph) return;
    const { width, height } = viewportSizeRef.current;
    const k = Math.max(MIN_GRAPH_ZOOM, Math.min(1, Math.min(width / layout.width, height / layout.height) * 0.95));
    viewRef.current = { x: (width - layout.width * k) / 2, y: (height - layout.height * k) / 2, k };
    setZoomPercent(Math.round(k * 100));
    scheduleDraw();
  }, [graph, layout.width, layout.height, scheduleDraw]);

  useEffect(() => {
    scheduleDraw();
  }, [scheduleDraw, selected, t]);

  useEffect(() => () => {
    if (frameRef.current !== null) {
      window.cancelAnimationFrame(frameRef.current);
      frameRef.current = null;
    }
  }, []);

  const zoomAt = useCallback((factor: number, anchor: { x: number; y: number }) => {
    const current = viewRef.current;
    const k = Math.max(MIN_GRAPH_ZOOM, Math.min(MAX_GRAPH_ZOOM, current.k * factor));
    if (k === current.k) return;
    const worldX = (anchor.x - current.x) / current.k;
    const worldY = (anchor.y - current.y) / current.k;
    viewRef.current = { x: anchor.x - worldX * k, y: anchor.y - worldY * k, k };
    setZoomPercent(Math.round(k * 100));
    scheduleDraw();
  }, [scheduleDraw]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const handleWheel = (event: WheelEvent) => {
      event.preventDefault();
      const rect = canvas.getBoundingClientRect();
      zoomAt(event.deltaY < 0 ? GRAPH_ZOOM_STEP : 1 / GRAPH_ZOOM_STEP, {
        x: event.clientX - rect.left,
        y: event.clientY - rect.top,
      });
    };
    canvas.addEventListener("wheel", handleWheel, { passive: false });
    return () => canvas.removeEventListener("wheel", handleWheel);
  }, [graph, zoomAt]);

  const zoomAtCenter = (factor: number) => {
    const { width, height } = viewportSizeRef.current;
    zoomAt(factor, { x: width / 2, y: height / 2 });
  };

  const resetView = () => {
    const { width, height } = viewportSizeRef.current;
    viewRef.current = { x: (width - layout.width) / 2, y: (height - layout.height) / 2, k: 1 };
    setZoomPercent(100);
    scheduleDraw();
  };

  const fitView = () => {
    const { width, height } = viewportSizeRef.current;
    if (width === 0 || height === 0) return;
    const k = Math.max(MIN_GRAPH_ZOOM, Math.min(MAX_GRAPH_ZOOM,
      Math.min(width / layout.width, height / layout.height) * 0.95));
    viewRef.current = { x: (width - layout.width * k) / 2, y: (height - layout.height * k) / 2, k };
    setZoomPercent(Math.round(k * 100));
    scheduleDraw();
  };

  const handlePointerDown = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    if (event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    const view = viewRef.current;
    panRef.current = { pointerId: event.pointerId, startX: event.clientX, startY: event.clientY, x: view.x, y: view.y, moved: false };
  };

  const handlePointerMove = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    const pan = panRef.current;
    if (!pan || pan.pointerId !== event.pointerId) return;
    const dx = event.clientX - pan.startX;
    const dy = event.clientY - pan.startY;
    if (Math.abs(dx) + Math.abs(dy) > 3) pan.moved = true;
    viewRef.current = { ...viewRef.current, x: pan.x + dx, y: pan.y + dy };
    scheduleDraw();
  };

  const handlePointerUp = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    const pan = panRef.current;
    if (!pan || pan.pointerId !== event.pointerId) return;
    panRef.current = null;
    event.currentTarget.releasePointerCapture(event.pointerId);
    if (pan.moved) return;
    const rect = event.currentTarget.getBoundingClientRect();
    const view = viewRef.current;
    const x = (event.clientX - rect.left - view.x) / view.k;
    const y = (event.clientY - rect.top - view.y) / view.k;
    const hit = [...layout.nodes].reverse().find((node) => {
      const position = layout.positions.get(node.node_id);
      if (!position) return false;
      if (view.k < 0.6 && node.node_id !== selected?.node_id) {
        return Math.hypot(x - position.x, y - position.y) <= Math.max(9, 4 / view.k);
      }
      const width = node.node_type === "function" ? 118 : 136;
      return Math.abs(x - position.x) <= width / 2 && Math.abs(y - position.y) <= 22;
    });
    onSelect(hit ?? null);
  };

  if (!graph) {
    return (
      <div className="flex-1 min-h-0 flex items-center justify-center text-[13px] text-text-secondary">
        {t("projectMap.loadingGraph")}
      </div>
    );
  }

  if (layout.nodes.length === 0) {
    return (
      <div className="flex-1 min-h-0 flex items-center justify-center text-[13px] text-text-secondary">
        {t("projectMap.emptyGraph")}
      </div>
    );
  }

  return (
    <div className="relative min-h-0 flex-1">
      <div ref={viewportRef} className="absolute inset-0 overflow-hidden" role="region" aria-label={t("projectMap.canvas")} tabIndex={0}>
        <canvas
          ref={canvasRef}
          className="block h-full w-full touch-none select-none cursor-grab active:cursor-grabbing"
          role="img"
          aria-label={t("projectMap.relationships")}
          onPointerDown={handlePointerDown}
          onPointerMove={handlePointerMove}
          onPointerUp={handlePointerUp}
          onPointerCancel={() => { panRef.current = null; }}
        />
      </div>

      <div data-app-surface="popover" className="absolute bottom-4 right-4 z-10 flex items-center gap-1 rounded-xl border border-border-theme bg-elevated-bg p-1 shadow-sm">
        <HoverInfo content={t("knowledgeView.zoomOut")}>
          <Button variant="ghost" size="icon" className="h-7 w-7" aria-label={t("projectMap.zoomOut")} disabled={zoomPercent <= MIN_GRAPH_ZOOM * 100} onClick={() => zoomAtCenter(1 / GRAPH_ZOOM_STEP)}>
            <ZoomOut className="h-4 w-4" aria-hidden="true" />
          </Button>
        </HoverInfo>
        <HoverInfo content={t("projectMap.reset")}>
          <Button variant="ghost" size="sm" className="h-7 min-w-[48px] px-1.5" aria-label={t("projectMap.resetZoom")} onClick={resetView}>
            {zoomPercent}%
          </Button>
        </HoverInfo>
        <HoverInfo content={t("knowledgeView.zoomIn")}>
          <Button variant="ghost" size="icon" className="h-7 w-7" aria-label={t("projectMap.zoomIn")} disabled={zoomPercent >= MAX_GRAPH_ZOOM * 100} onClick={() => zoomAtCenter(GRAPH_ZOOM_STEP)}>
            <ZoomIn className="h-4 w-4" aria-hidden="true" />
          </Button>
        </HoverInfo>
        <HoverInfo content={t("projectMap.fit")}>
          <Button variant="ghost" size="icon" className="h-7 w-7" aria-label={t("projectMap.fitMap")} onClick={fitView}>
            <Maximize className="h-4 w-4" aria-hidden="true" />
          </Button>
        </HoverInfo>
      </div>

      {selected && (
          <div data-app-surface="popover" className="popover-menu absolute right-4 top-4 w-[280px] max-w-[calc(100%-32px)] rounded-xl shadow-[0_8px_30px_rgb(0,0,0,0.12)] border border-border-theme bg-elevated-bg backdrop-blur-md p-4 flex flex-col max-h-[calc(100%-88px)] overflow-y-auto custom-scrollbar z-10">
            <div className="text-[12px] font-medium text-text-secondary mb-3">{t("projectMap.nodeInfo")}</div>
            <div className="text-[14px] font-medium text-text-base break-words">{selected.name}</div>
            <div className="mt-1 text-[11px] text-text-secondary break-all">
              {selected.file_path ?? selected.node_id}
            </div>
            <div className="mt-3 flex items-center gap-2">
              <span className="text-[10px] border rounded px-1.5 py-0.5 text-text-secondary bg-sidebar-bg">
                {translateNodeType(selected.node_type, t)}
              </span>
              <span className={`text-[10px] border rounded px-1.5 py-0.5 whitespace-nowrap flex-shrink-0 ${complexityClass(selected.complexity)}`}>
                {translateComplexity(selected.complexity, t)}
              </span>
            </div>
            {selected.summary && (
              <div className="mt-3 break-words text-[12px] leading-5 text-text-secondary bg-sidebar-bg p-2 rounded-lg border border-border-theme">
                {selected.summary}
              </div>
            )}
          </div>
        )}
    </div>
  );
}

function shortLabel(value: string, limit: number): string {
  return value.length > limit ? `${value.slice(0, limit - 1)}...` : value;
}

function graphPalette(canvas: HTMLCanvasElement) {
  const style = getComputedStyle(canvas);
  const token = (name: string) => style.getPropertyValue(`--theme-${name}`).trim();
  const surface = token("elevated") || token("bg");
  const text = token("fg");
  const secondary = token("text-secondary");
  const accent = mixHex(token("accent"), text, 0.22);
  const service = mixHex(token("skill") || "#7c3aed", text, 0.28);
  const endpoint = mixHex("#f97316", text, 0.28);
  return {
    surface, text, secondary, accent, border: mixHex(token("border"), text, 0.15),
    selected: mixHex(surface, accent, 0.16),
    nodes: new Map([["class", accent], ["function", mixHex(token("diff-added") || "#22a06b", text, 0.28)],
      ["endpoint", endpoint], ["service", service]]),
    edges: new Map([["calls", accent], ["imports", service], ["contains", secondary], ["routes", endpoint]]),
  };
}

function RelationBlock({
  title,
  items,
  onSelect,
}: {
  title: string;
  items: { node: ProjectMapHit }[];
  onSelect: (hit: ProjectMapHit) => void;
}) {
  const { t } = useTranslation();
  if (items.length === 0) return null;
  return (
    <div className="mt-4">
      <div className="mb-2 text-[12px] font-medium text-text-secondary">{title}</div>
      <div className="space-y-1">
        {items.map((item) => (
          <button
            key={`${title}:${item.node.node_id}`}
            className="w-full flex items-center justify-between gap-3 rounded-lg border border-border-theme px-3 py-2 text-left hover:bg-hover-bg transition-colors"
            onClick={() => onSelect(item.node)}
          >
            <div className="min-w-0">
              <div className="text-[13px] text-text-base truncate">{item.node.name}</div>
              <div className="text-[11px] text-text-secondary truncate">
                {item.node.file_path ?? translateNodeType(item.node.node_type, t)}
              </div>
            </div>
            <ChevronRight className="h-3.5 w-3.5 text-text-secondary" aria-hidden="true" />
          </button>
        ))}
      </div>
    </div>
  );
}

function translateNodeType(type: string, t: TFunction): string {
  switch (type) {
    case "class": return t("projectMap.type.class");
    case "function": return t("projectMap.type.function");
    case "file": return t("projectMap.type.file");
    case "service": return t("projectMap.type.service");
    case "endpoint": return t("projectMap.type.endpoint");
    case "method": return t("projectMap.type.method");
    default: return type;
  }
}

function translateComplexity(comp: string, t: TFunction): string {
  switch (comp) {
    case "complex": return t("projectMap.complexity.complex");
    case "moderate": return t("projectMap.complexity.moderate");
    case "simple": return t("projectMap.complexity.simple");
    default: return comp;
  }
}
