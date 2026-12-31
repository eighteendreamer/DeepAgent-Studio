import { Fragment, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { continuousCornerStyle } from "../../../theme/continuousCorners";
import { createPortal } from "react-dom";
import {
  Paintbrush,
  Eraser,
  Sparkles,
  Maximize,
  Library,
  Clapperboard,
  Move3d,
  Lightbulb,
  Crop,
  Images,
  Download,
  PenLine,
  Copy,
  Trash2,
  Languages,
  RefreshCw,
  ChevronRight,
  Grid2x2,
  Grid3x3,
  LayoutGrid,
  PersonStanding,
  Users,
  IdCard,
  Smile,
  Laugh,
  Clock,
  Sun,
  Wind,
  Layers3,
  FastForward,
  Rewind,
  Video,
  type LucideIcon,
} from "lucide-react";
import {
  DropdownMenu,
  DropdownMenuTrigger,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSub,
  DropdownMenuSubTrigger,
  DropdownMenuSubContent,
} from "../../../components/shadcn/dropdown-menu";
import { SpringSurface } from "../../../components/ui/SpringSurface";
import {
  HoverCard,
  HoverCardTrigger,
  HoverCardContent,
} from "../../../components/shadcn/hover-card";
import { CATEGORY_TREE, type CategoryNode } from "../utils/categoryTree";
import type { WorkflowNodeKind } from "../types";

interface SubmenuItem {
  key: string;
  labelKey: string;
  desc?: string;
  icon?: LucideIcon;
  hasMore?: boolean;
  children?: SubmenuItem[];
  disabled?: boolean;
}

export interface ToolbarAction {
  key: string;
  labelKey: string;
  icon: LucideIcon;
  group: "edit" | "creative" | "finalize" | "system";
  tooltipKey?: string;
  disabled?: boolean;
  danger?: boolean;
  submenu?: SubmenuItem[];
}

// 分镜大师子菜单（照抄 Penguin-Magic NodeFloatingToolbar）
const STORYBOARD_SUBMENU: SubmenuItem[] = [
  { key: "plot-4", labelKey: "canvas.nodeToolbar.items.plot-4", icon: Grid2x2 },
  { key: "multi-cam-9", labelKey: "canvas.nodeToolbar.items.multi-cam-9", icon: Grid3x3 },
  { key: "continuous-25", labelKey: "canvas.nodeToolbar.items.continuous-25", icon: LayoutGrid },
  { key: "char-3view", labelKey: "canvas.nodeToolbar.items.char-3view", icon: PersonStanding },
  { key: "char-4view", labelKey: "canvas.nodeToolbar.items.char-4view", icon: Users },
  { key: "char-design-sheet", labelKey: "canvas.nodeToolbar.items.char-design-sheet", icon: IdCard },
  { key: "emoji-grid-9", labelKey: "canvas.nodeToolbar.items.emoji-grid-9", icon: Smile },
  { key: "scene-after-3", labelKey: "canvas.nodeToolbar.items.scene-after-3", icon: FastForward },
  { key: "scene-before-5", labelKey: "canvas.nodeToolbar.items.scene-before-5", icon: Rewind },
  { key: "camera-control", labelKey: "canvas.nodeToolbar.items.camera-control", icon: Video, hasMore: true, children: [
    { key: "cam-dolly-in", labelKey: "canvas.nodeToolbar.items.cam-dolly-in" },
    { key: "cam-dolly-out", labelKey: "canvas.nodeToolbar.items.cam-dolly-out" },
    { key: "cam-pan-left", labelKey: "canvas.nodeToolbar.items.cam-pan-left" },
    { key: "cam-pan-right", labelKey: "canvas.nodeToolbar.items.cam-pan-right" },
    { key: "cam-tilt-up", labelKey: "canvas.nodeToolbar.items.cam-tilt-up" },
    { key: "cam-tilt-down", labelKey: "canvas.nodeToolbar.items.cam-tilt-down" },
    { key: "cam-zoom-in", labelKey: "canvas.nodeToolbar.items.cam-zoom-in" },
    { key: "cam-zoom-out", labelKey: "canvas.nodeToolbar.items.cam-zoom-out" },
    { key: "cam-orbit-left", labelKey: "canvas.nodeToolbar.items.cam-orbit-left" },
    { key: "cam-orbit-right", labelKey: "canvas.nodeToolbar.items.cam-orbit-right" },
    { key: "cam-crane-up", labelKey: "canvas.nodeToolbar.items.cam-crane-up" },
    { key: "cam-crane-down", labelKey: "canvas.nodeToolbar.items.cam-crane-down" },
    { key: "cam-move", labelKey: "canvas.nodeToolbar.items.cam-move" },
    { key: "cam-follow", labelKey: "canvas.nodeToolbar.items.cam-follow" },
    { key: "cam-static", labelKey: "canvas.nodeToolbar.items.cam-static" },
    { key: "cam-arc", labelKey: "canvas.nodeToolbar.items.cam-arc" },
    { key: "cam-dutch", labelKey: "canvas.nodeToolbar.items.cam-dutch" },
  ]},
  { key: "film-light", labelKey: "canvas.nodeToolbar.items.film-light", icon: Sun, hasMore: true, children: [
    { key: "film-light-key", labelKey: "canvas.nodeToolbar.items.film-light-key" },
    { key: "film-light-fill", labelKey: "canvas.nodeToolbar.items.film-light-fill" },
    { key: "film-light-rim", labelKey: "canvas.nodeToolbar.items.film-light-rim" },
    { key: "film-light-hair", labelKey: "canvas.nodeToolbar.items.film-light-hair" },
    { key: "film-light-side", labelKey: "canvas.nodeToolbar.items.film-light-side" },
    { key: "film-light-edge", labelKey: "canvas.nodeToolbar.items.film-light-edge" },
    { key: "film-light-top", labelKey: "canvas.nodeToolbar.items.film-light-top" },
    { key: "film-light-bottom", labelKey: "canvas.nodeToolbar.items.film-light-bottom" },
    { key: "film-light-eye", labelKey: "canvas.nodeToolbar.items.film-light-eye" },
    { key: "film-light-chiaroscuro", labelKey: "canvas.nodeToolbar.items.film-light-chiaroscuro" },
    { key: "film-light-rembrandt", labelKey: "canvas.nodeToolbar.items.film-light-rembrandt" },
    { key: "film-light-butterfly", labelKey: "canvas.nodeToolbar.items.film-light-butterfly" },
    { key: "film-light-loop", labelKey: "canvas.nodeToolbar.items.film-light-loop" },
    { key: "film-light-split", labelKey: "canvas.nodeToolbar.items.film-light-split" },
    { key: "film-light-highkey", labelKey: "canvas.nodeToolbar.items.film-light-highkey" },
    { key: "film-light-flat", labelKey: "canvas.nodeToolbar.items.film-light-flat" },
  ]},
  { key: "time-design", labelKey: "canvas.nodeToolbar.items.time-design", icon: Clock, hasMore: true, children: [
    { key: "time-spring-dawn", labelKey: "canvas.nodeToolbar.items.time-spring-dawn" },
    { key: "time-spring-noon", labelKey: "canvas.nodeToolbar.items.time-spring-noon" },
    { key: "time-spring-dusk", labelKey: "canvas.nodeToolbar.items.time-spring-dusk" },
    { key: "time-spring-night", labelKey: "canvas.nodeToolbar.items.time-spring-night" },
    { key: "time-summer-dawn", labelKey: "canvas.nodeToolbar.items.time-summer-dawn" },
    { key: "time-summer-noon", labelKey: "canvas.nodeToolbar.items.time-summer-noon" },
    { key: "time-summer-dusk", labelKey: "canvas.nodeToolbar.items.time-summer-dusk" },
    { key: "time-summer-night", labelKey: "canvas.nodeToolbar.items.time-summer-night" },
    { key: "time-autumn-dawn", labelKey: "canvas.nodeToolbar.items.time-autumn-dawn" },
    { key: "time-autumn-noon", labelKey: "canvas.nodeToolbar.items.time-autumn-noon" },
    { key: "time-autumn-dusk", labelKey: "canvas.nodeToolbar.items.time-autumn-dusk" },
    { key: "time-autumn-night", labelKey: "canvas.nodeToolbar.items.time-autumn-night" },
    { key: "time-winter-dawn", labelKey: "canvas.nodeToolbar.items.time-winter-dawn" },
    { key: "time-winter-noon", labelKey: "canvas.nodeToolbar.items.time-winter-noon" },
    { key: "time-winter-dusk", labelKey: "canvas.nodeToolbar.items.time-winter-dusk" },
    { key: "time-winter-night", labelKey: "canvas.nodeToolbar.items.time-winter-night" },
  ]},
  { key: "emotion-reset", labelKey: "canvas.nodeToolbar.items.emotion-reset", icon: Laugh, hasMore: true, children: [
    { key: "emo-angry", labelKey: "canvas.nodeToolbar.items.emo-angry" },
    { key: "emo-smile", labelKey: "canvas.nodeToolbar.items.emo-smile" },
    { key: "emo-think", labelKey: "canvas.nodeToolbar.items.emo-think" },
    { key: "emo-confused", labelKey: "canvas.nodeToolbar.items.emo-confused" },
    { key: "emo-scared", labelKey: "canvas.nodeToolbar.items.emo-scared" },
    { key: "emo-peek", labelKey: "canvas.nodeToolbar.items.emo-peek" },
    { key: "emo-evil", labelKey: "canvas.nodeToolbar.items.emo-evil" },
    { key: "emo-cry", labelKey: "canvas.nodeToolbar.items.emo-cry" },
  ]},
  { key: "depth-parallax", labelKey: "canvas.nodeToolbar.items.depth-parallax", icon: Layers3 },
  { key: "dynamic-effect", labelKey: "canvas.nodeToolbar.items.dynamic-effect", icon: Wind, hasMore: true, children: [
    { key: "fx-rain", labelKey: "canvas.nodeToolbar.items.fx-rain" },
    { key: "fx-snow", labelKey: "canvas.nodeToolbar.items.fx-snow" },
    { key: "fx-sand", labelKey: "canvas.nodeToolbar.items.fx-sand" },
    { key: "fx-god-rays", labelKey: "canvas.nodeToolbar.items.fx-god-rays" },
    { key: "fx-ember", labelKey: "canvas.nodeToolbar.items.fx-ember" },
    { key: "fx-biolum", labelKey: "canvas.nodeToolbar.items.fx-biolum" },
    { key: "fx-petal-fall", labelKey: "canvas.nodeToolbar.items.fx-petal-fall" },
    { key: "fx-firefly", labelKey: "canvas.nodeToolbar.items.fx-firefly" },
    { key: "fx-dust-beam", labelKey: "canvas.nodeToolbar.items.fx-dust-beam" },
    { key: "fx-fallen-leaves", labelKey: "canvas.nodeToolbar.items.fx-fallen-leaves" },
    { key: "fx-fog", labelKey: "canvas.nodeToolbar.items.fx-fog" },
    { key: "fx-sparkle", labelKey: "canvas.nodeToolbar.items.fx-sparkle" },
    { key: "fx-steam", labelKey: "canvas.nodeToolbar.items.fx-steam" },
    { key: "fx-wind", labelKey: "canvas.nodeToolbar.items.fx-wind" },
  ]},
];

const IMAGE_ACTIONS: ToolbarAction[] = [
  { key: "repaint", labelKey: "canvas.nodeToolbar.items.repaint", icon: Paintbrush, group: "edit", tooltipKey: "canvas.nodeToolbar.tooltips.repaint" },
  { key: "erase", labelKey: "canvas.nodeToolbar.items.erase", icon: Eraser, group: "edit", tooltipKey: "canvas.nodeToolbar.tooltips.erase" },
  { key: "enhance", labelKey: "canvas.nodeToolbar.items.upscale", icon: Sparkles, group: "edit", tooltipKey: "canvas.nodeToolbar.tooltips.upscale", disabled: true },
  { key: "outpaint", labelKey: "canvas.nodeToolbar.items.outpaint", icon: Maximize, group: "edit", tooltipKey: "canvas.nodeToolbar.tooltips.outpaint" },
  { key: "creative-library", labelKey: "canvas.nodeToolbar.items.creative-library", icon: Library, group: "creative", tooltipKey: "canvas.nodeToolbar.tooltips.creative-library" },
  { key: "storyboard", labelKey: "canvas.nodeToolbar.items.storyboard", icon: Clapperboard, group: "creative", tooltipKey: "canvas.nodeToolbar.tooltips.storyboard", submenu: STORYBOARD_SUBMENU },
  { key: "angle", labelKey: "canvas.nodeToolbar.items.angle", icon: Move3d, group: "creative", tooltipKey: "canvas.nodeToolbar.tooltips.angle", disabled: true },
  { key: "lighting", labelKey: "canvas.nodeToolbar.items.lighting", icon: Lightbulb, group: "creative", tooltipKey: "canvas.nodeToolbar.tooltips.lighting", disabled: true },
  { key: "crop", labelKey: "canvas.nodeToolbar.items.crop", icon: Crop, group: "finalize", tooltipKey: "canvas.nodeToolbar.tooltips.crop" },
  { key: "save-asset", labelKey: "canvas.nodeToolbar.items.save-asset", icon: Images, group: "finalize", tooltipKey: "canvas.nodeToolbar.tooltips.save-asset" },
  { key: "download", labelKey: "canvas.nodeToolbar.items.download", icon: Download, group: "finalize" },
  { key: "rename", labelKey: "canvas.nodeToolbar.items.rename", icon: PenLine, group: "system", tooltipKey: "canvas.nodeToolbar.tooltips.rename" },
  { key: "duplicate", labelKey: "canvas.nodeToolbar.items.duplicate", icon: Copy, group: "system", tooltipKey: "canvas.nodeToolbar.tooltips.duplicate" },
  { key: "delete", labelKey: "canvas.nodeToolbar.items.delete", icon: Trash2, group: "system", danger: true },
];

const VIDEO_ACTIONS: ToolbarAction[] = [
  { key: "enhance", labelKey: "canvas.nodeToolbar.items.enhance", icon: Sparkles, group: "edit", tooltipKey: "canvas.nodeToolbar.tooltips.enhance", disabled: true },
  { key: "translate", labelKey: "canvas.nodeToolbar.items.translate", icon: Languages, group: "edit" },
  { key: "regen", labelKey: "canvas.nodeToolbar.items.regen", icon: RefreshCw, group: "edit" },
  { key: "creative-library", labelKey: "canvas.nodeToolbar.items.creative-library", icon: Library, group: "finalize", tooltipKey: "canvas.nodeToolbar.tooltips.creative-library" },
  { key: "download", labelKey: "canvas.nodeToolbar.items.download", icon: Download, group: "finalize" },
  { key: "rename", labelKey: "canvas.nodeToolbar.items.rename", icon: PenLine, group: "system", tooltipKey: "canvas.nodeToolbar.tooltips.rename" },
  { key: "duplicate", labelKey: "canvas.nodeToolbar.items.duplicate", icon: Copy, group: "system", tooltipKey: "canvas.nodeToolbar.tooltips.duplicate" },
  { key: "delete", labelKey: "canvas.nodeToolbar.items.delete", icon: Trash2, group: "system", danger: true },
];

const TEXT_ACTIONS: ToolbarAction[] = [
  { key: "creative-library", labelKey: "canvas.nodeToolbar.items.creative-library", icon: Library, group: "creative", tooltipKey: "canvas.nodeToolbar.tooltips.creative-library" },
  { key: "translate", labelKey: "canvas.nodeToolbar.items.translate", icon: Languages, group: "edit" },
  { key: "regen", labelKey: "canvas.nodeToolbar.items.regen", icon: RefreshCw, group: "edit" },
  { key: "download", labelKey: "canvas.nodeToolbar.items.download", icon: Download, group: "finalize" },
  { key: "rename", labelKey: "canvas.nodeToolbar.items.rename", icon: PenLine, group: "system", tooltipKey: "canvas.nodeToolbar.tooltips.rename" },
  { key: "duplicate", labelKey: "canvas.nodeToolbar.items.duplicate", icon: Copy, group: "system", tooltipKey: "canvas.nodeToolbar.tooltips.duplicate" },
  { key: "delete", labelKey: "canvas.nodeToolbar.items.delete", icon: Trash2, group: "system", danger: true },
];

const PRO_ACTIONS: ToolbarAction[] = [
  { key: "rename", labelKey: "canvas.nodeToolbar.items.rename", icon: PenLine, group: "system", tooltipKey: "canvas.nodeToolbar.tooltips.rename" },
  { key: "duplicate", labelKey: "canvas.nodeToolbar.items.duplicate", icon: Copy, group: "system", tooltipKey: "canvas.nodeToolbar.tooltips.duplicate" },
  { key: "delete", labelKey: "canvas.nodeToolbar.items.delete", icon: Trash2, group: "system", danger: true },
];

const PICKER_ACTIONS: ToolbarAction[] = [
  { key: "rename", labelKey: "canvas.nodeToolbar.items.rename", icon: PenLine, group: "system", tooltipKey: "canvas.nodeToolbar.tooltips.rename" },
  { key: "duplicate", labelKey: "canvas.nodeToolbar.items.duplicate", icon: Copy, group: "system", tooltipKey: "canvas.nodeToolbar.tooltips.duplicate" },
  { key: "delete", labelKey: "canvas.nodeToolbar.items.delete", icon: Trash2, group: "system", danger: true },
];

const PRO_KINDS: Set<string> = new Set([
  "start", "end", "if-else", "iteration", "llm", "agent", "question-classifier",
  "parameter-extractor", "knowledge-retrieval", "code", "http-request",
  "template-transform", "variable-aggregator", "tool", "human-input",
]);

function getActions(kind: WorkflowNodeKind): ToolbarAction[] {
  if (PRO_KINDS.has(kind)) return PRO_ACTIONS;
  switch (kind) {
    case "category-picker":
      return PICKER_ACTIONS;
    case "image-gen":
    case "image-edit":
    case "image-compare":
      return IMAGE_ACTIONS;
    case "video-gen":
    case "video-stitch":
      return VIDEO_ACTIONS;
    case "text-gen":
    case "script-gen":
      return TEXT_ACTIONS;
    default:
      return PRO_ACTIONS;
  }
}

const ICON_COLOR = "rgba(255,255,255,0.82)";
const LABEL_COLOR = "rgba(255,255,255,0.85)";
const DIVIDER_COLOR = "rgba(255,255,255,0.12)";
const SUB_ITEM_COLOR = "rgba(255,255,255,0.88)";
const SUB_DESC_COLOR = "rgba(255,255,255,0.5)";
const OPEN_BG = "rgba(255,255,255,0.1)";

// 与二级菜单同一套暗色玻璃，遮盖 shadcn 默认亮色变量
const TOOLTIP_CONTENT_CLASS =
  "!rounded-lg !p-2 !text-[12px] !font-medium !text-[rgba(255,255,255,0.85)] " +
  "!border !border-white/8 !bg-[rgba(24,24,27,0.92)] backdrop-blur-[40px] " +
  "!shadow-[0_6px_24px_rgba(0,0,0,0.32)]";

// 二级和三级菜单沿用节点工具栏的底色。
const SUBMENU_SURFACE: React.CSSProperties = {
  background: "var(--wf-panel)",
  border: "1px solid rgba(255,255,255,0.08)",
  boxShadow: "0 6px 24px rgba(0,0,0,0.24)",
  backdropFilter: "blur(40px)",
  WebkitBackdropFilter: "blur(40px)",
  ...continuousCornerStyle(12),
};

const SUBMENU_Z_INDEX = 10001;

function resolveSubmenuPosition({
  triggerRect,
  menuWidth,
  menuHeight,
  viewportWidth,
  viewportHeight,
  gap = 8,
}: {
  triggerRect: DOMRect;
  menuWidth: number;
  menuHeight: number;
  viewportWidth: number;
  viewportHeight: number;
  gap?: number;
}): { left: number; top: number } {
  let left = triggerRect.left + triggerRect.width / 2 - menuWidth / 2;
  left = Math.max(gap, Math.min(left, viewportWidth - menuWidth - gap));
  const spaceAbove = triggerRect.top - gap;
  const spaceBelow = viewportHeight - triggerRect.bottom - gap;
  let top = spaceBelow < menuHeight && spaceAbove > spaceBelow
    ? triggerRect.top - menuHeight - gap
    : triggerRect.bottom + gap;
  top = Math.max(gap, Math.min(top, viewportHeight - menuHeight - gap));
  return { left, top };
}

const GROUP_ORDER: Array<ToolbarAction["group"]> = ["edit", "creative", "finalize", "system"];

interface NodeFloatingToolbarProps {
  kind: WorkflowNodeKind;
  onDelete: () => void;
  onRename: () => void;
  onDuplicate: () => void;
  onDownload: () => void;
  onCrop?: () => void;
  onAnnotate?: () => void;
  onErase?: () => void;
  onOutpaint?: () => void;
  onCreativeLibrary?: () => void;
  onSaveAsset?: (categoryKey: string) => void;
  onStoryboardPreset?: (key: string) => void;
}

export function NodeFloatingToolbar({ kind, onDelete, onRename, onDuplicate, onDownload, onCrop, onAnnotate, onErase, onOutpaint, onCreativeLibrary, onSaveAsset, onStoryboardPreset }: NodeFloatingToolbarProps) {
  const { t } = useTranslation();
  const actions = getActions(kind);
  const [openSubmenu, setOpenSubmenu] = useState<string | null>(null);
  const [openNestedKey, setOpenNestedKey] = useState<string | null>(null);
  const [submenuPos, setSubmenuPos] = useState<{ left: number; top: number } | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const submenuRef = useRef<HTMLDivElement>(null);
  const triggerRectRef = useRef<DOMRect | null>(null);
  const nestedRectRef = useRef<DOMRect | null>(null);

  // Portal 到 body 后按触发按钮实测定位（layout effect 在绘制前修正）
  useLayoutEffect(() => {
    if (!openSubmenu || !submenuRef.current || !triggerRectRef.current) return;
    const menuRect = submenuRef.current.getBoundingClientRect();
    setSubmenuPos(
      resolveSubmenuPosition({
        triggerRect: triggerRectRef.current,
        menuWidth: menuRect.width || 230,
        menuHeight: menuRect.height || 360,
        viewportWidth: window.innerWidth,
        viewportHeight: window.innerHeight,
      }),
    );
  }, [openSubmenu]);

  // 点击外部关闭（排除工具栏本体与 Portal 渲染的子菜单）
  useEffect(() => {
    if (!openSubmenu) return;
    const handler = (e: MouseEvent) => {
      const target = e.target as Node;
      if (rootRef.current && rootRef.current.contains(target)) return;
      if (target instanceof HTMLElement && target.closest?.('[data-wf-popover="true"]')) return;
      setOpenSubmenu(null);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      event.preventDefault();
      if (openNestedKey) setOpenNestedKey(null);
      else setOpenSubmenu(null);
    };
    window.addEventListener("mousedown", handler);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("mousedown", handler);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [openSubmenu, openNestedKey]);

  useEffect(() => {
    if (!openSubmenu) setOpenNestedKey(null);
  }, [openSubmenu]);

  const renderSubmenuPortal = (action: ToolbarAction) => {
    if (!action.submenu?.length || openSubmenu !== action.key) return null;
    const trigger = triggerRectRef.current;
    const fallbackLeft = trigger ? trigger.left + trigger.width / 2 - 115 : 0;
    const fallbackTop = trigger ? trigger.bottom + 8 : 0;
    return createPortal(
      <SpringSurface
        ref={submenuRef}
        reveal="menu" data-state="open"
        data-side={trigger && submenuPos && submenuPos.top < trigger.top ? "top" : "bottom"}
        data-wf-popover="true"
        className="wf-floating-layer overflow-hidden"
        onDoubleClick={(e) => e.stopPropagation()}
        onContextMenu={(e) => e.stopPropagation()}
        style={{
          ...SUBMENU_SURFACE,
          position: "fixed",
          left: submenuPos?.left ?? fallbackLeft,
          top: submenuPos?.top ?? fallbackTop,
          zIndex: SUBMENU_Z_INDEX,
        }}
      >
        <div className="max-h-[360px] overflow-y-auto overscroll-contain" style={{ scrollbarWidth: "none" }}>
          <div className="flex min-w-[230px] flex-col gap-0.5 p-1.5">
            {action.submenu.map((child) => {
              const ChildIcon = child.icon;
              const hasNested = !!(child.hasMore && child.children?.length);
              const isNestedOpen = openNestedKey === child.key;
              return (
                <div key={child.key} className="relative">
                  <button
                    type="button"
                    disabled={child.disabled}
                    onClick={(e) => {
                      e.stopPropagation();
                      if (hasNested) {
                        nestedRectRef.current = e.currentTarget.getBoundingClientRect();
                        setOpenNestedKey((prev) => (prev === child.key ? null : child.key));
                      } else {
                        if (action.key === "storyboard" && onStoryboardPreset) {
                          onStoryboardPreset(child.key);
                        }
                        setOpenSubmenu(null);
                      }
                    }}
                    onMouseEnter={(e) => {
                      if (child.disabled) return;
                      if (hasNested) {
                        nestedRectRef.current = e.currentTarget.getBoundingClientRect();
                        setOpenNestedKey(child.key);
                      } else {
                        setOpenNestedKey(null);
                      }
                    }}
                    className="flex w-full items-center gap-2 rounded-lg px-2.5 py-2 text-left transition-colors duration-100 hover:bg-white/10"
                    style={{
                      color: SUB_ITEM_COLOR,
                      opacity: child.disabled ? 0.45 : 1,
                      cursor: child.disabled ? "not-allowed" : "pointer",
                    }}
                  >
                    {ChildIcon && <ChildIcon className="h-4 w-4 flex-shrink-0 opacity-70" strokeWidth={1.8} />}
                    <div className="min-w-0 flex-1">
                      <div className="truncate text-[12.5px] font-medium leading-snug">{t(child.labelKey)}</div>
                      {child.desc && (
                        <div className="mt-0.5 truncate text-[10.5px]" style={{ color: SUB_DESC_COLOR }}>
                          {child.desc}
                        </div>
                      )}
                    </div>
                    {child.hasMore && <ChevronRight className="h-4 w-4 flex-shrink-0 opacity-50" />}
                  </button>
                  {hasNested && isNestedOpen && nestedRectRef.current && createPortal(
                    (() => {
                      const rect = nestedRectRef.current;
                      const nestedW = 230;
                      const nestedH = Math.min((child.children?.length || 0) * 36 + 16, 400);
                      let left = rect.right + 4;
                      let top = rect.top;
                      if (left + nestedW > window.innerWidth) left = rect.left - nestedW - 4;
                      if (top + nestedH > window.innerHeight) top = Math.max(8, window.innerHeight - nestedH - 8);
                      return (
                        <SpringSurface
                          reveal="menu" data-state="open" data-side={left < rect.left ? "left" : "right"}
                          data-wf-popover="true"
                          className="wf-floating-layer overflow-hidden"
                          style={{ ...SUBMENU_SURFACE, position: "fixed", left, top, zIndex: SUBMENU_Z_INDEX }}
                          onMouseLeave={() => setOpenNestedKey(null)}
                        >
                          <div className="max-h-[400px] overflow-y-auto overscroll-contain" style={{ scrollbarWidth: "none" }}>
                            <div className="flex min-w-[230px] flex-col gap-0.5 p-1.5">
                              {child.children!.map((grandChild) => (
                                <button
                                  key={grandChild.key}
                                  type="button"
                                  onClick={(e) => {
                                    e.stopPropagation();
                                    setOpenNestedKey(null);
                                    setOpenSubmenu(null);
                                  }}
                                  className="flex w-full items-center whitespace-nowrap rounded-lg px-2.5 py-2 text-left transition-colors duration-100 hover:bg-white/10"
                                  style={{ color: SUB_ITEM_COLOR }}
                                >
                                <div className="text-[12.5px] font-medium leading-snug">{t(grandChild.labelKey)}</div>
                                </button>
                              ))}
                            </div>
                          </div>
                        </SpringSurface>
                      );
                    })(),
                    document.body,
                  )}
                </div>
              );
            })}
            <div className="mt-0.5 pt-1.5">
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  setOpenSubmenu(null);
                }}
                className="flex w-full items-center rounded-lg px-2.5 py-2 text-left text-[12px] font-medium transition-colors duration-100 hover:bg-white/10"
                style={{ color: SUB_DESC_COLOR }}
              >
                {t("canvas.nodeToolbar.cancel")}
              </button>
            </div>
          </div>
        </div>
      </SpringSurface>,
      document.body,
    );
  };

  const renderCategoryMenu = (nodes: CategoryNode[]): React.ReactNode =>
    nodes.map((node) =>
      node.children && node.children.length > 0 ? (
        <DropdownMenuSub key={node.key}>
          <DropdownMenuSubTrigger className="!min-h-9 !text-[13px] data-[highlighted]:!bg-white/10">
            <node.icon className="mr-2 h-4 w-4" />
            {t(node.labelKey)}
          </DropdownMenuSubTrigger>
          <DropdownMenuSubContent className="!max-h-[60vh] !overflow-y-auto">
            {renderCategoryMenu(node.children)}
          </DropdownMenuSubContent>
        </DropdownMenuSub>
      ) : (
        <DropdownMenuItem key={node.key} onClick={() => { onSaveAsset?.(node.key); }} className="!min-h-9 !text-[13px] data-[highlighted]:!bg-white/10">
          <node.icon className="mr-2 h-4 w-4" />
          {t(node.labelKey)}
        </DropdownMenuItem>
      ),
    );

  const actionClass = "flex h-8 shrink-0 items-center gap-[3px] rounded-[10px] px-2 transition-colors duration-100 hover:bg-white/10 disabled:cursor-not-allowed disabled:opacity-45 disabled:hover:bg-transparent";
  const renderAction = (action: ToolbarAction) => {
    const Icon = action.icon;
    const hasSubmenu = !!action.submenu?.length;
    const isSaveAsset = action.key === "save-asset";
    const isOpen = openSubmenu === action.key;

    if (isSaveAsset) {
      return (
        <DropdownMenu key={action.key}>
          <DropdownMenuTrigger asChild>
            <button
              type="button"
              disabled={action.disabled}
              className={actionClass}
              onMouseDown={(e) => e.stopPropagation()}
            >
              <Icon className="h-4 w-4" strokeWidth={1.8} style={{ color: ICON_COLOR }} />
              <span className="whitespace-nowrap text-[13px] font-medium" style={{ color: LABEL_COLOR }}>{t(action.labelKey)}</span>
            </button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start" className="!max-h-[70vh] !overflow-y-auto">
            <div className="px-2 py-1 text-[11px] font-medium" style={{ color: "rgba(255,255,255,0.4)" }}>{t("canvas.nodeToolbar.saveToCategory")}</div>
            {renderCategoryMenu(CATEGORY_TREE)}
          </DropdownMenuContent>
        </DropdownMenu>
      );
    }

    const wired: Record<string, (() => void) | undefined> = {
      delete: onDelete,
      rename: onRename,
      duplicate: onDuplicate,
      download: onDownload,
      crop: onCrop,
      repaint: onAnnotate,
      erase: onErase,
      outpaint: onOutpaint,
      "creative-library": onCreativeLibrary,
    };
    const handler = wired[action.key];
    const button = (
      <button
        type="button"
        disabled={action.disabled}
        className={actionClass}
        style={{ background: isOpen ? OPEN_BG : undefined }}
        onMouseDown={(e) => e.stopPropagation()}
        onClick={(e) => {
          e.stopPropagation();
          if (hasSubmenu) {
            triggerRectRef.current = e.currentTarget.getBoundingClientRect();
            setOpenNestedKey(null);
            setOpenSubmenu((prev) => (prev === action.key ? null : action.key));
            return;
          }
          setOpenSubmenu(null);
          handler?.();
        }}
      >
        <Icon
          className="h-4 w-4"
          strokeWidth={1.8}
          style={{ color: action.danger ? "rgba(248,113,113,0.9)" : ICON_COLOR }}
        />
        <span
          className="whitespace-nowrap text-[13px] font-medium"
          style={{ color: action.danger ? "rgba(248,113,113,0.9)" : LABEL_COLOR }}
        >
          {t(action.labelKey)}
        </span>
        {hasSubmenu && <ChevronRight className="h-4 w-4" style={{ color: "rgba(255,255,255,0.45)" }} />}
      </button>
    );
    const buttonWithTooltip = action.tooltipKey ? (
      <HoverCard>
        <HoverCardTrigger render={button} delay={250} closeDelay={100} />
        <HoverCardContent side="bottom" sideOffset={8} className={TOOLTIP_CONTENT_CLASS}>
          {t(action.tooltipKey)}
        </HoverCardContent>
      </HoverCard>
    ) : (
      button
    );
    return (
      <Fragment key={action.key}>
        {buttonWithTooltip}
        {renderSubmenuPortal(action)}
      </Fragment>
    );
  };

  const groups = GROUP_ORDER.map((group) => actions.filter((a) => a.group === group)).filter(
    (items) => items.length > 0,
  );

  return (
    <div
      ref={rootRef}
      className="wf-node-tools flex items-center gap-0.5 rounded-[14px] px-1.5"
      style={{
        height: 44,
        background: "var(--wf-panel)",
        border: "1px solid rgba(255,255,255,0.08)",
        boxShadow: "0 6px 24px rgba(0,0,0,0.24)",
        backdropFilter: "blur(40px)",
        WebkitBackdropFilter: "blur(40px)",
      }}
      onMouseDown={(e) => e.stopPropagation()}
      onClick={(e) => e.stopPropagation()}
    >
      {groups.map((items, index) => (
        <div key={items[0].group} className="flex items-center gap-0.5">
          {index > 0 && <div className="h-[18px] w-px" style={{ background: DIVIDER_COLOR }} />}
          {items.map(renderAction)}
        </div>
      ))}
    </div>
  );
}
