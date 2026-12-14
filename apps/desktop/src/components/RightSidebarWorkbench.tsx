import { HoverInfo } from "./ui/HoverInfo";
import { useEffect, useId, useMemo, useState, type ReactNode } from "react";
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
  type PluginType,
} from "./plugins/pluginRegistry";
import { usePluginAppCards } from "./plugins/usePluginAppCards";
import { ResizablePanel, ResizablePanels } from "./arc/resizable-panels/resizable-panels";
import { openStudioCanvasWindow } from "../api";
import { message } from "./message";
import { Button } from "./shadcn/button";

const STUDIO_CANVAS_CARD: ToolLauncherCard = {
  type: "canvas",
  icon: ["fas", "border-all"],
  title: "Studio Canvas",
  desc: "Open extensible workspace",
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
  renderContext?: PluginRenderContext;
  extraActions?: React.ReactNode;
}

const MIN_CHAT_WIDTH = 500;
const SIDEBAR_MIN_WIDTH = {
  launcher: 280,
  chat: 420,
  files: 400,
  browser: 380,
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
  renderContext,
  extraActions,
}: RightSidebarWorkbenchProps) {
  const [pluginAppCards, , pluginAppsLoaded] = usePluginAppCards(open);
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
        return SIDEBAR_MIN_WIDTH.browser;
      case "terminal":
        return SIDEBAR_MIN_WIDTH.terminal;
      default:
        return SIDEBAR_MIN_WIDTH.default;
    }
  }, [activeTab, showPluginContent]);

  const availablePluginCards = pluginAppCards;
  const launcherCards: ToolLauncherCard[] = useMemo(
    () => [...availablePluginCards, STUDIO_CANVAS_CARD],
    [availablePluginCards],
  );

  const showHeader = visibleTabs.length > 0;

  useEffect(() => {
    if (!open || tabs.length === 0) setIsMaximized(false);
  }, [open, tabs.length]);

  const handleLauncherSelect = (card: ToolLauncherCard) => {
    if (card.type === STUDIO_CANVAS_CARD.type) {
      void openStudioCanvasWindow().catch((error) => {
        message.error(`打开工作画布失败：${String(error)}`);
      });
      return;
    }
    const existing = visibleTabs.find((tab) => tab.type === card.type && !tab.subagent);
    if (existing) {
      onSelectTab(existing.id);
      return;
    }
    onSelectPlugin(card as PluginToolCard);
  };

  const tabContent = (
    <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className={showingSubagent ? "hidden" : "flex min-h-0 flex-1 flex-col overflow-hidden motion-safe:animate-[view-frame-in_120ms_ease-out]"} inert={showingSubagent}>
        {visibleTabs.filter(tab => tab.type === "browser").map(tab => {
          const selected = ordinaryTab?.id === tab.id;
          return <div key={tab.id} className={selected ? "min-h-0 min-w-0 flex-1" : "hidden"} inert={!selected}>
            {renderPluginTab(tab, { ...renderContext, active: open && selected && !showingSubagent })}
          </div>;
        })}
        {ordinaryTab ? ordinaryTab.type !== "browser" && renderPluginTab(ordinaryTab, { ...renderContext, active: open && !showingSubagent })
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
          <HoverInfo content={isMaximized ? "退出全屏文件视图" : "全屏文件视图"}><Button
            variant="ghost"
            size="icon"
            onClick={() => setIsMaximized((value) => !value)}
            className="flex h-7 w-7 flex-shrink-0 items-center justify-center rounded-md text-text-secondary transition-colors hover:bg-hover-bg hover:text-text-base"

          >
            {isMaximized ? (
              <Minimize2 className="h-3.5 w-3.5" strokeWidth={1.8} aria-hidden="true" />
            ) : (
              <Maximize2 className="h-3.5 w-3.5" strokeWidth={1.8} aria-hidden="true" />
            )}
          </Button></HoverInfo>
        ) : null}
        {extraActions}
      </>
    ) : null;

  return (
    <ResizablePanels label="对话与工作区" className={`workbench-panel-split ${isMaximized ? "is-maximized" : ""}`}
      overlay={isMaximized ? 1 : undefined} overlayBelow={MIN_CHAT_WIDTH + sidebarMinWidth}>
      <ResizablePanel id={`${panelId}-conversation`} label="对话" defaultSize={70} minSize={MIN_CHAT_WIDTH}>
        {children}
      </ResizablePanel>
      <ResizablePanel id={`${panelId}-workspace`} label="工作区" defaultSize={30} minSize={sidebarMinWidth}
        overlaySize={Math.max(400, sidebarMinWidth)} collapsible collapsed={!open}
        onCollapsedChange={(collapsed) => {
          onOpenChange(!collapsed);
          if (collapsed) requestAnimationFrame(() => document.querySelector<HTMLButtonElement>("[data-workbench-sidebar-toggle]")?.focus());
        }} className="right-sidebar-workbench">
      <div data-app-surface="workspace" className="relative flex h-full min-h-0 w-full min-w-0 flex-col overflow-hidden bg-bg-base">
        {showHeader && (
          <SidebarPluginHeader
            tabs={visibleTabs}
            activeTabId={activeTabId}
            onSelectTab={onSelectTab}
            onCloseTab={onCloseTab}
            onShowLauncher={onShowLauncher}
            availablePlugins={availablePluginCards}
            onSelectPlugin={(plugin) => onSelectPlugin(plugin as PluginToolCard & { type: PluginType })}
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
