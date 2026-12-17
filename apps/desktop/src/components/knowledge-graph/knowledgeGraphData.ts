import type { KnowledgeGraphPage, KnowledgeGraphScope, KnowledgeSummary } from "../../types";

export type GraphScope = KnowledgeGraphScope;
export interface KnowledgeNode {
  id: string;
  type: "entry" | "tag" | "kind";
  value: string;
  label: string;
  kind?: string;
  count?: number;
}
export interface KnowledgeLink { source: string; target: string }
export interface KnowledgeTopology { nodes: KnowledgeNode[]; links: KnowledgeLink[] }
export interface GraphPage extends KnowledgeTopology { pageCount: number; page: number }

export const ALL_KNOWLEDGE: GraphScope = { type: "all" };
export const GRAPH_LIMITS = { entries: 96, nodes: 180, links: 360, pageSize: 64 } as const;

export function indexKnowledge(entries: KnowledgeSummary[]) {
  const byId = new Map<string, KnowledgeSummary>();
  const kinds = new Map<string, KnowledgeSummary[]>();
  const tags = new Map<string, KnowledgeSummary[]>();
  let links = 0;
  for (const entry of entries) {
    byId.set(entry.id, entry);
    add(kinds, entry.kind, entry);
    for (const tag of new Set(entry.tags)) {
      add(tags, tag, entry);
      links++;
    }
  }
  return { entries, byId, kinds, tags, links };
}

function add(map: Map<string, KnowledgeSummary[]>, key: string, entry: KnowledgeSummary) {
  const bucket = map.get(key);
  if (bucket) bucket.push(entry);
  else map.set(key, [entry]);
}

type KnowledgeIndex = ReturnType<typeof indexKnowledge>;

export function projectGraphPage(result: KnowledgeGraphPage, scope: GraphScope) {
  const index = indexKnowledge(result.entries);
  if (scope.type === "all" && !result.entries.length) {
    const nodes: KnowledgeNode[] = Object.entries(result.kinds).map(([kind, count]) =>
      ({ id: `kind:${kind}`, type: "kind", value: kind, label: kind, kind, count }));
    return { index, topology: { nodes, links: [], pageCount: 1, page: 0 } };
  }
  // Server pages are already sliced. Project only the current page's tags and links.
  const topology = projectKnowledge(index, scope, 0);
  return { index, topology: { ...topology, page: result.page, pageCount: result.page_count } };
}

export function projectKnowledge(index: KnowledgeIndex, scope: GraphScope, requestedPage: number): GraphPage {
  const { entries, tags, kinds, links } = index;
  if (scope.type === "all" && (entries.length > GRAPH_LIMITS.entries || entries.length + tags.size > GRAPH_LIMITS.nodes || links > GRAPH_LIMITS.links)) {
    return {
      nodes: Array.from(kinds, ([value, group]) => ({ id: `kind:${value}`, type: "kind", value, label: value, kind: value, count: group.length })),
      links: [], page: 0, pageCount: 1,
    };
  }
  const scopedEntries = scope.type === "all" ? entries : (scope.type === "kind" ? kinds : tags).get(scope.value) ?? [];
  const pageSize = scope.type === "all" ? GRAPH_LIMITS.entries : GRAPH_LIMITS.pageSize;
  const pageCount = Math.max(1, Math.ceil(scopedEntries.length / pageSize));
  const page = Math.max(0, Math.min(pageCount - 1, requestedPage));
  const slice = scopedEntries.slice(page * pageSize, (page + 1) * pageSize);
  const nodes: KnowledgeNode[] = slice.map(entry => ({ id: `entry:${entry.id}`, type: "entry", value: entry.id, label: entry.title, kind: entry.kind }));
  const tagEntries = new Map<string, KnowledgeSummary[]>();
  for (const entry of slice) {
    for (const tag of new Set(entry.tags)) add(tagEntries, tag, entry);
  }
  // Prefer shared tags when a page is too dense; keep the focused tag even if it is rare on this page.
  const sortedTags = [...tagEntries].sort(([a, aEntries], [b, bEntries]) =>
    Number(scope.type === "tag" && b === scope.value) - Number(scope.type === "tag" && a === scope.value) || bEntries.length - aEntries.length,
  );
  const visibleLinks: KnowledgeLink[] = [];
  for (const [value, group] of sortedTags) {
    if (nodes.length >= GRAPH_LIMITS.nodes) break;
    if (visibleLinks.length + group.length > GRAPH_LIMITS.links) continue;
    const id = `tag:${value}`;
    nodes.push({ id, type: "tag", value, label: `#${value}`, count: tags.get(value)?.length });
    for (const entry of group) visibleLinks.push({ source: `entry:${entry.id}`, target: id });
  }
  return { nodes, links: visibleLinks, page, pageCount };
}
