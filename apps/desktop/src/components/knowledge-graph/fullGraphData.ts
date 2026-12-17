import type { KnowledgeSummary } from "../../types";

export interface FullGraphData {
  positions: Float32Array;
  edges: Uint32Array;
  offsets: Uint32Array;
  neighbors: Uint32Array;
  tags: string[];
}

// Use the most specific shared tag as a local anchor. Keep every other
// membership as an edge, including single-use tags and global hubs.
export function buildFullGraph(entries: Pick<KnowledgeSummary, "tags">[]): FullGraphData {
  const tags: string[] = [];
  const ids = new Map<string, number>();
  const degree: number[] = [];
  const pairs: number[] = [];
  const n = entries.length;
  entries.forEach((entry, i) => {
    for (const tag of new Set(entry.tags)) {
      let id = ids.get(tag);
      if (id === undefined) {
        id = tags.length;
        tags.push(tag);
        ids.set(tag, id);
        degree.push(0);
      }
      degree[id]++;
      pairs.push(i, id + n);
    }
  });
  const anchors = new Int32Array(n).fill(-1);
  for (let i = 0; i < pairs.length; i += 2) {
    const row = pairs[i], tag = pairs[i + 1] - n;
    const old = anchors[row];
    if (degree[tag] > 1 && (old < 0 || degree[old] > degree[tag])) anchors[row] = tag;
  }
  const groups = new Map<number, number[]>();
  anchors.forEach((id, i) => {
    const group = groups.get(id);
    if (group) group.push(i);
    else groups.set(id, [i]);
  });
  const positions = new Float32Array((n + tags.length) * 3);
  const golden = Math.PI * (3 - Math.sqrt(5));
  let g = 0;
  for (const [id, members] of groups) {
    const a = g * golden;
    const r = groups.size === 1 ? 0 : 0.8 * Math.sqrt((g + 0.5) / groups.size);
    const x = Math.cos(a) * r, y = Math.sin(a) * r, z = Math.sin(a * 1.7) * 0.28;
    const spread = groups.size === 1 ? 0.9 : Math.min(0.32, 0.64 / Math.sqrt(groups.size));
    if (id >= 0) positions.set([x, y, z], (n + id) * 3);
    members.forEach((row, j) => {
      const angle = j * golden + a;
      const radius = spread * Math.sqrt((j + 0.5) / members.length);
      positions.set([x + radius * Math.cos(angle), y + radius * Math.sin(angle),
        z + spread * 0.52 * Math.sin(j * 1.37)], row * 3);
    });
    g++;
  }
  // Non-anchor tags sit at their incident entries' centroid.
  for (let i = 0; i < pairs.length; i += 2) {
    const row = pairs[i], tag = pairs[i + 1] - n;
    if (groups.has(tag)) continue;
    const dest = (n + tag) * 3;
    for (let d = 0; d < 3; d++) positions[dest + d] += positions[row * 3 + d] / degree[tag];
    if (degree[tag] === 1) {
      positions[dest] += 0.024 * Math.cos(tag * golden);
      positions[dest + 1] += 0.024 * Math.sin(tag * golden);
    }
  }
  // Store both directions contiguously so hover only visits incident edges.
  const offsets = new Uint32Array(n + tags.length + 1);
  for (const id of pairs) offsets[id + 1]++;
  for (let i = 1; i < offsets.length; i++) offsets[i] += offsets[i - 1];
  const cursor = offsets.slice();
  const neighbors = new Uint32Array(pairs.length);
  for (let i = 0; i < pairs.length; i += 2) {
    const a = pairs[i], b = pairs[i + 1];
    neighbors[cursor[a]++] = b;
    neighbors[cursor[b]++] = a;
  }
  return { positions, edges: Uint32Array.from(pairs), tags, offsets, neighbors };
}
