import { HoverInfo } from "./ui/HoverInfo";
import { useEffect, useId, useMemo, useRef, useState, type ReactNode } from "react";
import { useAppKeyboardShortcuts } from "../keyboardShortcuts";
import { useTranslation } from "react-i18next";
import { Maximize2, Minimize2 } from "lucide-react";
import { SidebarPluginHeader } from "./SidebarPluginHeader";
import { ToolLauncherPanel, type ToolLauncherCard } from "./ToolLauncherPanel";
import {
  createPluginTab,
  getPluginDefinition,
  renderPluginTab,
  type PluginRenderContext,
  type PluginTab,
  type PluginTitleContext,
  type PluginToolCard,
} from "./plugins/pluginRegistry";
import { usePluginAppCards } from "./plugins/usePluginAppCards";
import { ResizablePanel, ResizablePanels } from "./arc/resizable-panels/resizable-panels";
import { RESIZABLE_LAYOUT_PRESETS } from "./arc/resizable-panels/layout-presets";
import { openStudioCanvasWindow } from "../api";
import { message } from "./message";
import { Button } from "./shadcn/button";

const STUDIO_CANVAS_CARD: ToolLauncherCard = {
  type: "canvas",
  title: "Studio Canvas",
  desc: "Open extensible workspace",
};

const MOBILE_PREVIEW_CARD: ToolLauncherCard = {
  type: "mobile_preview",
  title: "Mobile preview",
  desc: "Preview the mobile app",
};

interface RightSidebarWorkbenchProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  children: ReactNode;
  tabs: PluginTab[];
  activeTabId: string;
  onSelectTab: (id: string) => void;
  onCloseTab: (id: string) => void;
  onShowLauncher: () => void;
  onSelectPlugin: (card: PluginToolCard) => void;
  onToggleTerminal?: () => void;
  onCloseOverlay?: () => void;
  onCloseBottom?: () => void;
  renderContext?: PluginRenderContext;
  extraActions?: React.ReactNode;
}

const MIN_CHAT_WIDTH = 500;
const SIDEBAR_MIN_WIDTH = {
  launcher: 280,
  chat: 420,
  files: 468,
  changes: 500,
  browser: 420,
  recording: 454,
  utilities: 516,
  terminal: 360,
  default: 340,
} as const;

export function RightSidebarWorkbench({
  open,
  onOpenChange,
  children,
  tabs,
  activeTabId,
  onSelectTab,
  onCloseTab,
  onShowLauncher,
  onSelectPlugin,
  onToggleTerminal,
  onCloseOverlay,
  onCloseBottom,
  renderContext,
  extraActions,
}: RightSidebarWorkbenchProps) {
  const { t } = useTranslation();
  const [pluginAppCards, refreshCards, pluginAppsLoaded] = usePluginAppCards(open);
  const pending = useRef(0);
  useEffect(() => () => { ++pending.current; }, []);
  const [toolRequest, setToolRequest] = useState<PluginRenderContext["toolRequest"]>();
  const panelId = useId();
  const [isMaximized, setIsMaximized] = useState(false);

  const visibleTabs = useMemo(
    () => tabs.filter((tab) => getPluginDefinition(tab.type) != null
      && (tab.type !== "utilities" || pluginAppCards.some(card => card.type === "utilities"))
      && (tab.type !== "browser" || pluginAppCards.some(card => card.type === "browser" && card.pluginId === "browser@builtin"))),
    [tabs, pluginAppCards],
  );
  const activeTab = visibleTabs.find((tab) => tab.id === activeTabId) ?? null;
  useEffect(() => {
    if (!pluginAppsLoaded || !open || pluginAppCards.some(card => card.type === "browser" && card.pluginId === "browser@builtin")) return;
    tabs.filter(tab => tab.type === "browser").forEach(tab => onCloseTab(tab.id));
  }, [pluginAppsLoaded, open, pluginAppCards, tabs, onCloseTab]);
  const showPluginContent = Boolean(activeTab && activeTabId !== "new");
  const subagentTab = visibleTabs.find((tab) => tab.subagent);
  const showingSubagent = !!activeTab?.subagent;
  // While reading a child, retain the mounted workspace behind it: this keeps
  // file selection and ordinary side-chat drafts exactly where the user left them.
  const ordinaryTab = showingSubagent
    ? visibleTabs.find((tab) => tab.id === subagentTab?.subagent?.returnTabId && !tab.subagent)
    : activeTab;

  const sidebarMinWidth = useMemo(() => {
    if (!showPluginContent || !activeTab) return SIDEBAR_MIN_WIDTH.launcher;
    switch (activeTab.type) {
      case "chat":
        return SIDEBAR_MIN_WIDTH.chat;
      case "files":
        return SIDEBAR_MIN_WIDTH.files;
      case "browser":
      case "project_map":
        return SIDEBAR_MIN_WIDTH.browser;
      case "changes":
      case "recording":
      case "utilities":
        return SIDEBAR_MIN_WIDTH[activeTab.type];
      case "terminal":
        return SIDEBAR_MIN_WIDTH.terminal;
      default:
        return SIDEBAR_MIN_WIDTH.default;
    }
  }, [activeTab, showPluginContent]);

  const workspaceWidth = Math.max(400, sidebarMinWidth);
  const availablePluginCards = pluginAppCards;
  const launcherCards: ToolLauncherCard[] = useMemo(
    () => [...availablePluginCards, MOBILE_PREVIEW_CARD, STUDIO_CANVAS_CARD],
    [availablePluginCards],
  );

  const showHeader = visibleTabs.length > 0;

  useEffect(() => {
    if (!open || tabs.length === 0) setIsMaximized(false);
  }, [open, tabs.length]);

  const handleLauncherSelect = (card: ToolLauncherCard, request?: PluginRenderContext["toolRequest"]) => {
    ++pending.current;
    if (card.type === STUDIO_CANVAS_CARD.type) {
      void openStudioCanvasWindow().catch((error) => {
        message.error(t("chatView.canvasOpenFailed", { error: String(error) }));
      });
      return;
    }
    if (card.type === "terminal" && onToggleTerminal) {
      onToggleTerminal();
      return;
    }
    onOpenChange(true);
    setToolRequest(request);
    const existing = activeTab?.type === card.type && !activeTab.subagent ? activeTab
      : tabs.find((tab) => tab.type === card.type && !tab.subagent);
    if (existing) {
      onSelectTab(existing.id);
      return;
    }
    onSelectPlugin(card as PluginToolCard);
  };

  const launch = async (type: PluginToolCard["type"], action?: NonNullable<PluginRenderContext["toolRequest"]>["action"]) => {
    const id = ++pending.current;
    const cards = open && pluginAppsLoaded ? pluginAppCards : await refreshCards();
    if (pending.current !== id) return;
    const card = cards.find(item => item.type === type && (type !== "browser" || item.pluginId === "browser@builtin"));
    if (!card) {
      message.error(type === "browser" ? t("settings.browser.pluginDisabled")
        : t("settings.shortcuts.toolUnavailable", { tool: t(`chatView.tools.${type}`) }));
      return;
    }
    handleLauncherSelect(card, action ? { id, action } : undefined);
  };
  useAppKeyboardShortcuts({
    toggleSidePanel: () => { ++pending.current; onOpenChange(!open); },
    toggleTerminal: onToggleTerminal,
    openSideChat: () => launch("chat"),
    openProjectMap: () => launch("project_map"),
    openRecording: () => launch("recording"),
    openFilePreview: () => launch("file_preview"),
    openUtilities: () => launch("utilities"),
    openCanvas: () => handleLauncherSelect(STUDIO_CANVAS_CARD),
    searchFiles: () => launch("files", "search"),
    toggleFileTree: () => launch("files", open && activeTab?.type === "files" ? "toggleTree" : "showTree"),
    openBrowserTab: () => launch("browser", "address"),
    focusBrowserAddress: () => launch("browser", "address"),
    toggleBrowserPanel: () => {
      if (open && activeTab?.type === "browser") onOpenChange(false);
      else void launch("browser");
    },
    close: onCloseOverlay ?? (open ? () => {
      if (activeTab) onCloseTab(activeTab.id);
      else onOpenChange(false);
    } : onCloseBottom),
  }, true, "workspace");

  useEffect(() => {
    if (!open || !activeTab) setToolRequest(undefined);
  }, [open, activeTab]);

  const fullscreenLabel = t(isMaximized ? "chatView.exitFileFullscreen" : "chatView.fileFullscreen");
  const tabContent = (
    <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className={showingSubagent ? "hidden" : "flex min-h-0 flex-1 flex-col overflow-hidden motion-safe:animate-[view-frame-in_120ms_ease-out]"} inert={showingSubagent}>
        {visibleTabs.filter(tab => tab.type === "browser").map(tab => {
          const selected = ordinaryTab?.id === tab.id;
          return <div key={tab.id} className={selected ? "min-h-0 min-w-0 flex-1" : "hidden"} inert={!selected}>
            {renderPluginTab(tab, { ...renderContext, toolRequest: selected ? toolRequest : undefined, active: open && selected && !showingSubagent })}
          </div>;
        })}
        {ordinaryTab ? ordinaryTab.type !== "browser" && renderPluginTab(ordinaryTab, { ...renderContext, toolRequest, active: open && !showingSubagent })
          : <ToolLauncherPanel cards={launcherCards} onSelect={handleLauncherSelect} variant="codex" />}
      </div>
      {subagentTab && <div className={showingSubagent ? "flex min-h-0 flex-1 flex-col overflow-hidden" : "hidden"} inert={!showingSubagent}>
        {renderPluginTab(subagentTab, { ...renderContext, subagentVisible: showingSubagent && open })}
      </div>}
    </div>
  );

  const headerExtraActions =
    activeTab?.type === "files" || activeTab?.type === "changes" || extraActions ? (
      <>
        {activeTab?.type === "files" || activeTab?.type === "changes" ? (
          <HoverInfo content={fullscreenLabel}><Button
            variant="ghost"
            size="icon"
            aria-label={fullscreenLabel}
            onClick={() => setIsMaximized((value) => !value)}
            className="flex size-8 flex-shrink-0 items-center justify-center rounded-[10px] text-text-secondary transition-colors duration-100 ease-out hover:bg-hover-bg hover:text-text-base"

          >
            {isMaximized ? (
              <Minimize2 className="h-4 w-4" strokeWidth={1.8} aria-hidden="true" />
            ) : (
              <Maximize2 className="h-4 w-4" strokeWidth={1.8} aria-hidden="true" />
            )}
          </Button></HoverInfo>
        ) : null}
        {extraActions}
      </>
    ) : null;

  return (
    <ResizablePanels label={t("chatView.splitWorkspace")} className={`workbench-panel-split ${isMaximized ? "is-maximized" : ""}`}
      initialPaneIndex={1} initialPaneWidth={workspaceWidth}
      overlay={isMaximized ? 1 : undefined} overlayBelow={MIN_CHAT_WIDTH + sidebarMinWidth}>
      <ResizablePanel id={`${panelId}-conversation`} label={t("chatView.chat")} defaultSize={RESIZABLE_LAYOUT_PRESETS.workbench.conversationShare} minSize={MIN_CHAT_WIDTH}>
        {children}
      </ResizablePanel>
      <ResizablePanel id={`${panelId}-workspace`} label={t("chatView.bottomPanel.workspace")} defaultSize={RESIZABLE_LAYOUT_PRESETS.workbench.workspaceShare} minSize={sidebarMinWidth}
        overlaySize={workspaceWidth} collapsible collapsed={!open}
        onCollapsedChange={(collapsed) => {
          onOpenChange(!collapsed);
          if (collapsed) requestAnimationFrame(() => document.querySelector<HTMLButtonElement>("[data-workbench-sidebar-toggle]")?.focus());
        }} className="right-sidebar-workbench">
      <div data-app-surface="workspace" className="relative flex h-full min-h-0 w-full min-w-0 flex-col overflow-hidden bg-bg-base">
        {showHeader && (
          <SidebarPluginHeader
            tabs={visibleTabs}
            activeTabId={activeTabId}
            onSelectTab={id => { setToolRequest(undefined); onSelectTab(id); }}
            onCloseTab={onCloseTab}
            onShowLauncher={onShowLauncher}
            availablePlugins={launcherCards}
            onSelectPlugin={handleLauncherSelect}
            reserveRightActionsSpace
            extraActions={headerExtraActions}
          />
        )}

        {tabContent}
      </div>
      </ResizablePanel>
    </ResizablePanels>
  );
}

export { createPluginTab };
export type { PluginTab, PluginTitleContext, PluginToolCard };
