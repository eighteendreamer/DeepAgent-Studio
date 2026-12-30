import { HoverInfo } from "./ui/HoverInfo";
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { createPortal } from "react-dom";
import { Archive, Ellipsis, FolderOpen, Layers, Network, SquarePen, X } from "lucide-react";
import { PinThumbtackIcon } from "./ui/PinThumbtackIcon";
import { useTranslation } from "react-i18next";
import { MENU_ITEM_ATTR, SlidingMenuList } from "./ui/SlidingMenuList";
import { MENU_LIST, MOTION } from "./ui/motion";
import { SpringSurface } from "./ui/SpringSurface";
import { MenuTriggerOpenContext, MorphPanelLayoutContext } from "./ui/MorphPanelLayoutContext";
import { cn } from "./shadcn/utils";
import { Button } from "./shadcn/button";

const PANEL_WIDTH = 232;

const PROJECT_MENU = {
  pad: "p-1.5 space-y-0.5",
  row: "relative z-[1] flex h-[38px] w-full cursor-pointer items-center rounded-xl px-2.5 text-left text-sm text-text-base whitespace-nowrap",
  icon: "mr-2.5 size-4 shrink-0 stroke-[1.8] text-text-secondary",
  pill: "left-0 right-0 rounded-lg",
} as const;

type Anchor = { top: number; left: number };

type Props = {
  isPinned: boolean;
  open: boolean;
  contextMenuPosition?: Anchor;
  onOpenChange: (open: boolean) => void;
  onTriggerReady: (button: HTMLButtonElement) => void;
  onPin: () => void;
  onEdit: () => void;
  onAddSection: () => void;
  onOpenExplorer: () => void;
  onOpenMap: () => void;
  onArchive: () => void;
  onRemove: () => void;
};

const PANEL_GAP = 6;

function anchorPanelRightOfTrigger(triggerRect: DOMRect) {
  const margin = 8;
  let left = triggerRect.right + PANEL_GAP;
  left = Math.min(left, window.innerWidth - PANEL_WIDTH - margin);
  left = Math.max(margin, left);
  return left;
}

export function SidebarProjectMenu({
  isPinned,
  open,
  contextMenuPosition,
  onOpenChange,
  onTriggerReady,
  onPin,
  onEdit,
  onAddSection,
  onOpenExplorer,
  onOpenMap,
  onArchive,
  onRemove,
}: Props) {
  const { t } = useTranslation();
  const [present, setPresent] = useState(open);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const initialItem = useRef<"first" | "last" | null>(null);
  const panelRef = useRef<HTMLDivElement>(null);
  const [anchor, setAnchor] = useState<Anchor>({ top: 0, left: 0 });
  const [layoutAnimating, setLayoutAnimating] = useState(false);

  const close = () => {
    triggerRef.current?.focus({ preventScroll: true });
    onOpenChange(false);
  };

  const choices = () => Array.from(panelRef.current?.querySelectorAll<HTMLButtonElement>(
    `[${MENU_ITEM_ATTR}]:not(:disabled)`,
  ) ?? []);

  const onMenuKey = (event: ReactKeyboardEvent) => {
    const { key } = event;
    if (open && key === "Tab") {
      // The portal is at the end of <body>. Resume native tab order at the opener.
      close();
      return;
    }
    if (key !== "ArrowDown" && key !== "ArrowUp" && !(open && (key === "Home" || key === "End"))) return;
    event.preventDefault();
    if (!open) {
      initialItem.current = key === "ArrowUp" ? "last" : "first";
      onOpenChange(true);
      return;
    }
    const items = choices();
    const current = items.findIndex(item => item === document.activeElement);
    const last = items.length - 1;
    const next = key === "Home" ? 0 : key === "End" ? last
      : key === "ArrowUp" ? (current <= 0 ? last : current - 1)
      : current === last ? 0 : current + 1;
    items[next]?.focus();
  };

  useLayoutEffect(() => {
    if (!open || !initialItem.current) return;
    // A retained surface clears inert after the DOM state change.
    const frame = requestAnimationFrame(() => {
      const items = choices();
      items[initialItem.current === "last" ? items.length - 1 : 0]?.focus({ preventScroll: true });
      initialItem.current = null;
    });
    return () => cancelAnimationFrame(frame);
  }, [open]);

  const syncAnchor = useCallback(() => {
    const triggerRect = triggerRef.current?.getBoundingClientRect();
    if (!triggerRect) return;
    const margin = 8;
    const panelHeight = panelRef.current?.offsetHeight ?? 0;
    setAnchor({
      top: Math.max(margin, Math.min(
        contextMenuPosition?.top ?? triggerRect.top,
        window.innerHeight - panelHeight - margin,
      )),
      left: contextMenuPosition
        ? Math.max(margin, Math.min(contextMenuPosition.left, window.innerWidth - PANEL_WIDTH - margin))
        : anchorPanelRightOfTrigger(triggerRect),
    });
  }, [contextMenuPosition]);

  useLayoutEffect(() => {
    if (!open) {
      setLayoutAnimating(false);
      return;
    }
    syncAnchor();
    setPresent(true);
    setLayoutAnimating(true);
    const fallback = window.setTimeout(() => setLayoutAnimating(false), 820);
    return () => clearTimeout(fallback);
  }, [open, syncAnchor]);

  useEffect(() => {
    if (!open) return;
    const onScrollOrResize = () => syncAnchor();
    window.addEventListener("resize", onScrollOrResize);
    window.addEventListener("scroll", onScrollOrResize, true);
    return () => {
      window.removeEventListener("resize", onScrollOrResize);
      window.removeEventListener("scroll", onScrollOrResize, true);
    };
  }, [open, syncAnchor]);

  useEffect(() => {
    if (!open) return;
    const onOutside = (e: MouseEvent) => {
      const target = e.target as Node;
      if (triggerRef.current?.contains(target) || panelRef.current?.contains(target)) return;
      onOpenChange(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !e.defaultPrevented) {
        e.preventDefault();
        triggerRef.current?.focus({ preventScroll: true });
        onOpenChange(false);
      }
    };
    document.addEventListener("mousedown", onOutside);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onOutside);
      document.removeEventListener("keydown", onKey);
    };
  }, [open, onOpenChange]);

  const run = (action: () => void) => {
    close();
    action();
  };

  const menuContent = (
    <div className={PROJECT_MENU.pad} onClick={(e) => e.stopPropagation()}>
      <SlidingMenuList activeId="__none__" pillClassName={PROJECT_MENU.pill}>
        <button type="button" role="menuitem" tabIndex={-1}
          {...{ [MENU_ITEM_ATTR]: "pin" }}
          className={cn(PROJECT_MENU.row, MOTION.fast)}
          onClick={() => run(onPin)}
        >
          <PinThumbtackIcon pinned={isPinned} className="mr-2.5 size-4 shrink-0" />
          {isPinned ? t("sidebar.unpin") : t("sidebar.pin")}
        </button>
        <button type="button" role="menuitem" tabIndex={-1}
          {...{ [MENU_ITEM_ATTR]: "edit" }}
          className={cn(PROJECT_MENU.row, MOTION.fast)}
          onClick={() => run(onEdit)}
        >
          <SquarePen className={PROJECT_MENU.icon} />
          {t("sidebar.edit")}
        </button>
        <button type="button" role="menuitem" tabIndex={-1}
          {...{ [MENU_ITEM_ATTR]: "section" }}
          className={cn(PROJECT_MENU.row, MOTION.fast)}
          onClick={() => run(onAddSection)}
        >
          <Layers className={PROJECT_MENU.icon} />
          {t("sidebar.addSection")}
        </button>
        <button type="button" role="menuitem" tabIndex={-1}
          {...{ [MENU_ITEM_ATTR]: "explorer" }}
          className={cn(PROJECT_MENU.row, MOTION.fast)}
          onClick={() => run(onOpenExplorer)}
        >
          <FolderOpen className={PROJECT_MENU.icon} />
          {t("sidebar.openInExplorer")}
        </button>
        <button type="button" role="menuitem" tabIndex={-1}
          {...{ [MENU_ITEM_ATTR]: "map" }}
          className={cn(PROJECT_MENU.row, MOTION.fast)}
          onClick={() => run(onOpenMap)}
        >
          <Network className={PROJECT_MENU.icon} />
          {t("sidebar.projectMap")}
        </button>
        <div className={MENU_LIST.divider} />
        <button type="button" role="menuitem" tabIndex={-1}
          {...{ [MENU_ITEM_ATTR]: "archive" }}
          className={cn(PROJECT_MENU.row, MOTION.fast)}
          onClick={() => run(onArchive)}
        >
          <Archive className={PROJECT_MENU.icon} />
          {t("sidebar.archiveChats")}
        </button>
        <button type="button" role="menuitem" tabIndex={-1}
          {...{ [MENU_ITEM_ATTR]: "remove" }}
          className={cn(PROJECT_MENU.row, MOTION.fast, "text-red-700 dark:text-red-400")}
          onClick={() => run(onRemove)}
        >
          <X className={cn(PROJECT_MENU.icon, "text-current")} />
          {t("sidebar.removeProject")}
        </button>
      </SlidingMenuList>
    </div>
  );

  return (
    <div className="relative" onKeyDown={onMenuKey}>
      <MenuTriggerOpenContext.Provider value={open}>
        <HoverInfo content={t("sidebar.projectOptions")}>
          <Button variant="ghost" size="icon" aria-label={t("sidebar.projectOptions")} aria-haspopup="menu" aria-expanded={open}
            ref={(node) => {
              triggerRef.current = node;
              if (node) onTriggerReady(node);
            }}
            type="button"
            className="sidebar-action-button"
            onClick={(e) => {
              e.stopPropagation();
              onOpenChange(!open);
            }}
          >
            <Ellipsis className="size-4" />
          </Button>
        </HoverInfo>
      </MenuTriggerOpenContext.Provider>

      {(open || present) &&
        createPortal(
          <div
            data-custom-contextmenu="1"
            onContextMenu={(event) => {
              event.preventDefault();
              event.stopPropagation();
            }}
            style={{
              position: "fixed",
              top: anchor.top,
              left: anchor.left,
              width: PANEL_WIDTH,
              zIndex: 200,
            }}
          >
            <SpringSurface
              ref={panelRef}
              reveal={contextMenuPosition ? "menu" : "liquid"}
              tabIndex={-1}
              role="menu"
              data-side={contextMenuPosition ? "bottom" : "right"}
              data-align="start"
              data-state={open ? "open" : "closed"}
              anchor={contextMenuPosition ? undefined : triggerRef}
              onMotionExit={() => setPresent(false)}
              style={{ transformOrigin: "top left" }}
              className={cn(
                "overflow-hidden rounded-2xl bg-elevated-bg shadow-[0_6px_24px_rgba(0,0,0,0.10)]",
                layoutAnimating && "overflow-hidden",
              )}
            >
              <MorphPanelLayoutContext.Provider value={layoutAnimating}>
                {menuContent}
              </MorphPanelLayoutContext.Provider>
            </SpringSurface>
          </div>,
          document.body,
        )}
    </div>
  );
}
