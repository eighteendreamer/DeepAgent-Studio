import { useTranslation } from "react-i18next";
import { HoverInfo } from "../../../components/ui/HoverInfo";
import {
  AlignHorizontalJustifyCenter,
  AlignHorizontalJustifyEnd,
  AlignHorizontalJustifyStart,
  AlignVerticalJustifyCenter,
  AlignVerticalJustifyEnd,
  AlignVerticalJustifyStart,
  Grid3x3,
  Magnet,
  Maximize2,
  Play,
  Redo2,
  Settings,
  Square,
  Undo2,
  ZoomIn,
  ZoomOut,
  LayoutGrid,
  type LucideIcon,
} from "lucide-react";
import { Button } from "../../../components/shadcn/button";
import { useCanvasStore } from "../store/canvasStore";
import { useCreativeStore } from "../store/creativeStore";
import { useProfessionalStore } from "../store/professionalStore";
import { cancelWorkflow, runWorkflow, resetAllStatus, isWorkflowRunning } from "../utils/workflowExecutor";
import { applyDagreLayout } from "../utils/layout";
import type { NodeAlignMode } from "../types";
import type { Viewport } from "@xyflow/react";
import type { ReactFlowInstance } from "@xyflow/react";
import { useState, useEffect } from "react";
import { CanvasToolbarDock } from "./CanvasToolbarDock";

interface Props {
  viewport: Viewport;
  viewportSize: { width: number; height: number };
  onViewportChange: (vp: Viewport) => void;
  rfInstance: ReactFlowInstance | null;
}

const BTN_CLASS =
  "size-8 shrink-0 rounded-[10px] bg-transparent p-0 text-white/70 hover:bg-white/10 hover:text-white disabled:opacity-45";

const ICON_COLOR = "var(--wf-muted)";
const ICON_ACTIVE = "var(--wf-accent-text)";
const ICON_MUTED = "var(--wf-muted)";
const DIVIDER_STYLE: React.CSSProperties = {
  width: 1,
  height: 18,
  background: "rgba(255,255,255,0.14)",
  flexShrink: 0,
};

const ALIGN_BUTTONS: Array<{ mode: NodeAlignMode; Icon: LucideIcon }> = [
  { mode: "left", Icon: AlignHorizontalJustifyStart },
  { mode: "center-x", Icon: AlignHorizontalJustifyCenter },
  { mode: "right", Icon: AlignHorizontalJustifyEnd },
  { mode: "top", Icon: AlignVerticalJustifyStart },
  { mode: "center-y", Icon: AlignVerticalJustifyCenter },
  { mode: "bottom", Icon: AlignVerticalJustifyEnd },
];

export function BottomBar({ viewport, viewportSize, onViewportChange, rfInstance }: Props) {
  const { t } = useTranslation();
  const mode = useCanvasStore((s) => s.mode);
  const gridVisible = useCanvasStore((s) => s.gridVisible);
  const toggleGrid = useCanvasStore((s) => s.toggleGrid);
  const snapToGrid = useCanvasStore((s) => s.snapToGrid);
  const toggleSnap = useCanvasStore((s) => s.toggleSnap);

  const creativeUndo = useCreativeStore((s) => s.undo);
  const creativeRedo = useCreativeStore((s) => s.redo);
  const creativePast = useCreativeStore((s) => s.past);
  const creativeFuture = useCreativeStore((s) => s.future);
  const creativeNodeCount = useCreativeStore((s) => s.nodes.length);
  const creativeSelectedCount = useCreativeStore((s) => s.nodes.filter((n) => n.selected).length);
  const creativeAlignNodes = useCreativeStore((s) => s.alignNodes);

  const proUndo = useProfessionalStore((s) => s.undo);
  const proRedo = useProfessionalStore((s) => s.redo);
  const proPast = useProfessionalStore((s) => s.past);
  const proFuture = useProfessionalStore((s) => s.future);
  const proNodeCount = useProfessionalStore((s) => s.nodes.length);
  const proSelectedCount = useProfessionalStore((s) => s.nodes.filter((n) => n.selected).length);
  const proAlignNodes = useProfessionalStore((s) => s.alignNodes);

  const canUndo = mode === "creative" ? creativePast.length > 0 : proPast.length > 0;
  const canRedo = mode === "creative" ? creativeFuture.length > 0 : proFuture.length > 0;
  const nodeCount = mode === "creative" ? creativeNodeCount : proNodeCount;
  const selectedCount = mode === "creative" ? creativeSelectedCount : proSelectedCount;
  const canAlign = selectedCount >= 2;

  const handleAlign = (alignMode: NodeAlignMode) => {
    if (mode === "creative") creativeAlignNodes(alignMode);
    else proAlignNodes(alignMode);
  };

  const [running, setRunning] = useState(false);
  useEffect(() => {
    const interval = setInterval(() => setRunning(isWorkflowRunning()), 200);
    return () => clearInterval(interval);
  }, []);

  const handleUndo = () => (mode === "creative" ? creativeUndo() : proUndo());
  const handleRedo = () => (mode === "creative" ? creativeRedo() : proRedo());

  const handleRun = () => {
    if (running) {
      void cancelWorkflow();
    } else {
      resetAllStatus();
      void runWorkflow();
    }
  };

  const zoom = viewport.zoom;
  const percent = Math.round(zoom * 100);

  const zoomAtViewportCenter = (nextZoom: number) => {
    const centerX = (viewportSize.width / 2 - viewport.x) / viewport.zoom;
    const centerY = (viewportSize.height / 2 - viewport.y) / viewport.zoom;
    const next = {
      x: viewportSize.width / 2 - centerX * nextZoom,
      y: viewportSize.height / 2 - centerY * nextZoom,
      zoom: nextZoom,
    };
    onViewportChange(next);
    rfInstance?.setViewport(next);
  };

  const handleZoomIn = () => {
    const next = Math.min(zoom + 0.1, 3);
    zoomAtViewportCenter(next);
  };
  const handleZoomOut = () => {
    const next = Math.max(zoom - 0.1, 0.2);
    zoomAtViewportCenter(next);
  };
  const handleResetZoom = () => {
    zoomAtViewportCenter(1);
  };
  const handleFitScreen = () => {
    rfInstance?.fitView({ padding: 0.2, duration: 300, maxZoom: 0.9 });
  };

  const handleSlider = (e: React.ChangeEvent<HTMLInputElement>) => {
    const next = Number(e.target.value) / 100;
    zoomAtViewportCenter(next);
  };

  const handleAutoLayout = () => {
    const store = mode === "creative" ? useCreativeStore.getState() : useProfessionalStore.getState();
    const nodes = store.nodes;
    const edges = store.edges;
    if (nodes.length === 0) return;

    store.pushHistory();
    const laidOut = applyDagreLayout(nodes, edges, { direction: "TB", nodeSpacing: 80, rankSpacing: 120 });
    store.setNodes(laidOut);

    // Fit view after layout
    setTimeout(() => {
      rfInstance?.fitView({ padding: 0.2, duration: 300, maxZoom: 0.9 });
    }, 50);
  };

  return (
    <CanvasToolbarDock>
      {/* Grid / Snap */}
      <HoverInfo content={t("canvas.grid")}><Button variant="ghost" size="icon"
        aria-label={t("canvas.grid")}
        className={BTN_CLASS}
        onClick={toggleGrid}

        style={{ background: gridVisible ? "var(--wf-accent-soft)" : undefined }}
      >
        <Grid3x3 size={16} strokeWidth={1.8} color={gridVisible ? ICON_ACTIVE : ICON_COLOR} />
      </Button></HoverInfo>
      <HoverInfo content={t("canvas.snap")}><Button variant="ghost" size="icon"
        aria-label={t("canvas.snap")}
        className={BTN_CLASS}
        onClick={toggleSnap}

        style={{ background: snapToGrid ? "var(--wf-accent-soft)" : undefined }}
      >
        <Magnet size={16} strokeWidth={1.8} color={snapToGrid ? ICON_ACTIVE : ICON_COLOR} />
      </Button></HoverInfo>
      <HoverInfo content={t("chatTimeline.undo")}><Button variant="ghost" size="icon" aria-label={t("chatTimeline.undo")} className={BTN_CLASS} onClick={handleUndo} disabled={!canUndo} >
        <Undo2 size={16} strokeWidth={1.8} color={canUndo ? ICON_COLOR : ICON_MUTED} />
      </Button></HoverInfo>
      <HoverInfo content={t("canvas.redo")}><Button variant="ghost" size="icon" aria-label={t("canvas.redo")} className={BTN_CLASS} onClick={handleRedo} disabled={!canRedo} >
        <Redo2 size={16} strokeWidth={1.8} color={canRedo ? ICON_COLOR : ICON_MUTED} />
      </Button></HoverInfo>

      <div style={DIVIDER_STYLE} />

      {/* Align */}
      {ALIGN_BUTTONS.map(({ mode: alignMode, Icon }) => (
        <HoverInfo key={alignMode} content={canAlign ? t(`canvas.align.${alignMode}`) : t("canvas.alignHint")}><Button variant="ghost" size="icon"
          aria-label={t(`canvas.align.${alignMode}`)}
          className={BTN_CLASS}
          onClick={() => handleAlign(alignMode)}
          disabled={!canAlign}

        >
          <Icon size={16} strokeWidth={1.8} color={canAlign ? ICON_COLOR : ICON_MUTED} />
        </Button></HoverInfo>
      ))}

      <div style={DIVIDER_STYLE} />

      {/* Auto layout */}
      <HoverInfo content={t(nodeCount > 0 ? "canvas.autoLayout" : "canvas.empty")}><Button variant="ghost" size="icon"
        aria-label={t("canvas.autoLayout")}
        className={BTN_CLASS}
        onClick={handleAutoLayout}
        disabled={nodeCount === 0}

      >
        <LayoutGrid size={16} strokeWidth={1.8} color={nodeCount > 0 ? ICON_COLOR : ICON_MUTED} />
      </Button></HoverInfo>

      <div style={DIVIDER_STYLE} />

      {/* Fit screen + Zoom */}
      <HoverInfo content={t("canvas.fit")}><Button variant="ghost" size="icon" aria-label={t("canvas.fit")} className={BTN_CLASS} onClick={handleFitScreen} >
        <Maximize2 size={16} strokeWidth={1.8} color={ICON_COLOR} />
      </Button></HoverInfo>
      <HoverInfo content={t("knowledgeView.zoomOut")}><Button variant="ghost" size="icon" aria-label={t("knowledgeView.zoomOut")} className={BTN_CLASS} onClick={handleZoomOut} >
        <ZoomOut size={16} strokeWidth={1.8} color={ICON_COLOR} />
      </Button></HoverInfo>
      <input
        type="range"
        aria-label={t("canvas.zoom")}
        min={20}
        max={300}
        step={5}
        value={percent}
        onChange={handleSlider}
        className="w-28 cursor-pointer"
        style={{ accentColor: "var(--wf-accent)" }}
      />
      <HoverInfo content={t("knowledgeView.zoomIn")}><Button variant="ghost" size="icon" aria-label={t("knowledgeView.zoomIn")} className={BTN_CLASS} onClick={handleZoomIn} >
        <ZoomIn size={16} strokeWidth={1.8} color={ICON_COLOR} />
      </Button></HoverInfo>
      <HoverInfo content={t("canvas.resetZoom")}><Button variant="ghost" size="sm"
        aria-label={t("canvas.resetZoom")}
        className="h-8 rounded-[10px] px-1.5 text-xs font-medium transition-colors duration-100"
        style={{ color: ICON_COLOR, minWidth: 36 }}
        onClick={handleResetZoom}

      >
        {percent}%
      </Button></HoverInfo>

      <div style={DIVIDER_STYLE} />

      {/* Node count */}
      <span className="px-1.5 text-[13px] whitespace-nowrap" style={{ color: "var(--wf-muted)" }}>
        {selectedCount > 0 ? `${selectedCount}/${nodeCount}` : t("canvas.nodes", { count: nodeCount })}
      </span>

      <div style={DIVIDER_STYLE} />

      {/* Run / Stop */}
      <Button variant="ghost"
        className="flex !h-9 items-center gap-1.5 !rounded-full !px-3.5 py-1.5 text-sm font-medium hover:bg-white/10"
        style={{
          background: running ? "#e7000b" : "var(--wf-accent)",
          color: "rgb(248,248,248)",
        }}
        onClick={handleRun}
      >
        {running ? <Square size={16} fill="currentColor" strokeWidth={0} /> : <Play size={16} fill="currentColor" strokeWidth={0} />}
        {t(running ? "composer.stop" : "canvas.run")}
      </Button>

      <div style={DIVIDER_STYLE} />

      {/* Settings */}
      <HoverInfo content={t("sidebar.settings")}><Button variant="ghost" size="icon" aria-label={t("sidebar.settings")} className={BTN_CLASS}  onClick={useCanvasStore.getState().openSettings}>
        <Settings size={16} strokeWidth={1.8} color={ICON_COLOR} />
      </Button></HoverInfo>
    </CanvasToolbarDock>
  );
}
