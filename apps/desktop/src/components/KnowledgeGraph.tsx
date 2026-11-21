import { Minus, Plus } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "./shadcn/button";
import { HoverInfo } from "./ui/HoverInfo";
import { useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";
import { SurfaceVisibility } from "./ui/SurfaceVisibility";
import type { KnowledgeEntry } from "../types";

// Accent color per entry kind (matches the badge palette used elsewhere).
const KIND_COLOR: Record<string, string> = {
  pitfall: "#dc2626", // red-600
  solution: "#16a34a", // green-600
  command: "#4b5563", // gray-600
  config: "#2563eb", // blue-600
  note: "#ca8a04", // yellow-600
  memory: "#7c3aed", // violet-600
};

const TAG_COLOR = "#94a3b8"; // slate-400

function kindColor(kind: string): string {
  return KIND_COLOR[kind] ?? "#6b7280";
}

interface SimNode {
  id: string;
  type: "entry" | "tag";
  label: string;
  entry?: KnowledgeEntry;
  tag?: string;
  degree: number;
  x: number;
  y: number;
  vx: number;
  vy: number;
  fx?: number | null; // pinned position while dragging
  fy?: number | null;
}

interface SimLink {
  source: string;
  target: string;
}

interface Transform {
  x: number;
  y: number;
  k: number;
}

interface LabelBox {
  left: number;
  right: number;
  top: number;
  bottom: number;
}

function overlaps(a: LabelBox, b: LabelBox): boolean {
  return a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top;
}

function labelText(node: SimNode): string {
  return node.type === "tag" ? `#${truncate(node.label, 18)}` : truncate(node.label, 24);
}

// SVG labels use a constant screen-space font size. Approximate their bounds
// without measuring the DOM on every animation frame.
function labelWidth(text: string): number {
  return Array.from(text).reduce((width, char) => width + (char.charCodeAt(0) > 127 ? 11 : 6.5), 0);
}

interface Props {
  entries: KnowledgeEntry[];
  selectedId: string | null;
  search: string;
  onSelect?: (entry: KnowledgeEntry) => void;
}

// --- force simulation constants -------------------------------------------
const REPULSION = 1600;
const LINK_DISTANCE = 70;
const LINK_STRENGTH = 0.04;
const CENTER_GRAVITY = 0.015;
const DAMPING = 0.86;
const ALPHA_DECAY = 0.985;
const ALPHA_MIN = 0.004;
const MAX_VELOCITY = 18;

/**
 * A dependency-free, Obsidian-style force-directed graph of the knowledge base.
 * Entries are nodes (colored by kind); tags are hub nodes; an edge links an
 * entry to each of its tags so shared-tag entries cluster. Supports pan, zoom,
 * node drag, click-to-select, and hover highlighting.
 */
export function KnowledgeGraph({ entries, selectedId, search, onSelect }: Props) {
  const { t } = useTranslation();
  const visible = useContext(SurfaceVisibility);
  const containerRef = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 800, h: 600 });

  // Live simulation state kept in refs (mutated each frame, not React state).
  const nodesRef = useRef<Map<string, SimNode>>(new Map());
  const linksRef = useRef<SimLink[]>([]);
  const alphaRef = useRef(1);
  const rafRef = useRef<number | null>(null);

  const transformRef = useRef<Transform>({ x: 0, y: 0, k: 1 });
  const [, setTick] = useState(0); // bump to re-render from rAF

  const [hoverId, setHoverId] = useState<string | null>(null);

  // Interaction state (refs to avoid re-renders during drag/pan).
  const dragRef = useRef<{ id: string; moved: boolean } | null>(null);
  const panRef = useRef<{ startX: number; startY: number; ox: number; oy: number } | null>(null);

  // Track container size.
  useEffect(() => {
    if (!visible) return;
    const el = containerRef.current;
    if (!el) return;
    const measure = () => {
      const { width: w, height: h } = el.getBoundingClientRect();
      if (w > 0 && h > 0) {
        setSize(previous => previous.w === w && previous.h === h ? previous : { w, h });
      }
    };
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    measure();
    return () => ro.disconnect();
  }, [visible]);

  // (Re)build the graph whenever entries change, preserving positions of nodes
  // that still exist so the layout doesn't jump on a refresh.
  useEffect(() => {
    const prev = nodesRef.current;
    const next = new Map<string, SimNode>();
    const links: SimLink[] = [];
    const cx = size.w / 2;
    const cy = size.h / 2;

    const ensure = (
      id: string,
      type: "entry" | "tag",
      label: string,
      seedAngle: number,
      entry?: KnowledgeEntry,
      tag?: string
    ): SimNode => {
      const existing = prev.get(id);
      if (existing) {
        existing.degree = 0;
        existing.label = label;
        existing.entry = entry ?? existing.entry;
        next.set(id, existing);
        return existing;
      }
      const radius = 120 + Math.random() * 80;
      const node: SimNode = {
        id,
        type,
        label,
        entry,
        tag,
        degree: 0,
        x: cx + Math.cos(seedAngle) * radius,
        y: cy + Math.sin(seedAngle) * radius,
        vx: 0,
        vy: 0,
      };
      next.set(id, node);
      return node;
    };

    entries.forEach((entry, i) => {
      const angle = (i / Math.max(1, entries.length)) * Math.PI * 2;
      const en = ensure(`entry:${entry.id}`, "entry", entry.title, angle, entry);
      en.entry = entry;
      for (const tag of entry.tags) {
        const tn = ensure(`tag:${tag}`, "tag", tag, angle + 0.3, undefined, tag);
        en.degree += 1;
        tn.degree += 1;
        links.push({ source: en.id, target: tn.id });
      }
    });

    nodesRef.current = next;
    linksRef.current = links;
    alphaRef.current = 1; // reheat
    setTick((n) => n + 1);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [entries, size.w, size.h]);

  // The animation loop: step the simulation until it cools, then idle.
  const step = useCallback(() => {
    const nodes = Array.from(nodesRef.current.values());
    const links = linksRef.current;
    const cx = size.w / 2;
    const cy = size.h / 2;
    let alpha = alphaRef.current;

    if (nodes.length > 0 && alpha > ALPHA_MIN) {
      // Repulsion (O(n^2), fine for a personal knowledge base).
      for (let i = 0; i < nodes.length; i++) {
        const a = nodes[i];
        for (let j = i + 1; j < nodes.length; j++) {
          const b = nodes[j];
          let dx = a.x - b.x;
          let dy = a.y - b.y;
          let d2 = dx * dx + dy * dy;
          if (d2 < 0.01) {
            dx = (Math.random() - 0.5) * 0.1;
            dy = (Math.random() - 0.5) * 0.1;
            d2 = 0.01;
          }
          const dist = Math.sqrt(d2);
          const f = (REPULSION * alpha) / d2;
          const fx = (dx / dist) * f;
          const fy = (dy / dist) * f;
          a.vx += fx;
          a.vy += fy;
          b.vx -= fx;
          b.vy -= fy;
        }
      }
      // Link springs.
      for (const link of links) {
        const s = nodesRef.current.get(link.source);
        const tn = nodesRef.current.get(link.target);
        if (!s || !tn) continue;
        const dx = tn.x - s.x;
        const dy = tn.y - s.y;
        const dist = Math.sqrt(dx * dx + dy * dy) || 0.01;
        const f = (dist - LINK_DISTANCE) * LINK_STRENGTH * alpha;
        const fx = (dx / dist) * f;
        const fy = (dy / dist) * f;
        s.vx += fx;
        s.vy += fy;
        tn.vx -= fx;
        tn.vy -= fy;
      }
      // Center gravity + integrate.
      for (const n of nodes) {
        n.vx += (cx - n.x) * CENTER_GRAVITY * alpha;
        n.vy += (cy - n.y) * CENTER_GRAVITY * alpha;
        n.vx *= DAMPING;
        n.vy *= DAMPING;
        n.vx = Math.max(-MAX_VELOCITY, Math.min(MAX_VELOCITY, n.vx));
        n.vy = Math.max(-MAX_VELOCITY, Math.min(MAX_VELOCITY, n.vy));
        if (n.fx != null && n.fy != null) {
          n.x = n.fx;
          n.y = n.fy;
          n.vx = 0;
          n.vy = 0;
        } else {
          n.x += n.vx;
          n.y += n.vy;
        }
      }
      alpha *= ALPHA_DECAY;
      alphaRef.current = alpha;
      setTick((n) => n + 1);
    }
    rafRef.current = requestAnimationFrame(step);
  }, [size.w, size.h]);

  useEffect(() => {
    if (!visible) return;
    rafRef.current = requestAnimationFrame(step);
    return () => {
      if (rafRef.current != null) cancelAnimationFrame(rafRef.current);
    };
  }, [step, visible]);

  const reheat = () => {
    alphaRef.current = Math.max(alphaRef.current, 0.6);
  };

  // --- coordinate helpers ---------------------------------------------------
  const screenToWorld = (sx: number, sy: number) => {
    const tr = transformRef.current;
    return { x: (sx - tr.x) / tr.k, y: (sy - tr.y) / tr.k };
  };

  const localPoint = useCallback((e: React.PointerEvent | WheelEvent) => {
    const rect = containerRef.current?.getBoundingClientRect();
    return { x: e.clientX - (rect?.left ?? 0), y: e.clientY - (rect?.top ?? 0) };
  }, []);

  // --- pointer interaction --------------------------------------------------
  const onPointerDownNode = (e: React.PointerEvent, node: SimNode) => {
    if (e.button !== 0 || !e.isPrimary) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    dragRef.current = { id: node.id, moved: false };
    const p = localPoint(e);
    const w = screenToWorld(p.x, p.y);
    node.fx = w.x;
    node.fy = w.y;
    reheat();
  };

  const onPointerDownBg = (e: React.PointerEvent) => {
    if (e.button !== 0 || !e.isPrimary) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const p = localPoint(e);
    const tr = transformRef.current;
    panRef.current = { startX: p.x, startY: p.y, ox: tr.x, oy: tr.y };
  };

  const onPointerMove = (e: React.PointerEvent) => {
    if (!e.isPrimary) return;
    const p = localPoint(e);
    if (dragRef.current) {
      const node = nodesRef.current.get(dragRef.current.id);
      if (node) {
        const w = screenToWorld(p.x, p.y);
        node.fx = w.x;
        node.fy = w.y;
        dragRef.current.moved = true;
        reheat();
      }
    } else if (panRef.current) {
      transformRef.current = {
        ...transformRef.current,
        x: panRef.current.ox + (p.x - panRef.current.startX),
        y: panRef.current.oy + (p.y - panRef.current.startY),
      };
      setTick((n) => n + 1);
    }
  };

  const finishInteraction = (select: boolean) => {
    if (dragRef.current) {
      const node = nodesRef.current.get(dragRef.current.id);
      const wasClick = !dragRef.current.moved;
      if (node) {
        // Release the pin so the node rejoins the simulation.
        node.fx = null;
        node.fy = null;
        if (select && wasClick && node.entry) {
          onSelect?.(node.entry);
        }
      }
      dragRef.current = null;
    }
    panRef.current = null;
  };

  const zoomAt = useCallback((factor: number, x: number, y: number) => {
    const tr = transformRef.current;
    const k = Math.max(0.25, Math.min(3, tr.k * factor));
    const ratio = k / tr.k;
    transformRef.current = { k, x: x - (x - tr.x) * ratio, y: y - (y - tr.y) * ratio };
    setTick((n) => n + 1);
  }, []);

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;

    const handleWheel = (e: WheelEvent) => {
      e.preventDefault();
      const p = localPoint(e);
      zoomAt(e.deltaY < 0 ? 1.12 : 1 / 1.12, p.x, p.y);
    };

    el.addEventListener("wheel", handleWheel, { passive: false });
    return () => el.removeEventListener("wheel", handleWheel);
  }, [localPoint, zoomAt]);

  const resetView = () => {
    transformRef.current = { x: 0, y: 0, k: 1 };
    reheat();
    setTick((n) => n + 1);
  };

  // --- search highlighting --------------------------------------------------
  const q = search.trim().toLowerCase();
  const matchIds = useMemo(() => {
    if (!q) return null;
    const ids = new Set<string>();
    for (const node of nodesRef.current.values()) {
      if (node.type === "entry" && node.entry) {
        const e = node.entry;
        if (
          e.title.toLowerCase().includes(q) ||
          e.body.toLowerCase().includes(q) ||
          e.tags.some((tg) => tg.toLowerCase().includes(q))
        ) {
          ids.add(node.id);
        }
      } else if (node.type === "tag" && node.tag?.toLowerCase().includes(q)) {
        ids.add(node.id);
      }
    }
    return ids;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [q, entries]);

  // Neighbors of the hovered node, for highlight.
  const neighborIds = useMemo(() => {
    if (!hoverId) return null;
    const set = new Set<string>([hoverId]);
    for (const l of linksRef.current) {
      if (l.source === hoverId) set.add(l.target);
      if (l.target === hoverId) set.add(l.source);
    }
    return set;
  }, [hoverId]);

  const tr = transformRef.current;
  const nodes = Array.from(nodesRef.current.values());
  const links = linksRef.current;

  const nodeRadius = (n: SimNode) =>
    n.type === "entry" ? 7 + Math.min(6, n.degree) : 4 + Math.min(5, n.degree * 0.8);

  const isDimmed = (id: string): boolean => {
    if (matchIds && !matchIds.has(id)) return true;
    if (neighborIds && !neighborIds.has(id)) return true;
    return false;
  };

  // Place important labels first, then suppress only the ordinary labels that
  // would collide. The graph's physics positions nodes, not their text.
  const visibleLabels = new Set<string>();
  const labelBoxes: LabelBox[] = [];
  const orderedNodes = [...nodes].sort((a, b) => {
    const priority = (n: SimNode) => n.id === hoverId ? 2 : n.entry?.id === selectedId ? 1 : 0;
    return priority(b) - priority(a) || b.degree - a.degree || a.id.localeCompare(b.id);
  });
  for (const n of orderedNodes) {
    const important = n.id === hoverId || n.entry?.id === selectedId;
    if (!important && (isDimmed(n.id) || tr.k < (n.type === "entry" ? 0.9 : 1.35))) {
      continue;
    }
    const x = tr.x + n.x * tr.k;
    const y = tr.y + n.y * tr.k + nodeRadius(n) * tr.k + 11;
    const width = labelWidth(labelText(n));
    const box = { left: x - width / 2 - 3, right: x + width / 2 + 3, top: y - 11, bottom: y + 4 };
    if (
      !important &&
      (box.left < 0 ||
        box.right > size.w ||
        box.top < 0 ||
        box.bottom > size.h ||
        labelBoxes.some((placed) => overlaps(box, placed)) ||
        nodes.some((other) => {
          if (other.id === n.id) return false;
          const cx = tr.x + other.x * tr.k;
          const cy = tr.y + other.y * tr.k;
          const radius = nodeRadius(other) * tr.k + 2;
          return overlaps(box, {
            left: cx - radius,
            right: cx + radius,
            top: cy - radius,
            bottom: cy + radius,
          });
        }))
    ) {
      continue;
    }
    visibleLabels.add(n.id);
    labelBoxes.push(box);
  }

  return (
    <div ref={containerRef} className="relative w-full h-full overflow-hidden">
      <div className="absolute right-3 top-3 z-10 flex items-center gap-0.5 rounded-lg border border-border-theme bg-elevated-bg p-0.5 shadow-sm">
        <HoverInfo content={t("knowledgeView.zoomOut")}>
          <Button variant="ghost" size="icon" className="size-7" aria-label={t("knowledgeView.zoomOut")}
            disabled={tr.k <= 0.25} onClick={() => zoomAt(1 / 1.12, size.w / 2, size.h / 2)}>
            <Minus size={14} aria-hidden="true" />
          </Button>
        </HoverInfo>
        <HoverInfo content={t("knowledgeView.resetGraph")}>
          <Button variant="ghost" size="sm" className="h-7 min-w-12 px-1.5 text-xs tabular-nums"
            aria-label={`${t("knowledgeView.resetGraph")} (${Math.round(tr.k * 100)}%)`} onClick={resetView}>
            {Math.round(tr.k * 100)}%
          </Button>
        </HoverInfo>
        <HoverInfo content={t("knowledgeView.zoomIn")}>
          <Button variant="ghost" size="icon" className="size-7" aria-label={t("knowledgeView.zoomIn")}
            disabled={tr.k >= 3} onClick={() => zoomAt(1.12, size.w / 2, size.h / 2)}>
            <Plus size={14} aria-hidden="true" />
          </Button>
        </HoverInfo>
      </div>

      <svg
        width="100%"
        height="100%"
        className="block touch-none select-none cursor-grab active:cursor-grabbing"
        onPointerDown={onPointerDownBg}
        onPointerMove={onPointerMove}
        onPointerUp={event => { if (event.isPrimary) finishInteraction(true); }}
        onLostPointerCapture={event => { if (event.isPrimary) finishInteraction(false); }}
      >
        <g transform={`translate(${tr.x},${tr.y}) scale(${tr.k})`}>
          {/* Links */}
          {links.map((l, i) => {
            const s = nodesRef.current.get(l.source);
            const t = nodesRef.current.get(l.target);
            if (!s || !t) return null;
            const dim = isDimmed(s.id) && isDimmed(t.id);
            return (
              <line
                key={i}
                x1={s.x}
                y1={s.y}
                x2={t.x}
                y2={t.y}
                stroke={dim ? "#e5e7eb" : "#cbd5e1"}
                strokeWidth={1 / tr.k}
                opacity={dim ? 0.35 : 0.8}
              />
            );
          })}
          {/* Nodes */}
          {nodes.map((n) => {
            const r = nodeRadius(n);
            const dim = isDimmed(n.id);
            const selected = n.entry != null && n.entry.id === selectedId;
            const fill = n.type === "entry" ? kindColor(n.entry?.kind ?? "note") : TAG_COLOR;
            return (
              <HoverInfo key={n.id} content={n.type === "tag" ? `#${n.label}` : n.label} side="right"><g
                transform={`translate(${n.x},${n.y})`}
                opacity={dim ? 0.28 : 1}
                style={{ cursor: n.type === "entry" ? "pointer" : "default" }}
                role={n.entry ? "button" : undefined}
                tabIndex={n.entry && onSelect ? 0 : undefined}
                aria-disabled={n.entry && !onSelect ? true : undefined}
                aria-label={n.type === "tag" ? `#${n.label}` : n.label}
                onKeyDown={event => {
                  if (n.entry && onSelect && (event.key === "Enter" || event.key === " ")) {
                    event.preventDefault();
                    onSelect(n.entry);
                  }
                }}
                onPointerDown={(e) => onPointerDownNode(e, n)}
                onPointerEnter={() => setHoverId(n.id)}
                onPointerLeave={() => setHoverId((h) => (h === n.id ? null : h))}
              >
                <circle
                  r={r}
                  fill={n.type === "tag" ? "#fff" : fill}
                  stroke={n.type === "tag" ? TAG_COLOR : selected ? "#111827" : "#fff"}
                  strokeWidth={(selected ? 3 : n.type === "tag" ? 1.5 : 1.5) / tr.k}
                />
                {selected && (
                  <circle r={r + 4 / tr.k} fill="none" stroke={fill} strokeWidth={1.5 / tr.k} opacity={0.5} />
                )}
              </g></HoverInfo>
            );
          })}
          {/* Labels are drawn above all nodes so hovered and selected titles stay readable. */}
          {orderedNodes.filter((n) => visibleLabels.has(n.id)).reverse().map((n) => (
            <text
              key={`label:${n.id}`}
              x={n.x}
              y={n.y + nodeRadius(n) + 11 / tr.k}
              textAnchor="middle"
              fontSize={11 / tr.k}
              fill={n.type === "tag" ? "#64748b" : "#374151"}
              fontWeight={n.type === "entry" ? 500 : 400}
              stroke="#fff"
              strokeWidth={3 / tr.k}
              strokeLinejoin="round"
              paintOrder="stroke"
              pointerEvents="none"
            >
              {labelText(n)}
            </text>
          ))}
        </g>
      </svg>
    </div>
  );
}

function truncate(s: string, max: number): string {
  return s.length <= max ? s : s.slice(0, max - 1) + "…";
}
