import { useState, type ReactNode } from "react";
import type { IconProp } from "@fortawesome/fontawesome-svg-core";
import { Bot, Plus, X } from "lucide-react";
import { Button } from "./shadcn/button";
import { useTranslation } from "react-i18next";
import { useKeyboardBindings } from "../keyboardShortcuts";
import { toolIconComponent } from "./plugins/toolIconComponents";
import { DropdownMenu, DropdownMenuTrigger, DropdownMenuContent, DropdownMenuItem } from "./shadcn/dropdown-menu";

export type SidebarHeaderTab = {
  id: string;
  type: string;
  title: string;
  icon: IconProp;
  subagent?: unknown;
};

interface Props {
  tabs: SidebarHeaderTab[];
  activeTabId: string;
  onSelectTab: (id: string) => void;
  onCloseTab: (id: string) => void;
  onShowLauncher?: () => void;
  availablePlugins?: { id?: string; type: string; icon: IconProp; title: string; desc: string }[];
  onSelectPlugin?: (plugin: { id?: string; type: string; icon: IconProp; title: string; desc: string }) => void;
  extraActions?: ReactNode;
  reserveRightActionsSpace?: boolean;
  className?: string;
}

const FALLBACK_TOOL_NAMES: Record<string, string> = {
  changes: "变更",
  utilities: "小工具",
  files: "Files",
  chat: "Side Chat",
  browser: "Browser",
  terminal: "Terminal",
  project_map: "Project Map",
  recording: "Recording",
  file_preview: "File Preview",
};

function toolLabel(type: string) {
  return FALLBACK_TOOL_NAMES[type] ?? type;
}

function normalizeToolText(value: string) {
  return value
    .replace(/([a-z0-9])([A-Z])/g, "$1_$2")
    .replace(/[\s-]+/g, "_")
    .toLowerCase();
}

function explicitLabel(value: string | undefined, type: string) {
  if (!value || value.startsWith("chatView.")) return "";
  const normalized = normalizeToolText(value);
  const fallback = normalizeToolText(toolLabel(type));
  if (normalized === type || normalized === fallback) return "";
  if (type === "chat" && normalized === "side_chat") return "";
  if (type === "recording" && normalized === "meeting_recorder") return "";
  return value;
}

export function SidebarPluginHeader({
  tabs,
  activeTabId,
  onSelectTab,
  onCloseTab,
  onShowLauncher,
  availablePlugins,
  onSelectPlugin,
  extraActions = null,
  reserveRightActionsSpace = false,
  className = "",
}: Props) {
  const { t } = useTranslation();
  const { toolLabel: shortcutFor } = useKeyboardBindings();
  const [isMenuOpen, setIsMenuOpen] = useState(false);

  return (
    <div data-app-surface="card" className={`min-w-0 max-w-full bg-bg-base ${className}`.trim()}>
      <div
        className={`grid h-8 min-w-0 max-w-full grid-cols-[minmax(0,1fr)_auto] items-center gap-2 pl-4 ${
          reserveRightActionsSpace ? "pr-24" : "pr-2"
        }`}
      >
        <div className="min-w-0 flex-1 overflow-hidden">
          <div className="flex min-w-0 max-w-full items-center gap-1.5 overflow-x-auto overscroll-x-contain pr-1 no-scrollbar">
            {tabs.map((tab) => {
              const active = activeTabId === tab.id;
              const Icon = toolIconComponent(tab.type);
              const title = explicitLabel(tab.title, tab.type) ||
                t(`chatView.tools.${tab.type}`, { defaultValue: toolLabel(tab.type) });
              if (tab.subagent) return (
                <div key={tab.id} className={`group flex h-6 shrink-0 items-center gap-0.5 rounded-md text-text-base ${active ? "bg-ui-tint" : "hover:bg-ui-tint"}`}>
                  <Button variant="ghost" aria-pressed={active} onClick={() => onSelectTab(tab.id)}
                    className="h-6 max-w-[145px] gap-1.5 rounded-md px-2 py-0 text-[12px] hover:bg-transparent">
                    <Bot className="size-3.5 shrink-0" aria-hidden="true" /><span className="truncate">{title}</span>
                  </Button>
                  <Button variant="ghost" size="icon" className="mr-1 size-5 rounded hover:bg-hover-bg"
                    aria-label={t("subagent.close", { defaultValue: "Close subagent tab" })}
                    onClick={() => onCloseTab(tab.id)}><X size={12} /></Button>
                </div>
              );
              return (
                <button
                  key={tab.id}
                  data-workbench-tab={tab.type}
                  aria-pressed={active}
                  type="button"
                  onClick={() => onSelectTab(tab.id)}
                  className={`group relative flex h-6 min-w-[74px] max-w-[180px] flex-shrink-0 items-center gap-1.5 rounded-md px-2 text-[12px] transition-colors ${
                    active
                      ? "bg-ui-tint font-medium text-text-base"
                      : "text-text-base hover:bg-ui-tint"
                  }`}
                >
                  <Icon className="h-3.5 w-3.5 flex-shrink-0" strokeWidth={1.8} aria-hidden="true" />
                  <span className="min-w-0 flex-1 truncate text-left font-medium">{title}</span>
                  <span
                    onClick={(event) => {
                      event.stopPropagation();
                      onCloseTab(tab.id);
                    }}
                    className={`flex h-3.5 w-3.5 flex-shrink-0 items-center justify-center rounded text-[9px] transition-colors ${
                      active
                        ? "text-text-secondary hover:bg-hover-bg hover:text-text-base"
                        : "text-transparent group-hover:text-text-secondary hover:bg-hover-bg hover:text-text-base"
                    }`}
                  >
                    <X className="h-3 w-3" strokeWidth={1.8} aria-hidden="true" />
                  </span>
                </button>
              );
            })}
          </div>
        </div>

        <div
          className={`flex flex-none items-center justify-end gap-2 ${
            extraActions ? "w-[78px]" : "w-7"
          }`}
        >
          <DropdownMenu open={isMenuOpen} onOpenChange={setIsMenuOpen} modal={false}>
            <DropdownMenuTrigger asChild disabled={!availablePlugins?.length && !onShowLauncher}>
              <Button variant="ghost" size="icon"
                aria-label={t("chatView.recommended", { defaultValue: "Open plugin" })}
                type="button"
                onClick={!availablePlugins?.length ? () => onShowLauncher?.() : undefined}

                className={`flex h-7 w-7 flex-shrink-0 items-center justify-center rounded-md transition-colors ${
                  isMenuOpen
                    ? "bg-hover-bg text-text-base"
                    : "text-text-secondary hover:bg-hover-bg hover:text-text-base"
                }`}
              >
                <Plus className="h-4 w-4" strokeWidth={1.8} aria-hidden="true" />
              </Button>
            </DropdownMenuTrigger>

            {!!availablePlugins?.length && (
              <DropdownMenuContent align="end" side="bottom" avoidCollisions collisionPadding={8}
                aria-label="添加工作区工具" className="w-64"
                style={{ maxHeight: "min(420px, var(--radix-dropdown-menu-content-available-height, calc(100dvh - 16px)))", overflowY: "auto", overscrollBehavior: "contain" }}>
                {availablePlugins.map((plugin) => {
                  const Icon = toolIconComponent(plugin.type);
                  return (
                    <DropdownMenuItem
                      key={plugin.id ?? `${plugin.type}:${plugin.title}`}
                      onSelect={() => {
                        setIsMenuOpen(false);
                        onSelectPlugin?.(plugin);
                      }}
                      className="w-full cursor-pointer text-left"
                    >
                      <div className="mr-3 flex h-6 w-6 items-center justify-center text-text-secondary">
                        <Icon className="h-4 w-4" strokeWidth={1.8} aria-hidden="true" />
                      </div>
                      <span className="truncate text-[13px] font-medium text-text-base">
                        {explicitLabel(plugin.title, plugin.type) ||
                          t(`chatView.tools.${plugin.type}`, {
                            defaultValue: toolLabel(plugin.type),
                          })}
                      </span>
                      {shortcutFor(plugin.type) && <span className="ml-auto shrink-0 pl-2 font-mono text-[11px] text-text-secondary">{shortcutFor(plugin.type)}</span>}
                    </DropdownMenuItem>
                  );
                })}
              </DropdownMenuContent>
            )}
          </DropdownMenu>

          {extraActions && (
            <>
              <div className="mx-0.5 h-5 w-px flex-shrink-0 bg-border-theme" />
              <div className="flex flex-shrink-0 items-center gap-1.5">{extraActions}</div>
            </>
          )}
        </div>
      </div>
    </div>
  );
}
