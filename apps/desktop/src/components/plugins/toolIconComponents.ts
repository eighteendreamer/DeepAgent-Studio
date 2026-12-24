import {
  Compass,
  GitCompareArrows,
  FileText,
  FolderOpen,
  LayoutGrid,
  MessageSquare,
  Mic,
  Network,
  Puzzle,
  SquareTerminal,
  Blocks,
  Files,
  MessagesSquare,
  Smartphone,
  Globe,
  Map as MapIcon,
  LayoutDashboard,
  type LucideIcon,
} from "lucide-react";

const TOOL_ICONS: Record<string, LucideIcon> = {
  changes: GitCompareArrows,
  utilities: Blocks,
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
