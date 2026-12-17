import { Component, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { KnowledgeSummary } from "../types";
import { kbGraphPage, kbSummaries } from "../api";
import { deferredPage } from "./DeferredPage";
import { Button } from "./shadcn/button";
import { SurfaceVisibility } from "./ui/SurfaceVisibility";
import { ALL_KNOWLEDGE, GRAPH_LIMITS, indexKnowledge, projectGraphPage, projectKnowledge, type GraphScope, type KnowledgeNode } from "./knowledge-graph/knowledgeGraphData";
import { useGraphLayout } from "./knowledge-graph/useGraphLayout";
import type { SceneProps } from "./knowledge-graph/KnowledgeGraphScene";

const Scene = deferredPage<SceneProps>(() => import("./knowledge-graph/KnowledgeGraphScene"), "knowledgeView.graphView", () => <GraphLoading />);
const FullGraph = deferredPage<React.ComponentProps<typeof import("./knowledge-graph/FullGraph").default>>(
  () => import("./knowledge-graph/FullGraph"), "knowledgeView.graphView", () => <GraphLoading />,
);
export function preloadGraph() {
  void Scene.preload().catch(() => {});
}

function GraphLoading() {
  const { t } = useTranslation();
  return <div className="grid h-full place-items-center text-sm text-text-secondary" role="status">{t("knowledgeView.loadingGraph")}</div>;
}

const KIND_COLOR: Record<string, string> = {
  pitfall: "#dc2626",
  solution: "#16a34a",
  command: "#4b5563",
  config: "#2563eb",
  note: "#ca8a04",
  memory: "#7c3aed",
};

function KnowledgeGraphFallback({ onShowList }: { onShowList: () => void }) {
  const { t } = useTranslation();
  return <div className="flex h-full flex-col items-center justify-center gap-2 p-4 text-center text-sm text-text-secondary" role="status">
    <p>{t("knowledgeView.graphUnavailable")}</p>
    <Button variant="outline" size="sm" onClick={onShowList}>{t("knowledgeView.listView")}</Button>
  </div>;
}

class GraphBoundary extends Component<{ onShowList: () => void; children: ReactNode }, { failed: boolean }> {
  state = { failed: false };
  static getDerivedStateFromError() { return { failed: true }; }
  componentDidCatch(error: Error) { console.error("Knowledge graph renderer failed", error); }
  render() { return this.state.failed ? <KnowledgeGraphFallback onShowList={this.props.onShowList} /> : this.props.children; }
}

interface Props {
  entries: KnowledgeSummary[];
  total: number;
  query: string;
  active: boolean;
  onLegend: (legend: { kinds: string[]; hasTags: boolean }) => void;
  selectedId: string | null;
  onSelect?: (entry: KnowledgeSummary) => void;
  onShowList: () => void;
}

export function KnowledgeGraph({ entries, total, query, active, onLegend, selectedId, onSelect, onShowList }: Props) {
  const { t } = useTranslation();
  const surfaceVisible = useContext(SurfaceVisibility);
  const visible = active && surfaceVisible;
  const [scopes, setScopes] = useState<GraphScope[]>([]);
  // Keep one full graph for this result set. KnowledgeView unmounts on reload.
  const [fullState, setFullState] = useState<"unused" | "hidden" | "active">("unused");
  const full = fullState === "active";
  const [page, setPage] = useState(0);
  const scope = scopes[scopes.length - 1] ?? ALL_KNOWLEDGE;
  const local = useMemo(() => entries.length === total && total <= GRAPH_LIMITS.entries
    ? indexKnowledge(entries) : null, [entries, total]);
  const request = useMemo(() => ({ query, scope, page }), [query, scope, page]);
  const [remote, setRemote] = useState<{ request: typeof request; result?: ReturnType<typeof projectGraphPage> }>();
  useEffect(() => {
    if (local || !visible || remote?.request === request) return;
    let current = true;
    async function fetchPage() {
      const response = await kbGraphPage(query, scope, page);
      if (!current) return;
      if (response) {
        onLegend({ kinds: Object.keys(response.kinds), hasTags: response.has_tags });
        setRemote({ request, result: projectGraphPage(response, scope) });
      } else {
        // Browser fixtures have no Tauri graph endpoint.
        const all = await kbSummaries(query, 0, true);
        if (!current) return;
        const index = indexKnowledge(all.entries);
        onLegend({ kinds: [...index.kinds.keys()], hasTags: !!index.tags.size });
        setRemote({ request, result: { index, topology: projectKnowledge(index, scope, page) } });
      }
    }
    void fetchPage().catch(error => {
      if (!current) return;
      console.error("Knowledge graph page failed", error);
      setRemote({ request });
    });
    return () => { current = false; };
  }, [local, visible, request, remote, query, scope, page, onLegend]);
  const index = local ?? remote?.result?.index;
  const topology = useMemo(() => local ? projectKnowledge(local, scope, page)
    : remote?.request === request ? remote.result?.topology : undefined, [local, scope, page, remote, request]);
  const layout = useGraphLayout(topology, !full && surfaceVisible && (visible || !!local));
  const [mounted, setMounted] = useState(visible);
  useEffect(() => { if (visible) setMounted(true); }, [visible]);

  function activate(node: KnowledgeNode) {
    if (node.type === "entry") {
      const entry = index?.byId.get(node.value);
      if (entry) onSelect?.(entry);
    } else if (scope.type !== node.type || scope.value !== node.value) {
      const next: GraphScope = { type: node.type, value: node.value };
      setScopes(current => [...(scope.type === "all" ? [] : scope.type === "tag" ? current.slice(0, -1) : current), next]);
      setPage(0);
    }
  }

  const scopeLabel = scope.type === "tag" ? `#${scope.value}` : scope.type === "kind" ? t(`knowledgeView.kind.${scope.value}`, scope.value) : "";
  const canExpand = scope.type === "all" && (total > GRAPH_LIMITS.entries || topology?.nodes[0]?.type === "kind");
  return (
    <div className="relative h-full w-full overflow-hidden" aria-label={t("knowledgeView.graphView")}>
      {canExpand && <div className="absolute left-3 top-3 z-10 flex rounded-lg bg-ui-tint p-0.5">
        {([false, true] as const).map(value => <Button key={String(value)} variant="ghost" size="sm"
          aria-pressed={full === value} data-graph-mode={value ? "full" : "groups"}
          className="h-7 px-2 text-xs text-text-secondary aria-pressed:bg-elevated-bg aria-pressed:text-text-base"
          onPointerEnter={() => { if (value) void FullGraph.preload().catch(() => {}); }}
          onClick={() => setFullState(current => value ? "active" : current === "unused" ? current : "hidden")}>
          {t(value ? "knowledgeView.fullGraph" : "knowledgeView.groupGraph")}
        </Button>)}
      </div>}
      {fullState !== "unused" && <div className="h-full" hidden={!full || !visible}>
        <GraphBoundary onShowList={onShowList}>
          <FullGraph key={query} query={query} visible={visible && full} colors={KIND_COLOR} onSelect={onSelect}
            onExit={() => setFullState("unused")} onTag={value => {
              setFullState("hidden");
              setScopes([{ type: "tag", value }]);
              setPage(0);
            }} />
        </GraphBoundary>
      </div>}
      {!full && ((!local && remote?.request === request && !remote.result) || layout.failed || topology?.nodes.length === 0
        ? <KnowledgeGraphFallback onShowList={onShowList} />
        : (mounted || visible) && (
          <GraphBoundary onShowList={onShowList}>
            <Scene data={layout.data} pending={layout.pending} visible={visible} selectedId={selectedId} onActivate={activate} fallback={<KnowledgeGraphFallback onShowList={onShowList} />} kindColors={KIND_COLOR} />
          </GraphBoundary>
        ))}
      {scope.type !== "all" && (
        <div className="absolute left-3 top-12 z-10 flex max-w-[calc(100%-1.5rem)] flex-wrap items-center gap-0.5 rounded-lg border border-border-theme bg-elevated-bg p-0.5 sm:top-3">
          <Button variant="ghost" size="icon" className="size-7" aria-label={t("knowledgeView.graphBack")} onClick={() => { setScopes(items => items.slice(0, -1)); setPage(0); }}>
            <ChevronLeft size={14} aria-hidden="true" />
          </Button>
          <span className="max-w-[9rem] truncate px-1 text-xs">{scopeLabel}</span>
          {topology && topology.pageCount > 1 && <>
            <Button variant="ghost" size="icon" className="size-7" aria-label={t("knowledgeView.graphPreviousPage")} disabled={!topology.page} onClick={() => setPage(topology.page - 1)}><ChevronLeft size={14} aria-hidden="true" /></Button>
            <span className="text-xs tabular-nums" aria-live="polite">{topology.page + 1}/{topology.pageCount}</span>
            <Button variant="ghost" size="icon" className="size-7" aria-label={t("knowledgeView.graphNextPage")} disabled={topology.page + 1 >= topology.pageCount} onClick={() => setPage(topology.page + 1)}><ChevronRight size={14} aria-hidden="true" /></Button>
          </>}
        </div>
      )}
    </div>
  );
}
