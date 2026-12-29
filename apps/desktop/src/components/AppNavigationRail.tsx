import { Blocks, Book, Clock, Database, Ellipsis, MessageSquarePlus, MonitorUp, Search, Server, SquarePen, type LucideIcon } from "lucide-react";
import { FontAwesomeIcon } from "@fortawesome/react-fontawesome";
import { faHouse } from "@fortawesome/free-solid-svg-icons";
import { useTranslation } from "react-i18next";
import { useState } from "react";
import { useKeyboardBindings } from "../keyboardShortcuts";
import { Button } from "./shadcn/button";
import { cn } from "./shadcn/utils";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "./shadcn/dropdown-menu";
import { HoverInfo, HoverInfoGroup } from "./ui/HoverInfo";
import { MenuTriggerOpenContext } from "./ui/MorphPanelLayoutContext";
import { SlidingPill, useSlidingIndicator } from "./ui/SlidingPill";
import { NAVIGATION_MOTION } from "./ui/motion";
import { SidebarSettingsMenu } from "./SidebarSettingsMenu";
import type { PluginMenuPage, PluginPageId } from "./plugins/pluginTypes";

type OverflowSurface = "automation" | "remote" | "database";
type NavigationSurface = "start" | "chat" | "plugins" | "skills" | "knowledge" | "settings" | OverflowSurface | PluginPageId;
const OVERFLOW_NAV: { id: OverflowSurface; icon: LucideIcon }[] = [
  { id: "automation", icon: Clock },
  { id: "remote", icon: Server },
  { id: "database", icon: Database },
];

interface Props {
  activeSurface: NavigationSurface;
  onHome: () => void;
  onNewChat: () => void;
  onOpenSearch: () => void;
  onOpenCustomize: () => void;
  onOpenKnowledge: () => void;
  onOpenAutomation: () => void;
  onOpenRemote: () => void;
  onOpenDatabase: () => void;
  onOpenSkydive?: () => void;
  onFeedback: () => void;
  onOpenSettings: () => void;
  onLogout: () => void;
  onPrepareSurface?: (id: string) => void;
  pluginPages?: readonly PluginMenuPage[];
  onOpenPluginPage?: (id: PluginPageId) => void;
}

/** Persistent feature navigation; the adjacent sidebar belongs to the active workspace. */
export function AppNavigationRail(props: Props) {
  const { t } = useTranslation();
  const { hint } = useKeyboardBindings();
  const [otherMenuOpen, setOtherMenuOpen] = useState(false);
  const overflowActive = props.activeSurface.startsWith("plugin:") || OVERFLOW_NAV.some(item => item.id === props.activeSurface);
  const customizing = props.activeSurface === "plugins" || props.activeSurface === "skills";
  const activeNavId = overflowActive ? "other" : customizing ? "customize" : props.activeSurface;
  const { containerRef, containerProps, indicatorStyle } = useSlidingIndicator({
    hoverSelector: "[data-nav]", activeSelector: `[data-nav="${activeNavId}"]`,
    followFocus: true,
  });
  const overflowActions: Record<OverflowSurface, () => void> = {
    automation: props.onOpenAutomation,
    remote: props.onOpenRemote,
    database: props.onOpenDatabase,
  };
  const mainNav = [
    { id: "new-chat", key: "newChat", icon: SquarePen, action: props.onNewChat },
    { id: "search", key: "search", icon: Search, action: props.onOpenSearch },
    { id: "customize", key: "customize", icon: Blocks, action: props.onOpenCustomize, preload: "plugins" },
    { id: "knowledge", key: "knowledge", icon: Book, action: props.onOpenKnowledge },
  ];

  return <HoverInfoGroup side="right" delay={NAVIGATION_MOTION.tooltipDelay} closeDelay={0}><nav className="app-navigation-rail" aria-label={t("sidebar.navigation")}>
    <HoverInfo content={t("sidebar.home")} side="right">
    <Button variant="ghost" size="icon" className="app-navigation-home"
      aria-label={t("sidebar.home")}
      aria-current={props.activeSurface === "start" ? "page" : undefined} onClick={props.onHome}>
      <FontAwesomeIcon icon={faHouse} />
    </Button>
    </HoverInfo>
    <div ref={containerRef} {...containerProps} className="app-navigation-items">
      {mainNav.map(item => <HoverInfo key={item.id} content={hint(t(`sidebar.${item.key}`),
        item.id === "new-chat" ? "newChat" : item.id === "search" ? "searchChats" : undefined)} side="right">
        <Button variant="ghost" size="icon" className="app-navigation-button relative z-[1] hover:bg-transparent"
          data-nav={item.id} aria-label={t(`sidebar.${item.key}`)}
          onPointerEnter={() => props.onPrepareSurface?.(item.preload ?? item.id)} onFocus={() => props.onPrepareSurface?.(item.preload ?? item.id)}
          aria-current={activeNavId === item.id ? "page" : undefined} onClick={item.action}>
          <item.icon />
        </Button>
      </HoverInfo>)}
      <DropdownMenu modal={false} onOpenChange={setOtherMenuOpen}>
        <MenuTriggerOpenContext.Provider value={otherMenuOpen}>
        <HoverInfo content={t("sidebar.other")} side="right">
        <DropdownMenuTrigger asChild>
          <Button variant="ghost" size="icon" data-nav="other" className="app-navigation-button relative z-[1] hover:bg-transparent"
            aria-label={t("sidebar.other")} aria-current={overflowActive ? "page" : undefined}>
            <Ellipsis />
          </Button>
        </DropdownMenuTrigger>
        </HoverInfo>
        </MenuTriggerOpenContext.Provider>
        <DropdownMenuContent side="right" align="start" sideOffset={10}
          className="max-h-[var(--radix-dropdown-menu-content-available-height)] min-w-[10.5rem] max-w-[18rem] overflow-y-auto">
          {OVERFLOW_NAV.map(item => <DropdownMenuItem key={item.id}
            data-nav-surface={item.id}
            onPointerEnter={() => props.onPrepareSurface?.(item.id)} onFocus={() => props.onPrepareSurface?.(item.id)}
            className={cn("gap-2 text-sm", props.activeSurface === item.id && "font-medium bg-sidebar-highlight")}
            onSelect={() => overflowActions[item.id]()}>
            <item.icon className="h-4 w-4 shrink-0 text-text-secondary" />{t(`sidebar.${item.id}`)}
          </DropdownMenuItem>)}
          {Boolean(props.pluginPages?.length) && <DropdownMenuSeparator />}
          {props.pluginPages?.map(page => <DropdownMenuItem key={page.id}
            data-nav-surface={page.id}
            aria-current={props.activeSurface === page.id ? "page" : undefined}
            className={cn("gap-2 text-sm", props.activeSurface === page.id && "font-medium bg-sidebar-highlight")}
            onSelect={() => props.onOpenPluginPage?.(page.id)}>
            <FontAwesomeIcon icon={page.icon} className="h-4 w-4 shrink-0 text-text-secondary" />
            <span className="truncate">{page.title}</span>
          </DropdownMenuItem>)}
        </DropdownMenuContent>
      </DropdownMenu>
      <SlidingPill style={indicatorStyle} className="left-0 right-0 bg-sidebar-highlight rounded-[10px]" />
    </div>
    <div className="app-navigation-bottom">
      <HoverInfo content="DAS-Skydive" side="right">
        <Button variant="ghost" size="icon" className="app-navigation-button" aria-label="DAS-Skydive"
          data-skydive-open onClick={() => props.onOpenSkydive?.()}><MonitorUp /></Button>
      </HoverInfo>
      <HoverInfo content={t("feedback.title")} side="right">
        <Button variant="ghost" size="icon" className="app-navigation-button" aria-label={t("feedback.title")}
          data-feedback-open onClick={props.onFeedback}><MessageSquarePlus /></Button>
      </HoverInfo>
      <SidebarSettingsMenu compact onOpenSettings={props.onOpenSettings} onLogout={props.onLogout} />
    </div>
  </nav></HoverInfoGroup>;
}
