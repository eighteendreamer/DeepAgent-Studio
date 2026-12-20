import {
  Anchor,
  Archive,
  ArrowLeft,
  Boxes,
  ChartColumnIncreasing,
  Compass,
  Download,
  type LucideIcon,
  GitBranch,
  Info,
  Keyboard,
  Leaf,
  Link,
  Network,
  PawPrint,
  Puzzle,
  GitFork,
  Monitor,
  Server,
  Settings,
  SlidersHorizontal,
  Smile,
  Sun,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { useEffect, useRef } from "react";
import { usePluginContributions } from "../hooks/usePluginContributions";
import { useSlidingIndicator, SlidingPill } from "./ui/SlidingPill";
import { preloadSettingsCategory } from "./settings/settingsCategories";
import { pluginSettingsPages } from "./settings/pluginSettingsPages";

interface Category {
  id: string;
  label: string;
  icon: LucideIcon;
}

const PLUGIN_PAGE_ICONS: Record<string, LucideIcon> = {
  "git-fork": GitFork,
  monitor: Monitor,
  puzzle: Puzzle,
};

const CATEGORIES: Category[] = [
  { id: "usage", label: "使用统计", icon: ChartColumnIncreasing },
  { id: "general", label: "常规", icon: Settings },
  { id: "appearance", label: "外观", icon: Sun },
  { id: "pet", label: "宠物", icon: PawPrint },
  { id: "config", label: "配置", icon: SlidersHorizontal },
  { id: "models", label: "模型", icon: Boxes },
  { id: "personalize", label: "个性化", icon: Smile },
  { id: "shortcuts", label: "键盘快捷键", icon: Keyboard },
  { id: "resources", label: "按需下载资源", icon: Download },
  { id: "system", label: "系统管理", icon: Monitor },
  { id: "mcp", label: "MCP 服务器", icon: Server },
  { id: "hooks", label: "钩子", icon: Anchor },
  { id: "connections", label: "连接", icon: Link },
  { id: "git", label: "Git", icon: GitBranch },
  { id: "env", label: "环境", icon: Leaf },
  { id: "browser", label: "浏览器", icon: Compass },
  { id: "project_map_debug", label: "项目地图调试", icon: Network },
  { id: "archive", label: "已归档对话", icon: Archive },
  { id: "about", label: "关于", icon: Info },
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
    ...CATEGORIES,
    ...pluginPages.map(page => ({
      id: page.id,
      label: page.title,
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

  /* 滑动药丸指示器（静默着色）：悬停跟随，离开滑回激活项 */
  const { containerRef: listRef, containerProps, indicatorStyle } = useSlidingIndicator({
    hoverSelector: "[data-cat]",
    activeSelector: `[data-cat="${activeCategoryId}"]`,
  });

  return (
    <aside data-app-surface="workspace" className="w-full min-w-0 flex flex-col bg-sidebar-bg h-full no-select pb-2">
      <div className="px-3 pt-4 pb-4">
        <button
          onClick={onBack}
          className="flex items-center text-text-base transition-colors text-[13px] font-medium px-2"
        >
          <ArrowLeft className="mr-2 h-4 w-4" />
          {t("settings.tabs.back")}
        </button>
      </div>

      <div
        ref={listRef}
        {...containerProps}
        className="relative flex-1 overflow-y-auto px-3"
      >
        <div className="space-y-0.5">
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
                className={`relative z-[1] w-full flex items-center px-2.5 py-1.5 rounded-md text-[13px] text-text-base ${
                  activeCategoryId === cat.id ? "font-medium" : ""
                }`}
              >
                <Icon className="mr-2 h-4 w-4 text-text-secondary" />
                <span>{t(`settings.tabs.${cat.id}`, { defaultValue: cat.label })}</span>
              </button>
            );
          })}
        </div>

        {/* 滑动药丸指示器 */}
        <SlidingPill style={indicatorStyle} className="bg-sidebar-highlight" />
      </div>
    </aside>
  );
}
