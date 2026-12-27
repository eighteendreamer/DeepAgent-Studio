import { lazy, Suspense, type ReactNode } from "react";
import type {
  CreatePluginTabOptions,
  PluginDefinition,
  PluginMenuPage,
  PluginRenderContext,
  PluginTab,
  PluginTitleContext,
  PluginToolCard,
  PluginType,
} from "./pluginTypes";
import type { PluginApp, PluginSummary } from "../../types";
import { WorkspacePlaceholder } from "../WorkspacePlaceholder";

const FilesPlugin = lazy(() => import("./FilesPlugin").then((m) => ({ default: m.FilesPlugin })));
const WorkspaceChangesPanel = lazy(() => import("../changes/WorkspaceChangesPanel").then(m => ({ default: m.WorkspaceChangesPanel })));
const SideChatPlugin = lazy(() => import("./SideChatPlugin").then((m) => ({ default: m.SideChatPlugin })));
const SubagentConversationPanel = lazy(() => import("./SubagentConversationPanel").then((m) => ({ default: m.SubagentConversationPanel })));
const BrowserPlugin = lazy(() => import("./BrowserPlugin").then((m) => ({ default: m.BrowserPlugin })));
const TerminalWorkspace = lazy(() => import("../terminal/TerminalWorkspace").then((m) => ({ default: m.TerminalWorkspace })));
const ProjectMapPlugin = lazy(() => import("./ProjectMapPlugin").then((m) => ({ default: m.ProjectMapPlugin })));
const RecordingPlugin = lazy(() => import("./RecordingPlugin").then((m) => ({ default: m.RecordingPlugin })));
const FilePreviewPlugin = lazy(() => import("./FilePreviewPlugin").then((m) => ({ default: m.FilePreviewPlugin })));
const PluginSettingsSchemaView = lazy(() => import("../settings/PluginSettingsSchemaView").then(m => ({ default: m.PluginSettingsSchemaView })));
const MobilePreviewPlugin = lazy(() => import("./MobilePreviewPlugin").then(m => ({ default: m.MobilePreviewPlugin })));

function PluginLoading() {
  return (
    <div data-app-surface="card" className="flex h-full w-full items-center justify-center bg-bg-base" aria-busy="true">
      <div className="h-5 w-5 animate-spin rounded-full border-2 border-gray-200 border-t-primary" />
    </div>
  );
}

function renderLazyPlugin(node: ReactNode) {
  return <Suspense fallback={<PluginLoading />}>{node}</Suspense>;
}

function pathLabel(path: string | null | undefined): string {
  return path?.split(/[\\/]/).filter(Boolean).pop() ?? "";
}

function browserTitle(url: string | undefined): string {
  if (!url) return "";
  try {
    const normalized = /^https?:\/\//i.test(url) ? url : `https://${url}`;
    return new URL(normalized).host;
  } catch {
    return url;
  }
}

export type {
  PluginConnectionSummary,
  PluginDefinition,
  PluginRenderContext,
  PluginTab,
  PluginTitleContext,
  PluginToolCard,
  PluginType,
} from "./pluginTypes";

export const PLUGIN_DEFINITIONS: PluginDefinition[] = [
  {
    type: "changes", icon: ["fas", "code-compare"], titleKey: "changes", descKey: "changesDesc",
    fallbackTitle: "变更", fallbackDesc: "查看文件差异",
    render: ({ tab, sessionId, changesProjectPath, changesRevision, runActive, envMode, active, onOpenWorkspaceFile }) => renderLazyPlugin(
      <WorkspaceChangesPanel key={`${sessionId}:${changesProjectPath}:${envMode}`} sessionId={sessionId}
        projectPath={changesProjectPath} revision={changesRevision} runActive={runActive} active={active} remote={envMode === "remote"}
        onOpenFile={onOpenWorkspaceFile} target={tab.changeTarget} />,
    ),
  },
  {
    type: "mobile_preview",
    icon: ["fas", "mobile-screen-button"],
    titleKey: "mobile_preview", descKey: "mobilePreviewDesc",
    fallbackTitle: "移动端预览", fallbackDesc: "预览移动端应用",
    getTabTitle: ({ t }) => t?.("chatView.tools.mobile_preview", { defaultValue: "移动端预览" }) || "移动端预览",
    render: ({ activeProjectPath }) => renderLazyPlugin(<MobilePreviewPlugin projectPath={activeProjectPath} />),
  },
  {
    type: "utilities",
    icon: ["fas", "puzzle-piece"],
    titleKey: "utilities", descKey: "utilitiesDesc",
    fallbackTitle: "小工具", fallbackDesc: "实用工具工作区",
    getTabTitle: ({ t }) => t?.("chatView.tools.utilities", { defaultValue: "小工具" }) || "小工具",
    render: () => <WorkspacePlaceholder title="小工具" showTitle={false} />,
  },
  {
    type: "files",
    icon: ["far", "folder-open"],
    titleKey: "files",
    descKey: "filesDesc",
    fallbackTitle: "Files",
    fallbackDesc: "Browse project files",
    getTabTitle: ({ activeProjectPath, t }) =>
      pathLabel(activeProjectPath) || t?.("chatView.tools.files", { defaultValue: "Files" }) || "Files",
    render: ({ activeProjectPath, toolRequest }) => renderLazyPlugin(<FilesPlugin projectPath={activeProjectPath} request={toolRequest} />),
  },
  {
    type: "chat",
    icon: ["far", "comment-dots"],
    titleKey: "chat",
    descKey: "chatDesc",
    fallbackTitle: "Side Chat",
    fallbackDesc: "Start a side chat",
    getTabTitle: ({ t }) => t?.("chatView.tools.chat", { defaultValue: "Side Chat" }) || "Side Chat",
    render: ({ tab, sessionId, subagent, subagentVisible }) => renderLazyPlugin(
      tab.subagent && sessionId && subagent ? <SubagentConversationPanel
        sessionId={sessionId} agent={tab.subagent.agent} agents={subagent.agents}
        visible={subagentVisible === true} onSelect={subagent.select} onLocate={subagent.locate}
      /> : <SideChatPlugin />,
    ),
  },
  {
    type: "browser",
    icon: ["fas", "globe"],
    titleKey: "browser",
    descKey: "browserDesc",
    fallbackTitle: "Browser",
    fallbackDesc: "Open website",
    getTabTitle: ({ t }, options) =>
      browserTitle(options?.url) || t?.("chatView.tools.browser", { defaultValue: "Browser" }) || "Browser",
    render: ({ tab, sessionId, envMode, active, toolRequest }) => renderLazyPlugin(
      <BrowserPlugin initialUrl={tab.url} active={active} focusRequest={toolRequest?.action === "address" ? toolRequest.id : undefined} sessionId={envMode === "remote" ? null : sessionId} />,
    ),
  },
  {
    type: "terminal",
    icon: ["fas", "terminal"],
    titleKey: "terminal",
    descKey: "terminalDesc",
    fallbackTitle: "Terminal",
    fallbackDesc: "Launch interactive shell",
    getTabTitle: ({ activeProjectPath, envMode = "local", selectedConnection }) => {
      if (envMode === "remote") {
        if (selectedConnection?.name) return selectedConnection.name;
        if (selectedConnection?.username && selectedConnection?.host) {
          return `${selectedConnection.username}@${selectedConnection.host}`;
        }
        return "SSH Terminal";
      }
      return activeProjectPath?.trim() || "Terminal";
    },
    render: ({ envMode = "local", selectedConnectionId, active }) =>
      renderLazyPlugin(<TerminalWorkspace key={`${envMode}:${selectedConnectionId ?? "local"}`} mode={envMode} connectionId={selectedConnectionId} active={active} />),
  },
  {
    type: "project_map",
    icon: ["fas", "share-nodes"],
    titleKey: "project_map",
    descKey: "projectMapDesc",
    fallbackTitle: "Project Map",
    fallbackDesc: "Inspect module relationships",
    getTabTitle: ({ t }) => t?.("chatView.tools.project_map", { defaultValue: "Project Map" }) || "Project Map",
    render: ({ activeProjectPath, onProjectMapStatusChange }) =>
      renderLazyPlugin(<ProjectMapPlugin projectPath={activeProjectPath} onStatusChange={onProjectMapStatusChange} />),
  },
  {
    type: "recording",
    icon: ["fas", "microphone"],
    titleKey: "recording",
    descKey: "recordingDesc",
    fallbackTitle: "Recording",
    fallbackDesc: "Meeting recording and transcription",
    getTabTitle: ({ t }) => t?.("chatView.tools.recording", { defaultValue: "Recording" }) || "Recording",
    render: () => renderLazyPlugin(<RecordingPlugin />),
  },
  {
    type: "file_preview",
    icon: ["far", "file-lines"],
    titleKey: "filePreview",
    descKey: "filePreviewDesc",
    fallbackTitle: "File Preview",
    fallbackDesc: "Preview office and project files",
    getTabTitle: ({ t }) => t?.("chatView.tools.file_preview", { defaultValue: "File Preview" }) || "File Preview",
    render: ({ tab }) => renderLazyPlugin(
      <FilePreviewPlugin initialPath={tab.filePath} initialLine={tab.fileLine} initialContent={tab.content} />,
    ),
  },
];

const PLUGIN_DEFINITION_MAP = new Map(
  PLUGIN_DEFINITIONS.map((definition) => [definition.type, definition]),
);

const BUILTIN_COMPONENT_TYPES: Record<string, PluginType> = {
  utilities: "utilities",
  files: "files",
  "side-chat": "chat",
  side_chat: "chat",
  chat: "chat",
  browser: "browser",
  terminal: "terminal",
  "project-map": "project_map",
  project_map: "project_map",
  recording: "recording",
  "file-preview": "file_preview",
  file_preview: "file_preview",
};

const PLUGIN_APP_ICON_MAP: Record<string, PluginToolCard["icon"]> = {
  files: ["far", "folder"],
  folder: ["far", "folder"],
  chat: ["far", "comments"],
  browser: ["fas", "arrow-pointer"],
  desktop: ["fas", "desktop"],
  terminal: ["fas", "terminal"],
  project_map: ["fas", "diagram-project"],
  "project-map": ["fas", "diagram-project"],
  recording: ["fas", "microphone"],
  file_preview: ["far", "file-lines"],
  "file-preview": ["far", "file-lines"],
  preview: ["far", "file-lines"],
};

export function getPluginDefinition(type: PluginType): PluginDefinition | null {
  return PLUGIN_DEFINITION_MAP.get(type) ?? null;
}

function pluginAppPresentation(component: string, icon?: string | null) {
  const name = component.trim().toLowerCase().replace(/^builtin[:.]/, "");
  const definition = getPluginDefinition(BUILTIN_COMPONENT_TYPES[name]);
  if (!definition) return null;
  return {
    type: definition.type,
    icon: pluginAppIcon(icon || name) ?? definition.icon,
  };
}

function pluginAppIcon(icon?: string | null) {
  const key = icon?.trim().toLowerCase() ?? "";
  return Object.prototype.hasOwnProperty.call(PLUGIN_APP_ICON_MAP, key) ? PLUGIN_APP_ICON_MAP[key] : undefined;
}

export function pluginAppToToolCard(app: PluginApp): PluginToolCard | null {
  const placement = (app.placement || "right-sidebar").trim().toLowerCase();
  if (placement !== "right-sidebar" && placement !== "sidebar") {
    return null;
  }

  const presentation = pluginAppPresentation(app.component, app.icon);
  if (!presentation) return null;
  return {
    id: `plugin-app:${app.plugin_id}:${app.id}`,
    pluginId: app.plugin_id,
    pluginAppId: app.id,
    component: app.component,
    ...presentation,
    title: app.title,
    desc: app.description || `${app.plugin_name} plugin app`,
  };
}

export function pluginMoreMenuPages(plugins: PluginSummary[]): PluginMenuPage[] {
  return plugins.flatMap((plugin) => {
    if (!plugin.enabled || !plugin.available) return [];
    return (plugin.contributions ?? []).flatMap<PluginMenuPage>((page) => {
      if (page.kind !== "page" || page.placement !== "more_menu") return [];
      const base = { id: `plugin:${plugin.id}:${page.id}` as const, title: page.title };
      if (page.entry.kind === "settings_schema") {
        return [{
          ...base,
          icon: pluginAppIcon(page.icon) ?? ["fas", "puzzle-piece"],
          kind: "settings_schema",
          pluginId: plugin.id,
          contributionId: page.id,
        }];
      }
      const presentation = pluginAppPresentation(page.entry.binding, page.icon);
      if (!presentation) return [];
      return [{ ...base, kind: "host_component", ...presentation }];
    });
  });
}

export function renderPluginMenuPage(page: PluginMenuPage, activeProjectPath: string | null) {
  if (page.kind === "settings_schema") {
    return <div className="h-full w-full overflow-y-auto bg-bg-base px-6 py-10">
      {renderLazyPlugin(<PluginSettingsSchemaView page={page} />)}
    </div>;
  }
  const tab = createPluginTab(page.type, {}, { id: page.id, title: page.title });
  return renderPluginTab(tab, { active: true, activeProjectPath });
}

export function createPluginTab(
  type: PluginType,
  context: PluginTitleContext = {},
  options: CreatePluginTabOptions = {},
): PluginTab {
  const definition = getPluginDefinition(type);
  const title =
    options.title ??
    definition?.getTabTitle?.(context, options) ??
    definition?.fallbackTitle ??
    type;

  return {
    id: options.id ?? `${type}-${Date.now()}`,
    type,
    title,
    icon: definition?.icon ?? ["far", "square"],
    url: options.url,
    filePath: options.filePath,
    fileLine: options.fileLine,
    content: options.content,
  };
}

export function renderPluginTab(
  tab: PluginTab,
  context: PluginRenderContext = {},
) {
  return getPluginDefinition(tab.type)?.render({ ...context, tab }) ?? null;
}
