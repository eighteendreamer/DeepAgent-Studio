import { useState, type ReactNode } from "react";
import type { IconProp } from "@fortawesome/fontawesome-svg-core";
import { Bot, Plus, X } from "lucide-react";
import { HoverInfo } from "./ui/HoverInfo";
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
    <div data-app-surface="card" className={`studio-workbench-tabs min-w-0 max-w-full bg-bg-base ${className}`.trim()}>
      <div
        className={`grid min-w-0 max-w-full grid-cols-[minmax(0,1fr)_auto] items-center gap-1 ${
          reserveRightActionsSpace ? "h-[50px] pl-4 pr-[88px]" : "h-[38px] px-3"
        }`}
      >
        <div className="min-w-0 flex-1 overflow-hidden">
          <div className="flex min-w-0 max-w-full items-center gap-1 overflow-x-auto overscroll-x-contain pr-1 no-scrollbar">
            {tabs.map((tab) => {
              const active = activeTabId === tab.id;
              const compact = reserveRightActionsSpace && tabs.length > 2 && !active;
              const Icon = tab.subagent ? Bot : toolIconComponent(tab.type);
              const title = explicitLabel(tab.title, tab.type) ||
                t(`chatView.tools.${tab.type}`, { defaultValue: toolLabel(tab.type) });
              return (
                <div key={tab.id}
                  className={`group flex max-w-[180px] shrink-0 items-center transition-colors duration-100 ease-out motion-reduce:transition-none ${
                    reserveRightActionsSpace ? "h-[30px] rounded-[9px]" : "h-[26px] rounded-lg"
                  } ${active ? "bg-ui-tint" : "hover:bg-ui-tint focus-within:bg-ui-tint"}`}
                >
                  <HoverInfo content={compact ? title : undefined}>
                    <button
                      type="button"
                      data-workbench-tab={tab.type}
                      aria-pressed={active}
                      onClick={() => onSelectTab(tab.id)}
                      className={`flex h-full min-w-0 items-center gap-[5px] rounded-[inherit] text-[13px] font-medium text-text-base focus-visible:-outline-offset-2 ${compact ? "w-8 justify-center" : "pl-[7px] pr-1"}`}
                    >
                      <Icon className="size-3.5 shrink-0" strokeWidth={1.8} aria-hidden="true" />
                      <span className={compact ? "sr-only" : "truncate"}>{title}</span>
                    </button>
                  </HoverInfo>
                  {!compact && <button
                    type="button"
                    aria-label={tab.subagent
                      ? t("subagent.close", { defaultValue: "Close subagent tab" })
                      : t("chatView.closeTool", { tool: title, defaultValue: "Close {{tool}}" })}
                    onClick={() => onCloseTab(tab.id)}
                    className={`group/close flex size-5 shrink-0 items-center justify-center rounded-[6px] text-text-base transition-colors hover:bg-ui-tint-strong focus-visible:bg-ui-tint-strong focus-visible:-outline-offset-2 ${reserveRightActionsSpace ? "mr-[5px]" : "mr-[3px]"}`}
                  >
                    <X className="size-3.5 text-text-secondary group-hover/close:text-text-base" strokeWidth={1.8} aria-hidden="true" />
                  </button>}
                </div>
              );
            })}
          </div>
        </div>

        <div
          className="flex flex-none items-center justify-end gap-1"
        >
          <DropdownMenu open={isMenuOpen} onOpenChange={setIsMenuOpen} modal={false}>
            <DropdownMenuTrigger asChild disabled={!availablePlugins?.length && !onShowLauncher}>
              <Button variant="ghost" size="icon"
                aria-label={t("chatView.openTools", { defaultValue: "Open tools" })}
                type="button"
                onClick={!availablePlugins?.length ? () => onShowLauncher?.() : undefined}

                className={`flex h-8 w-8 flex-shrink-0 items-center justify-center rounded-[10px] transition-colors ${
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
                aria-label="添加工作区工具" className="w-[252px] rounded-2xl p-1.5"
                style={{ maxHeight: "min(420px, var(--radix-dropdown-menu-content-available-height, calc(100dvh - 16px)))", overflowY: "auto", overscrollBehavior: "contain" }}>
                {availablePlugins.map((plugin) => {
                  const Icon = toolIconComponent(plugin.type, "launcher");
                  const shortcut = shortcutFor(plugin.type);
                  return (
                    <DropdownMenuItem
                      key={plugin.id ?? `${plugin.type}:${plugin.title}`}
                      onSelect={() => {
                        setIsMenuOpen(false);
                        onSelectPlugin?.(plugin);
                      }}
                      className="h-9 w-full cursor-pointer gap-2.5 rounded-xl px-2.5 text-left"
                    >
                      <div className="flex size-4 items-center justify-center text-text-secondary">
                        <Icon className="h-4 w-4" strokeWidth={1.8} aria-hidden="true" />
                      </div>
                      <span className="truncate text-sm font-medium text-text-base">
                        {explicitLabel(plugin.title, plugin.type) ||
                          t(`chatView.tools.${plugin.type}`, {
                            defaultValue: toolLabel(plugin.type),
                          })}
                      </span>
                      {shortcut && <span className="ml-auto shrink-0 text-xs font-normal text-text-secondary">{shortcut.replace(/\+/g, " + ")}</span>}
                    </DropdownMenuItem>
                  );
                })}
              </DropdownMenuContent>
            )}
          </DropdownMenu>

          {extraActions && (
            <>
              <div className="flex flex-shrink-0 items-center gap-1">{extraActions}</div>
            </>
          )}
        </div>
      </div>
    </div>
  );
}
