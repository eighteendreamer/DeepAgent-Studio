import type { IconProp } from "@fortawesome/fontawesome-svg-core";
import type { ReactNode } from "react";
import type { ProjectMapStatus, SubagentSummary } from "../../types";

export type PluginType =
  | "none"
  | "files"
  | "changes"
  | "chat"
  | "browser"
  | "terminal"
  | "project_map"
  | "recording"
  | "utilities"
  | "file_preview"
  | "mobile_preview";

export type PluginTab = {
  id: string;
  type: PluginType;
  title: string;
  icon: IconProp;
  url?: string;
  filePath?: string;
  fileLine?: number;
  content?: string;
  changeTarget?: { runId: string; request: number };
  subagent?: { agent: SubagentSummary; returnTabId: string };
};

export type PluginToolCard = {
  icon: IconProp;
  title: string;
  desc: string;
  type: PluginType;
  id?: string;
  pluginId?: string;
  pluginAppId?: string;
  component?: string;
};

export type PluginPageId = `plugin:${string}`;

export type PluginMenuPage = {
  id: PluginPageId;
  title: string;
  icon: IconProp;
} & (
  | { kind: "host_component"; type: PluginType }
  | { kind: "settings_schema"; pluginId: string; contributionId: string }
);

export type PluginConnectionSummary = {
  id?: string;
  name?: string | null;
  username?: string | null;
  host?: string | null;
};

export type PluginTitleContext = {
  activeProjectPath?: string | null;
  envMode?: "local" | "remote";
  selectedConnection?: PluginConnectionSummary | null;
  t?: (key: string, options?: Record<string, unknown>) => string;
};

export type PluginRenderContext = {
  toolRequest?: { id: number; action: "search" | "toggleTree" | "showTree" | "address" };
  active?: boolean;
  sessionId?: string | null;
  activeProjectPath?: string | null;
  changesProjectPath?: string | null;
  changesRevision?: string;
  runActive?: boolean;
  onOpenWorkspaceFile?: (path: string) => void;
  envMode?: "local" | "remote";
  selectedConnectionId?: string | null;
  onProjectMapStatusChange?: (status: ProjectMapStatus) => void;
  subagent?: {
    agents: SubagentSummary[];
    select: (agent: SubagentSummary) => void;
    locate: (agent: SubagentSummary) => void;
  };
  subagentVisible?: boolean;
};

export type CreatePluginTabOptions = {
  id?: string;
  title?: string;
  url?: string;
  filePath?: string;
  fileLine?: number;
  content?: string;
};

export type PluginDefinition = {
  type: PluginType;
  icon: IconProp;
  titleKey: string;
  descKey: string;
  fallbackTitle: string;
  fallbackDesc: string;
  getTabTitle?: (
    context: PluginTitleContext,
    options?: CreatePluginTabOptions,
  ) => string;
  render: (context: PluginRenderContext & { tab: PluginTab }) => ReactNode;
};
