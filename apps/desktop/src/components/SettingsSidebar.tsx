import {
  Archive, ArrowLeft, Blocks, Cable, ChartNoAxesColumn, CloudDownload, Cpu,
  FileCog, GitBranch, Globe, Info, Keyboard, Map, Monitor, MonitorCog,
  Network, Palette, PawPrint, Puzzle, SlidersHorizontal, SquareTerminal,
  UserRound, Webhook, type LucideIcon,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { useEffect, useRef } from "react";
import { usePluginContributions } from "../hooks/usePluginContributions";
import { useSlidingIndicator, SlidingPill } from "./ui/SlidingPill";
import { preloadSettingsCategory } from "./settings/settingsCategories";
import { pluginSettingsPages } from "./settings/pluginSettingsPages";
import "./settings/SettingsSurface.css";

interface Category {
  id: string;
  icon: LucideIcon;
}

const PLUGIN_PAGE_ICONS: Record<string, LucideIcon> = {
  "git-fork": Network,
  monitor: Monitor,
  puzzle: Puzzle,
};

const CATEGORIES: Category[] = [
  { id: "usage", icon: ChartNoAxesColumn },
  { id: "general", icon: SlidersHorizontal },
  { id: "appearance", icon: Palette },
  { id: "pet", icon: PawPrint },
  { id: "config", icon: FileCog },
  { id: "models", icon: Cpu },
  { id: "personalize", icon: UserRound },
  { id: "shortcuts", icon: Keyboard },
  { id: "resources", icon: CloudDownload },
  { id: "system", icon: MonitorCog },
  { id: "mcp", icon: Blocks },
  { id: "hooks", icon: Webhook },
  { id: "connections", icon: Cable },
  { id: "git", icon: GitBranch },
  { id: "env", icon: SquareTerminal },
  { id: "browser", icon: Globe },
  { id: "project_map_debug", icon: Map },
  { id: "archive", icon: Archive },
  { id: "about", icon: Info },
];

export const DEFAULT_SETTINGS_CATEGORY = CATEGORIES[0].id;

interface Props {
  onBack: () => void;
  activeCategoryId: string;
  onSelectCategory: (id: string) => void;
}

export function SettingsSidebar({ onBack, activeCategoryId, onSelectCategory }: Props) {
  const { t } = useTranslation();
  const plugins = usePluginContributions();
  const pluginPages = pluginSettingsPages(plugins);
  const hoverTimer = useRef<number | undefined>(undefined);
  const cancelPreload = () => window.clearTimeout(hoverTimer.current);
  useEffect(() => () => window.clearTimeout(hoverTimer.current), []);
  const categories = [
    ...CATEGORIES.map(category => ({ ...category, label: t(`settings.tabs.${category.id}`) })),
    ...pluginPages.map(page => ({
      id: page.id,
      label: page.category === "computer" ? t("settings.tabs.computer")
        : page.category === "subagents" ? t("settings.tabs.subagents") : page.title,
      icon: PLUGIN_PAGE_ICONS[page.icon] ?? Puzzle,
    })),
  ];
  useEffect(() => {
    const oldPluginPage = pluginPages.find(page => page.category === activeCategoryId);
    if (oldPluginPage && activeCategoryId !== oldPluginPage.id) {
      onSelectCategory(oldPluginPage.id);
      return;
    }
    if (activeCategoryId.startsWith("plugin:") && !pluginPages.some(page => page.id === activeCategoryId)) onSelectCategory("general");
  }, [activeCategoryId, onSelectCategory, pluginPages]);

  const { containerRef: listRef, containerProps, indicatorStyle } = useSlidingIndicator({
    hoverSelector: "[data-cat]",
    followFocus: true,
    activeSelector: `[data-cat="${activeCategoryId}"]`,
  });

  return (
    <aside data-app-surface="workspace" className="settings-navigation h-full min-w-0 w-full no-select bg-sidebar-bg">
      <button onClick={onBack} className="settings-back">
        <ArrowLeft aria-hidden />
        {t("settings.tabs.back")}
      </button>
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div ref={listRef} {...containerProps} className="relative px-3">
          {categories.map((cat) => {
            const Icon = cat.icon;
            return (
              <button
                key={cat.id}
                data-cat={cat.id}
                aria-current={activeCategoryId === cat.id ? "page" : undefined}
                onPointerEnter={() => {
                  cancelPreload();
                  hoverTimer.current = window.setTimeout(() => {
                    void preloadSettingsCategory(pluginPages.find(page => page.id === cat.id)?.category ?? cat.id).catch(() => {});
                  }, 150);
                }}
                onPointerLeave={cancelPreload}
                onPointerDown={() => {
                  cancelPreload();
                  void preloadSettingsCategory(pluginPages.find(page => page.id === cat.id)?.category ?? cat.id).catch(() => {});
                }}
                onFocus={() => { void preloadSettingsCategory(pluginPages.find(page => page.id === cat.id)?.category ?? cat.id).catch(() => {}); }}
                onClick={() => onSelectCategory(cat.id)}
                className="relative z-[1]"
              >
                <Icon aria-hidden />
                <span>{cat.label}</span>
              </button>
            );
          })}
          <SlidingPill style={indicatorStyle} className="bg-sidebar-highlight rounded-xl" />
        </div>
      </div>
    </aside>
  );
}
