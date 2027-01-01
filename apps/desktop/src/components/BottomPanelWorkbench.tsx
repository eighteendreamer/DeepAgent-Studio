import { useId, useState, type ReactNode } from "react";
import { Maximize2, Minimize2, X } from "lucide-react";
import { ResizablePanel, ResizablePanels } from "./arc/resizable-panels/resizable-panels";
import { RESIZABLE_LAYOUT_PRESETS } from "./arc/resizable-panels/layout-presets";
import { SidebarPluginHeader } from "./SidebarPluginHeader";
import { ToolLauncherPanel } from "./ToolLauncherPanel";
import { renderPluginTab, type PluginRenderContext, type PluginTab, type PluginToolCard } from "./plugins/pluginRegistry";
import { Button } from "./shadcn/button";
import { HoverInfo } from "./ui/HoverInfo";
import { message } from "./message";
import { useTranslation } from "react-i18next";

export function useTerminalToggle(
  open: boolean, setOpen: (open: boolean) => void, tabs: PluginTab[], activeId: string,
  select: (id: string) => void, launch: (card: PluginToolCard) => void, refresh: () => Promise<PluginToolCard[]>,
) {
  const { t } = useTranslation();
  return async () => {
    const terminal = tabs.find(tab => tab.type === "terminal" && tab.id === activeId)
      ?? tabs.find(tab => tab.type === "terminal");
    if (open && terminal?.id === activeId) {
      setOpen(false);
      return;
    }
    const card = (await refresh()).find(item => item.type === "terminal");
    if (!card) {
      message.error(t("settings.shortcuts.toolUnavailable", { tool: t("chatView.tools.terminal") }));
      return;
    }
    if (terminal) select(terminal.id);
    else launch(card);
    setOpen(true);
  };
}

interface Props {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  tabs: PluginTab[];
  activeTabId: string;
  onSelectTab: (id: string) => void;
  onCloseTab: (id: string) => void;
  onOpenPlugin: (card: PluginToolCard) => void;
  cards: PluginToolCard[];
  renderContext: PluginRenderContext;
  children: ReactNode;
}

/** Same Arc layout as the sidebars. Collapsing keeps shell sessions mounted. */
export function BottomPanelWorkbench({ open, onOpenChange, tabs, activeTabId, onSelectTab, onCloseTab, onOpenPlugin, cards, renderContext, children }: Props) {
  const { t } = useTranslation();
  const id = useId();
  const [expanded, setExpanded] = useState(false);
  const resizeLabel = expanded ? t("chatView.bottomPanel.restore") : t("chatView.bottomPanel.maximize");
  const ResizeIcon = expanded ? Minimize2 : Maximize2;
  return <ResizablePanels direction="vertical" label={t("chatView.bottomPanel.workspaceAndTerminal")} className="bottom-workbench-split" overlay={expanded && open ? 1 : undefined}>
    <ResizablePanel id={`${id}-main`} label={t("chatView.bottomPanel.workspace")} defaultSize={RESIZABLE_LAYOUT_PRESETS.bottom.mainShare} minSize={160}>
      {children}
    </ResizablePanel>
    <ResizablePanel id={`${id}-bottom`} label={t("chatView.bottomPanel.terminal")} defaultSize={RESIZABLE_LAYOUT_PRESETS.bottom.terminalShare} minSize={160} overlaySize={246}
      collapsible collapsed={!open} className="bottom-panel-workbench"
      onCollapsedChange={collapsed => {
        if (collapsed) setExpanded(false);
        onOpenChange(!collapsed);
        if (collapsed) requestAnimationFrame(() => document.querySelector<HTMLButtonElement>("[data-workbench-bottom-toggle]")?.focus());
      }}>
      <section data-app-surface="workspace" aria-label={t("chatView.bottomPanel.terminal")} className="flex h-full min-h-0 flex-col overflow-hidden bg-bg-base">
        <SidebarPluginHeader tabs={tabs} activeTabId={activeTabId} onSelectTab={onSelectTab} onCloseTab={onCloseTab}
          onShowLauncher={() => onSelectTab("new")} availablePlugins={cards} onSelectPlugin={card => onOpenPlugin(card as PluginToolCard)}
          extraActions={<>
            <HoverInfo content={resizeLabel}><Button variant="ghost" size="icon" className="size-[26px] rounded-lg"
              aria-label={resizeLabel} aria-pressed={expanded} onClick={() => setExpanded(value => !value)}>
              <ResizeIcon size={16} strokeWidth={1.8} />
            </Button></HoverInfo>
            <HoverInfo content={t("chatView.bottomPanel.collapse")}><Button variant="ghost" size="icon" className="size-[26px] rounded-lg"
              aria-label={t("chatView.bottomPanel.collapse")} onClick={() => onOpenChange(false)}><X size={16} strokeWidth={1.8} /></Button></HoverInfo>
          </>} />
        <div className="relative flex min-h-0 flex-1 flex-col overflow-hidden">
          {activeTabId === "new" && <ToolLauncherPanel cards={cards} onSelect={onOpenPlugin} variant="bottom" />}
          {tabs.map(tab => <div key={tab.id} className={activeTabId === tab.id ? "flex min-h-0 flex-1 flex-col" : "hidden"}
            inert={!open || activeTabId !== tab.id}>
            {(tab.type === "terminal" || activeTabId === tab.id) && renderPluginTab(tab, { ...renderContext, active: open && activeTabId === tab.id })}
          </div>)}
        </div>
      </section>
    </ResizablePanel>
  </ResizablePanels>;
}
