import { HoverInfo } from "./ui/HoverInfo";
import { useContext, useEffect, useMemo, useRef, useState } from "react";
import { Brain, Notebook, Terminal, TriangleAlert, Wrench, type LucideIcon, Inbox, List, Network, Pencil, Plus, RotateCw, Search, SlidersHorizontal, Trash2, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { ResizablePanel, ResizablePanels } from "./arc/resizable-panels/resizable-panels";
import { RESIZABLE_LAYOUT_PRESETS } from "./arc/resizable-panels/layout-presets";
import type { KnowledgeEntry, KnowledgeDraft, KnowledgeSummary } from "../types";
import {
  kbSummaries,
  kbGet,
  kbSave,
  kbDelete,
  kbSetPassive,
  kbPassiveEnabled,
  kbListDrafts,
  kbAcceptDraft,
  kbDiscardDraft,
  kbSetAutoCapture,
  kbAutoCaptureEnabled,
} from "../api";
import { message } from "./message";
import { KnowledgeGraph, preloadGraph } from "./KnowledgeGraph";
import { LoadMore } from "./ui/ListBatch";
import { Button } from "./shadcn/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "./shadcn/dialog";
import { Input } from "./shadcn/input";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "./shadcn/popover";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "./shadcn/select";
import { Textarea } from "./shadcn/textarea";
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from "./shadcn/tooltip";
import "./KnowledgeView.css";
import { ToggleSwitchRow } from "./ui/ToggleSwitch";
import { SurfaceVisibility } from "./ui/SurfaceVisibility";
import { Drawer, DrawerContent, useDrawerItem } from "./arc/drawer/drawer";

const EDITOR_FIELD = "rounded-xl border-transparent bg-ui-tint shadow-none";
const KINDS = ["pitfall", "solution", "command", "config", "note", "memory"] as const;

// Map an entry kind to an icon + accent color.
function visualFor(kind: string): { icon: LucideIcon; bg: string } {
  const map: Record<string, { icon: LucideIcon; bg: string }> = {
    pitfall: { icon: TriangleAlert, bg: "bg-red-100 text-red-600" },
    solution: { icon: Wrench, bg: "bg-green-100 text-green-600" },
    command: { icon: Terminal, bg: "bg-gray-100 text-gray-700" },
    config: { icon: SlidersHorizontal, bg: "bg-blue-100 text-blue-600" },
    note: { icon: Notebook, bg: "bg-yellow-100 text-yellow-700" },
    memory: { icon: Brain, bg: "bg-violet-100 text-violet-600" },
  };
  return map[kind] ?? { icon: Notebook, bg: "bg-gray-100 text-gray-600" };
}

// Legend dot colors mirror KnowledgeGraph's KIND_COLOR.
const KIND_DOT: Record<string, string> = {
  pitfall: "bg-red-600",
  solution: "bg-green-600",
  command: "bg-gray-600",
  config: "bg-blue-600",
  note: "bg-yellow-600",
  memory: "bg-violet-600",
};

const EMPTY_DRAFT: KnowledgeDraft = {
  title: "",
  body: "",
  kind: "note",
  tags: [],
  scope: "global",
};

type ViewMode = "graph" | "list";

export function KnowledgeView() {
  const { t } = useTranslation();
  const visible = useContext(SurfaceVisibility);
  const [drawerContainer, setDrawerContainer] = useState<HTMLDivElement | null>(null);
  const [search, setSearch] = useState("");
  const [entries, setEntries] = useState<KnowledgeSummary[]>([]);
  const [total, setTotal] = useState(0);
  const [draftCount, setDraftCount] = useState(0);
  const [draftLoading, setDraftLoading] = useState(false);
  const [revision, setRevision] = useState(0);
  const [rescan, setRescan] = useState(false);
  const listRequest = useRef(0);
  const detailRequest = useRef(0);
  const [loading, setLoading] = useState(true);
  const [selected, setSelected] = useState<KnowledgeEntry | null>(null);
  const [passive, setPassive] = useState(true);
  const [drafts, setDrafts] = useState<KnowledgeEntry[]>([]);
  const [autoCapture, setAutoCapture] = useState(true);
  const [mode, setMode] = useState<ViewMode>("list");
  const [legend, setLegend] = useState<{ kinds: string[]; hasTags: boolean }>();
  const [showDrafts, setShowDrafts] = useState(false);
  const [showSettings, setShowSettings] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<KnowledgeEntry | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [saving, setSaving] = useState(false);
  const returnFocus = useRef<Element | null>(null);
  const newButtonRef = useRef<HTMLButtonElement>(null);
  const deleteCancelRef = useRef<HTMLButtonElement>(null);
  const draftsCloseRef = useRef<HTMLButtonElement>(null);
  const draftsButtonRef = useRef<HTMLButtonElement>(null);
  const settingsButtonRef = useRef<HTMLButtonElement>(null);
  const deletingEntryButtonRef = useRef<HTMLButtonElement>(null);

  // Editor state (used for both create and edit).
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState<KnowledgeDraft>(EMPTY_DRAFT);
  const [tagsInput, setTagsInput] = useState("");

  function refresh(reload = false) {
    setRescan(reload);
    setRevision(value => value + 1);
  }

  async function loadPage(offset: number, reload = false) {
    const request = ++listRequest.current;
    setLoading(true);
    try {
      const result = await kbSummaries(search.trim(), offset, false, reload);
      if (request !== listRequest.current) return;
      setEntries(previous => offset ? [...previous, ...result.entries] : result.entries);
      setTotal(result.total);
      setDraftCount(result.draft_count);
    } catch (error) {
      if (request === listRequest.current) message.error(t("knowledgeView.loadFailed", { error: String(error) }));
    } finally {
      if (request === listRequest.current) setLoading(false);
    }
  }

  useEffect(() => {
    setEntries([]);
    setLegend(undefined);
    setLoading(true);
    const timer = window.setTimeout(() => {
      void loadPage(0, rescan);
      setRescan(false);
    }, search.trim() ? 180 : 0);
    return () => { window.clearTimeout(timer); listRequest.current++; detailRequest.current++; };
  }, [search, revision]);

  useEffect(() => {
    if (!visible || !entries.length) return;
    const id = window.setTimeout(preloadGraph, 0);
    return () => window.clearTimeout(id);
  }, [visible, entries.length]);

  useEffect(() => {
    if (!showDrafts || !visible) return;
    let active = true;
    setDraftLoading(true);
    kbListDrafts().then(rows => {
      if (active) { setDrafts(rows); setDraftCount(rows.length); }
    }).catch(error => {
      if (active) message.error(t("knowledgeView.loadFailed", { error: String(error) }));
    }).finally(() => { if (active) setDraftLoading(false); });
    return () => { active = false; };
  }, [showDrafts, visible, revision, t]);

  useEffect(() => {
    if (!showSettings) return;
    kbPassiveEnabled().then(setPassive).catch(() => {});
    kbAutoCaptureEnabled().then(setAutoCapture).catch(() => {});
  }, [showSettings]);

  // Distinct kinds present, for the graph legend.
  const presentKinds = useMemo(() => {
    const set = new Set(legend?.kinds ?? entries.map(e => e.kind));
    return KINDS.filter((k) => set.has(k));
  }, [entries, legend]);

  const panelOpen = !!selected || editing;
  const selectedId = selected?.id;
  const panelItem = useMemo(() => panelOpen ? { selected, editing } : null, [panelOpen, selected, editing]);
  const detail = useDrawerItem(panelItem);
  const detailEntry = detail?.selected;
  const detailEditing = detail?.editing;
  const [reader, setReader] = useState<HTMLDivElement | null>(null);
  useEffect(() => {
    if (showDrafts) draftsCloseRef.current?.focus();
  }, [showDrafts]);
  useEffect(() => {
    if (deleteTarget) deleteCancelRef.current?.focus();
  }, [deleteTarget]);

  async function selectEntry(summary: KnowledgeSummary) {
    const request = ++detailRequest.current;
    returnFocus.current = document.activeElement;
    try {
      const entry = await kbGet(summary.id);
      if (request !== detailRequest.current) return;
      if (entry) setSelected(entry);
      else message.error(t("knowledgeView.missingEntry"));
    } catch (error) {
      if (request === detailRequest.current) message.error(t("knowledgeView.loadFailed", { error: String(error) }));
    }
  }

  function closePanel() {
    if (saving) return;
    if (editing && selected) {
      setEditing(false);
      return;
    }
    dismissPanel();
  }

  function dismissPanel() {
    detailRequest.current++;
    if (saving) return;
    setSelected(null);
    setEditing(false);
  }

  function restorePanelFocus() {
    const element = returnFocus.current;
    if ((element instanceof HTMLElement || element instanceof SVGElement) && element.isConnected) {
      element.focus({ preventScroll: true });
    } else {
      newButtonRef.current?.focus({ preventScroll: true });
    }
  }

  function openNew() {
    detailRequest.current++;
    returnFocus.current = document.activeElement;
    setDraft(EMPTY_DRAFT);
    setTagsInput("");
    setSelected(null);
    setEditing(true);
  }

  function openEdit(entry: KnowledgeEntry) {
    setDraft({
      title: entry.title,
      body: entry.body,
      kind: entry.kind,
      tags: entry.tags,
      scope: entry.scope,
    });
    setTagsInput(entry.tags.join(", "));
    setSelected(entry);
    setEditing(true);
  }

  async function onTogglePassive() {
    const next = !passive;
    try {
      const state = await kbSetPassive(next);
      setPassive(state);
      message.success(state ? t("knowledgeView.passiveOn") : t("knowledgeView.passiveOff"));
    } catch (e: any) {
      message.error(t("knowledgeView.saveFailed", { error: e?.message ?? e }));
    }
  }

  async function onToggleAutoCapture() {
    const next = !autoCapture;
    try {
      const state = await kbSetAutoCapture(next);
      setAutoCapture(state);
      message.success(state ? t("knowledgeView.autoCaptureOn") : t("knowledgeView.autoCaptureOff"));
    } catch (e: any) {
      message.error(t("knowledgeView.saveFailed", { error: e?.message ?? e }));
    }
  }

  async function onAcceptDraft(draftEntry: KnowledgeEntry) {
    try {
      await kbAcceptDraft(draftEntry.id);
      message.success(t("knowledgeView.draftAccepted"));
      refresh();
    } catch (e: any) {
      message.error(t("knowledgeView.saveFailed", { error: e?.message ?? e }));
    }
  }

  async function onDiscardDraft(draftEntry: KnowledgeEntry) {
    try {
      await kbDiscardDraft(draftEntry.id);
      message.success(t("knowledgeView.draftDiscarded"));
      refresh();
    } catch (e: any) {
      message.error(t("knowledgeView.deleteFailed", { error: e?.message ?? e }));
    }
  }

  async function onSave() {
    if (saving) return;
    if (!draft.title.trim()) {
      message.error(t("knowledgeView.titleRequired"));
      return;
    }
    if (!draft.body.trim()) {
      message.error(t("knowledgeView.bodyRequired"));
      return;
    }
    const tags = tagsInput
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
    setSaving(true);
    try {
      const saved = await kbSave({ ...draft, tags });
      message.success(t("knowledgeView.saved"));
      setEditing(false);
      setSelected(saved);
      refresh();
    } catch (e: any) {
      message.error(t("knowledgeView.saveFailed", { error: e?.message ?? e }));
    } finally {
      setSaving(false);
    }
  }

  function closeDrafts() {
    setShowDrafts(false);
    draftsButtonRef.current?.focus();
  }

  function cancelDelete() {
    if (deleting) return;
    setDeleteTarget(null);
    deletingEntryButtonRef.current?.focus();
  }

  async function onDelete() {
    if (!deleteTarget || deleting) return;
    setDeleting(true);
    try {
      const removed = await kbDelete(deleteTarget.id);
      if (removed) message.success(t("knowledgeView.deleted"));
      setDeleteTarget(null);
      closePanel();
      refresh();
    } catch (e: any) {
      message.error(t("knowledgeView.deleteFailed", { error: e?.message ?? e }));
    } finally {
      setDeleting(false);
    }
  }

  return (
    <Drawer open={visible && panelOpen} modal={false} onOpenChange={open => { if (!open) dismissPanel(); }}>
    <div data-app-surface="workspace" className="knowledge-view flex h-full w-full min-w-0 flex-col overflow-hidden bg-white">
      <header data-app-surface="caption" className="knowledge-toolbar border-b border-border-theme">
        <div className="knowledge-heading flex flex-wrap items-baseline gap-x-2.5 gap-y-0.5">
          <h1 className="whitespace-nowrap text-lg font-bold leading-7 text-text-base">{t("knowledgeView.title")}</h1>
          <span className="whitespace-nowrap text-[13px] leading-[18px] text-text-secondary" aria-live="polite">{t("knowledgeView.count", { count: total })}</span>
        </div>
        <div className="knowledge-search flex h-9 items-center rounded-xl bg-hover-bg px-3 focus-within:ring-1 focus-within:ring-text-secondary">
          <Search className="size-4 shrink-0 text-text-secondary" aria-hidden="true" />
          <Input type="search" value={search} onChange={event => setSearch(event.target.value)}
            aria-label={t("knowledgeView.searchPlaceholder")} placeholder={t("knowledgeView.searchPlaceholder")}
            className="h-full min-w-0 border-0 bg-transparent px-2 text-[13px] shadow-none focus:ring-0 [&::-webkit-search-cancel-button]:hidden" />
          {search && <Button variant="ghost" size="icon" className="size-6" onClick={() => setSearch("")} aria-label={t("knowledgeView.clearSearch")}>
            <X size={14} aria-hidden="true" />
          </Button>}
        </div>
        <div className="knowledge-controls flex flex-wrap items-center justify-between gap-2">
          <div className="knowledge-modes flex h-[38px] shrink-0 items-center gap-[3px] rounded-[14px] bg-ui-tint-strong p-1">
            {(["list", "graph"] as const).map(view => {
              const Icon = view === "graph" ? Network : List;
              const label = t(`knowledgeView.${view}View`);
              return <Button key={view} variant="ghost" size="sm" aria-label={label} aria-pressed={mode === view}
                disabled={editing}
                onPointerEnter={view === "graph" ? preloadGraph : undefined}
                onFocus={view === "graph" ? preloadGraph : undefined}
                onClick={() => {
                  if (mode === view) return;
                  detailRequest.current++;
                  setMode(view);
                  setSelected(null);
                }}
                className={`h-[30px] gap-1.5 whitespace-nowrap rounded-[10px] px-2.5 text-[13px] ${mode === view ? "bg-elevated-bg text-text-base shadow-sm" : ""}`}>
                <Icon size={16} aria-hidden="true" /><span className="knowledge-mode-label">{label}</span>
              </Button>;
            })}
          </div>
          <div className="knowledge-actions flex shrink-0 items-center gap-2.5">
            <HoverInfo content={t("knowledgeView.draftsTitle", { count: draftCount })} side="bottom">
              <Button ref={draftsButtonRef} variant="ghost" size="icon" className="relative size-8"
                aria-label={t("knowledgeView.draftsTitle", { count: draftCount })} aria-haspopup="dialog" onClick={() => setShowDrafts(true)}>
                <Inbox size={16} aria-hidden="true" />
                {draftCount > 0 && <span className="absolute -right-0.5 -top-0.5 min-w-4 rounded-full bg-amber-500 px-1 text-[10px] leading-4 text-white" aria-hidden="true">{draftCount}</span>}
              </Button>
            </HoverInfo>
            <HoverInfo content={t("knowledgeView.refresh")} side="bottom">
              <Button variant="ghost" size="icon" className="size-8" aria-label={t("knowledgeView.refresh")}
                disabled={loading} onClick={() => void refresh(true)}>
                <RotateCw size={16} className={loading ? "animate-spin" : ""} aria-hidden="true" />
              </Button>
            </HoverInfo>
            <Popover open={showSettings} onOpenChange={setShowSettings}>
              <TooltipProvider>
                <Tooltip>
                  <TooltipTrigger render={<PopoverTrigger ref={settingsButtonRef} render={<Button variant="ghost" size="icon" />} />}
                    aria-label={t("knowledgeView.settings")}>
                    <SlidersHorizontal size={16} aria-hidden="true" />
                  </TooltipTrigger>
                  {!showSettings && <TooltipContent side="bottom">{t("knowledgeView.settings")}</TooltipContent>}
                </Tooltip>
              </TooltipProvider>
              <PopoverContent liquidFrom={settingsButtonRef} align="end" className="max-h-[var(--available-height)] w-[236px] max-w-[calc(100vw-2rem)] overflow-y-auto rounded-[18px] p-4">
                <PopoverTitle className="mb-2 text-[15px] font-bold leading-[22px]">{t("knowledgeView.settings")}</PopoverTitle>
                <div className="space-y-2 [&>div]:min-h-[30px]">
                  <ToggleSwitchRow tone="primary" checked={passive} onChange={onTogglePassive} label={t("knowledgeView.passive")} hint={t("knowledgeView.passiveHint")} size="sm" />
                  <ToggleSwitchRow tone="primary" checked={autoCapture} onChange={onToggleAutoCapture} label={t("knowledgeView.autoCapture")} hint={t("knowledgeView.autoCaptureHint")} size="sm" />
                </div>
              </PopoverContent>
            </Popover>
            <HoverInfo content={t("knowledgeView.new")} side="bottom">
              <Button ref={newButtonRef} className="knowledge-new h-9 gap-[7px] whitespace-nowrap rounded-full bg-[var(--theme-accent)] px-3.5 py-0 text-white hover:bg-[var(--theme-accent-hover)]" onClick={openNew}
                disabled={editing || saving} aria-label={t("knowledgeView.new")}>
                <Plus size={16} aria-hidden="true" /><span className="knowledge-new-label">{t("knowledgeView.new")}</span>
              </Button>
            </HoverInfo>
          </div>
        </div>
      </header>
      <div ref={setDrawerContainer} className="knowledge-body relative min-h-0 min-w-0 flex-1 overflow-hidden">
        <ResizablePanels label={t("knowledgeView.title")} overlayBelow={720}>
          <ResizablePanel id="knowledge-index" label={t("knowledgeView.listView")} defaultSize={RESIZABLE_LAYOUT_PRESETS.knowledge.indexShare} minSize={260}>
            <div className="h-full min-h-0 min-w-0 overflow-hidden">
              {loading && entries.length === 0 ? (
                <p className="py-10 text-center text-sm text-text-secondary" role="status">{t("knowledgeView.loading")}</p>
              ) : entries.length === 0 ? (
                <div className="flex h-full flex-col items-center justify-center gap-3 overflow-y-auto px-6 py-4 text-center">
                  {search.trim() ? <Search size={25} className="text-text-tertiary" aria-hidden="true" /> : <Network size={25} className="text-text-tertiary" aria-hidden="true" />}
                  <p data-app-surface="caption" className="max-w-md text-sm text-text-secondary">{t(search.trim() ? "knowledgeView.noResults" : "knowledgeView.empty")}</p>
                  <Button variant="outline" size="sm" disabled={editing && !search.trim()}
                    onClick={search.trim() ? () => setSearch("") : openNew}>
                    {t(search.trim() ? "knowledgeView.clearSearch" : "knowledgeView.new")}
                  </Button>
                </div>
              ) : <>
                <div className={mode === "graph" ? "flex h-full min-h-0 flex-col" : "hidden"}>
                  <div className="min-h-0 flex-1">
                    <KnowledgeGraph entries={entries} total={total} query={search.trim()} active={mode === "graph"}
                      onLegend={setLegend} selectedId={selectedId ?? null} onSelect={editing ? undefined : selectEntry} onShowList={() => setMode("list")} />
                  </div>
                  <ul data-app-surface="caption" aria-label={t("knowledgeView.graphLegend")} className="flex shrink-0 flex-wrap gap-x-3 gap-y-1.5 px-4 py-2 text-xs text-text-secondary">
                    {presentKinds.map(kind => <li key={kind} className="flex items-center gap-1.5 whitespace-nowrap">
                      <span className={`size-2 rounded-full ${KIND_DOT[kind]}`} aria-hidden="true" />{t(`knowledgeView.kind.${kind}`)}
                    </li>)}
                    {(legend?.hasTags ?? entries.some(entry => entry.tags.length > 0)) && <li className="flex items-center gap-1.5 whitespace-nowrap">
                      <span className="size-2 rounded-full border border-slate-400" aria-hidden="true" />{t("knowledgeView.tagNode")}
                    </li>}
                  </ul>
                </div>
              {mode === "list" && (
                <div className="h-full overflow-y-auto px-4 py-5">
                  <div data-app-surface="copy" className="knowledge-list mx-auto max-w-[1200px]">
                    {entries.map(entry => {
                      const visual = visualFor(entry.kind);
                      const active = selectedId === entry.id;
                      return <Button key={entry.id} variant="ghost" disabled={editing} aria-current={active || undefined}
                        onClick={() => selectEntry(entry)}
                        className={`h-[68px] w-full min-w-0 justify-start gap-3 ${selected && !editing ? "rounded-xl" : "rounded-[14px]"} border-none px-3 text-left ${active ? "bg-ui-tint-strong" : ""}`}>
                        <span className={`flex h-9 w-9 shrink-0 items-center justify-center rounded-xl ${visual.bg}`} aria-hidden="true">
                          <visual.icon size={16} strokeWidth={1.8} />
                        </span>
                        <span className="min-w-0 flex-1">
                          <span className="block truncate text-sm font-medium text-text-base">{entry.title}</span>
                          <span className="mt-1 block truncate text-[13px] leading-[18px] font-normal text-text-secondary">{t(`knowledgeView.kind.${entry.kind}`, entry.kind)} · {new Date(entry.updated_at).toLocaleDateString()}</span>
                        </span>
                      </Button>;
                    })}
                    {entries.length < total && <LoadMore disabled={loading} onClick={() => void loadPage(entries.length)} />}
                  </div>
                </div>
              )}</>}
            </div>
          </ResizablePanel>
          <ResizablePanel id="knowledge-reader" label={detailEntry?.title || t("knowledgeView.fieldBody")}
            defaultSize={RESIZABLE_LAYOUT_PRESETS.knowledge.readerShare} minSize={420} overlaySize={1019} collapsible collapsed={!selected || editing}
            onCollapsedChange={collapsed => { if (collapsed && selected && !editing) dismissPanel(); }}>
            <div ref={setReader} className="knowledge-reader relative h-full w-full" />
          </ResizablePanel>
        </ResizablePanels>
        {detail && <DrawerContent container={detailEditing ? drawerContainer : reader}
          className={detailEditing ? "knowledge-detail" : "knowledge-detail shadow-none"}
          title={detailEditing ? t(detailEntry ? "knowledgeView.editTitle" : "knowledgeView.newTitle") : detailEntry ? `${t(`knowledgeView.kind.${detailEntry.kind}`, detailEntry.kind)} · ${t(`knowledgeView.scope.${detailEntry.scope}`, detailEntry.scope)}` : ""}
          closeLabel={t("knowledgeView.close")} closeDisabled={saving}
          onCloseAutoFocus={event => { event.preventDefault(); if (visible) restorePanelFocus(); }}
          onInteractOutside={event => {
            if (deleteTarget || showDrafts || showSettings || (!detailEditing && event.target instanceof Element && event.target.closest(".knowledge-body"))) event.preventDefault();
          }}
          onEscapeKeyDown={event => {
            if (deleteTarget || showDrafts || showSettings || saving) {
              event.preventDefault();
              if (deleteTarget) cancelDelete();
              else if (showDrafts) closeDrafts();
              else if (showSettings) setShowSettings(false);
            }
          }}
          headerActions={!detailEditing && detailEntry && <>
            <Button variant="secondary" size="sm" onClick={() => openEdit(detailEntry)}>
              <Pencil size={16} aria-hidden="true" />
              {t("knowledgeView.edit")}
            </Button>
            <HoverInfo content={t("knowledgeView.delete")}><Button ref={deletingEntryButtonRef} variant="ghost" size="icon" className="h-8 w-8 hover:text-red-600" aria-label={t("knowledgeView.delete")} onClick={() => setDeleteTarget(detailEntry)}><Trash2 size={16} aria-hidden="true" /></Button></HoverInfo>
          </>}>
          {detailEditing ? (
            <form className="flex min-h-0 flex-1 flex-col" onSubmit={event => { event.preventDefault(); void onSave(); }}>
              <div className="min-h-0 flex-1 space-y-5 overflow-y-auto px-6 py-5">
                <label className="block space-y-2 text-[13px] leading-[18px] text-text-secondary">
                  <span>{t("knowledgeView.fieldTitle")}</span>
                  <Input className={EDITOR_FIELD} value={draft.title} disabled={saving} onChange={e => setDraft({ ...draft, title: e.target.value })} placeholder={t("knowledgeView.fieldTitlePlaceholder")} />
                </label>
                <div className="grid grid-cols-2 gap-3">
                  <div className="min-w-0 space-y-2 text-[13px] leading-[18px] text-text-secondary">
                    <span id="knowledge-field-kind">{t("knowledgeView.fieldKind")}</span>
                    <Select value={draft.kind ?? "note"} onValueChange={kind => setDraft({ ...draft, kind })}>
                      <SelectTrigger aria-labelledby="knowledge-field-kind" disabled={saving}><SelectValue placeholder={t(`knowledgeView.kind.${draft.kind ?? "note"}`)} /></SelectTrigger>
                      <SelectContent>{KINDS.map(kind => <SelectItem key={kind} value={kind}>{t(`knowledgeView.kind.${kind}`)}</SelectItem>)}</SelectContent>
                    </Select>
                  </div>
                  <div className="min-w-0 space-y-2 text-[13px] leading-[18px] text-text-secondary">
                    <span id="knowledge-field-scope">{t("knowledgeView.fieldScope")}</span>
                    <Select value={draft.scope ?? "global"} onValueChange={scope => setDraft({ ...draft, scope })}>
                      <SelectTrigger aria-labelledby="knowledge-field-scope" disabled={!!selected || saving}><SelectValue placeholder={t(`knowledgeView.scope.${draft.scope ?? "global"}`)} /></SelectTrigger>
                      <SelectContent>{["project", "global"].map(scope => <SelectItem key={scope} value={scope}>{t(`knowledgeView.scope.${scope}`)}</SelectItem>)}</SelectContent>
                    </Select>
                  </div>
                </div>
                <label className="block space-y-2 text-[13px] leading-[18px] text-text-secondary">
                  <span>{t("knowledgeView.fieldTags")}</span>
                  <Input className={EDITOR_FIELD} value={tagsInput} disabled={saving} onChange={e => setTagsInput(e.target.value)} placeholder={t("knowledgeView.fieldTagsPlaceholder")} />
                </label>
                <label className="block space-y-2 text-[13px] leading-[18px] text-text-secondary">
                  <span>{t("knowledgeView.fieldBody")}</span>
                  <Textarea className={`${EDITOR_FIELD} min-h-[164px]`} value={draft.body} disabled={saving} onChange={e => setDraft({ ...draft, body: e.target.value })} placeholder={t("knowledgeView.fieldBodyPlaceholder")} />
                </label>
              </div>
              <div className="flex shrink-0 justify-end gap-2 px-6 pb-6 [&>button]:h-9 [&>button]:rounded-full">
                <Button variant="ghost" disabled={saving} onClick={closePanel}>{t("knowledgeView.cancel")}</Button>
                <Button type="submit" className="bg-[var(--theme-accent)] px-4 text-white hover:bg-[var(--theme-accent-hover)]" disabled={saving || !draft.title.trim() || !draft.body.trim()}>{t("knowledgeView.save")}</Button>
              </div>
            </form>
          ) : detailEntry && (
            <div className="min-h-0 min-w-0 flex-1 overflow-y-auto px-6 pb-6 pt-[46px]">
              <article className="mx-auto max-w-[720px]">
                <h2 className="mb-4 text-[30px] font-bold leading-9 [overflow-wrap:anywhere]">{detailEntry.title}</h2>
                <div className="mb-9 flex min-h-[26px] flex-wrap items-center gap-4 text-[13px] text-text-secondary">
                  <time>{new Date(detailEntry.updated_at).toLocaleDateString()}</time>
                  {detailEntry.tags.map(tag => <span key={tag} className="max-w-full rounded-full bg-hover-bg px-2 py-1 [overflow-wrap:anywhere]">#{tag}</span>)}
                </div>
                <div data-app-surface="copy" className="whitespace-pre-wrap text-[15px] leading-7 text-text-base [overflow-wrap:anywhere]">{detailEntry.body}</div>
              </article>
            </div>
          )}
        </DrawerContent>}
      </div>
      <Dialog open={showDrafts} onOpenChange={open => { if (!open) closeDrafts(); }}>
        <DialogContent aria-labelledby="knowledge-drafts-title" className="max-w-[560px] rounded-3xl">
          <DialogHeader className="shrink-0 items-center border-0 px-[22px] pt-[22px] pb-0">
            <DialogTitle id="knowledge-drafts-title">{t("knowledgeView.draftsTitle", { count: draftCount })}</DialogTitle>
            <Button ref={draftsCloseRef} variant="ghost" size="icon" aria-label={t("knowledgeView.close")} onClick={closeDrafts}><X size={16} aria-hidden="true" /></Button>
          </DialogHeader>
          <div className="min-h-0 space-y-2 overflow-y-auto px-[22px] pt-6 pb-[22px]">
            {draftLoading ? <p role="status">{t("knowledgeView.loading")}</p> : draftCount === 0 ? <p className="py-6 text-center text-sm text-text-secondary">{t("knowledgeView.noDrafts")}</p> : drafts.map(entry => (
              <article key={entry.id} className="rounded-lg border border-border-theme p-3">
                <h3 className="break-words text-sm font-medium text-text-base [overflow-wrap:anywhere]">{entry.title}</h3>
                <p className="my-2 whitespace-pre-wrap text-xs text-text-secondary [overflow-wrap:anywhere]">{entry.body}</p>
                <div className="flex justify-end gap-2">
                  <Button variant="ghost" size="sm" onClick={() => void onDiscardDraft(entry)}>{t("knowledgeView.discard")}</Button>
                  <Button size="sm" onClick={() => void onAcceptDraft(entry)}>{t("knowledgeView.accept")}</Button>
                </div>
              </article>
            ))}
          </div>
        </DialogContent>
      </Dialog>
      <Dialog open={!!deleteTarget} onOpenChange={open => { if (!open) cancelDelete(); }}>
        <DialogContent aria-labelledby="knowledge-delete-title" aria-describedby="knowledge-delete-description" className="max-w-sm">
          <DialogHeader className="flex-col gap-2">
            <DialogTitle id="knowledge-delete-title">{t("knowledgeView.deleteTitle")}</DialogTitle>
            <DialogDescription id="knowledge-delete-description" className="break-words [overflow-wrap:anywhere]">
              {t("knowledgeView.deleteConfirm", { title: deleteTarget?.title })}
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button ref={deleteCancelRef} variant="outline" disabled={deleting} onClick={cancelDelete}>{t("knowledgeView.cancel")}</Button>
            <Button variant="destructive" disabled={deleting} onClick={() => void onDelete()}>{t("knowledgeView.delete")}</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
    </Drawer>
  );
}
