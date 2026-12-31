import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "../../../components/shadcn/dropdown-menu";
import { Checkbox } from "../../../components/shadcn/checkbox";
import {
  X, Plus, Search, Trash2, Star, Download, Upload,
  ChevronDown, ChevronRight, Check, FolderOpen, Image as ImageIcon,
  Folder, Library,
} from "lucide-react";
import { CATEGORY_TREE, findCategoryNode, type CategoryNode } from "../utils/categoryTree";
import { importCanvasMedia, isArtifactReference, useCanvasMediaSrc } from "../utils/canvasMedia";
import {
  onCreativeLibraryChanged,
  readCreativeLibrary,
  writeCreativeLibrary,
  type CreativeItem,
} from "../utils/creativeLibrary";

// ─── Types ───────────────────────────────────────────────────────────────────

type SortKey = "time" | "name" | "manual";
type FilterTab = "all" | "favorite";

// ─── Constants ───────────────────────────────────────────────────────────────

const GRID_PAGE = 24;

// Older library entries stored the original default label instead of a category ID.
function categoryId(category: string) {
  return category === "其他" ? "other" : category;
}

function normalizeTimestamp(t: number | string): number {
  if (typeof t === "number") return t;
  return new Date(t).getTime() || 0;
}

// ─── Component ───────────────────────────────────────────────────────────────

interface Props {
  onClose: () => void;
  onUse?: (item: CreativeItem) => void;
}

export function CreativeLibraryPanel({ onClose, onUse }: Props) {
  const { t } = useTranslation();
  function categoryLabel(category: string) {
    const node = findCategoryNode(CATEGORY_TREE, categoryId(category));
    return node ? t(node.labelKey) : category;
  }
  const [items, setItems] = useState<CreativeItem[]>(() => readCreativeLibrary() ?? []);
  const [search, setSearch] = useState("");
  const [sortKey, setSortKey] = useState<SortKey>("time");
  const [filterTab, setFilterTab] = useState<FilterTab>("all");
  const [selectedCategory, setSelectedCategory] = useState("all");
  const [multiSelect, setMultiSelect] = useState(false);
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());
  const [showAdd, setShowAdd] = useState(false);
  const [visibleCount, setVisibleCount] = useState(GRID_PAGE);
  const [sortOpen, setSortOpen] = useState(false);
  const [expandedCats, setExpandedCats] = useState<Set<string>>(new Set(["environment_design", "tool"]));
  const sentinelRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  // Persist on change：只在内容确实变化时回写，未载入的空初始值不会覆盖库。
  const persistedRef = useRef<string>(JSON.stringify(items));
  useEffect(() => {
    const snapshot = JSON.stringify(items);
    if (snapshot === persistedRef.current) return;
    persistedRef.current = snapshot;
    writeCreativeLibrary(items);
  }, [items]);

  // 其他入口（节点工具栏存素材、旧数据迁移完成）改动库时同步到面板。
  useEffect(
    () =>
      onCreativeLibraryChanged(() => {
        const next = readCreativeLibrary() ?? [];
        persistedRef.current = JSON.stringify(next);
        setItems(next);
      }),
    [],
  );

  // Escape to close
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      if (showAdd) setShowAdd(false);
      else if (sortOpen) setSortOpen(false);
      else onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose, showAdd, sortOpen]);

  // Infinite scroll
  useEffect(() => {
    const el = sentinelRef.current;
    if (!el) return;
    const obs = new IntersectionObserver(
      (entries) => { if (entries[0].isIntersecting) setVisibleCount((c) => c + GRID_PAGE); },
      { rootMargin: "200px" },
    );
    obs.observe(el);
    return () => obs.disconnect();
  }, []);

  // Filtered + sorted
  const filtered = useMemo(() => {
    let result = items.filter((item) => {
      const matchSearch = !search || item.name.toLowerCase().includes(search.toLowerCase()) || (item.prompt ?? "").toLowerCase().includes(search.toLowerCase());
      const matchCategory = selectedCategory === "all" || categoryId(item.category) === selectedCategory;
      const matchFavorite = filterTab === "all" || item.isFavorite;
      return matchSearch && matchCategory && matchFavorite;
    });

    if (sortKey === "time") {
      result.sort((a, b) => normalizeTimestamp(b.createdAt) - normalizeTimestamp(a.createdAt));
    } else if (sortKey === "name") {
      result.sort((a, b) => a.name.localeCompare(b.name, "zh"));
    }
    // manual: keep order field or insertion order
    return result;
  }, [items, search, selectedCategory, filterTab, sortKey]);

  const visible = filtered.slice(0, visibleCount);

  // Category counts
  const categoryCounts = useMemo(() => {
    const counts: Record<string, number> = { all: items.length };
    for (const item of items) {
      const id = categoryId(item.category);
      counts[id] = (counts[id] || 0) + 1;
    }
    return counts;
  }, [items]);

  // Actions
  const toggleFavorite = useCallback((id: string) => {
    setItems((prev) => prev.map((it) => it.id === id ? { ...it, isFavorite: !it.isFavorite } : it));
  }, []);

  const deleteItem = useCallback((id: string) => {
    setItems((prev) => prev.filter((it) => it.id !== id));
    setSelectedIds((prev) => { const n = new Set(prev); n.delete(id); return n; });
  }, []);

  const deleteSelected = useCallback(() => {
    if (!selectedIds.size) return;
    setItems((prev) => prev.filter((it) => !selectedIds.has(it.id)));
    setSelectedIds(new Set());
    setMultiSelect(false);
  }, [selectedIds]);

  const toggleSelect = useCallback((id: string) => {
    setSelectedIds((prev) => {
      const n = new Set(prev);
      if (n.has(id)) n.delete(id); else n.add(id);
      return n;
    });
  }, []);

  const selectAll = useCallback(() => {
    setSelectedIds(new Set(filtered.map((it) => it.id)));
  }, [filtered]);

  const clearSelection = useCallback(() => {
    setSelectedIds(new Set());
  }, []);

  const toggleExpanded = (key: string) => {
    setExpandedCats((prev) => {
      const n = new Set(prev);
      if (n.has(key)) n.delete(key); else n.add(key);
      return n;
    });
  };

  const renderSidebarTree = (nodes: CategoryNode[], depth: number): React.ReactNode =>
    nodes.map((node) => {
      const hasChildren = node.children && node.children.length > 0;
      const isExpanded = expandedCats.has(node.key);
      const isActive = selectedCategory === node.key;
      const count = categoryCounts[node.key] || 0;
      const indent = depth * 12;

      return (
        <div key={node.key}>
          <button
            onClick={() => {
              setSelectedCategory(node.key);
              setVisibleCount(GRID_PAGE);
              if (hasChildren) toggleExpanded(node.key);
            }}
            className="flex w-full items-center justify-between rounded-[9px] px-2 py-1.5 text-xs transition-colors"
            style={{
              paddingLeft: 8 + indent,
              background: isActive ? "var(--wf-accent-soft)" : "transparent",
              color: isActive ? "var(--wf-accent-text)" : "rgba(255,255,255,0.7)",
            }}
          >
            <span className="flex items-center gap-1.5 min-w-0">
              {hasChildren ? (
                <ChevronRight className="h-4 w-4 shrink-0 transition-transform" style={{ transform: isExpanded ? "rotate(90deg)" : "none" }} />
              ) : (
                <span className="w-3" />
              )}
              <node.icon className="h-4 w-4 shrink-0" />
              <span className="truncate">{t(node.labelKey)}</span>
            </span>
            <span className="text-[10px] shrink-0 ml-1" style={{ color: "rgba(255,255,255,0.35)" }}>{count}</span>
          </button>
          {hasChildren && isExpanded && renderSidebarTree(node.children!, depth + 1)}
        </div>
      );
    });

  const handleUse = useCallback((item: CreativeItem) => {
    onUse?.(item);
    onClose();
  }, [onUse, onClose]);

  const handleAddItem = useCallback((item: Omit<CreativeItem, "id" | "createdAt">) => {
    const newItem: CreativeItem = {
      ...item,
      id: `creative-${Date.now()}`,
      createdAt: Date.now(),
    };
    setItems((prev) => [newItem, ...prev]);
    setShowAdd(false);
  }, []);

  const handleExport = useCallback(() => {
    const data = JSON.stringify(items, null, 2);
    const blob = new Blob([data], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `creative_library_${new Date().toISOString().slice(0, 10)}.json`;
    a.click();
    URL.revokeObjectURL(url);
  }, [items]);

  const handleImport = useCallback(() => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = ".json";
    input.onchange = async () => {
      const file = input.files?.[0];
      if (!file) return;
      try {
        const text = await file.text();
        const imported: CreativeItem[] = JSON.parse(text);
        if (!Array.isArray(imported)) return;
        const existingIds = new Set(items.map((it) => it.id));
        const newItems = imported
          .filter((it) => !existingIds.has(it.id))
          .map((it) => ({ ...it, id: it.id || `creative-${Date.now()}-${Math.random().toString(36).slice(2, 8)}` }));
        setItems((prev) => [...newItems, ...prev]);
      } catch { /* invalid file */ }
    };
    input.click();
  }, [items]);

  // ── Render ──────────────────────────────────────────────────────────────

  return createPortal(
    <div
      inert={showAdd}
      className="wf-floating-layer fixed inset-0 flex flex-col"
      style={{ zIndex: 10000, background: "var(--wf-base)" }}
      onMouseDown={(e) => e.stopPropagation()}
      onDoubleClick={(e) => e.stopPropagation()}
      onContextMenu={(e) => e.stopPropagation()}
    >
      {/* Header */}
      <div className="flex h-14 shrink-0 items-center justify-between px-6" style={{ background: "var(--wf-panel)", borderBottom: "1px solid rgba(255,255,255,0.08)" }}>
        <div className="flex items-center gap-2">
          <Library className="h-4 w-4" style={{ color: "var(--wf-accent-text)" }} />
          <span className="text-base font-semibold" style={{ color: "rgba(255,255,255,0.9)" }}>{t("canvas.creativeLibrary.title")}</span>
        </div>
        <button aria-label={t("canvas.creativeLibrary.close")} onClick={onClose} className="ui-icon-button flex size-8">
          <X className="h-4 w-4" style={{ color: "rgba(255,255,255,0.7)" }} />
        </button>
      </div>

      {/* Toolbar */}
      <div className="flex min-h-[54px] shrink-0 flex-wrap items-center justify-between gap-2 whitespace-nowrap px-4 py-2.5" style={{ borderBottom: "1px solid rgba(255,255,255,0.06)", background: "var(--wf-panel)" }}>
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          {/* Search */}
          <div className="relative">
            <Search className="absolute left-2.5 top-1/2 h-4 w-4 -translate-y-1/2" style={{ color: "rgba(255,255,255,0.4)" }} />
            <input
              ref={searchRef}
              value={search}
              onChange={(e) => { setSearch(e.target.value); setVisibleCount(GRID_PAGE); }}
              placeholder={t("canvas.creativeLibrary.searchPlaceholder")}
              aria-label={t("canvas.creativeLibrary.searchAria")} className="h-[34px] rounded-xl pl-8 pr-3 text-xs focus-visible:border-white/40"
              style={{ width: 220, background: "var(--wf-panel)", border: "1px solid rgba(255,255,255,0.08)", color: "rgba(255,255,255,0.85)" }}
            />
          </div>

          <DropdownMenu open={sortOpen} onOpenChange={setSortOpen}>
            <DropdownMenuTrigger asChild>
              <button aria-label={t("canvas.creativeLibrary.sortAria")} className="flex h-8 items-center gap-1 rounded-full border border-white/[0.08] px-3 text-[13px] hover:bg-white/10">
                {sortKey === "time" ? t("canvas.creativeLibrary.sort.time") : sortKey === "name" ? t("canvas.creativeLibrary.sort.name") : t("canvas.creativeLibrary.sort.manual")}
                <ChevronDown className="size-4 text-[var(--wf-muted)]" />
              </button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" motionTone="compact" className="wf-floating-layer !z-[11000] !min-w-[132px] !rounded-[14px] !border-white/10 !bg-[var(--wf-panel)] !p-1.5">
              {(["time", "name", "manual"] as SortKey[]).map((k) => (
                <DropdownMenuItem
                  key={k}
                  aria-current={sortKey === k}
                  onSelect={() => setSortKey(k)}
                  className="!h-9 !rounded-[10px] !text-white data-[highlighted]:!bg-white/10"
                >
                  {k === "time" ? t("canvas.creativeLibrary.sort.time") : k === "name" ? t("canvas.creativeLibrary.sort.name") : t("canvas.creativeLibrary.sort.manual")}
                  {sortKey === k && <Check aria-hidden className="ml-auto size-4" />}
                </DropdownMenuItem>
              ))}
            </DropdownMenuContent>
          </DropdownMenu>

          {/* Multi-select */}
          <button
            aria-pressed={multiSelect}
            onClick={() => { setMultiSelect(!multiSelect); setSelectedIds(new Set()); }}
            className="flex h-8 items-center gap-1 rounded-full px-3 text-[13px] transition-colors hover:bg-white/10"
            style={{ color: multiSelect ? "var(--wf-accent-text)" : "rgba(255,255,255,0.7)", border: "1px solid rgba(255,255,255,0.08)" }}
          >
            <Check className="h-4 w-4" />
            {t("canvas.creativeLibrary.multiSelect")}
          </button>

          {/* Filter tabs */}
          <div className="flex items-center gap-1">
            {(["all", "favorite"] as FilterTab[]).map((key) => (
              <button
                key={key}
                aria-pressed={filterTab === key}
                onClick={() => setFilterTab(key)}
                className="flex h-8 items-center gap-1 rounded-xl px-3 text-[13px] font-medium transition-colors"
                style={{
                  background: filterTab === key ? "var(--wf-accent-soft)" : "transparent",
                  color: filterTab === key ? "var(--wf-accent-text)" : "rgba(255,255,255,0.5)",
                }}
              >
                {key === "favorite" && <Star className="h-4 w-4" style={{ fill: filterTab === "favorite" ? "#fbbf24" : "none", color: filterTab === "favorite" ? "#fbbf24" : "currentColor" }} />}
                {key === "all" ? t("canvas.creativeLibrary.filter.all") : t("canvas.creativeLibrary.filter.favorite")}
              </button>
            ))}
          </div>
        </div>

        <div className="ml-auto flex flex-wrap items-center justify-end gap-2">
          {multiSelect && selectedIds.size > 0 && (
            <div className="flex items-center gap-2 mr-2">
              <span className="text-xs" style={{ color: "rgba(255,255,255,0.5)" }}>{t("canvas.creativeLibrary.selected", { count: selectedIds.size })}</span>
              <button onClick={selectAll} className="text-xs hover:text-white/80" style={{ color: "rgba(255,255,255,0.5)" }}>{t("canvas.creativeLibrary.selectAll")}</button>
              <button onClick={clearSelection} className="text-xs hover:text-white/80" style={{ color: "rgba(255,255,255,0.5)" }}>{t("canvas.creativeLibrary.cancelSelection")}</button>
              <button onClick={deleteSelected} className="flex items-center gap-1 rounded-lg px-2 py-1 text-xs hover:bg-red-500/20" style={{ color: "#ef4444" }}>
                <Trash2 className="h-4 w-4" /> {t("canvas.creativeLibrary.delete")}
              </button>
            </div>
          )}
          <button onClick={handleImport} className="flex h-8 items-center gap-1 rounded-full px-3 text-[13px] transition-colors hover:bg-white/10" style={{ color: "rgba(255,255,255,0.7)" }}>
            <Upload className="h-4 w-4" /> {t("canvas.creativeLibrary.import")}
          </button>
          <button onClick={handleExport} className="flex h-8 items-center gap-1 rounded-full px-3 text-[13px] transition-colors hover:bg-white/10" style={{ color: "rgba(255,255,255,0.7)" }}>
            <Download className="h-4 w-4" /> {t("canvas.creativeLibrary.export")}
          </button>
          <button
            onClick={() => setShowAdd(true)}
            className="flex h-8 items-center gap-1 rounded-full px-3 text-[13px] font-medium transition-colors"
            style={{ background: "var(--wf-accent)", color: "white" }}
          >
            <Plus className="h-4 w-4" /> {t("canvas.creativeLibrary.add")}
          </button>
        </div>
      </div>

      {/* Body: sidebar + grid */}
      <div className="flex flex-1 overflow-hidden">
        {/* Sidebar */}
        <div className="creative-sidebar-scroll flex shrink-0 flex-col overflow-y-auto px-2 py-2.5" style={{ width: "min(208px, 42vw)", background: "var(--wf-nav)", borderRight: "1px solid rgba(255,255,255,0.06)" }}>
          <div className="px-3 mb-2 text-[10px] font-medium uppercase tracking-wider" style={{ color: "rgba(255,255,255,0.35)" }}>{t("canvas.creativeLibrary.category")}</div>
          <button
            onClick={() => { setSelectedCategory("all"); setVisibleCount(GRID_PAGE); }}
            className="flex min-h-7 items-center justify-between rounded-[9px] px-2 py-1.5 text-xs transition-colors"
            style={{
              background: selectedCategory === "all" ? "var(--wf-accent-soft)" : "transparent",
              color: selectedCategory === "all" ? "var(--wf-accent-text)" : "rgba(255,255,255,0.7)",
            }}
          >
            <span className="flex items-center gap-1.5"><Folder className="h-4 w-4" /><span>{t("canvas.creativeLibrary.filter.all")}</span></span>
            <span className="text-[10px]" style={{ color: "rgba(255,255,255,0.35)" }}>{items.length}</span>
          </button>
          {renderSidebarTree(CATEGORY_TREE, 0)}
        </div>

        {/* Main grid */}
        <div className="min-w-0 flex-1 overflow-y-auto p-4 text-center">
          {visible.length === 0 ? (
            <div className="flex flex-col items-center justify-center py-20">
              <FolderOpen className="mb-3 h-12 w-12" style={{ color: "rgba(255,255,255,0.15)" }} />
              <div className="text-sm font-medium" style={{ color: "rgba(255,255,255,0.4)" }}>
                {items.length === 0 ? t("canvas.creativeLibrary.empty") : t("canvas.creativeLibrary.notFound")}
              </div>
              <div className="mt-1 text-xs" style={{ color: "rgba(255,255,255,0.3)" }}>
                {items.length === 0 ? t("canvas.creativeLibrary.emptyHint") : t("canvas.creativeLibrary.searchHint")}
              </div>
            </div>
          ) : (
            <div className="grid grid-cols-1 gap-3 text-left min-[490px]:grid-cols-2 sm:grid-cols-3 lg:grid-cols-4 xl:grid-cols-5">
              {visible.map((item) => (
                <div
                  key={item.id}
                  className="group relative rounded-xl overflow-hidden transition-all hover:ring-1 hover:ring-white/10"
                  style={{ background: "rgba(255,255,255,0.03)", border: "1px solid rgba(255,255,255,0.06)" }}
                >
                  {/* Thumbnail */}
                  <div className="relative" style={{ aspectRatio: "4/3", background: "rgba(255,255,255,0.02)" }}>
                    {item.imageUrl ? (
                      <MediaThumb reference={item.imageUrl} alt={item.name} />
                    ) : (
                      <div className="flex h-full w-full items-center justify-center">
                        <ImageIcon className="h-8 w-8" style={{ color: "rgba(255,255,255,0.1)" }} />
                      </div>
                    )}

                    {/* Hover overlay */}
                    <div className="absolute inset-0 flex items-center justify-center gap-2 opacity-0 transition-opacity group-hover:opacity-100" style={{ background: "rgba(0,0,0,0.5)" }}>
                      <button
                        onClick={() => toggleFavorite(item.id)}
                        className="ui-icon-button flex size-8 transition-colors"
                        style={{ background: "rgba(255,255,255,0.15)" }}
                      >
                        <Star className="h-4 w-4" style={{ color: item.isFavorite ? "#fbbf24" : "white", fill: item.isFavorite ? "#fbbf24" : "none" }} />
                      </button>
                      <button
                        onClick={() => handleUse(item)}
                        className="ui-icon-button flex size-8 transition-colors"
                        style={{ background: "rgba(4,133,247,0.6)" }}
                      >
                        <Check className="h-4 w-4" style={{ color: "white" }} />
                      </button>
                      <button
                        onClick={() => deleteItem(item.id)}
                        className="flex size-8 shrink-0 items-center justify-center rounded-xl transition-colors hover:bg-red-500/40"
                        style={{ background: "rgba(255,255,255,0.15)" }}
                      >
                        <Trash2 className="h-4 w-4" style={{ color: "white" }} />
                      </button>
                    </div>

                    {/* Multi-select checkbox */}
                    {multiSelect && (
                      <Checkbox
                        aria-label={t("canvas.creativeLibrary.selectItem", { name: item.name })}
                        checked={selectedIds.has(item.id)}
                        onCheckedChange={() => toggleSelect(item.id)}
                        className="absolute top-2 left-2 h-5 w-5"
                      />
                    )}

                    {/* Favorite badge */}
                    {item.isFavorite && !multiSelect && (
                      <div className="absolute top-2 right-2">
                        <Star className="h-4 w-4" style={{ color: "#fbbf24", fill: "#fbbf24" }} />
                      </div>
                    )}
                  </div>

                  {/* Info */}
                  <div className="p-2.5">
                    <div className="truncate text-xs font-medium" style={{ color: "rgba(255,255,255,0.85)" }}>{item.name}</div>
                    <div className="mt-0.5 flex items-center justify-between">
                      <span className="text-[10px]" style={{ color: "rgba(4,133,247,0.7)" }}>{categoryLabel(item.category)}</span>
                      <button
                        onClick={() => handleUse(item)}
                        className="rounded px-2 py-0.5 text-[10px] font-medium transition-colors hover:bg-white/10"
                        style={{ background: "var(--wf-accent-soft)", color: "var(--wf-accent-text)" }}
                      >
                        {t("canvas.creativeLibrary.use")}
                      </button>
                    </div>
                  </div>
                </div>
              ))}
            </div>
          )}
          <div ref={sentinelRef} className="h-1" />
        </div>
      </div>

      {/* Add modal */}
      {showAdd && <AddCreativeModal onClose={() => setShowAdd(false)} onSave={handleAddItem} />}
    </div>,
    document.body,
  );
}

// ─── Add Modal ───────────────────────────────────────────────────────────────

function AddCreativeModal({ onClose, onSave }: { onClose: () => void; onSave: (item: Omit<CreativeItem, "id" | "createdAt">) => void }) {
  const { t } = useTranslation();
  const [name, setName] = useState("");
  const [category, setCategory] = useState("other");
  const [prompt, setPrompt] = useState("");
  const [imageUrl, setImageUrl] = useState("");
  const [dragOver, setDragOver] = useState(false);

  const handleFile = (file: File) => {
    if (!file.type.startsWith("image/")) return;
    const reader = new FileReader();
    reader.onload = () => setImageUrl(reader.result as string);
    reader.readAsDataURL(file);
  };

  const handleSave = async () => {
    if (!name.trim()) return;
    let reference = imageUrl;
    if (imageUrl && !isArtifactReference(imageUrl)) {
      try {
        reference = await importCanvasMedia("image", { dataUrl: imageUrl, fileName: `${name.trim()}.png` });
      } catch (error) {
        console.error("[canvas] 创意库图片入库失败:", error);
        return;
      }
    }
    onSave({ name: name.trim(), category, prompt: prompt.trim() || undefined, imageUrl: reference || undefined });
  };

  return createPortal(
    <div className="wf-floating-layer fixed inset-0 flex items-center justify-center" style={{ zIndex: 10001, background: "rgba(0,0,0,0.6)" }} onMouseDown={(e) => e.stopPropagation()} onDoubleClick={(e) => e.stopPropagation()} onContextMenu={(e) => e.stopPropagation()}>
      <div role="dialog" aria-modal="true" aria-label={t("canvas.creativeLibrary.addDialog.title")} className="flex max-w-[calc(100vw-32px)] flex-col rounded-[22px]" style={{ width: 560, maxHeight: "85vh", background: "var(--wf-panel)", border: "1px solid rgba(255,255,255,0.08)" }}>
        <div className="flex h-[61px] shrink-0 items-center justify-between px-5" style={{ borderBottom: "1px solid rgba(255,255,255,0.08)" }}>
          <span className="text-base font-semibold">{t("canvas.creativeLibrary.addDialog.title")}</span>
          <button aria-label={t("canvas.creativeLibrary.addDialog.close")} onClick={onClose} className="ui-icon-button flex size-8">
            <X className="h-4 w-4" style={{ color: "rgba(255,255,255,0.6)" }} />
          </button>
        </div>

        <div className="min-h-0 flex-1 overflow-y-auto p-5">
          {/* Image upload */}
          <button type="button" aria-label={t("canvas.creativeLibrary.addDialog.upload")}
            className="mb-3.5 flex w-full items-center justify-center overflow-hidden rounded-2xl"
            style={{ height: 160, border: `1px dashed ${dragOver ? "var(--wf-accent-text)" : "rgba(255,255,255,0.12)"}`, background: "rgba(255,255,255,0.02)" }}
            onDragOver={(e) => { e.preventDefault(); setDragOver(true); }}
            onDragLeave={() => setDragOver(false)}
            onDrop={(e) => { e.preventDefault(); setDragOver(false); handleFile(e.dataTransfer.files[0]); }}
            onClick={() => { const i = document.createElement("input"); i.type = "file"; i.accept = "image/*"; i.onchange = () => i.files?.[0] && handleFile(i.files[0]); i.click(); }}
          >
            {imageUrl ? (
              <img src={imageUrl} alt="preview" className="h-full w-full object-cover" />
            ) : (
              <div className="text-center">
                <ImageIcon className="mx-auto mb-1 h-8 w-8" style={{ color: "rgba(255,255,255,0.2)" }} />
                <div className="text-xs" style={{ color: "rgba(255,255,255,0.4)" }}>{t("canvas.creativeLibrary.addDialog.dropHint")}</div>
              </div>
            )}
          </button>

          <input autoFocus aria-label={t("canvas.creativeLibrary.addDialog.nameAria")} value={name} onChange={(e) => setName(e.target.value)} placeholder={t("canvas.creativeLibrary.addDialog.namePlaceholder")} className="mb-3.5 block h-10 w-full rounded-xl px-3 text-sm" style={{ background: "rgba(255,255,255,0.05)", border: "1px solid rgba(255,255,255,0.08)", color: "rgba(255,255,255,0.85)" }} />

          <div className="mb-3.5">
            <div className="mb-1.5 text-xs text-[var(--wf-muted)]">{t("canvas.creativeLibrary.addDialog.chooseCategory")}</div>
            <div className="h-[198px] overflow-y-auto rounded-xl" style={{ background: "rgba(255,255,255,0.02)", border: "1px solid rgba(255,255,255,0.08)" }}>
              {(() => {
                const renderTree = (nodes: CategoryNode[], depth: number): React.ReactNode =>
                  nodes.map((node) => {
                    const hasChildren = node.children && node.children.length > 0;
                    const isActive = category === node.key;
                    const indent = depth * 12;
                    return (
                      <div key={node.key}>
                        <button
                          type="button"
                          onClick={() => setCategory(node.key)}
                          className="flex w-full items-center gap-1.5 px-2 py-1.5 text-xs transition-colors hover:bg-white/5"
                          style={{
                            paddingLeft: 8 + indent,
                            background: isActive ? "var(--wf-accent-soft)" : "transparent",
                            color: isActive ? "var(--wf-accent-text)" : "rgba(255,255,255,0.7)",
                          }}
                        >
                          <node.icon className="h-4 w-4 shrink-0" />
                          <span className="truncate">{t(node.labelKey)}</span>
                        </button>
                        {hasChildren && renderTree(node.children!, depth + 1)}
                      </div>
                    );
                  });
                return renderTree(CATEGORY_TREE, 0);
              })()}
            </div>
          </div>

          <textarea value={prompt} onChange={(e) => setPrompt(e.target.value)} placeholder={t("canvas.creativeLibrary.addDialog.promptPlaceholder")} rows={4} aria-label={t("canvas.creativeLibrary.addDialog.promptAria")} className="block h-[84px] w-full resize-none rounded-xl p-3 text-xs" style={{ background: "rgba(255,255,255,0.05)", border: "1px solid rgba(255,255,255,0.08)", color: "rgba(255,255,255,0.85)" }} />
        </div>

        <div className="flex shrink-0 justify-end gap-2 px-5 py-3" style={{ borderTop: "1px solid rgba(255,255,255,0.08)" }}>
          <button onClick={onClose} className="h-8 rounded-full px-3 text-sm transition-colors hover:bg-white/10">{t("canvas.creativeLibrary.addDialog.cancel")}</button>
          <button onClick={handleSave} disabled={!name.trim()} className="h-8 rounded-full px-3 text-sm font-medium disabled:opacity-40" style={{ background: "var(--wf-accent)", color: "white" }}>{t("canvas.creativeLibrary.addDialog.save")}</button>
        </div>
      </div>
    </div>,
    document.body,
  );
}

function MediaThumb({ reference, alt }: { reference: string; alt: string }) {
  const src = useCanvasMediaSrc(reference);
  if (!src) return null;
  return (
    <img
      src={src}
      alt={alt}
      loading="lazy"
      decoding="async"
      className="h-full w-full object-cover"
      style={{ pointerEvents: "none" }}
    />
  );
}
