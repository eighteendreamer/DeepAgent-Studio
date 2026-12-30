import {
  Compass,
  GitCompareArrows,
  FileText,
  FolderOpen,
  LayoutGrid,
  MessageSquare,
  Mic,
  Monitor,
  Network,
  Puzzle,
  SquareTerminal,
  Files,
  MessagesSquare,
  Smartphone,
  Globe,
  Map as MapIcon,
  LayoutDashboard,
  Wrench,
  type LucideIcon,
} from "lucide-react";

const TOOL_ICONS: Record<string, LucideIcon> = {
  changes: GitCompareArrows,
  utilities: Wrench,
  browser: Compass,
  canvas: LayoutGrid,
  chat: MessageSquare,
  file_preview: FileText,
  files: FolderOpen,
  project_map: Network,
  recording: Mic,
  terminal: SquareTerminal,
  mobile_preview: Smartphone,
};

const LAUNCHER_ICONS: Record<string, LucideIcon> = {
  browser: Globe,
  canvas: LayoutDashboard,
  chat: MessagesSquare,
  files: Files,
  project_map: MapIcon,
};

/** Visual icons for right-sidebar tools; plugin identifiers and launch behavior stay unchanged. */
export function toolIconComponent(type: string, surface: "tab" | "launcher" = "tab"): LucideIcon {
  if (surface === "launcher" && LAUNCHER_ICONS[type]) return LAUNCHER_ICONS[type];
  return TOOL_ICONS[type] ?? Puzzle;
}

const MENU_ICON_ALIASES: Record<string, LucideIcon> = {
  folder: FolderOpen,
  desktop: Monitor,
  monitor: Monitor,
  preview: FileText,
};

/** Resolve plugin-provided names only against the studio's supported icons. */
export function pluginMenuIcon(name?: string | null, fallback?: string): LucideIcon {
  const key = name?.trim().toLowerCase().replace(/-/g, "_") ?? "";
  if (Object.prototype.hasOwnProperty.call(MENU_ICON_ALIASES, key)) return MENU_ICON_ALIASES[key];
  if (Object.prototype.hasOwnProperty.call(TOOL_ICONS, key)) return TOOL_ICONS[key];
  return fallback ? toolIconComponent(fallback) : Puzzle;
}
