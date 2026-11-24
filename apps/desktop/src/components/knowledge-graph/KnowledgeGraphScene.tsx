import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { Minus, Plus } from "lucide-react";
import { useTranslation } from "react-i18next";
import ForceGraph, { type ForceGraphMethods, type GraphData } from "react-force-graph-3d";
import { useThemeContext } from "../../theme/ThemeProvider";
import { Button } from "../shadcn/button";
import { HoverInfo } from "../ui/HoverInfo";
import type { KnowledgeNode, KnowledgeTopology } from "./knowledgeGraphData";

export interface SceneProps {
  topology: KnowledgeTopology;
  visible: boolean;
  selectedId: string | null;
  kindColors: Record<string, string>;
  onActivate: (node: KnowledgeNode) => void;
  fallback: ReactNode;
}

interface Point { x: number; y: number; z: number }
type PlacedNode = KnowledgeNode & Point & { fx: number; fy: number; fz: number };
type SceneData = GraphData<PlacedNode>;
const EMPTY_DATA: SceneData = { nodes: [], links: [] };
const RENDERER_CONFIG = { alpha: true, antialias: true, powerPreference: "high-performance" } as const;
const ORIGIN = { x: 0, y: 0, z: 0 };
const REST_MS = 140;
const NODE_RESOLUTION = 8;
const nodeValue = (node: KnowledgeNode) => node.type === "kind" ? 5 : node.type === "tag" ? 0.4 : 1.5;
const htmlText = (text: string) => text.replace(/[&<>]/g, char => char === "&" ? "&amp;" : char === "<" ? "&lt;" : "&gt;");

function useLayout(topology: KnowledgeTopology, visible: boolean) {
  const [layout, setLayout] = useState<{ source: KnowledgeTopology; data: SceneData }>();
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (!visible || layout?.source === topology) return;
    let worker: Worker | undefined;
    const fail = (error: unknown) => {
      console.error("Knowledge graph layout failed", error);
      setFailed(true);
      worker?.terminate();
    };
    const start = window.setTimeout(() => {
      try {
        worker = new Worker(new URL("./knowledgeGraphLayout.worker.js", import.meta.url), { type: "module" });
        worker.onmessage = ({ data }: MessageEvent<Point[]>) => {
          if (data.length !== topology.nodes.length || data.some(p => ![p.x, p.y, p.z].every(Number.isFinite))) {
            fail(new Error("Invalid node positions"));
            return;
          }
          setLayout({ source: topology, data: {
            nodes: topology.nodes.map((node, i) => ({ ...node, ...data[i], fx: data[i].x, fy: data[i].y, fz: data[i].z })),
            // The renderer replaces link IDs with object references. Keep the topology immutable.
            links: topology.links.map(link => ({ ...link })),
          } });
          worker?.terminate();
        };
        worker.onerror = fail;
        worker.postMessage({ nodes: topology.nodes.map(node => ({ id: node.id, radius: Math.cbrt(nodeValue(node)) * 4 })), links: topology.links });
      } catch (error) { fail(error); }
    }, 80);
    return () => { window.clearTimeout(start); worker?.terminate(); };
  }, [topology, visible, layout?.source]);
  return { data: layout?.data ?? EMPTY_DATA, pending: layout?.source !== topology, failed };
}

interface Label { id: string; text: string; x: number; y: number; emphasis: boolean }

export default function KnowledgeGraphScene({ topology, visible, selectedId, kindColors, onActivate, fallback }: SceneProps) {
  const { t } = useTranslation();
  const { activeIsDark } = useThemeContext();
  const container = useRef<HTMLDivElement>(null);
  const graph = useRef<ForceGraphMethods<PlacedNode>>(undefined);
  const labelOverlay = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ width: 0, height: 0 });
  const [labels, setLabels] = useState<Label[]>([]);
  const [percent, setPercent] = useState(100);
  const [keyboardId, setKeyboardId] = useState<string | null>(null);
  const [contextLost, setContextLost] = useState(false);
  const { data, pending, failed } = useLayout(topology, visible);
  const resting = useRef<number>(undefined);
  const initialDistance = useRef(180);
  const center = useRef(ORIGIN);
  const interactive = visible && size.width > 0 && size.height > 0;
  const ready = data.nodes.length > 0 && !failed && !contextLost;
  const labelById = useMemo(() => new Map(data.nodes.map(node => [node.id, node.type === "kind"
    ? `${t(`knowledgeView.kind.${node.value}`, node.value)} · ${node.count}` : node.label])), [data, t]);
  const nodeLabel = useCallback((node: PlacedNode) => htmlText(labelById.get(node.id) ?? node.label), [labelById]);
  const nodeColor = useCallback((node: PlacedNode) => node.type === "tag" ? activeIsDark ? "#cbd5e1" : "#94a3b8"
    : kindColors[node.kind ?? ""] ?? "#64748b", [kindColors, activeIsDark]);
  const keyboardIndex = data.nodes.findIndex(node => node.id === keyboardId);

  useEffect(() => {
    const element = container.current;
    if (!element || !visible) return;
    const measure = () => {
      const next = { width: element.clientWidth, height: element.clientHeight };
      setSize(size => size.width === next.width && size.height === next.height ? size : next);
    };
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    measure();
    return () => observer.disconnect();
  }, [visible, failed, contextLost]);

  const distance = useCallback(() => {
    const camera = graph.current?.camera();
    const target = (graph.current?.controls() as { target?: Point } | undefined)?.target ?? center.current;
    return camera ? Math.hypot(camera.position.x - target.x, camera.position.y - target.y, camera.position.z - target.z) : initialDistance.current;
  }, []);

  const refreshLabels = useCallback(() => {
    const api = graph.current;
    if (!api || !interactive) return;
    const scale = initialDistance.current / Math.max(1, distance());
    const next: Label[] = [];
    const priority = (node: PlacedNode) => Number(node.id === keyboardId || node.id === `entry:${selectedId}`) * 2 + Number(node.type === "kind");
    const candidates = data.nodes.filter(node => priority(node) || (scale >= 1.25 && node.type === "entry") || (scale >= 1.9 && node.type === "tag"));
    candidates.sort((a, b) => priority(b) - priority(a) || (b.count ?? 0) - (a.count ?? 0));
    for (const node of candidates) {
      if (next.length >= 30) break;
      const point = api.graph2ScreenCoords(node.x, node.y, node.z);
      if (!point || point.x < 36 || point.y < 12 || point.x > size.width - 36 || point.y > size.height - 24) continue;
      const label = labelById.get(node.id) ?? node.label;
      const text = label.length > 22 ? `${label.slice(0, 21)}…` : label;
      const x = point.x, y = point.y + 12;
      const emphasis = priority(node) > 1;
      if (!emphasis && next.some(item => Math.abs(item.x - x) < (item.text.length + text.length) * 3.2 && Math.abs(item.y - y) < 16)) continue;
      next.push({ id: node.id, text, x, y, emphasis });
    }
    setLabels(next);
    if (labelOverlay.current) labelOverlay.current.style.visibility = "";
    setPercent(Math.round(scale * 100));
  }, [interactive, distance, keyboardId, selectedId, data, size, labelById]);

  const refreshRef = useRef(refreshLabels);
  refreshRef.current = refreshLabels;
  const wake = useCallback(() => {
    if (!interactive || !graph.current) return;
    graph.current.resumeAnimation();
    window.clearTimeout(resting.current);
    resting.current = window.setTimeout(() => {
      graph.current?.pauseAnimation();
      refreshRef.current();
    }, REST_MS);
  }, [interactive]);

  const fit = useCallback(() => {
    if (!data.nodes.length || !interactive || !graph.current) return;
    // Compute from the worker data; the force graph may not have consumed new props yet.
    const { x, y, z } = data.nodes[0];
    const low = { x, y, z }, high = { x, y, z };
    for (const node of data.nodes) for (const axis of ["x", "y", "z"] as const) {
      low[axis] = Math.min(low[axis], node[axis]);
      high[axis] = Math.max(high[axis], node[axis]);
    }
    center.current = { x: (low.x + high.x) / 2, y: (low.y + high.y) / 2, z: (low.z + high.z) / 2 };
    const extent = Math.max((high.x - low.x) * size.height / size.width, high.y - low.y, 40);
    initialDistance.current = (high.z - low.z) / 2 + extent * 1.7 + 20;
    graph.current.cameraPosition({ ...center.current, z: center.current.z + initialDistance.current }, center.current);
    wake();
  }, [data, interactive, size, wake]);

  function hideLabels() {
    if (labelOverlay.current) labelOverlay.current.style.visibility = "hidden";
  }

  // Resize and new projections restore an initial framing. Hover, selection and theme do not change it.
  useEffect(() => {
    if (!ready || !interactive) return;
    const id = requestAnimationFrame(fit);
    return () => cancelAnimationFrame(id);
  }, [fit, ready, interactive]);
  useEffect(() => {
    if (!ready || !interactive) { graph.current?.pauseAnimation(); return; }
    const graphApi = graph.current;
    const element = container.current;
    const canvas = graphApi?.renderer().domElement;
    if (!element || !canvas) return;
    graphApi.renderer().setPixelRatio(Math.min(1.5, window.devicePixelRatio || 1));
    const lost = () => { console.error("Knowledge graph WebGL context lost"); setContextLost(true); };
    // Wake in the bubble phase so the library has the current pointer position before picking.
    const events = ["pointerleave", "pointermove", "pointerdown", "pointerup", "wheel", "pointercancel"] as const;
    const controls = graphApi.controls() as {
      addEventListener(type: "change", cb: () => void): void;
      removeEventListener(type: "change", cb: () => void): void;
    };
    for (const event of events) element.addEventListener(event, wake, { passive: true });
    controls.addEventListener("change", hideLabels);
    canvas.addEventListener("webglcontextlost", lost);
    wake();
    return () => {
      window.clearTimeout(resting.current);
      graphApi.pauseAnimation();
      canvas.removeEventListener("webglcontextlost", lost);
      controls.removeEventListener("change", hideLabels);
      for (const event of events) element.removeEventListener(event, wake);
    };
  }, [ready, interactive, wake]);
  useEffect(() => { if (ready) wake(); }, [wake, ready, nodeColor, refreshLabels]);

  const zoom = (factor: number) => {
    const api = graph.current;
    if (!api) return;
    const camera = api.camera();
    const target = (api.controls() as { target?: Point }).target ?? center.current;
    const ratio = Math.min(4, Math.max(0.25, distance() / initialDistance.current * factor)) * initialDistance.current / distance();
    api.cameraPosition({ x: target.x + (camera.position.x - target.x) * ratio, y: target.y + (camera.position.y - target.y) * ratio, z: target.z + (camera.position.z - target.z) * ratio }, target);
    wake();
  };

  const keyboard = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.currentTarget !== event.target || pending || !data.nodes.length) return;
    if (event.key === "ArrowRight" || event.key === "ArrowLeft") {
      event.preventDefault();
      const step = event.key === "ArrowRight" ? 1 : -1;
      const next = keyboardIndex === -1 ? (step === 1 ? 0 : data.nodes.length - 1) : (keyboardIndex + step + data.nodes.length) % data.nodes.length;
      setKeyboardId(data.nodes[next].id);
    } else if ((event.key === "Enter" || event.key === " ") && keyboardIndex !== -1) {
      event.preventDefault();
      onActivate(data.nodes[keyboardIndex]);
    }
  };

  if (failed || contextLost) return fallback;

  return (
    <div ref={container} className="relative h-full w-full" aria-label={t("knowledgeView.graphKeyboard")} role="region" tabIndex={ready ? 0 : undefined} onKeyDown={keyboard} onBlur={event => { if (event.target === event.currentTarget) setKeyboardId(null); }}>
      <span className="sr-only" aria-live="polite">{keyboardIndex >= 0 ? labelById.get(data.nodes[keyboardIndex].id) : ""}</span>
      {ready && size.width > 0 && size.height > 0 && <ForceGraph<PlacedNode>
        ref={graph} width={size.width} height={size.height} graphData={data}
        rendererConfig={RENDERER_CONFIG} controlType="orbit" backgroundColor="rgba(0,0,0,0)" showNavInfo={false}
        nodeRelSize={4} nodeResolution={NODE_RESOLUTION} nodeVal={nodeValue} nodeColor={nodeColor} nodeLabel={nodeLabel} nodeOpacity={1}
        linkColor={activeIsDark ? "#8796ad" : "#526179"} linkWidth={0} linkOpacity={activeIsDark ? 0.57 : 0.74} linkCurvature={0} linkDirectionalParticles={0} linkHoverPrecision={0}
        numDimensions={3} warmupTicks={0} cooldownTicks={0} enablePointerInteraction={interactive && !pending} enableNodeDrag={!pending} enableNavigationControls={interactive}
        onNodeDrag={hideLabels} onNodeClick={node => { if (!pending) onActivate(node); }}
      />}
      {!pending && <div ref={labelOverlay} className="pointer-events-none absolute inset-0 overflow-hidden" aria-hidden="true">
        {labels.map(label => <span key={label.id} className={`absolute -translate-x-1/2 whitespace-nowrap rounded px-1 py-0.5 text-[11px] ${label.emphasis ? "bg-elevated-bg text-text-base ring-1 ring-border-theme" : "bg-elevated-bg/80 text-text-secondary"}`} style={{ left: label.x, top: label.y }}>{label.text}</span>)}
      </div>}
      {pending && <div className="pointer-events-none absolute inset-0 grid place-items-center text-sm text-text-secondary" role="status">{t("knowledgeView.loadingGraph")}</div>}
      <div className="absolute right-3 top-3 z-10 flex items-center gap-0.5 rounded-lg border border-border-theme bg-elevated-bg p-0.5 shadow-sm">
        <HoverInfo content={t("knowledgeView.zoomOut")}><Button variant="ghost" size="icon" className="size-7" aria-label={t("knowledgeView.zoomOut")} disabled={!ready || percent <= 25} onClick={() => zoom(1.16)}><Minus size={14} aria-hidden="true" /></Button></HoverInfo>
        <HoverInfo content={t("knowledgeView.resetGraph")}><Button variant="ghost" size="sm" className="h-7 min-w-12 px-1.5 text-xs tabular-nums" aria-label={t("knowledgeView.resetGraph")} disabled={!ready} onClick={fit}>{percent}%</Button></HoverInfo>
        <HoverInfo content={t("knowledgeView.zoomIn")}><Button variant="ghost" size="icon" className="size-7" aria-label={t("knowledgeView.zoomIn")} disabled={!ready || percent >= 400} onClick={() => zoom(1 / 1.16)}><Plus size={14} aria-hidden="true" /></Button></HoverInfo>
      </div>
    </div>
  );
}
