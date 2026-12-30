import { Trans, useTranslation } from "react-i18next";
import { useCallback, useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import {
  ReactFlow,
  ReactFlowProvider,
  Background,
  BackgroundVariant,
  SelectionMode,
  useStoreApi,
  type ReactFlowInstance,
  type Viewport,
  type Connection,
  type FinalConnectionState,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import { useCanvasStore } from "./workflow/store/canvasStore";
import { useCreativeStore } from "./workflow/store/creativeStore";
import { useProfessionalStore } from "./workflow/store/professionalStore";
import { ModeSwitcher } from "./workflow/components/ModeSwitcher";
import { BottomBar as WorkflowBottomBar } from "./workflow/components/BottomBar";
import { MiniMap } from "./workflow/components/MiniMap";
import { NodePicker } from "./workflow/components/NodePicker";
import { CanvasSettingsDialog } from "./workflow/components/CanvasSettingsDialog";
import { WorkflowApprovalDialog } from "./workflow/components/WorkflowApprovalDialog";
import {
  SelectionFrameNode,
  SELECTION_NODE_ID,
  SELECTION_NODE_TYPE,
  SELECTION_FRAME_PADDING,
  type SelectionFrameConnectionSide,
  type SelectionFrameNodeData,
} from "./workflow/components/SelectionFrameNode";
import { boundsOfNodes } from "./workflow/utils/nodeBounds";
import { importCanvasMedia } from "./workflow/utils/canvasMedia";
import { CropOverlay } from "./workflow/components/CropOverlay";
import { DrawingOverlay } from "./workflow/components/DrawingOverlay";
import { OutpaintOverlay } from "./workflow/components/OutpaintOverlay";
import { CreativeLibraryPanel } from "./workflow/components/CreativeLibraryPanel";
import { WorkflowNodeShell } from "./workflow/components/WorkflowNodeShell";
import { WorkflowEdge } from "./workflow/components/WorkflowEdge";
import { useWorkflowPersistence } from "./workflow/hooks/useWorkflowPersistence";
import { WorkflowPersistenceNotice } from "./workflow/components/WorkflowPersistenceNotice";
import { CREATIVE_NODE_KINDS, PROFESSIONAL_NODE_CATEGORIES, type WorkflowNode } from "./workflow/types";
import { isTauri } from "../api";
import "./canvas.css";
import { Button } from "../components/shadcn/button";

function buildNodeTypes(prefix: string, kinds: string[]) {
  const map: Record<string, React.ComponentType<any>> = {};
  for (const kind of kinds) {
    map[`${prefix}-${kind}`] = WorkflowNodeShell;
  }
  return map;
}

const CREATIVE_KINDS = CREATIVE_NODE_KINDS;
const PROFESSIONAL_KINDS = PROFESSIONAL_NODE_CATEGORIES.flatMap((c) => c.items.map((i) => i.kind));
const creativeNodeTypes = buildNodeTypes("creative", CREATIVE_KINDS);
const professionalNodeTypes = buildNodeTypes("professional", PROFESSIONAL_KINDS);
const edgeTypes = { default: WorkflowEdge };

function isEditableTarget(target: EventTarget | null) {
  return target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement || (target instanceof HTMLElement && target.isContentEditable);
}

interface BatchConnectionPoint {
  x: number;
  y: number;
}

interface BatchConnectionDrag {
  pointerId: number;
  side: SelectionFrameConnectionSide;
  nodeIds: string[];
  startClientX: number;
  startClientY: number;
  anchors: BatchConnectionPoint[];
  captureTarget: HTMLButtonElement;
  moved: boolean;
}

function makeBatchConnectionPath(from: BatchConnectionPoint, to: BatchConnectionPoint): string {
  const direction = Math.sign(to.x - from.x) || 1;
  const controlOffset = Math.max(36, Math.abs(to.x - from.x) * 0.45);
  const firstControlX = from.x + direction * controlOffset;
  const secondControlX = to.x - direction * controlOffset;
  return `M ${from.x} ${from.y} C ${firstControlX} ${from.y}, ${secondControlX} ${to.y}, ${to.x} ${to.y}`;
}

function WorkflowCanvasInner() {
  const { t } = useTranslation();
  const mode = useCanvasStore((s) => s.mode);
  const settingsOpen = useCanvasStore((s) => s.settingsOpen);
  const gridVisible = useCanvasStore((s) => s.gridVisible);
  const snapToGrid = useCanvasStore((s) => s.snapToGrid);
  const selectedNodeId = useCanvasStore((s) => s.selectedNodeId);
  const setSelectedNodeId = useCanvasStore((s) => s.setSelectedNodeId);
  const openNodePicker = useCanvasStore((s) => s.openNodePicker);
  const closeNodePicker = useCanvasStore((s) => s.closeNodePicker);
  const setViewport = useCanvasStore((s) => s.setViewport);
  const viewportHydrated = useCanvasStore((s) => s.viewportHydrated);
  const viewport = useCanvasStore((s) => s.viewport);
  const cropTarget = useCanvasStore((s) => s.cropTarget);
  const setCropTarget = useCanvasStore((s) => s.setCropTarget);
  const drawingTarget = useCanvasStore((s) => s.drawingTarget);
  const setDrawingTarget = useCanvasStore((s) => s.setDrawingTarget);
  const outpaintTarget = useCanvasStore((s) => s.outpaintTarget);
  const setOutpaintTarget = useCanvasStore((s) => s.setOutpaintTarget);
  const creativeLibraryOpen = useCanvasStore((s) => s.creativeLibraryOpen);
  const setCreativeLibraryOpen = useCanvasStore((s) => s.setCreativeLibraryOpen);

  const creativeNodes = useCreativeStore((s) => s.nodes);
  const creativeEdges = useCreativeStore((s) => s.edges);
  const creativeOnNodesChange = useCreativeStore((s) => s.onNodesChange);
  const creativeOnEdgesChange = useCreativeStore((s) => s.onEdgesChange);

  const proNodes = useProfessionalStore((s) => s.nodes);
  const proEdges = useProfessionalStore((s) => s.edges);
  const proOnNodesChange = useProfessionalStore((s) => s.onNodesChange);
  const proOnEdgesChange = useProfessionalStore((s) => s.onEdgesChange);

  const [rfInstance, setRfInstance] = useState<ReactFlowInstance | null>(null);
  const containerRef = useRef<HTMLDivElement>(null);
  const rfWrapperRef = useRef<HTMLDivElement>(null);
  const batchConnectionSvgRef = useRef<SVGSVGElement>(null);
  const batchConnectionDragRef = useRef<BatchConnectionDrag | null>(null);
  const batchConnectionPathsRef = useRef<SVGPathElement[]>([]);
  const flowStore = useStoreApi();
  const isSpaceHeldRef = useRef(false);
  const [isSpaceHeld, setIsSpaceHeld] = useState(false);
  const clipboardRef = useRef<{ mode: string; nodes: any[] } | null>(null);
  const [containerSize, setContainerSize] = useState({ width: 1200, height: 800 });
  const [isExternalDragOver, setIsExternalDragOver] = useState(false);
  const isDesktop = isTauri();

  // WebView2 can end a captured pointer with pointercancel/lostpointercapture.
  // React Flow releases the DOM capture there, but older versions leave the
  // selection state active, which blocks every subsequent drag selection.
  // Keep this compatibility cleanup desktop-only; browser behavior stays on
  // React Flow's native path.
  useEffect(() => {
    if (!isDesktop) return;

    const finishCapturedPointer = (event: PointerEvent) => {
      window.setTimeout(() => {
        const pane = rfWrapperRef.current?.querySelector<HTMLElement>(".react-flow__pane");
        if (pane?.hasPointerCapture(event.pointerId)) {
          pane.releasePointerCapture(event.pointerId);
        }

        const state = flowStore.getState();
        if (state.userSelectionActive || state.userSelectionRect) {
          flowStore.setState({
            userSelectionActive: false,
            userSelectionRect: null,
            nodesSelectionActive: false,
          });
        }
      }, 0);
    };

    window.addEventListener("pointerup", finishCapturedPointer, true);
    window.addEventListener("pointercancel", finishCapturedPointer, true);
    window.addEventListener("lostpointercapture", finishCapturedPointer, true);
    return () => {
      window.removeEventListener("pointerup", finishCapturedPointer, true);
      window.removeEventListener("pointercancel", finishCapturedPointer, true);
      window.removeEventListener("lostpointercapture", finishCapturedPointer, true);
    };
  }, [flowStore, isDesktop]);

  const handleMediaFiles = useCallback(
    async (
      files: Array<{ name: string; url: string; kind: "image" | "video"; localPath?: string }>,
      dropPoint?: { x: number; y: number },
    ) => {
      if (files.length === 0 || !rfInstance) return;

      const rect = containerRef.current?.getBoundingClientRect();
      if (!rect) return;

      const baseX = dropPoint
        ? rfInstance.screenToFlowPosition({ x: dropPoint.x - rect.left, y: dropPoint.y - rect.top }).x
        : containerSize.width / 2;
      const baseY = dropPoint
        ? rfInstance.screenToFlowPosition({ x: dropPoint.x - rect.left, y: dropPoint.y - rect.top }).y
        : containerSize.height / 2;

      const cols = 3;
      const spacing = 280;
      const startOffsetX = -((Math.min(files.length, cols) - 1) * spacing) / 2;

      for (let i = 0; i < files.length; i++) {
        const row = Math.floor(i / cols);
        const col = i % cols;
        const f = files[i];
        const nodeKind = f.kind === "video" ? "video-gen" : "image-gen";
        // 落盘统一走制品库：本地文件按路径导入，剪贴板图片按 data URL 导入，
        // 节点上只保留 artifact 引用。
        let reference: string;
        try {
          reference = await importCanvasMedia(f.kind, {
            localPath: f.localPath,
            dataUrl: f.localPath ? undefined : f.url,
            fileName: f.name,
          });
        } catch (error) {
          console.error(`[canvas] ${f.name} 入库失败，已跳过:`, error);
          continue;
        }
        const label = f.name.replace(/\.[^.]+$/, "");
        const data = f.kind === "video" ? { label, videoUrl: reference } : { label, imageUrl: reference };
        useCreativeStore.getState().addNodeAt(nodeKind as any, baseX + startOffsetX + col * spacing, baseY + row * spacing, data);
      }
    },
    [rfInstance, containerSize],
  );

  const handleDragOver = useCallback((e: React.DragEvent) => {
    e.preventDefault();
    e.dataTransfer.dropEffect = "copy";
  }, []);

  const handleDrop = useCallback(
    (e: React.DragEvent) => {
      e.preventDefault();
      const kind = e.dataTransfer.getData("application/workflow-node-kind");
      if (!kind || !rfInstance) return;
      const rect = containerRef.current?.getBoundingClientRect();
      if (!rect) return;
      const screenX = e.clientX - rect.left;
      const screenY = e.clientY - rect.top;
      const worldPos = rfInstance.screenToFlowPosition({ x: screenX, y: screenY });
      if (mode === "creative") {
        const newNodeId = useCreativeStore.getState().addNode(kind as any, worldPos.x, worldPos.y);
        const rawAction = e.dataTransfer.getData("application/workflow-node-action");
        if (rawAction) {
          try {
            const action = JSON.parse(rawAction) as { key?: string; label?: string };
            useCreativeStore.getState().updateNodeData(newNodeId, {
              creativeAction: action.label,
              creativeActionKey: action.key,
            });
          } catch {
            // 拖拽来源可能是外部应用，非法元数据不应阻断节点创建。
          }
        }
      } else {
        useProfessionalStore.getState().addNode(kind as any, worldPos.x, worldPos.y);
      }
    },
    [rfInstance, mode],
  );

  // Tauri native drag-drop: OS files dragged onto the webview
  useEffect(() => {
    if (!isDesktop) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;

    const setup = async () => {
      const { getCurrentWebview } = await import("@tauri-apps/api/webview");
      if (disposed) return;

      unlisten = await getCurrentWebview().onDragDropEvent(async (event) => {
        if (event.payload.type === "enter" || event.payload.type === "over") {
          setIsExternalDragOver(true);
          return;
        }
        if (event.payload.type === "leave") {
          setIsExternalDragOver(false);
          return;
        }
        if (event.payload.type === "drop") {
          setIsExternalDragOver(false);
          const paths = event.payload.paths;
          if (paths.length === 0) return;

          const imageExts = new Set([".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp", ".svg", ".avif"]);
          const videoExts = new Set([".mp4", ".webm", ".mov", ".avi", ".mkv", ".flv", ".wmv", ".m4v"]);
          const entries: Array<{ name: string; url: string; kind: "image" | "video"; localPath?: string }> = [];
          for (const p of paths) {
            const ext = p.slice(p.lastIndexOf(".")).toLowerCase();
            const sepIdx = p.replace(/\\/g, "/").lastIndexOf("/");
            const name = p.slice(sepIdx + 1);
            if (imageExts.has(ext)) {
              entries.push({ name, url: p, localPath: p, kind: "image" });
            } else if (videoExts.has(ext)) {
              entries.push({ name, url: p, localPath: p, kind: "video" });
            }
          }
          if (entries.length > 0) {
            await handleMediaFiles(entries, { x: window.innerWidth / 2, y: window.innerHeight / 2 });
          }
        }
      });
    };

    void setup();
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [handleMediaFiles, isDesktop]);

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const ro = new ResizeObserver((entries) => {
      for (const entry of entries) {
        setContainerSize({ width: entry.contentRect.width, height: entry.contentRect.height });
      }
    });
    ro.observe(el);
    setContainerSize({ width: el.clientWidth, height: el.clientHeight });
    return () => ro.disconnect();
  }, []);

  const nodes = mode === "creative" ? creativeNodes : proNodes;
  const edges = mode === "creative" ? creativeEdges : proEdges;
  const onNodesChange = mode === "creative" ? creativeOnNodesChange : proOnNodesChange;
  const onEdgesChange = mode === "creative" ? creativeOnEdgesChange : proOnEdgesChange;

  const clearBatchConnectionPreview = useCallback(() => {
    for (const path of batchConnectionPathsRef.current) path.remove();
    batchConnectionPathsRef.current = [];
  }, []);

  const cancelBatchConnectionDrag = useCallback(() => {
    const drag = batchConnectionDragRef.current;
    batchConnectionDragRef.current = null;
    clearBatchConnectionPreview();
    if (drag?.captureTarget.hasPointerCapture(drag.pointerId)) {
      drag.captureTarget.releasePointerCapture(drag.pointerId);
    }
  }, [clearBatchConnectionPreview]);

  const handleBatchConnectionPointerDown = useCallback((
    nodeIds: string[],
    side: SelectionFrameConnectionSide,
    event: ReactPointerEvent<HTMLButtonElement>,
  ) => {
    cancelBatchConnectionDrag();
    const svg = batchConnectionSvgRef.current;
    const wrapper = rfWrapperRef.current;
    if (!svg || !wrapper) return;

    const svgRect = svg.getBoundingClientRect();
    const anchors: BatchConnectionPoint[] = [];
    const nodeElements = wrapper.querySelectorAll<HTMLElement>(".react-flow__node[data-id]");
    for (const id of nodeIds) {
      const nodeElement = Array.from(nodeElements).find((element) => element.dataset.id === id);
      const rect = nodeElement?.getBoundingClientRect();
      if (!rect) continue;
      anchors.push({
        x: (side === "right" ? rect.right : rect.left) - svgRect.left,
        y: rect.top + rect.height / 2 - svgRect.top,
      });
    }

    if (anchors.length === 0) {
      if (event.currentTarget.hasPointerCapture(event.pointerId)) {
        event.currentTarget.releasePointerCapture(event.pointerId);
      }
      return;
    }

    batchConnectionDragRef.current = {
      pointerId: event.pointerId,
      side,
      nodeIds: nodeIds.filter((id) => nodes.some((node) => node.id === id)),
      startClientX: event.clientX,
      startClientY: event.clientY,
      anchors,
      captureTarget: event.currentTarget,
      moved: false,
    };
  }, [cancelBatchConnectionDrag, nodes]);

  const handleBatchConnectionPointerMove = useCallback((
    event: ReactPointerEvent<HTMLButtonElement>,
  ) => {
    const drag = batchConnectionDragRef.current;
    if (!drag || drag.pointerId !== event.pointerId) return;

    const distance = Math.hypot(event.clientX - drag.startClientX, event.clientY - drag.startClientY);
    if (!drag.moved && distance <= 4) return;
    drag.moved = true;

    const svg = batchConnectionSvgRef.current;
    if (!svg) return;
    if (batchConnectionPathsRef.current.length !== drag.anchors.length) {
      clearBatchConnectionPreview();
      batchConnectionPathsRef.current = drag.anchors.map(() => {
        const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
        path.setAttribute("fill", "none");
        path.setAttribute("vector-effect", "non-scaling-stroke");
        path.setAttribute("stroke", "rgba(235,241,255,0.76)");
        path.setAttribute("stroke-width", "2");
        path.setAttribute("stroke-linecap", "round");
        path.setAttribute("stroke-dasharray", "6 5");
        svg.appendChild(path);
        return path;
      });
    }

    const svgRect = svg.getBoundingClientRect();
    const target = { x: event.clientX - svgRect.left, y: event.clientY - svgRect.top };
    batchConnectionPathsRef.current.forEach((path, index) => {
      const anchor = drag.anchors[index];
      if (anchor) path.setAttribute("d", makeBatchConnectionPath(anchor, target));
    });
  }, [clearBatchConnectionPreview]);

  const handleBatchConnectionPointerUp = useCallback((
    event: ReactPointerEvent<HTMLButtonElement>,
  ) => {
    const drag = batchConnectionDragRef.current;
    if (!drag || drag.pointerId !== event.pointerId) return;

    batchConnectionDragRef.current = null;
    clearBatchConnectionPreview();

    const canvasRect = containerRef.current?.getBoundingClientRect();
    const insideCanvas = !!canvasRect
      && event.clientX >= canvasRect.left
      && event.clientX <= canvasRect.right
      && event.clientY >= canvasRect.top
      && event.clientY <= canvasRect.bottom;
    if (!insideCanvas) return;

    const openPicker = () => {
      if (!rfInstance || !canvasRect) return;
      const world = rfInstance.screenToFlowPosition({
        x: event.clientX,
        y: event.clientY,
      });
      const wiring = drag.side === "right"
        ? { sources: drag.nodeIds, targets: [] }
        : { sources: [], targets: drag.nodeIds };
      openNodePicker(
        { x: event.clientX, y: event.clientY, worldX: world.x, worldY: world.y },
        wiring,
      );
    };

    const moved = Math.hypot(
      event.clientX - drag.startClientX,
      event.clientY - drag.startClientY,
    ) > 4;
    if (!moved) {
      openPicker();
      return;
    }

    const hit = document.elementFromPoint(event.clientX, event.clientY);
    const hitNode = hit instanceof Element
      ? hit.closest<HTMLElement>(".react-flow__node[data-id]")
      : null;
    const targetNodeId = hitNode?.dataset.id;
    if (targetNodeId === SELECTION_NODE_ID || drag.nodeIds.includes(targetNodeId ?? "")) return;

    if (targetNodeId && nodes.some((node) => node.id === targetNodeId)) {
      const connections = drag.side === "right"
        ? drag.nodeIds.map((source) => ({ source, target: targetNodeId }))
        : drag.nodeIds.map((target) => ({ source: targetNodeId, target }));
      const store = mode === "creative" ? useCreativeStore.getState() : useProfessionalStore.getState();
      store.connectMany(connections);
      return;
    }

    openPicker();
  }, [clearBatchConnectionPreview, mode, nodes, openNodePicker, rfInstance]);

  const handleBatchConnectionPointerCancel = useCallback((
    event: ReactPointerEvent<HTMLButtonElement>,
  ) => {
    if (batchConnectionDragRef.current?.pointerId === event.pointerId) {
      cancelBatchConnectionDrag();
    }
  }, [cancelBatchConnectionDrag]);

  useEffect(() => () => cancelBatchConnectionDrag(), [cancelBatchConnectionDrag]);

  const nodeTypes = useMemo(
    () => ({
      ...(mode === "creative" ? creativeNodeTypes : professionalNodeTypes),
      [SELECTION_NODE_TYPE]: SelectionFrameNode,
    }),
    [mode],
  );
  const selectedNodes = useMemo(() => nodes.filter((node) => node.selected), [nodes]);

  /** 框选≥2 个节点时追加一个虚拟选区节点，让选区能像节点一样左右拉线。 */
  const flowNodes = useMemo(() => {
    if (selectedNodes.length < 2) return nodes;
    const box = boundsOfNodes(selectedNodes);
    if (!box) return nodes;
    return [
      ...nodes,
      {
        id: SELECTION_NODE_ID,
        type: SELECTION_NODE_TYPE,
        position: { x: box.left - SELECTION_FRAME_PADDING, y: box.top - SELECTION_FRAME_PADDING },
        data: {
          selectedNodeIds: selectedNodes.map((node) => node.id),
          onConnectionPointerDown: handleBatchConnectionPointerDown,
          onConnectionPointerMove: handleBatchConnectionPointerMove,
          onConnectionPointerUp: handleBatchConnectionPointerUp,
          onConnectionPointerCancel: handleBatchConnectionPointerCancel,
        } as SelectionFrameNodeData,
        width: box.right - box.left + SELECTION_FRAME_PADDING * 2,
        height: box.bottom - box.top + SELECTION_FRAME_PADDING * 2,
        draggable: false,
        selectable: false,
        deletable: false,
        // Selected node cards use z-index 20; keep the group handles above them
        // so pointerdown reaches this batch-connection surface.
        style: { pointerEvents: "none", zIndex: 30 },
      // 这是仅用于画布交互的临时节点，不进入工作流 store 或持久化模型。
      } as unknown as WorkflowNode,
    ];
  }, [
    handleBatchConnectionPointerCancel,
    handleBatchConnectionPointerDown,
    handleBatchConnectionPointerMove,
    handleBatchConnectionPointerUp,
    nodes,
    selectedNodes,
  ]);

  /** 普通节点连线走 React Flow；选区批量连线由选区按钮的指针手势单独接管。 */
  const handleConnect = useCallback(
    (connection: Connection) => {
      const store = mode === "creative" ? useCreativeStore.getState() : useProfessionalStore.getState();
      store.onConnect(connection);
    },
    [mode],
  );

  const handleViewportChange = useCallback(
    (vp: Viewport) => {
      setViewport(vp);
    },
    [setViewport],
  );

  const handleNodeDragStart = useCallback(() => {
    // pushHistory snapshots current state, so it must run before the drag mutates positions
    (mode === "creative" ? useCreativeStore : useProfessionalStore).getState().pushHistory();
  }, [mode]);

  const handleNodeDragStop = useCallback(
    (_: unknown, node: { id: string; position: { x: number; y: number } }) => {
      // 拖动期间 onNodesChange 已被 rAF 批处理；落点用 React Flow 给的最终（已 snap）位置再补一次，确保 store 拿到精确坐标
      onNodesChange([{ id: node.id, type: "position", position: node.position }]);
    },
    [onNodesChange],
  );

  const handleDoubleClick = useCallback(
    (event: React.MouseEvent) => {
      if (settingsOpen) return;

      // React Flow 的默认 dblclick 会在 pane 上触发缩放，并可能在冒泡前消费事件。
      // 捕获阶段只接管空白 pane；节点、边和浮层仍保留各自的双击行为。
      const target = event.target;
      if (!(target instanceof HTMLElement)) return;
      if (target.closest(".react-flow__node, .react-flow__edge, .wf-floating-layer")) return;
      event.preventDefault();
      event.stopPropagation();
      if (!rfInstance) return;
      const rect = containerRef.current?.getBoundingClientRect();
      if (!rect) return;
      const screenX = event.clientX - rect.left;
      const screenY = event.clientY - rect.top;
      const worldPos = rfInstance.screenToFlowPosition({ x: screenX, y: screenY });
      openNodePicker({ x: event.clientX, y: event.clientY, worldX: worldPos.x, worldY: worldPos.y });
    },
    [rfInstance, openNodePicker, settingsOpen],
  );

  const handleNodeClick = useCallback(
    (_: React.MouseEvent, node: { id: string }) => {
      setSelectedNodeId(node.id);
      if (!rfInstance) return;
      // 等 React Flow 挂载上下工具栏。仅平移视口，保留节点坐标和缩放。
      requestAnimationFrame(() => {
        const bounds = containerRef.current?.getBoundingClientRect();
        const tools = containerRef.current?.querySelectorAll<HTMLElement>(
          `.react-flow__node-toolbar[data-id="${CSS.escape(node.id)}"]`,
        );
        if (!bounds || !tools?.length) return;
        const rects = Array.from(tools, (tool) => tool.getBoundingClientRect());
        const left = Math.min(...rects.map((rect) => rect.left));
        const right = Math.max(...rects.map((rect) => rect.right));
        const top = Math.min(...rects.map((rect) => rect.top));
        const bottom = Math.max(...rects.map((rect) => rect.bottom));
        const dx = Math.max(bounds.left + 16 - left, Math.min(0, bounds.right - 16 - right));
        const dy = Math.max(bounds.top + 16 - top, Math.min(0, bounds.bottom - 68 - bottom));
        if (Math.abs(dx) < 1 && Math.abs(dy) < 1) return;
        const viewport = rfInstance.getViewport();
        const duration = window.matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : 220;
        void rfInstance.setViewport({ ...viewport, x: viewport.x + dx, y: viewport.y + dy }, { duration });
      });
    },
    [rfInstance, setSelectedNodeId],
  );

  const handlePaneClick = useCallback(() => {
    setSelectedNodeId(null);
    closeNodePicker();
  }, [setSelectedNodeId, closeNodePicker]);

  const handleConnectEnd = useCallback(
    (event: MouseEvent | TouchEvent, state: FinalConnectionState) => {
      // Valid drops create the edge via onConnect; drops on any handle are deliberate, not a miss
      if (state.isValid || state.toHandle || !state.fromNode || !state.fromHandle) return;
      if (!rfInstance) return;
      const clientX = "changedTouches" in event ? event.changedTouches[0].clientX : event.clientX;
      const clientY = "changedTouches" in event ? event.changedTouches[0].clientY : event.clientY;
      const rect = containerRef.current?.getBoundingClientRect();
      if (!rect) return;
      const world = rfInstance.screenToFlowPosition({ x: clientX - rect.left, y: clientY - rect.top });
      openNodePicker(
        { x: clientX, y: clientY, worldX: world.x, worldY: world.y },
        state.fromHandle.type === "source"
          ? { sources: [state.fromNode.id], targets: [] }
          : { sources: [], targets: [state.fromNode.id] },
      );
    },
    [rfInstance, openNodePicker],
  );

  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      // The topmost editor or menu handles its own shortcuts and dismissal.
      const canvas = useCanvasStore.getState();
      if (e.defaultPrevented || canvas.settingsOpen || canvas.creativeLibraryOpen ||
          canvas.cropTarget || canvas.drawingTarget || canvas.outpaintTarget ||
          document.querySelector('[data-app-surface="dialog"], [aria-modal="true"], [data-wf-popover="true"], [role="menu"], [role="listbox"]')) return;
      if (canvas.nodePicker) {
        if (e.key === "Escape") closeNodePicker();
        return;
      }
      if (e.code === "Space" && !isEditableTarget(e.target)) {
        e.preventDefault();
        if (!isSpaceHeldRef.current) {
          isSpaceHeldRef.current = true;
          setIsSpaceHeld(true);
        }
        return;
      }

      if (e.key === "Escape") {
        cancelBatchConnectionDrag();
        onNodesChange(nodes.map((n) => ({ id: n.id, type: "select", selected: false })));
        setSelectedNodeId(null);
        closeNodePicker();
        return;
      }

      if (e.key === "Delete" || e.key === "Backspace") {
        if (selectedNodeId && !isEditableTarget(e.target)) {
          if (mode === "creative") useCreativeStore.getState().removeNode(selectedNodeId);
          else useProfessionalStore.getState().removeNode(selectedNodeId);
          setSelectedNodeId(null);
        }
        return;
      }

      if ((e.ctrlKey || e.metaKey) && e.key === "z" && !e.shiftKey) {
        e.preventDefault();
        if (mode === "creative") useCreativeStore.getState().undo();
        else useProfessionalStore.getState().undo();
        return;
      }
      if ((e.ctrlKey || e.metaKey) && e.key === "z" && e.shiftKey) {
        e.preventDefault();
        if (mode === "creative") useCreativeStore.getState().redo();
        else useProfessionalStore.getState().redo();
        return;
      }
      if ((e.ctrlKey || e.metaKey) && e.key === "y") {
        e.preventDefault();
        if (mode === "creative") useCreativeStore.getState().redo();
        else useProfessionalStore.getState().redo();
        return;
      }

      if ((e.ctrlKey || e.metaKey) && e.key === "a" && !isEditableTarget(e.target)) {
        e.preventDefault();
        const allIds = nodes.map((n) => n.id);
        if (mode === "creative") useCreativeStore.getState().setSelectedIds(allIds);
        else useProfessionalStore.getState().setSelectedIds(allIds);
        return;
      }

      if (e.key === "f" && !isEditableTarget(e.target) && !(e.ctrlKey || e.metaKey)) {
        rfInstance?.fitView({ padding: 0.2, duration: 300, maxZoom: 0.9 });
        return;
      }

      if ((e.ctrlKey || e.metaKey) && e.key === "c" && !isEditableTarget(e.target)) {
        const store = mode === "creative" ? useCreativeStore.getState() : useProfessionalStore.getState();
        const selected = store.nodes.filter((n) => n.selected);
        if (selected.length > 0) {
          clipboardRef.current = { mode, nodes: selected.map((n) => ({ ...n, data: { ...n.data } })) };
        }
        return;
      }

      if ((e.ctrlKey || e.metaKey) && e.key === "v" && !isEditableTarget(e.target)) {
        if (!clipboardRef.current || clipboardRef.current.mode !== mode) return;
        const offset = 40;
        for (const cn of clipboardRef.current.nodes) {
          if (mode === "creative") {
            useCreativeStore.getState().addNodeAt(cn.data.kind, cn.position.x + offset, cn.position.y + offset, cn.data);
          } else {
            useProfessionalStore.getState().addNodeAt(cn.data.kind, cn.position.x + offset, cn.position.y + offset, cn.data);
          }
        }
        return;
      }
    };

    const handleKeyUp = (e: KeyboardEvent) => {
      if (e.code === "Space") {
        isSpaceHeldRef.current = false;
        setIsSpaceHeld(false);
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    window.addEventListener("keyup", handleKeyUp);
    return () => {
      window.removeEventListener("keydown", handleKeyDown);
      window.removeEventListener("keyup", handleKeyUp);
    };
  }, [mode, selectedNodeId, setSelectedNodeId, closeNodePicker, nodes, onNodesChange, rfInstance, cancelBatchConnectionDrag]);

  useEffect(() => {
    const onPaste = (e: ClipboardEvent) => {
      if (isEditableTarget(e.target)) return;
      const items = Array.from(e.clipboardData?.items ?? []);
      const imageFiles = items
        .filter((it) => it.kind === "file" && it.type.startsWith("image/"))
        .map((it) => it.getAsFile())
        .filter((f): f is File => f !== null);
      if (imageFiles.length === 0) return;

      const toEntries = (files: File[]): Promise<Array<{ name: string; url: string; kind: "image" }>> =>
        Promise.all(
          files.map(
            (f, i) =>
              new Promise<{ name: string; url: string; kind: "image" }>((resolve, reject) => {
                const reader = new FileReader();
                reader.onload = () => resolve({ name: `clipboard-${Date.now()}-${i}.png`, url: reader.result as string, kind: "image" });
                reader.onerror = reject;
                reader.readAsDataURL(f);
              }),
          ),
        );

      void toEntries(imageFiles).then((entries) => handleMediaFiles(entries));
    };
    window.addEventListener("paste", onPaste);
    return () => window.removeEventListener("paste", onPaste);
  }, [handleMediaFiles]);

  const handleWheel = useCallback(
    (e: WheelEvent) => {
      if (!rfInstance) return;
      // Floating layers (node toolbar / node picker) scroll natively; don't pan the canvas under them
      if (e.target instanceof HTMLElement && e.target.closest(".react-flow__node-toolbar, .wf-floating-layer")) return;
      e.preventDefault();

      const vp = rfInstance.getViewport();
      const zoomSensitivity = 0.001;
      const panSensitivity = 1;

      if (e.ctrlKey || e.metaKey) {
        // Ctrl+scroll: zoom
        const delta = -e.deltaY * zoomSensitivity;
        const newZoom = Math.min(Math.max(vp.zoom + delta * vp.zoom, 0.2), 3);
        // Zoom toward cursor position
        const rect = containerRef.current?.getBoundingClientRect();
        if (rect) {
          const mouseX = e.clientX - rect.left;
          const mouseY = e.clientY - rect.top;
          const flowPos = rfInstance.screenToFlowPosition({ x: mouseX, y: mouseY });
          const zoomRatio = newZoom / vp.zoom;
          const newX = flowPos.x - (flowPos.x - vp.x) * zoomRatio;
          const newY = flowPos.y - (flowPos.y - vp.y) * zoomRatio;
          rfInstance.setViewport({ x: newX, y: newY, zoom: newZoom });
        } else {
          rfInstance.setViewport({ ...vp, zoom: newZoom });
        }
      } else if (e.shiftKey) {
        // Shift+scroll: horizontal pan
        const dx = e.deltaY * panSensitivity;
        rfInstance.setViewport({ ...vp, x: vp.x - dx });
      } else {
        // Plain scroll: vertical pan
        const dy = e.deltaY * panSensitivity;
        rfInstance.setViewport({ ...vp, y: vp.y - dy });
      }
    },
    [rfInstance],
  );

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    el.addEventListener("wheel", handleWheel, { passive: false });
    return () => el.removeEventListener("wheel", handleWheel);
  }, [handleWheel]);

  return (
    <div
      ref={containerRef}
      className="relative h-full w-full overflow-hidden"
      style={{ background: "var(--wf-base)" }}
      onDoubleClickCapture={handleDoubleClick}
      onDragOver={handleDragOver}
      onDrop={handleDrop}
      onContextMenuCapture={(event) => event.preventDefault()}
    >
      {isExternalDragOver && (
        <div
          className="absolute inset-0 z-50 flex items-center justify-center pointer-events-none"
          style={{ background: "rgba(59,130,246,0.06)", border: "2px dashed rgba(59,130,246,0.5)" }}
        >
          <div
            className="px-5 py-3 rounded-2xl"
            style={{
              background: "rgba(30,30,35,0.9)",
              border: "1px solid rgba(59,130,246,0.3)",
              backdropFilter: "blur(10px)",
            }}
          >
            <span className="text-sm font-medium" style={{ color: "rgba(248,248,248,0.85)" }}>
              {t("canvas.dropImage")}
            </span>
          </div>
        </div>
      )}

      <div ref={rfWrapperRef} className="absolute inset-0">
      <ReactFlow
        nodes={flowNodes}
        edges={edges}
        onNodesChange={onNodesChange}
        onEdgesChange={onEdgesChange}
        onConnect={handleConnect}
        onConnectEnd={handleConnectEnd}
        onNodeDragStart={handleNodeDragStart}
        onNodeDragStop={handleNodeDragStop}
        onInit={setRfInstance}
        onNodeClick={handleNodeClick}
        onPaneClick={handlePaneClick}
        onMove={(_, vp) => handleViewportChange(vp)}
        nodeTypes={nodeTypes}
        edgeTypes={edgeTypes}
        snapToGrid={snapToGrid}
        snapGrid={[32, 32]}
        fitView={!viewportHydrated}
        fitViewOptions={{ maxZoom: 1 }}
        defaultViewport={viewportHydrated ? viewport : undefined}
        minZoom={0.2}
        maxZoom={3}
        // 左键拖动交给框选，避免桌面 WebView 的原生 mousedown 被 pan 手势抢走。
        // 画布平移使用现有滚轮/Shift+滚轮逻辑。
        panOnDrag={isDesktop ? false : [1, 2]}
        selectionOnDrag
        selectionMode={SelectionMode.Partial}
        nodesDraggable={!isSpaceHeld}
        zoomOnScroll={false}
        panOnScroll={false}
        proOptions={{ hideAttribution: true }}
        style={{ background: "transparent" }}
        className="studio-workflow-canvas"
      >
        {gridVisible && <Background variant={BackgroundVariant.Dots} gap={32} size={1} color="rgb(159 159 169 / .22)" />}
      </ReactFlow>
      <svg
        ref={batchConnectionSvgRef}
        aria-hidden="true"
        className="pointer-events-none absolute inset-0 h-full w-full overflow-visible"
        style={{ zIndex: 1002 }}
      />
      </div>

      {nodes.length === 0 && (
        <div className="absolute inset-0 flex items-center justify-center pointer-events-none">
          <div className="wf-empty" data-mode={mode}>
            <div><Trans i18nKey="canvas.addNode" components={{ action: <span /> }} /></div>
            <div>
              {t(mode === "creative" ? "canvas.creativeHint" : "canvas.professionalHint")}
            </div>
          </div>
        </div>
      )}

      <ModeSwitcher />
      <WorkflowBottomBar viewport={viewport} viewportSize={containerSize} onViewportChange={handleViewportChange} rfInstance={rfInstance} />
      <MiniMap containerWidth={containerSize.width} containerHeight={containerSize.height} />
      <NodePicker />
      <CanvasSettingsDialog />
      <WorkflowApprovalDialog />
      {cropTarget && (
        <CropOverlay
          key={cropTarget.nodeId}
          imageUrl={cropTarget.imageUrl}
          itemName={cropTarget.name}
          initialRatio={cropTarget.ratio}
          onConfirm={(dataUrl) => {
            void importCanvasMedia("image", { dataUrl, fileName: `${cropTarget.name}-cropped.png` })
              .then((reference) => {
                useCreativeStore.getState().updateNodeData(cropTarget.nodeId, { imageUrl: reference });
                setCropTarget(null);
              })
              .catch((error) => console.error("[canvas] 裁剪结果入库失败:", error));
          }}
          onCancel={() => setCropTarget(null)}
        />
      )}
      {drawingTarget && (
        <DrawingOverlay
          key={`${drawingTarget.nodeId}-${drawingTarget.mode}`}
          imageUrl={drawingTarget.imageUrl}
          itemName={drawingTarget.name}
          mode={drawingTarget.mode}
          onConfirm={(dataUrl) => {
            void importCanvasMedia("image", { dataUrl, fileName: `${drawingTarget.name}-${drawingTarget.mode}.png` })
              .then((reference) => {
                useCreativeStore.getState().updateNodeData(drawingTarget.nodeId, { imageUrl: reference });
                setDrawingTarget(null);
              })
              .catch((error) => console.error("[canvas] 标注结果入库失败:", error));
          }}
          onCancel={() => setDrawingTarget(null)}
        />
      )}
      {outpaintTarget && (
        <OutpaintOverlay
          key={outpaintTarget.nodeId}
          imageUrl={outpaintTarget.imageUrl}
          itemName={outpaintTarget.name}
          onCancel={() => setOutpaintTarget(null)}
        />
      )}
      {creativeLibraryOpen && (
        <CreativeLibraryPanel
          onClose={() => setCreativeLibraryOpen(false)}
          onUse={(item) => {
            if (!selectedNodeId) return;
            const updates: Record<string, unknown> = {
              _creativeLabel: item.name,
              imagePrompt: item.prompt ?? "",
              status: "idle",
            };
            if (item.imageUrl) updates.imageInputUrls = [item.imageUrl];
            useCreativeStore.getState().updateNodeData(selectedNodeId, updates);
          }}
        />
      )}
    </div>
  );
}

export function CanvasApp() {
  const { t } = useTranslation();
  const { ready, error, retry, problems, preserveAndReload, retrySave } = useWorkflowPersistence();
  return (
    <div className="studio-canvas relative h-screen w-full overflow-hidden">
      <WorkflowPersistenceNotice problems={problems} preserveAndReload={preserveAndReload} retrySave={retrySave} />
      {!ready ? (
        <div className="flex h-full flex-col items-center justify-center gap-3 bg-[#0a0a0a] text-sm text-white/60" role={error ? "alert" : "status"}>
          <span>{t(error ? "canvas.restoreFailed" : "canvas.restoring")}</span>
          {error && <Button variant="secondary" size="sm" onClick={retry}>{t("viewLoading.reload")}</Button>}
        </div>
      ) : <ReactFlowProvider>
        <WorkflowCanvasInner />
      </ReactFlowProvider>}
    </div>
  );
}
