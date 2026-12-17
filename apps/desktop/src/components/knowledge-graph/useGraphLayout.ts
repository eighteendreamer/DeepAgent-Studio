import { useEffect, useMemo, useState } from "react";
import type { GraphData } from "react-force-graph-3d";
import type { KnowledgeNode, KnowledgeTopology } from "./knowledgeGraphData";

export interface Point { x: number; y: number; z: number }
export type PlacedNode = KnowledgeNode & Point & { fx: number; fy: number; fz: number };
export type SceneData = GraphData<PlacedNode>;
const EMPTY_DATA: SceneData = { nodes: [], links: [] };
export const nodeValue = (node: KnowledgeNode) => node.type === "kind" ? 5 : node.type === "tag" ? 0.4 : 1.5;

function place(topology: KnowledgeTopology, points: Point[]): SceneData {
  return {
    nodes: topology.nodes.map((node, i) => ({ ...node, ...points[i], fx: points[i].x, fy: points[i].y, fz: points[i].z })),
    // The renderer replaces link IDs with references. Do not mutate the projection.
    links: topology.links.map(link => ({ ...link })),
  };
}

export function useGraphLayout(topology: KnowledgeTopology | undefined, enabled: boolean) {
  const [layout, setLayout] = useState<{ source: KnowledgeTopology; data?: SceneData }>();
  const unlinked = useMemo(() => {
    if (!topology || topology.links.length) return;
    const count = topology.nodes.length;
    return place(topology, topology.nodes.map((node, i) => {
      const ring = node.type === "kind";
      const angle = ring ? i * Math.PI * 2 / count : i * 2.399963;
      const radius = ring && count > 1 ? 64 : 18 * Math.sqrt(i);
      return { x: radius * Math.cos(angle), y: radius * Math.sin(angle), z: ring ? 0 : Math.sin(i) * 12 };
    }));
  }, [topology]);
  useEffect(() => {
    if (!enabled || !topology || unlinked || layout?.source === topology) return;
    let worker: Worker | undefined;
    let cancelled = false;
    const fail = (error: unknown) => {
      if (cancelled) return;
      console.error("Knowledge graph layout failed", error);
      setLayout({ source: topology });
    };
    try {
      worker = new Worker(new URL("./knowledgeGraphLayout.worker.js", import.meta.url), { type: "module" });
      worker.onmessage = ({ data }: MessageEvent<Point[]>) => {
        if (cancelled) return;
        if (data.length !== topology.nodes.length || data.some(p => ![p.x, p.y, p.z].every(Number.isFinite))) {
          fail(new Error("Invalid node positions"));
          return;
        }
        setLayout({ source: topology, data: place(topology, data) });
      };
      worker.onerror = fail;
      worker.postMessage({ nodes: topology.nodes.map(node => ({ id: node.id, radius: Math.cbrt(nodeValue(node)) * 4 })), links: topology.links });
    } catch (error) { fail(error); }
    return () => { cancelled = true; worker?.terminate(); };
  }, [topology, enabled, unlinked, layout?.source]);
  return {
    data: unlinked ?? layout?.data ?? EMPTY_DATA,
    pending: !unlinked && (!topology || layout?.source !== topology),
    failed: !!layout && layout.source === topology && !layout.data,
  };
}
