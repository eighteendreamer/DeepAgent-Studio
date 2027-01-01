import type { MobileDebugSnapshot } from "./components/plugins/mobileDebugTypes";
import type { UsageCounts, UsageDay } from "./components/settings/usageStatistics";
import i18n from "./i18n";
import { invoke as invokeQuery } from "./queryDispatcher";
// API bridge to the Rust kernel via Tauri commands.
//
// When running inside Tauri, calls go through `invoke` to the Rust
// `deepagent-app-core::AppService`. When running in a plain browser (e.g.
// `vite dev` without Tauri, or the smoke build), it falls back to deterministic
// mock data so the UI is always runnable and the build never breaks.

import type {
  ApiKeyInfo,
  AnySearchApiKeyInfo,
  ApprovalRequest,
  ArchiveProjectResult,
  ArchivedConversation,
  AttachmentIngestInput,
  Balance,
  Command,
  ConversationMessage,
  CostSummary,
  DiagnosticResult,
  DiffResult,
  ForkResult,
  GitBatchCommitPreviewItem,
  GitBatchCommitTarget,
  GitBatchProjectResult,
  GitBranch,
  GitChanges,
  GitCommitMessageDraft,
  GitDiff,
  WorkspaceChangeTurn,
  WorkspaceChangeDiff,
  GitLogEntry,
  GitOperationResult,
  GitProjectStatus,
  GitPushPreview,
  GitPushRiskScan,
  GitRefCompare,
  GitWorktree,
  ProjectTrust,
  ExecutionFeatures,
  KnowledgeDraft,
  KnowledgeEntry,
  KnowledgePage,
  KnowledgeGraphPage,
  KnowledgeGraphScope,
  KnowledgeHit,
  MarketSearchData,
  MarketSearchInput,
  McpConnectionStatus,
  McpServer,
  PermissionPreset,
  PermissionPresetVisibility,
  PermissionRules,
  PersistedAttachment,
  QuestionRequest,
  CreatePluginDraft,
  Plugin,
  PluginApp,
  PluginOutputStyle,
  PluginScanReport,
  PluginSummary,
  PluginSettingsPage,
  Project,
  ProjectEnvironment,
  EnvironmentSnapshot,
  EnvironmentSummary,
  ProjectMapHit,
  ProjectMapGraph,
  ProjectMapImpact,
  ProjectMapNeighbors,
  ProjectMapNode,
  ProjectMapOverview,
  ProjectMapRefresh,
  ProjectMapStatus,
  PreviewMetadata,
  ProjectFileListResult,
  ProjectFileSearchResult,
  PreviewResult,
  PdfRenderResult,
  RecordingSession,
  RuntimeProgress,
  RuntimeRoots,
  RuntimeStatus,
  TranscriptSegment,
  RewindResult,
  RuntimeLogEntry,
  ScanResult,
  SandboxStatus,
  OnboardingResources,
  SessionDetail,
  SessionSearchReport,
  SessionSummary,
  SessionUiPrefs,
  SettingsView,
  Skill,
  SkillActivation,
  SkillAiReviewDone,
  SkillAiReviewToken,
  TestKeyResult,
  Transcript,
  WorkspaceInfo,
  WebSearchSettings,
  WebSearchSettingsView,
  WebSearchEngineId,
  WebSearchEngineTestResult,
  RunAttachment,
} from "./types";

type InvokeFn = <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;

function desktopRequired(action: string): string {
  return i18n.t("desktopHost.operation", { action });
}

export async function getSidebarPreferences(): Promise<import("./types").SidebarPreferences> {
  const invoke = getInvoke();
  if (invoke) return invoke("get_sidebar_preferences");
  return { version: 1, revision: 0, sections: [], unread: {}, session_sections: {}, default_open_target: "VS Code" };
}

export async function updateSidebarPreferences(action: import("./types").SidebarPreferenceAction): Promise<import("./types").SidebarPreferences> {
  const invoke = getInvoke();
  if (!invoke) throw new Error(desktopRequired(i18n.t("desktopHost.sidebar")));
  return invoke("update_sidebar_preferences", { action });
}

export async function sessionWorkingDirectory(sessionId: string): Promise<string> {
  const invoke = getInvoke();
  if (!invoke) throw new Error(desktopRequired(i18n.t("desktopHost.cwd")));
  return invoke("session_working_directory", { sessionId });
}

export async function openSessionTarget(sessionId: string, target: string): Promise<void> {
  const invoke = getInvoke();
  if (!invoke) throw new Error(desktopRequired(i18n.t("desktopHost.open")));
  return invoke("open_session_target", { sessionId, target });
}

export function sessionDeepLink(sessionId: string): string {
  return `${window.location.origin}${window.location.pathname}${window.location.search}#session=${encodeURIComponent(sessionId)}`;
}

export const SETTINGS_CHANGED_EVENT = "deepagent:settings-changed";
export const ARCHIVE_CHANGED_EVENT = "deepagent:archive-changed";
export const OPEN_AUTOMATION_EVENT = "deepagent:open-automation";
/** Starts a new chat whose prompt asks the model to persist a cron automation. */
export const CREATE_AUTOMATION_CHAT_EVENT = "deepagent:create-automation-chat";
export const PLUGINS_CHANGED_EVENT = "deepagent:plugins-changed";
/** Fired by office-agent panels to inject a message into the active chat. */
export const SEND_TO_CHAT_EVENT = "deepagent:send-to-chat";

export type SettingsChangedReason =
  | "api_key"
  | "models"
  | "chat_model"
  | "reasoning_effort"
  | "terminal_shell"
  | "skill_catalog"
  | "skill_ai_review"
  | "slash_settings"
  | "sandbox"
  | "tool_search"
  | "web_search"
  | "execution_features"
  | "output_style"
  | "other";

export type SettingsChangedDetail = {
  reason?: SettingsChangedReason;
  /** True only when DeepSeek account balance may have changed or become readable/unreadable. */
  affectsBalance?: boolean;
};

/** Dispatch text to be sent as a chat message (handled by ChatView). */
export function sendToChat(text: string): void {
  if (typeof window === "undefined") return;
  window.dispatchEvent(new CustomEvent<string>(SEND_TO_CHAT_EVENT, { detail: text }));
}

/** Ask the app shell to start a chat that creates a scheduled automation. */
export function createAutomationViaChat(prompt: string): void {
  if (typeof window === "undefined") return;
  window.dispatchEvent(new CustomEvent<string>(CREATE_AUTOMATION_CHAT_EVENT, { detail: prompt }));
}

export type SandboxMode = "read_only" | "workspace_write" | "full_access";

function emitSettingsChanged(detail: SettingsChangedDetail = {}): void {
  if (typeof window === "undefined") return;
  window.dispatchEvent(new CustomEvent<SettingsChangedDetail>(SETTINGS_CHANGED_EVENT, { detail }));
}

function emitArchiveChanged(): void {
  if (typeof window === "undefined") return;
  window.dispatchEvent(new CustomEvent(ARCHIVE_CHANGED_EVENT));
}

function emitPluginsChanged(): void {
  if (typeof window === "undefined") return;
  window.dispatchEvent(new CustomEvent(PLUGINS_CHANGED_EVENT));
}

function promptMayChangeSettings(prompt: string): boolean {
  const normalized = prompt.trim().toLowerCase();
  return /^\/(model|thinking|effort)(?:\s|$)/.test(normalized);
}

export function getInvoke(): InvokeFn | null {
  // Tauri injects __TAURI_INTERNALS__ / the api module at runtime.
  const w = window as unknown as { __TAURI_INTERNALS__?: unknown };
  if (typeof window !== "undefined" && w.__TAURI_INTERNALS__) {
    return invokeQuery;
  }
  return null;
}

export type AutomationSource = {kind:"file" | "folder";path:string} | {kind:"plugin";id:string};
export type AutomationOutput = "document" | "slides" | "spreadsheet" | "site";
export interface AutomationExecution {
  sources?: AutomationSource[];
  outputs?: AutomationOutput[];
  notification?: "important" | "always" | "failures" | "never";
  model?: {providerId: string; modelName: string; reasoningEffort?: string | null} | null;
  project?: string | null;
  readOnly?: boolean;
  reuseSession?: boolean;
}

export interface ScheduledTask {
  archived?: boolean;
  pinned?: boolean;
  execution?: AutomationExecution;
  title?: string | null;
  revision?: number;
  paused?: boolean;
  exhausted?: boolean;
  lastRun?: ScheduledRun | null;
  id: string;
  cron: string;
  prompt: string;
  recurring: boolean;
  createdAt: number;
  nextRunAt: number | null;
}

function desktopInvoke(): InvokeFn {
  const invoke = getInvoke();
  if (!invoke) throw new Error("desktop-required");
  return invoke;
}

/** Persisted cron automations. Same store the model uses through cron_create. */
export async function listScheduledTasks(): Promise<ScheduledTask[]> {
  return desktopInvoke()<ScheduledTask[]>("list_scheduled_tasks");
}

export type ScheduledSummary = Omit<ScheduledTask,"prompt"|"execution"|"title"> & {title:string};
export interface ScheduledPage {
  rows: ScheduledSummary[];
  recent: {id:string;title:string;createdAt:number}[];
  more:boolean;
}
export function scheduledTaskPage(query:string,filter:number,offset:number) {
  return desktopInvoke()<ScheduledPage>("scheduled_task_page",{query,filter,offset});
}
export function getScheduledTask(id:string) {
  return desktopInvoke()<ScheduledTask|null>("get_scheduled_task",{id});
}

export async function createScheduledTask(
  cron: string,
  prompt: string,
  recurring: boolean,
  execution?: AutomationExecution,
): Promise<ScheduledTask> {
  return desktopInvoke()<ScheduledTask>("create_scheduled_task", { cron, prompt, recurring, execution });
}

export interface ScheduledRun {runId:string; sessionId:string; state:string; finished:boolean}
export interface ScheduledRunEntry extends ScheduledRun {acceptedAt:number; manual:boolean}

export function listScheduledTaskRuns(id:string, before?:string) {
  return desktopInvoke()<ScheduledRunEntry[]>("list_scheduled_task_runs",{id,before});
}

export function scheduledOutputFiles(id:string, runId:string) {
  return desktopInvoke()<string[]>("scheduled_output_files",{id,runId});
}

export function updateScheduledTask({id, revision, title, cron, prompt, recurring, execution}: ScheduledTask) {
  return desktopInvoke()<ScheduledTask>("update_scheduled_task", {id, revision, title, cron, prompt, recurring, execution});
}
export function setScheduledTaskEnabled({id, revision}: ScheduledTask, enabled: boolean) {
  return desktopInvoke()<ScheduledTask>("set_scheduled_task_enabled", {id, revision, enabled});
}
export function runScheduledTaskNow(id:string) {
  return desktopInvoke()<ScheduledRun>("run_scheduled_task_now", {id, requestId:crypto.randomUUID()});
}

export function manageScheduledTask({id, revision, archived, pinned}: ScheduledTask, action:"pin"|"archive"|"fork") {
  return desktopInvoke()<ScheduledTask>(action+"_scheduled_task", {
    id, revision, ...(action==="pin" ? {pinned:!pinned} : action==="archive" ? {archived:!archived} : {}),
  });
}

export function getScheduledRun(id:string, runId:string) {
  return desktopInvoke()<ScheduledRun>("get_scheduled_run",{id,runId});
}

export async function deleteScheduledTask(id: string, revision?: number): Promise<number> {
  return desktopInvoke()<number>("delete_scheduled_task", { id, revision });
}

// Harness model commands share the main API module so lightweight composer
// tests can mock one bridge without importing Tauri directly.
export {
  getHarnessModelSelection,
  listActiveHarnessModels,
  selectHarnessModel,
  type HarnessActiveModelView,
} from "./harnessModelsApi";

/**
 * Tell the shell that the main window has painted its first frame. The Rust
 * side reveals the main window and closes the startup splash once this and the
 * splash animation have both finished. Windows other than `main` are ignored.
 */
export async function signalSplashReady(): Promise<void> {
  const invoke = getInvoke();
  if (!invoke) return;
  await invoke<void>("splash_signal", { kind: "ready" });
}

export type ActiveRun = {
  run_id: string;
  session_id: string;
  task_id?: string | null;
  state: string;
  created_at: number;
  updated_at: number;
};

/** Durable run event returned by the reconnect/replay command. */
export type StoredRunEvent = {
  run_id: string;
  sequence: number;
  timestamp: number;
  phase: string;
  status: string;
  event_type: string;
  data: unknown;
};

export async function listActiveRuns(): Promise<ActiveRun[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<ActiveRun[]>("list_active_runs");
  return [];
}

/** Read the exclusive durable event suffix for a run. */
export async function runEvents(runId: string, afterSequence?: number): Promise<StoredRunEvent[]> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<StoredRunEvent[]>("run_events", {
      runId,
      afterSequence: afterSequence ?? null,
    });
  }
  return [];
}

export type RunEventsWaitResult = {
  changed: boolean;
  revision: number;
};

/** Wait for the backend durable event ledger to advance past a cursor. */
export async function waitForRunEvents(
  runId: string,
  afterSequence?: number,
  timeoutMs = 30_000,
): Promise<RunEventsWaitResult> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<RunEventsWaitResult>("wait_for_run_events", {
      runId,
      afterSequence: afterSequence ?? null,
      timeoutMs,
    });
  }
  return { changed: false, revision: 0 };
}

export async function listSessions(): Promise<SessionSummary[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<SessionSummary[]>("list_sessions");
  return [];
}

export async function searchSessions(
  query: string,
  project?: string,
  limit = 50,
  validateAll = false,
): Promise<SessionSearchReport> {
  const invoke = getInvoke();
  if (invoke) {
    const report = await invoke<SessionSearchReport>("search_sessions", {
      query,
      project: project ?? null,
      limit,
      ...(validateAll ? { validateAll: true } : {}),
    });
    if (!report || report.version !== 1 || typeof report.complete !== "boolean"
      || !Array.isArray(report.results) || !Array.isArray(report.unavailable)
      || report.complete !== (report.unavailable.length === 0)) {
      throw new Error("Invalid or unsupported session search report");
    }
    if ((report.validation !== undefined && !["matching_histories", "all_histories"].includes(report.validation))
      || (validateAll && report.validation !== "all_histories")) {
      throw new Error("Invalid or unsupported session search validation report");
    }
    return report;
  }
  throw new Error("Persisted session search requires the desktop app");
}

export async function getSessionDetail(id: string, before?: string, paged = true): Promise<SessionDetail> {
  const invoke = getInvoke();
  if (invoke) return invoke<SessionDetail>("session_detail", { sessionId: id, paged, before });
  throw new Error("session detail requires the desktop app");
}

/** Reconstruct a session's styled conversation (messages with ordered parts:
 * reasoning / tool cards / text), for replaying a returned-to session. */
export async function getSessionConversation(id: string): Promise<ConversationMessage[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<ConversationMessage[]>("session_conversation", { sessionId: id });
  return [];
}

export async function getRuntimeLogsRecent(limit = 200): Promise<RuntimeLogEntry[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<RuntimeLogEntry[]>("runtime_logs_recent", { limit });
  return [];
}

export async function getRuntimeLogsForSession(
  sessionId: string,
  limit = 200,
): Promise<RuntimeLogEntry[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<RuntimeLogEntry[]>("runtime_logs_for_session", { sessionId, limit });
  return [];
}

export async function setSessionPinned(sessionId: string, pinned: boolean): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("set_session_pinned", { sessionId, pinned });
  return pinned;
}

export async function renameSession(sessionId: string, title: string): Promise<SessionSummary> {
  const invoke = getInvoke();
  if (invoke) return invoke<SessionSummary>("rename_session", { sessionId, title });
  return {
    id: sessionId,
    project: undefined,
    title,
    mode: "normal",
    created_at: Date.now(),
    updated_at: Date.now(),
    ended: false,
    pinned: false,
  };
}

export async function getSessionUiPrefs(sessionId: string): Promise<SessionUiPrefs> {
  const invoke = getInvoke();
  if (invoke) return invoke<SessionUiPrefs>("get_session_ui_prefs", { sessionId });
  return { env_panel_auto_open: true };
}

export async function setSessionEnvPanelAutoOpen(
  sessionId: string,
  enabled: boolean,
): Promise<SessionUiPrefs> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<SessionUiPrefs>("set_session_env_panel_auto_open", {
      sessionId,
      enabled,
    });
  }
  return { env_panel_auto_open: enabled };
}

export async function getCommands(query: string): Promise<Command[]> {
  const invoke = getInvoke();
  const commands = invoke ? await invoke<Command[]>("commands", { query }) : null;
  const descriptions = i18n.t("commands.slash", { returnObjects: true }) as Record<string, string>;
  const category = i18n.t("commands.category");
  if (commands) {
    // Only translate registered built-ins. Keep project and plugin metadata intact.
    return commands.map(command => {
      if (!command.id.startsWith("slash.")) return command;
      const name = command.id.slice("slash.".length);
      return Object.prototype.hasOwnProperty.call(descriptions, name)
        ? { ...command, description: descriptions[name], category }
        : command;
    });
  }
  const slash = Object.entries(descriptions).map(([name, description]) => ({
    id: `slash.${name}`, title: `/${name}`, description, category, shortcut: null,
  }));
  return filterMock(query, [...MOCK_COMMANDS, ...slash]);
}

export async function computeDiff(oldText: string, newText: string): Promise<DiffResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<DiffResult>("compute_diff", { old: oldText, new: newText });
  return mockDiff(oldText, newText);
}

// ---- settings / project initialization ------------------------------------

/** The current (redacted) settings view, or null if uninitialized. */
export async function getSettings(): Promise<SettingsView | null> {
  const invoke = getInvoke();
  if (invoke) return invoke<SettingsView | null>("get_settings");
  return null;
}

export type BrowserAccessRule = "ask" | "allow" | "block";
export type BrowserLinkTarget = "builtin" | "system";
export type WorkspaceBrowserSettings = {
  policy: {
    web_links: BrowserLinkTarget;
    local_links: BrowserLinkTarget;
    show_full_url: boolean;
    revision: number;
    manual_enabled: boolean;
    ai_enabled: boolean;
    webmcp_enabled: boolean;
    webmcp_sites: Record<string, BrowserAccessRule>;
    history_access: BrowserAccessRule;
    downloads: Record<string, BrowserAccessRule>;
    microphones: Record<string, BrowserAccessRule>;
    cameras: Record<string, BrowserAccessRule>;
    default_download: BrowserAccessRule;
    ask_destination: boolean;
    selection_only: boolean;
    download_dir: string | null;
    default_access: BrowserAccessRule;
    origins: Record<string, BrowserAccessRule>;
  };
  enabled: boolean;
  screenshots_enabled: boolean;
  require_approval: boolean;
  blocked_domains: string[];
  allowed_domains: string[];
};

export const BROWSER_SETTINGS_CHANGED_EVENT = "workspace-browser://settings-changed";
export const BROWSER_ACCESS_CHANGED_EVENT = "workspace-browser://access-changed";
let previewBrowserSettings: WorkspaceBrowserSettings = {
  policy: { revision: 0, manual_enabled: true, ai_enabled: true, history_access: "ask", default_access: "allow", origins: {},
    webmcp_enabled: false, webmcp_sites: {},
    downloads: {}, cameras: {}, microphones: {}, default_download: "ask", ask_destination: true, selection_only: false, download_dir: null,
    web_links: "builtin", local_links: "builtin", show_full_url: true },
  enabled: true,
  screenshots_enabled: true,
  require_approval: false,
  blocked_domains: [],
  allowed_domains: [],
};

export async function getBrowserSettings(): Promise<WorkspaceBrowserSettings> {
  const invoke = getInvoke();
  return invoke ? invoke("get_browser_settings") : previewBrowserSettings;
}

export async function setBrowserSettings(settings: WorkspaceBrowserSettings): Promise<WorkspaceBrowserSettings> {
  const invoke = getInvoke();
  if (invoke) return invoke("set_browser_settings", { settings });
  if (settings.policy.revision !== previewBrowserSettings.policy.revision) throw new Error("browser_settings_conflict");
  previewBrowserSettings = { ...settings, policy: { ...settings.policy, manual_enabled: settings.enabled, revision: settings.policy.revision + 1 } };
  return previewBrowserSettings;
}

/** Call the model for a one-shot remote assistant response. */
export async function remoteAssistantChat(message: string): Promise<string> {
  const invoke = getInvoke();
  if (invoke) return invoke<string>("remote_assistant_chat", { message });
  return "(mock) no Tauri runtime";
}

/** Read the user-defined welcome name from the persistent app settings. */
export async function getWelcomeName(): Promise<string> {
  const invoke = getInvoke();
  if (invoke) return invoke<string>("get_welcome_name");
  return localStorage.getItem("userName") || "";
}

/** Persist the user-defined welcome name in the desktop app database. */
export async function setWelcomeName(name: string): Promise<string> {
  const normalized = name.trim();
  const invoke = getInvoke();
  if (invoke) return invoke<string>("set_welcome_name", { name: normalized });
  localStorage.setItem("userName", normalized);
  return normalized;
}

export type PersonalizationSettings = {
  custom_instructions: string;
  memory_enabled: boolean;
  skip_tool_memory: boolean;
};

const personalizationPreviewKey = "deepagent.personalization.preview";

export async function getPersonalization(): Promise<PersonalizationSettings> {
  const invoke = getInvoke();
  if (invoke) return invoke<PersonalizationSettings>("get_personalization");
  return {
    custom_instructions: "",
    memory_enabled: true,
    skip_tool_memory: false,
    ...JSON.parse(localStorage.getItem(personalizationPreviewKey) ?? "{}"),
  };
}

export async function updatePersonalization(patch: Partial<PersonalizationSettings>): Promise<PersonalizationSettings> {
  const invoke = getInvoke();
  if (invoke) return invoke<PersonalizationSettings>("update_personalization", { patch });
  const next = { ...await getPersonalization(), ...patch };
  localStorage.setItem(personalizationPreviewKey, JSON.stringify(next));
  return next;
}

export async function resetConversationMemories(): Promise<number> {
  const invoke = getInvoke();
  return invoke ? invoke<number>("reset_conversation_memories") : 0;
}

/**
 * Query the selected registry provider's balance adapter. No selection yields
 * an unknown balance; provider errors remain visible to the UI.
 */
export async function getBalance(): Promise<Balance> {
  const invoke = getInvoke();
  if (!invoke) return { is_available: null, infos: [] };
  const { fetchSelectedHarnessBalance } = await import("./harnessModelsApi");
  const selected = await fetchSelectedHarnessBalance();
  if (!selected) return { is_available: null, infos: [] };
  return {
    is_available: selected.available,
    infos: selected.amount.unit === "none" ? [] : [{
      currency: selected.amount.unit,
      total_balance: selected.amount.amount === null ? "" : String(selected.amount.amount),
      unlimited: selected.amount.unlimited,
      granted_balance: "",
      topped_up_balance: "",
    }],
  };
}

/** Clear credentials referenced by registered providers (sign out). */
export async function clearProviderCredentials(): Promise<void> {
  const invoke = getInvoke();
  if (invoke) {
    await invoke("harness_credentials_clear");
    emitSettingsChanged({ reason: "api_key", affectsBalance: true });
  }
}

/** Set the selected registry model's reasoning effort for subsequent turns. */
export async function setReasoningEffort(
  effort: "none" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max"
): Promise<SettingsView> {
  const invoke = getInvoke();
  if (invoke) {
    const view = await invoke<SettingsView>("set_reasoning_effort", { effort });
    emitSettingsChanged({ reason: "reasoning_effort" });
    return view;
  }
  throw new Error("changing reasoning effort requires the desktop app");
}

/** Persist the preferred integrated-terminal shell. */
export async function setTerminalShell(
  shell: "powershell" | "command_prompt" | "git_bash" | "wsl" | "bash" | "zsh" | "sh"
): Promise<SettingsView> {
  const invoke = getInvoke();
  if (invoke) {
    const view = await invoke<SettingsView>("set_terminal_shell", { shell });
    emitSettingsChanged({ reason: "terminal_shell" });
    return view;
  }
  throw new Error("changing terminal shell requires the desktop app");
}

/** Read the opt-in advanced execution safeguards (§2.2/§2.3/§6.1/§6.2). */
export async function getExecutionFeatures(): Promise<ExecutionFeatures> {
  const invoke = getInvoke();
  if (invoke) return invoke<ExecutionFeatures>("get_execution_features");
  throw new Error("reading execution features requires the desktop app");
}

/** Persist the opt-in advanced execution safeguards; returns the stored set. */
export async function setExecutionFeatures(
  features: ExecutionFeatures
): Promise<ExecutionFeatures> {
  const invoke = getInvoke();
  if (invoke) {
    const stored = await invoke<ExecutionFeatures>("set_execution_features", {
      features,
    });
    emitSettingsChanged({ reason: "execution_features" });
    return stored;
  }
  throw new Error("changing execution features requires the desktop app");
}

/** Built-in output style (§7.1): default | explanatory | learning. */
export type OutputStyle = "default" | "explanatory" | "learning";

/** Read the selected built-in output style. */
export async function getOutputStyle(): Promise<OutputStyle> {
  const invoke = getInvoke();
  if (invoke) return invoke<OutputStyle>("get_output_style");
  throw new Error("reading output style requires the desktop app");
}

/** Persist the built-in output style; returns the stored style. */
export async function setOutputStyle(style: OutputStyle): Promise<OutputStyle> {
  const invoke = getInvoke();
  if (invoke) {
    const stored = await invoke<OutputStyle>("set_output_style", { style });
    emitSettingsChanged({ reason: "output_style" });
    return stored;
  }
  throw new Error("changing output style requires the desktop app");
}

/**
 * Fork a session at a timeline sequence: create a new branch copying events
 * `0..=atSeq` and restore checkpointed workspace files to the branch point.
 */
export async function forkSession(id: string, atSeq: number): Promise<ForkResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<ForkResult>("fork_session", { sessionId: id, atSeq });
  return {
    new_session_id: `${id}-fork`,
    source_session_id: id,
    forked_at: atSeq,
    restored_paths: [],
  };
}

/**
 * Rewind a session in place to a timeline sequence, discarding later events.
 * Destructive and user-initiated; the session is reopened afterwards.
 */
export async function rewindSession(id: string, toSeq: number): Promise<RewindResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<RewindResult>("rewind_session", { sessionId: id, toSeq });
  return { session_id: id, kept_through: toSeq, events_removed: 0, restored_paths: [] };
}

/** Export a session transcript as "markdown" or "json". */
export async function exportTranscript(
  id: string,
  format: "markdown" | "json"
): Promise<Transcript> {
  const invoke = getInvoke();
  if (invoke) return invoke<Transcript>("export_transcript", { sessionId: id, format });
  return {
    session_id: id,
    format,
    extension: format === "json" ? "json" : "md",
    content: format === "json" ? "[]" : "# Session transcript\n",
  };
}

/** Persist exported transcript content to a chosen file path. */
export async function saveTranscriptFile(
  transcript: Transcript,
  suggestedName?: string,
): Promise<string | null> {
  const defaultName = suggestedName?.trim() || `session-${transcript.session_id}.${transcript.extension}`;

  if (isTauri()) {
    const dialog = await import("@tauri-apps/plugin-dialog");
    const selected = await dialog.save({
      title: transcript.format === "json" ? "Export Transcript as JSON" : "Export Transcript",
      defaultPath: defaultName,
      filters: [
        {
          name: transcript.format === "json" ? "JSON" : "Markdown",
          extensions: [transcript.extension],
        },
      ],
    });
    if (typeof selected !== "string" || !selected.trim()) return null;
    const invoke = getInvoke();
    if (!invoke) throw new Error("desktop runtime is unavailable");
    await invoke("save_text_file", {
      path: selected,
      content: transcript.content,
    });
    return selected;
  }

  const blob = new Blob([transcript.content], {
    type: transcript.format === "json" ? "application/json" : "text/markdown",
  });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = defaultName;
  a.click();
  URL.revokeObjectURL(url);
  return defaultName;
}

/** Pending approvals are pushed by the runtime; mocked here for preview. */
export async function getPendingApprovals(): Promise<ApprovalRequest[]> {
  return mockApprovals();
}

export async function runDoctor(): Promise<DiagnosticResult[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<DiagnosticResult[]>("run_doctor");
  return [
    {
      name: "API Key",
      status: "warning",
      detail: "desktop runtime is unavailable in browser preview",
      fix_hint: "Run the Tauri desktop app to execute diagnostics.",
    },
  ];
}

// ---- skills ---------------------------------------------------------------

export async function listSkills(): Promise<Skill[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<Skill[]>("list_skills");
  return mockSkills();
}

export async function reloadSkills(): Promise<Skill[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<Skill[]>("reload_skills");
  return mockSkills();
}

export async function installSkill(sourceDir: string): Promise<Skill> {
  const invoke = getInvoke();
  if (invoke) return invoke<Skill>("install_skill", { sourceDir });
  throw new Error("install requires the desktop app");
}

export async function installSkillFromZip(zipPath: string): Promise<Skill> {
  const invoke = getInvoke();
  if (invoke) return invoke<Skill>("install_skill_from_zip", { zipPath });
  throw new Error("zip install requires the desktop app");
}

export async function uninstallSkill(id: string): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("uninstall_skill", { id });
  return false;
}

export async function previewSkillActivation(
  query: string
): Promise<SkillActivation | null> {
  const invoke = getInvoke();
  if (invoke)
    return invoke<SkillActivation | null>("preview_skill_activation", { query });
  return mockPreview(query);
}

export async function activateSkill(id: string): Promise<SkillActivation | null> {
  const invoke = getInvoke();
  if (invoke) return invoke<SkillActivation | null>("activate_skill", { id });
  const s = mockSkills().find((x) => x.id === id);
  return s ? { id, body: `# Skill: ${s.name}\n\n${s.description}` } : null;
}

// ---- plugins --------------------------------------------------------------

// Plugins are discovered from disk by the Rust `PluginService`, so there is no
// meaningful browser fallback: reads return empty, mutations fail loudly.

export async function listPlugins(): Promise<PluginSummary[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<PluginSummary[]>("list_plugins");
  return [];
}

export async function reloadPlugins(): Promise<Plugin[]> {
  const invoke = getInvoke();
  if (invoke) {
    const plugins = await invoke<Plugin[]>("reload_plugins");
    emitPluginsChanged();
    return plugins;
  }
  return [];
}

export async function readPlugin(id: string): Promise<Plugin | null> {
  const invoke = getInvoke();
  if (invoke) return invoke<Plugin | null>("read_plugin", { id });
  return null;
}

export async function readPluginSettingsPage(
  pluginId: string,
  contributionId: string,
): Promise<PluginSettingsPage> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<PluginSettingsPage>("read_plugin_settings_page", {
      pluginId,
      contributionId,
    });
  }
  throw new Error("plugin settings require the desktop app");
}

export async function savePluginSettingsPage(
  pluginId: string,
  contributionId: string,
  values: Record<string, unknown>,
): Promise<PluginSettingsPage> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<PluginSettingsPage>("save_plugin_settings_page", {
      pluginId,
      contributionId,
      values,
    });
  }
  throw new Error("plugin settings require the desktop app");
}

export async function listPluginApps(): Promise<PluginApp[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<PluginApp[]>("list_plugin_apps");
  return [];
}

export async function listPluginOutputStyles(): Promise<PluginOutputStyle[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<PluginOutputStyle[]>("list_plugin_output_styles");
  return [];
}

export async function setPluginEnabled(id: string, enabled: boolean): Promise<Plugin> {
  const invoke = getInvoke();
  if (invoke) {
    const plugin = await invoke<Plugin>("set_plugin_enabled", { id, enabled });
    emitPluginsChanged();
    return plugin;
  }
  throw new Error("toggling a plugin requires the desktop app");
}

export async function createPlugin(draft: CreatePluginDraft): Promise<Plugin> {
  const invoke = getInvoke();
  if (invoke) {
    const plugin = await invoke<Plugin>("create_plugin", { draft });
    emitPluginsChanged();
    return plugin;
  }
  throw new Error("creating a plugin requires the desktop app");
}

export async function installPluginFromDir(
  sourceDir: string,
  scanConfirmed = false
): Promise<Plugin> {
  const invoke = getInvoke();
  if (invoke) {
    const plugin = await invoke<Plugin>("install_plugin_from_dir", { sourceDir, scanConfirmed });
    emitPluginsChanged();
    return plugin;
  }
  throw new Error("plugin install requires the desktop app");
}

export async function installPluginFromZip(
  zipPath: string,
  scanConfirmed = false
): Promise<Plugin> {
  const invoke = getInvoke();
  if (invoke) {
    const plugin = await invoke<Plugin>("install_plugin_from_zip", { zipPath, scanConfirmed });
    emitPluginsChanged();
    return plugin;
  }
  throw new Error("plugin zip install requires the desktop app");
}

export async function uninstallPlugin(id: string, removeData = false): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) {
    const removed = await invoke<boolean>("uninstall_plugin", { id, removeData });
    emitPluginsChanged();
    return removed;
  }
  throw new Error("plugin uninstall requires the desktop app");
}

export async function scanPlugin(sourceDir: string): Promise<PluginScanReport> {
  const invoke = getInvoke();
  if (invoke) return invoke<PluginScanReport>("scan_plugin", { sourceDir });
  return {
    source_dir: sourceDir,
    manifest_ok: false,
    plugin_name: null,
    file_count: 0,
    total_bytes: 0,
    component_summaries: [],
    risks: [],
    errors: ["desktop runtime is unavailable"],
  };
}

export async function scanPluginZip(zipPath: string): Promise<PluginScanReport> {
  const invoke = getInvoke();
  if (invoke) return invoke<PluginScanReport>("scan_plugin_zip", { zipPath });
  return {
    source_dir: zipPath,
    manifest_ok: false,
    plugin_name: null,
    file_count: 0,
    total_bytes: 0,
    component_summaries: [],
    risks: [],
    errors: ["desktop runtime is unavailable"],
  };
}

// ---- skill marketplace (skillsmp.com + GitHub install flow) ---------------
//
// Wire-format notes (verified against `apps/desktop/src-tauri/src/lib.rs` and
// the Rust types in `crates/deepagent-skills/`):
//   - Tauri auto-converts snake_case command argument names to camelCase, so
//     `github_url` → `githubUrl`, `temp_id` → `tempId` on the JS call site.
//   - `MarketSearchInput` carries `#[serde(rename_all = "camelCase")]` so its
//     `sortBy` field is camelCase.
//   - Result structs (`ScanResult`, `ApiKeyInfo`, `TestKeyResult`,
//     `AiReviewResult`, `ScanReport`, …) stay snake_case on the wire.

/** `GET /api/v1/skills/search` via the SkillsMP REST client. */
export async function skillMarketSearch(
  input: MarketSearchInput
): Promise<MarketSearchData> {
  const invoke = getInvoke();
  if (invoke) return invoke<MarketSearchData>("skill_market_search", { input });
  return { skills: [], pagination: { page: 1, limit: 20, total: 0, hasNext: false, hasPrev: false } };
}

/** Run a tiny search to exercise the configured SkillsMP API key. */
export async function skillMarketTestKey(): Promise<TestKeyResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<TestKeyResult>("skill_market_test_key");
  return { ok: false, daily_remaining: null, error: "desktop runtime is unavailable" };
}

/** Inspect the current API-key configuration (never returns the key value). */
export async function skillMarketGetApiKey(): Promise<ApiKeyInfo> {
  const invoke = getInvoke();
  if (invoke) return invoke<ApiKeyInfo>("skill_market_get_api_key");
  return { has_user_key: false, source: "none" };
}

/** Save a user-supplied API key to encrypted SQLite storage. */
export async function skillMarketSetApiKey(key: string): Promise<void> {
  const invoke = getInvoke();
  if (invoke) await invoke("skill_market_set_api_key", { key });
}

/** Delete the user-supplied API key; the client falls back to the built-in
 *  / anonymous tier. */
export async function skillMarketClearApiKey(): Promise<void> {
  const invoke = getInvoke();
  if (invoke) await invoke("skill_market_clear_api_key");
}

/** Download a skill from GitHub via codeload, run the static safety scan,
 *  and stash the unpacked tempdir keyed by an opaque temp-id. */
export async function skillMarketScan(githubUrl: string): Promise<ScanResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<ScanResult>("skill_market_scan", { githubUrl });
  throw new Error("skill marketplace requires the desktop app");
}

/** Subscribe to the streaming AI security review for `tempId`.
 *
 *  Two Tauri events are emitted, both carrying the temp_id in the payload so
 *  multiple concurrent installs can be filtered apart:
 *    - `skill-ai-review`      → one per token (`{ temp_id, token }`)
 *    - `skill-ai-review-done` → one final settle (`{ temp_id, result, error }`)
 *
 *  Returns an unlisten function that stops both listeners. Call it from the
 *  install dialog's cleanup path (cancel / install / unmount). */
export async function skillMarketAiReviewSubscribe(
  tempId: string,
  onToken: (payload: SkillAiReviewToken) => void,
  onDone: (payload: SkillAiReviewDone) => void
): Promise<() => Promise<void>> {
  if (!isTauri()) {
    return async () => {};
  }
  const mod = await import("@tauri-apps/api/event");
  const unlistenToken = await mod.listen<SkillAiReviewToken>(
    "skill-ai-review",
    (event) => {
      if (event.payload && event.payload.temp_id === tempId) onToken(event.payload);
    }
  );
  const unlistenDone = await mod.listen<SkillAiReviewDone>(
    "skill-ai-review-done",
    (event) => {
      if (event.payload && event.payload.temp_id === tempId) onDone(event.payload);
    }
  );
  return async () => {
    unlistenToken();
    unlistenDone();
  };
}

/** Kick off the background AI review task. Tokens / verdict flow through the
 *  events subscribed via {@link skillMarketAiReviewSubscribe}.
 *
 *  Pass `reReview = true` to request a higher-effort second pass with a 3K
 *  reply cap. The default `false` runs the faster initial pass with a 2K cap. */
export async function skillMarketAiReview(
  tempId: string,
  reReview: boolean = false,
): Promise<void> {
  const invoke = getInvoke();
  if (invoke) await invoke("skill_market_ai_review", { tempId, reReview });
}

/** Confirm-and-install: copy the staged tempdir into the marketplace install
 *  root and return the freshly registered skill DTO. */
export async function skillMarketInstall(tempId: string): Promise<Skill> {
  const invoke = getInvoke();
  if (invoke) return invoke<Skill>("skill_market_install", { tempId });
  throw new Error("skill marketplace requires the desktop app");
}

/** Drop the pending scan (and its tempdir on disk). Idempotent — a missing
 *  `tempId` is treated as already-cleared. */
export async function skillMarketCancel(tempId: string): Promise<void> {
  const invoke = getInvoke();
  if (invoke) await invoke("skill_market_cancel", { tempId });
}

// ---- skill marketplace settings (R10) -------------------------------------

/** Whether the auto-activation catalog reminder is injected (R10.1). */
export async function getSkillCatalogEnabled(): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("get_skill_catalog_enabled");
  return true;
}

export async function setSkillCatalogEnabled(enabled: boolean): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) {
    const value = await invoke<boolean>("set_skill_catalog_enabled", { enabled });
    emitSettingsChanged({ reason: "skill_catalog" });
    return value;
  }
  return enabled;
}

/** Character budget for the catalog reminder block (R10.2). `0` disables it. */
export async function getSkillCatalogCharBudget(): Promise<number> {
  const invoke = getInvoke();
  if (invoke) return invoke<number>("get_skill_catalog_char_budget");
  return 8000;
}

export async function setSkillCatalogCharBudget(budget: number): Promise<number> {
  const invoke = getInvoke();
  if (invoke) {
    const value = await invoke<number>("set_skill_catalog_char_budget", { budget });
    emitSettingsChanged({ reason: "skill_catalog" });
    return value;
  }
  return budget;
}

/** Whether the AI security review runs before install (R10.3). */
export async function getSkillInstallAiReviewEnabled(): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("get_skill_install_ai_review_enabled");
  return true;
}

export async function setSkillInstallAiReviewEnabled(
  enabled: boolean
): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) {
    const value = await invoke<boolean>("set_skill_install_ai_review_enabled", {
      enabled,
    });
    emitSettingsChanged({ reason: "skill_ai_review" });
    return value;
  }
  return enabled;
}

/** Override model id for the AI review (R10.4). `null` = follow chat model. */
export async function getSkillInstallAiReviewModel(): Promise<string | null> {
  const invoke = getInvoke();
  if (invoke) return invoke<string | null>("get_skill_install_ai_review_model");
  return null;
}

export async function setSkillInstallAiReviewModel(
  model: string | null
): Promise<string | null> {
  const invoke = getInvoke();
  if (invoke) {
    const value = await invoke<string | null>("set_skill_install_ai_review_model", {
      model,
    });
    emitSettingsChanged({ reason: "skill_ai_review" });
    return value;
  }
  return model;
}

// ---- knowledge base -------------------------------------------------------

/** List all knowledge entries (sorted by id). */
export async function kbList(): Promise<KnowledgeEntry[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<KnowledgeEntry[]>("kb_list");
  return mockKnowledge();
}

export async function kbSummaries(query: string, offset: number, graph: boolean, rescan = false): Promise<KnowledgePage> {
  const invoke = getInvoke();
  if (invoke) return invoke<KnowledgePage>("kb_summaries", { query, offset, graph, rescan });
  const needle = query.trim().toLowerCase();
  const matches = mockKnowledge().filter(entry =>
    [entry.title, ...entry.tags, entry.body].some(value => value.toLowerCase().includes(needle)));
  const entries = matches.slice(offset, graph ? undefined : offset + 30)
    .map(({ id, title, kind, tags, updated_at }) => ({ id, title, kind, tags, updated_at }));
  return { entries, total: matches.length, draft_count: 0 };
}

export async function kbGraphPage(query: string, scope: KnowledgeGraphScope, page: number) {
  const invoke = getInvoke();
  if (!invoke) return null;
  return invoke<KnowledgeGraphPage>("kb_graph_page", { query, scope, page });
}

/** Search the knowledge base; returns scored hits (best first). */
export async function kbSearch(
  query: string,
  kind?: string | null,
  limit?: number
): Promise<KnowledgeHit[]> {
  const invoke = getInvoke();
  if (invoke)
    return invoke<KnowledgeHit[]>("kb_search", {
      query,
      kind: kind ?? null,
      limit: limit ?? null,
    });
  return mockKnowledge()
    .filter(
      (e) =>
        e.title.toLowerCase().includes(query.toLowerCase()) ||
        e.body.toLowerCase().includes(query.toLowerCase())
    )
    .filter((e) => !kind || e.kind === kind)
    .slice(0, limit ?? 10)
    .map((e) => ({
      id: e.id,
      title: e.title,
      kind: e.kind,
      scope: e.scope,
      score: 0.5,
      excerpt: e.body.slice(0, 160),
    }));
}

/** Get a single entry by composite id (`scope:slug`). */
export async function kbGet(id: string): Promise<KnowledgeEntry | null> {
  const invoke = getInvoke();
  if (invoke) return invoke<KnowledgeEntry | null>("kb_get", { id });
  return mockKnowledge().find((e) => e.id === id) ?? null;
}

/** Create or update a knowledge entry. */
export async function kbSave(draft: KnowledgeDraft): Promise<KnowledgeEntry> {
  const invoke = getInvoke();
  if (invoke) return invoke<KnowledgeEntry>("kb_save", { draft });
  const now = Date.now();
  return {
    id: `project:${draft.title.toLowerCase().replace(/\s+/g, "-")}`,
    title: draft.title,
    kind: draft.kind ?? "note",
    tags: draft.tags,
    scope: draft.scope ?? "project",
    created_at: now,
    updated_at: now,
    source_session: null,
    body: draft.body,
  };
}

/** Delete a knowledge entry by id. */
export async function kbDelete(id: string): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("kb_delete", { id });
  return true;
}

/** Re-scan vaults from disk and return the refreshed list. */
export async function kbReload(): Promise<KnowledgeEntry[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<KnowledgeEntry[]>("kb_reload");
  return mockKnowledge();
}

/** Toggle passive injection; returns the new state. */
export async function kbSetPassive(enabled: boolean): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("kb_set_passive", { enabled });
  return enabled;
}

/** Whether passive injection is currently enabled. */
export async function kbPassiveEnabled(): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("kb_passive_enabled");
  return true;
}

/** List pending auto-capture drafts awaiting confirmation. */
export async function kbListDrafts(): Promise<KnowledgeEntry[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<KnowledgeEntry[]>("kb_list_drafts");
  return [];
}

/** Accept a draft (promote to an active entry). */
export async function kbAcceptDraft(id: string): Promise<KnowledgeEntry> {
  const invoke = getInvoke();
  if (invoke) return invoke<KnowledgeEntry>("kb_accept_draft", { id });
  throw new Error("accepting a draft requires the desktop app");
}

/** Discard a draft. */
export async function kbDiscardDraft(id: string): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("kb_discard_draft", { id });
  return true;
}

/** Toggle session auto-capture; returns the new state. */
export async function kbSetAutoCapture(enabled: boolean): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("kb_set_auto_capture", { enabled });
  return enabled;
}

/** Whether session auto-capture is currently enabled. */
export async function kbAutoCaptureEnabled(): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("kb_auto_capture_enabled");
  return true;
}

// ---- cost tracking + budget -----------------------------------------------

const EMPTY_COST_SUMMARY: CostSummary = {
  session_cost: 0,
  today_cost: 0,
  month_cost: 0,
  total_cost: 0,
  currency: "USD",
  budget: { daily_limit: null, monthly_limit: null },
  input_tokens: 0,
  output_tokens: 0,
  cache_hit_tokens: 0,
  cache_miss_tokens: 0,
};

/** Accumulated cost summary (session / today / month / total + budget). */
export async function getCostSummary(sessionId?: string): Promise<CostSummary> {
  const invoke = getInvoke();
  if (invoke)
    return invoke<CostSummary>("get_cost_summary", { sessionId: sessionId ?? null });
  return EMPTY_COST_SUMMARY;
}

export async function getUsageStatistics(start: number, end: number, timezone: string): Promise<UsageDay[]> {
  const invoke = getInvoke();
  return invoke ? invoke<UsageDay[]>("get_usage_statistics", { start, end, timezone }) : [];
}

export async function getSessionUsageTotals(sessionId: string): Promise<UsageCounts | null> {
  const invoke = getInvoke();
  return invoke ? invoke<UsageCounts>("get_session_usage_totals", { sessionId }) : null;
}

/** Persist the ledger's daily/monthly budget (USD); null explicitly clears a limit.
 * Desktop failures reject the Promise, including policy persistence/recovery errors.
 */
export async function setBudget(
  dailyLimit: number | null,
  monthlyLimit: number | null,
): Promise<CostSummary> {
  const invoke = getInvoke();
  if (invoke)
    return invoke<CostSummary>("set_budget", {
      dailyLimit,
      monthlyLimit,
    });
  return EMPTY_COST_SUMMARY;
}

// ---- chat (streamed) ------------------------------------------------------

/** A live runtime event mirroring deepagent-runtime::RuntimeEvent. */
export interface RuntimeEvent {
  /** Live-only display projection. Never used as executable tool arguments. */
  file_draft?: import("./components/chat-timeline/processDisclosure").ModelFileDraft;
  /** Optional provider diagnostics; not the durable run-events cursor. */
  sequence_number?: number;
  sequence_gap?: number;
    response_id?: string;
    provider_model?: string;
  type:
    | "run_started"
    | "session_registered"
    | "turn_started"
    | "model_request_started"
    | "model_sampling_resolved"
    | "model_first_token"
    | "model_tool_progress"
    | "verification_started"
    | "model_request_completed"
    | "model_attempt_reset"
    | "reasoning_delta"
    | "content_delta"
    | "responses_stream_event"
    | "responses_web_search_call"
    | "tool_started"
    | "tool_completed"
    | "tool_blocked"
    | "hook_started"
    | "hook_completed"
    | "subagent_started"
    | "subagent_completed"
    | "subagent_cancelled"
    | "subagent_notification"
    | "worktree_created"
    | "worktree_removed"
    | "verification"
    | "completion_evidence"
    | "context_usage"
    | "context_compacted"
    | "relevant_memories_injected"
    | "usage"
    | "cost_recorded"
    | "run_completed"
    | "run_awaiting_approval"
    | "run_failed"
    | "run_cancelled"
    | "workflow_node";
  // Fields are variant-specific (tagged union); read what each type carries.
  [key: string]: unknown;
}

interface RunEventEnvelope<T> {
  run_id: string;
  payload: T;
}

/**
 * The runtime may have stopped execution successfully while persisting the
 * terminal outcome failed. Keep the completion status attached to the error so
 * the UI can distinguish an expected cancellation from a cancelled run whose
 * durable result is missing.
 */
export class RunCompletionError extends Error {
  readonly runId: string;
  readonly status: string;

  constructor(payload: { run_id: string; status: string; error?: string | null }) {
    super(payload.error ?? `chat run ${payload.status}`);
    this.name = "RunCompletionError";
    this.runId = payload.run_id;
    this.status = payload.status;
  }
}

/**
 * Normalize a `chat://event` payload. The desktop publishes a run envelope
 * (`{run_id, payload}`) and only older builds / the browser preview publish the
 * bare event, so reading `envelope.type` yields `undefined` and every consumer
 * has to unwrap first. One implementation so the two shapes cannot drift apart.
 */
export function unwrapRuntimeEvent(payload: unknown): RuntimeEvent | null {
  if (!payload || typeof payload !== "object") return null;
  const envelope = (payload as RunEventEnvelope<RuntimeEvent>).payload;
  if (envelope && typeof envelope === "object" && typeof envelope.type === "string") {
    return envelope;
  }
  const bare = payload as RuntimeEvent;
  return typeof bare.type === "string" ? bare : null;
}

export async function sandboxStatus(): Promise<SandboxStatus> {
  const invoke = getInvoke();
  if (invoke) return invoke<SandboxStatus>("sandbox_status");
  return {
    platform: "unknown",
    backend: "unknown",
    supported: false,
    checking: false,
    ready: false,
    message: "Sandbox status requires the desktop app",
  };
}

export async function initializePluginDependencies(id: string, personalConfirmed = false): Promise<void> {
  const invoke = getInvoke();
  if (!invoke) throw new Error(desktopRequired(i18n.t("desktopHost.dependencies")));
  await invoke<void>("initialize_plugin_dependencies", { id, personalConfirmed });
}

/** Detect first-run prerequisites. The backend returns only missing resources. */
export async function onboardingResources(): Promise<OnboardingResources> {
  const invoke = getInvoke();
  if (invoke) return invoke<OnboardingResources>("onboarding_resources");
  return {
    sandbox: {
      platform: "unknown",
      backend: "unknown",
      supported: false,
      checking: false,
      ready: false,
      message: desktopRequired(i18n.t("onboarding.resourceInit")),
    },
    resources: [],
  };
}

// ---- permission presets ------------------------------------------------------

/** Get the current active permission preset label. */
export async function getActivePermissionPreset(): Promise<PermissionPreset> {
  const invoke = getInvoke();
  if (invoke) return invoke<PermissionPreset>("get_active_permission_preset");
  return "default";
}

/** Set the active permission preset. */
export async function setActivePermissionPreset(preset: PermissionPreset): Promise<void> {
  const invoke = getInvoke();
  if (invoke) {
    await invoke("set_active_permission_preset", { preset });
    emitSettingsChanged({ reason: "sandbox" });
  }
}

/** Get which permission presets are visible in the Composer dropdown. */
export async function getPermissionPresetVisibility(): Promise<PermissionPresetVisibility> {
  const invoke = getInvoke();
  if (invoke) return invoke<PermissionPresetVisibility>("get_permission_preset_visibility");
  return { default_enabled: true, auto_review_enabled: true, full_access_enabled: true };
}

/** Set which permission presets are visible in the Composer dropdown. */
export async function setPermissionPresetVisibility(
  visibility: PermissionPresetVisibility,
): Promise<void> {
  const invoke = getInvoke();
  if (invoke) await invoke("set_permission_preset_visibility", { visibility });
}

export interface PreflightToolCall {
  call_id: string;
  name: string;
  arguments: unknown;
  ok: boolean;
  output: unknown;
  duration_ms: number;
}

function randomRunId(): string {
  const cryptoApi = globalThis.crypto;
  if (cryptoApi?.randomUUID) return cryptoApi.randomUUID();
  return `run_${Date.now()}_${Math.random().toString(16).slice(2)}`;
}

function unwrapRunPayload<T>(
  payload: T | RunEventEnvelope<T>,
  runId: string
): T | null {
  const maybe = payload as RunEventEnvelope<T>;
  if (maybe && typeof maybe === "object" && "run_id" in maybe && "payload" in maybe) {
    return maybe.run_id === runId ? maybe.payload : null;
  }
  // Browser/mock fallback and older desktop builds emitted the raw payload.
  return payload as T;
}

/**
 * Run a streamed chat turn-loop. Runtime events go to `onEvent`; any tool
 * approval request goes to `onApproval` (the UI shows a dialog and later calls
 * `resolveApproval`). When `sessionId` is given, the turn **continues** that
 * session (its prior conversation is replayed to the model); otherwise a new
 * session is created. Resolves with the session id used.
 */
export async function runChat(
  prompt: string,
  onEvent: (event: RuntimeEvent) => void,
  onApproval?: (request: ApprovalRequest) => void,
  sessionId?: string | null,
  runId?: string,
  envMode?: string | null,
  connectionId?: string | null,
  preflightTools: PreflightToolCall[] = [],
  preflightAbortMessage?: string | null,
  initialPlanMode = false,
  attachments: RunAttachment[] = [],
  /**
   * Called with the run's session id as soon as the backend has decided it
   * (before any event streams), so the caller never has to guess or reuse a
   * stale identity while waiting for `session_registered`.
   */
  onSessionReady?: (sessionId: string) => void,
  abortSignal?: AbortSignal,
  confirmedPlanId?: string,
  goalInput?: GoalRunInput,
): Promise<string> {
  const invoke = getInvoke();
  if (invoke) {
    const mod = await import("@tauri-apps/api/event");
    const actualRunId = runId ?? randomRunId();
    let admitted = false;
    let abortRequested = abortSignal?.aborted === true;
    const cancelAfterAdmission = () => {
      if (!admitted) return;
      void cancelRun(actualRunId).catch(() => {
        // The completion event remains authoritative; the UI will surface any
        // durable cancellation failure through the normal run error path.
      });
    };
    const onAbort = () => {
      abortRequested = true;
      cancelAfterAdmission();
    };
    abortSignal?.addEventListener("abort", onAbort, { once: true });
    let unlistenEvent: (() => void) | null = null;
    let unlistenApproval: (() => void) | null = null;
    let unlistenCompletion: (() => void) | null = null;
    // Old-chain retirement (kernel refactor Phase F): the long-held
    // `run_chat` IPC is gone. This wrapper keeps the legacy promise shape —
    // resolve with the session id on completion — by starting a v2 run and
    // awaiting its `session://completed` signal.
    type CompletedPayload = {
      run_id: string;
      session_id?: string | null;
      status: string;
      error?: string | null;
    };
    let completionTimer: ReturnType<typeof setTimeout> | null = null;
    let completionSettled = false;
    let resolveCompletion!: (sessionId: string) => void;
    let rejectCompletion!: (reason: unknown) => void;
    const completion = new Promise<string>((resolve, reject) => {
      resolveCompletion = resolve;
      rejectCompletion = reject;
    });
    try {
      // All listeners must be registered before start_chat_v2. Tauri's listen
      // call is asynchronous; merely starting it before invoke does not create
      // a readiness barrier, so await each registration explicitly.
      unlistenEvent = await mod.listen<RunEventEnvelope<RuntimeEvent> | RuntimeEvent>(
        "chat://event",
        (e) => {
          const payload = unwrapRunPayload(e.payload, actualRunId);
          if (payload) onEvent(payload);
        },
      );
      unlistenApproval = await mod.listen<RunEventEnvelope<ApprovalRequest> | ApprovalRequest>(
        "chat://approval",
        (e) => {
          const payload = unwrapRunPayload(e.payload, actualRunId);
          if (payload) onApproval?.({ ...payload, run_id: actualRunId });
        },
      );
      unlistenCompletion = await mod.listen<CompletedPayload>("session://completed", (e) => {
        if (e.payload.run_id !== actualRunId || completionSettled) return;
        // Delay resolve to give trailing events (like run_cancelled with edited_files)
        // time to arrive before the finally block tears down the event listeners.
        completionTimer = setTimeout(() => {
          completionSettled = true;
          if (e.payload.status === "completed" && e.payload.session_id) {
            resolveCompletion(e.payload.session_id);
          } else {
            rejectCompletion(new RunCompletionError(e.payload));
          }
        }, 100);
      });
      const ack = await invoke<StartChatV2Ack>("start_chat_v2", {
        prompt,
        sessionId: sessionId ?? null,
        envMode: envMode ?? null,
        connectionId: connectionId ?? null,
        runId: actualRunId,
        preflightTools,
        preflightAbortMessage: preflightAbortMessage ?? null,
        initialPlanMode,
        confirmedPlanId,
        goalInput,
        attachments,
      });
      admitted = true;
      if (ack?.session_id) onSessionReady?.(ack.session_id);
      if (abortRequested || abortSignal?.aborted) cancelAfterAdmission();
      const nextSessionId = await completion;
      if (promptMayChangeSettings(prompt)) emitSettingsChanged({ reason: "slash_settings" });
      return nextSessionId;
    } finally {
      abortSignal?.removeEventListener("abort", onAbort);
      if (completionTimer !== null) clearTimeout(completionTimer);
      unlistenEvent?.();
      unlistenApproval?.();
      unlistenCompletion?.();
    }
  }
  return mockChatStream(prompt, onEvent);
}

/**
 * Resolve a pending tool approval (true = approved). `scope` widens the answer
 * beyond this call and must be one of `request.scopes`; omitting it approves the
 * single call.
 */
export async function resolveApproval(
  callId: string,
  approved: boolean,
  scope?: string
): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("resolve_approval", { callId, approved, scope });
  return true;
}

/**
 * Answer a pending `ask_user_question` set. Omitting `answers` declines, which
 * unblocks the run with the same "no answer" contract headless hosts get.
 */
export async function respondQuestion(
  sessionId: string,
  questionId: string,
  answers?: Record<string, string>
): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<boolean>("respond_question", {
      sessionId,
      questionId,
      answers: answers ?? null,
    });
  }
  return false;
}

/**
 * Subscribe to `ask_user_question` requests. Subscribed once for the app rather
 * than per run, so every run entry point (chat, remote assistant) can ask.
 * Resolves with an unsubscribe function.
 */
export async function listenQuestions(
  onRequest: (request: QuestionRequest) => void
): Promise<() => void> {
  const invoke = getInvoke();
  if (!invoke) return () => {};
  const mod = await import("@tauri-apps/api/event");
  return mod.listen<QuestionRequest>("chat://question", (event) => onRequest(event.payload));
}

/** Request a manual stop of an in-flight run for `sessionId`. */
export async function stopChat(sessionId: string): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("stop_chat", { sessionId });
  return false;
}

export type SessionGoal = {
  revision: string;
  objective: string;
  status: "active" | "paused" | "blocked" | "complete";
  elapsedMs: number;
  resumedAt: number | null;
  detail: string | null;
};

export type GoalRunInput =
  | { type: "start"; objective: string }
  | { type: "resume"; revision: string };

export type GoalControl =
  | { type: "edit"; revision: string; objective: string }
  | { type: "pause" | "clear"; revision: string };

export async function getSessionGoal(sessionId: string): Promise<SessionGoal | null> {
  const invoke = getInvoke();
  return invoke ? invoke<SessionGoal | null>("get_session_goal", { sessionId }) : null;
}

export async function controlSessionGoal(sessionId: string, control: GoalControl): Promise<SessionGoal | null> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("Goal controls require the desktop host");
  return invoke<SessionGoal | null>("control_session_goal", { sessionId, control });
}

/** Whether a session is currently in read-only Plan mode. */
export type PlanProposal = { id: string; markdown: string };

type PlanReviewState = { active: boolean; proposal: PlanProposal | null };

export async function getPlanReview(sessionId: string): Promise<PlanReviewState> {
  const invoke = getInvoke();
  return invoke ? invoke<PlanReviewState>("get_plan_review", { sessionId }) : { active: false, proposal: null };
}

export async function getPlanMode(sessionId: string): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("get_plan_mode", { sessionId });
  return false;
}

/** Set a session's read-only Plan mode state. */
export async function setPlanMode(sessionId: string, active: boolean): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("set_plan_mode", { sessionId, active });
  return active;
}

/** Get the current approval policy label. */
export async function getApprovalPolicy(): Promise<string> {
  const invoke = getInvoke();
  if (invoke) return invoke<string>("get_approval_policy");
  return "always_ask";
}

/** Set the approval policy ("always_ask" | "auto_review" | "full_access"). */
export async function setApprovalPolicy(policy: string): Promise<void> {
  const invoke = getInvoke();
  if (invoke) {
    await invoke("set_approval_policy", { policy });
    emitSettingsChanged({ reason: "sandbox" });
  }
}

/** Get the current sandbox mode label. */
export async function getSandboxMode(): Promise<SandboxMode> {
  const invoke = getInvoke();
  if (invoke) return invoke<SandboxMode>("get_sandbox_mode");
  return "workspace_write";
}

/** Set the sandbox mode ("read_only" | "workspace_write" | "full_access"). */
export async function setSandboxMode(mode: SandboxMode): Promise<SettingsView> {
  const invoke = getInvoke();
  if (invoke) {
    const view = await invoke<SettingsView>("set_sandbox_mode", { mode });
    emitSettingsChanged({ reason: "sandbox" });
    return view;
  }
  throw new Error("changing sandbox mode requires the desktop app");
}

// ---- tool-search lazy loading (tool-search spec) --------------------------

export type ToolSearchMode = "disabled" | "enabled" | "auto";

/** Get the current tool-search mode label. Default `disabled` outside Tauri. */
export async function getToolSearchMode(): Promise<ToolSearchMode> {
  const invoke = getInvoke();
  if (invoke) return invoke<ToolSearchMode>("get_tool_search_mode");
  return "disabled";
}

/** Set the tool-search mode. Returns the persisted label on success. */
export async function setToolSearchMode(
  mode: ToolSearchMode,
): Promise<ToolSearchMode> {
  const invoke = getInvoke();
  if (invoke) {
    const label = await invoke<ToolSearchMode>("set_tool_search_mode", { mode });
    emitSettingsChanged({ reason: "tool_search" });
    return label;
  }
  throw new Error("changing tool-search mode requires the desktop app");
}

/** The current Auto-mode threshold in characters. Falls back to the
 *  backend default (8000) when no override is persisted. */
export async function getToolSearchThreshold(): Promise<number> {
  const invoke = getInvoke();
  if (invoke) return invoke<number>("get_tool_search_threshold");
  return 8000;
}

/** Persist the Auto-mode threshold. Pass `null` to revert to the default. */
export async function setToolSearchThreshold(
  value: number | null,
): Promise<number> {
  const invoke = getInvoke();
  if (invoke) {
    const v = await invoke<number>("set_tool_search_threshold", {
      value: value === null || value === undefined ? null : Math.max(1, Math.floor(value)),
    });
    emitSettingsChanged({ reason: "tool_search" });
    return v;
  }
  throw new Error("changing tool-search threshold requires the desktop app");
}

// ---- web-search provider settings ----------------------------------------

export async function getWebSearchSettings(): Promise<WebSearchSettingsView> {
  const invoke = getInvoke();
  if (invoke) return invoke<WebSearchSettingsView>("get_web_search_settings");
  return {
    schema_version: 2,
    strategy: "fallback",
    engines: [
      { id: "deepseek", enabled: true, base_url: null },
      { id: "anysearch", enabled: false, base_url: "https://api.anysearch.com" },
      { id: "searxng", enabled: true, base_url: null },
      { id: "duckduckgo", enabled: true, base_url: null },
    ],
    ranking: { method: "system", profile: "balanced" },
    engine_statuses: [
      { id: "deepseek", state: "needs_configuration" },
      { id: "anysearch", state: "disabled" },
      { id: "searxng", state: "needs_configuration" },
      { id: "duckduckgo", state: "ready" },
    ],
  };
}

export async function setWebSearchSettings(
  settings: WebSearchSettings,
): Promise<WebSearchSettingsView> {
  const invoke = getInvoke();
  if (invoke) {
    // Read receipts include engine_statuses; Rust deliberately rejects view-only
    // fields. Project the writable contract here, including nested DTOs.
    const value = await invoke<WebSearchSettingsView>("set_web_search_settings", {
      settings: {
        schema_version: settings.schema_version,
        strategy: settings.strategy,
        engines: settings.engines.map(({ id, enabled, base_url }) => ({ id, enabled, base_url })),
        ranking: { method: settings.ranking.method, profile: settings.ranking.profile },
      },
    });
    emitSettingsChanged({ reason: "web_search" });
    return value;
  }
  throw new Error(desktopRequired(i18n.t("desktopHost.search")));
}

/** Inspect whether an AnySearch API key is configured. */
export async function getAnySearchApiKeyInfo(): Promise<AnySearchApiKeyInfo> {
  const invoke = getInvoke();
  if (invoke) return invoke<AnySearchApiKeyInfo>("get_anysearch_api_key");
  return { has_user_key: false };
}

/** Save the AnySearch API key to encrypted SQLite storage. */
export async function setAnySearchApiKey(key: string): Promise<void> {
  const invoke = getInvoke();
  if (invoke) await invoke("set_anysearch_api_key", { key });
}

/** Clear the AnySearch API key from encrypted SQLite storage. */
export async function clearAnySearchApiKey(): Promise<void> {
  const invoke = getInvoke();
  if (invoke) await invoke("clear_anysearch_api_key");
}

/** Run one configured engine through the host's normal web_search run path. */
export async function testWebSearchEngine(
  engine: WebSearchEngineId,
): Promise<WebSearchEngineTestResult> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<WebSearchEngineTestResult>("test_web_search_engine", { engine });
  }
  return {
    engine,
    run_id: "",
    session_id: "",
    ok: false,
    error: i18n.t("desktopHost.unavailable"),
    count: null,
  };
}

// ---- MCP servers (visual config) ------------------------------------------

export async function listMcpServers(): Promise<McpServer[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<McpServer[]>("list_mcp_servers");
  return mockMcpServers();
}

export async function saveMcpServer(server: McpServer): Promise<McpServer> {
  const invoke = getInvoke();
  if (invoke) return invoke<McpServer>("save_mcp_server", { server });
  return server;
}

export async function removeMcpServer(name: string): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("remove_mcp_server", { name });
  return true;
}

export async function setMcpServerEnabled(
  name: string,
  enabled: boolean
): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("set_mcp_server_enabled", { name, enabled });
  return true;
}

export async function testMcpServer(
  server: McpServer
): Promise<McpConnectionStatus> {
  const invoke = getInvoke();
  if (invoke) return invoke<McpConnectionStatus>("test_mcp_server", { server });
  return { name: server.name, status: "failed", error: "desktop app required", tools: [] };
}

export async function mcpConnectionStatus(refresh = false): Promise<McpConnectionStatus[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<McpConnectionStatus[]>("mcp_connection_status", { refresh });
  return mockMcpConnectionStatus();
}

/** Completion only: startup checks and explicit settings refreshes, no polling. */
export async function mcpStatusCheckedSubscribe(onChecked: () => void): Promise<() => void> {
  if (!isTauri()) return () => {};
  const { listen } = await import("@tauri-apps/api/event");
  return listen("deepagent:mcp-status-checked", onChecked);
}

export async function computerStatus(refresh = false): Promise<import("./types").ComputerControlStatus> {
  const invoke = getInvoke();
  if (invoke) return invoke(refresh ? "computer_refresh" : "computer_status");
  return { supported: false, plugin_enabled: false, policy_allowed: false, driver_verified: false,
    driver_version: "0.69.0", grant: null, browser_grant: null, stopped: false, active_runs: [], error: null };
}

export async function computerAuthorize(executable: string, control: boolean, origins?: string[], scope?: "all_applications" | "all_applications_foreground"): Promise<import("./types").ComputerControlStatus> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("desktop app required");
  return invoke("computer_authorize", { executable, control, origins: origins ?? null, scope: scope ?? null });
}

export async function computerRevoke(scope?: "browser" | "desktop"): Promise<import("./types").ComputerControlStatus> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("desktop app required");
  return invoke("computer_revoke", { scope: scope ?? null });
}

export async function computerSubscribe(onChange: () => void, onApproval: (request: import("./types").ApprovalRequest) => void): Promise<() => void> {
  if (!isTauri()) return () => {};
  const { listen } = await import("@tauri-apps/api/event");
  const changed = await listen("computer:changed", onChange);
  try {
    const approval = await listen<import("./types").ApprovalRequest>("computer:approval", event => onApproval(event.payload));
    return () => { changed(); approval(); };
  } catch (error) { changed(); throw error; }
}

// ---- permission rules (declarative allow/ask/deny) ------------------------

export async function getPermissionRules(): Promise<PermissionRules> {
  const invoke = getInvoke();
  if (invoke) return invoke<PermissionRules>("get_permission_rules");
  return { allow: [], ask: [], deny: [] };
}

export async function setPermissionRules(rules: PermissionRules): Promise<void> {
  const invoke = getInvoke();
  if (invoke) await invoke("set_permission_rules", { rules });
}

// ---- declarative external hooks (hooks.json) ------------------------------

/** Get the raw hooks.json source (empty string when unset). */
export async function getHooksJson(): Promise<string> {
  const invoke = getInvoke();
  if (invoke) return invoke<string>("get_hooks_json");
  return "";
}

/**
 * Set the hooks.json source. Rejects (throws) with a parse-error message when
 * the JSON is malformed, so the UI can surface validation feedback.
 */
export async function setHooksJson(hooksJson: string): Promise<void> {
  const invoke = getInvoke();
  if (invoke) await invoke("set_hooks_json", { hooksJson });
}

export type StartChatV2Ack = {
  run_id: string;
  session_id?: string | null;
};

/** Start a streamed v2 run and return as soon as the backend accepts it. */
export async function startChatV2(
  prompt: string,
  options: {
    sessionId?: string | null;
    runId?: string;
    envMode?: string | null;
    connectionId?: string | null;
    remoteTerminal?: RemoteTerminalBinding;
    attachments?: RunAttachment[];
    preflightTools?: PreflightToolCall[];
    preflightAbortMessage?: string | null;
    initialPlanMode?: boolean;
  } = {},
): Promise<StartChatV2Ack> {
  const invoke = getInvoke();
  const runId = options.runId ?? randomRunId();
  if (!invoke) return { run_id: runId, session_id: options.sessionId ?? null };
  return invoke<StartChatV2Ack>("start_chat_v2", {
    prompt,
    sessionId: options.sessionId ?? null,
    envMode: options.envMode ?? null,
    connectionId: options.connectionId ?? null,
    remoteTerminal: options.remoteTerminal ?? null,
    attachments: options.attachments ?? [],
    runId,
    preflightTools: options.preflightTools ?? [],
    preflightAbortMessage: options.preflightAbortMessage ?? null,
    initialPlanMode: options.initialPlanMode ?? false,
  });
}

export type CancelRunAck = { accepted: boolean; state: string };

/** Cancel by run id, including the pre-session-registration window. */
export async function cancelRun(runId: string): Promise<CancelRunAck> {
  const invoke = getInvoke();
  if (invoke) return invoke<CancelRunAck>("cancel_run", { runId });
  return { accepted: false, state: "not_found" };
}

export async function getSubagentConversation(sessionId: string, parentRunId: string, subagentId: string) {
  const invoke = getInvoke();
  if (!invoke) throw new Error("Subagent conversation requires the desktop runtime");
  return invoke<import("./types").SubagentConversation>("subagent_conversation", { sessionId, parentRunId, subagentId });
}

export type SubagentRunRecord = {
  id: string;
  parent_run_id: string;
  origin_parent_run_id: string;
  state: "running" | "succeeded" | "failed" | "cancelled" | string;
  agent_type: string;
  transcript_path?: string | null;
  worktree_path?: string | null;
  summary?: string | null;
  created_at: number;
  updated_at: number;
  finished_at?: number | null;
  resume_count: number;
};

export async function listSubagentRuns(parentRunId: string): Promise<SubagentRunRecord[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<SubagentRunRecord[]>("subagent_runs", { parentRunId });
  return [];
}

export async function cancelSubagent(subagentId: string): Promise<CancelRunAck> {
  const invoke = getInvoke();
  if (invoke) return invoke<CancelRunAck>("cancel_subagent", { subagentId });
  return { accepted: false, state: "not_found" };
}

export type HooksValidation = {
  valid: boolean;
  action_count: number;
  warnings: string[];
  errors: string[];
};

export type EffectiveHookAction = {
  action_type: string;
  command: string;
  prompt: string;
  model?: string | null;
  agent?: string | null;
  arguments: Record<string, unknown> | null;
  url: string;
  timeout?: number | null;
  shell: string;
  env_count: number;
};

export type EffectiveHookGroup = {
  source: "user" | "plugin" | "builtin" | string;
  event: string;
  matcher?: string | null;
  actions: EffectiveHookAction[];
};

export type EffectiveHooks = {
  user_hooks: EffectiveHookGroup[];
  project_hooks: EffectiveHookGroup[];
  plugin_hooks: EffectiveHookGroup[];
  builtin_hooks: EffectiveHookGroup[];
  project_hooks_path?: string | null;
  project_hooks_trusted: boolean;
  project_hooks_exists: boolean;
  errors: string[];
};

export type ProjectHooksState = {
  hooks_json: string;
  path: string;
  trusted: boolean;
  exists: boolean;
};

export type TestHookActionInput = {
  type?: string;
  command: string;
  timeout?: number | null;
  shell?: string | null;
  env?: Record<string, string>;
};

export type TestHookCommandRequest = {
  event: string;
  matcher?: string | null;
  action: TestHookActionInput;
  sample_payload?: Record<string, unknown> | null;
};

export type TestHookCommandResult = {
  exit_code: number;
  stdout: string;
  stderr: string;
  outcome: "continued" | "blocked" | "error" | string;
  duration_ms: number;
  stdin_json: string;
};

export async function validateHooksJson(hooksJson: string): Promise<HooksValidation> {
  const invoke = getInvoke();
  if (invoke) return invoke<HooksValidation>("validate_hooks_json", { hooksJson });
  try {
    const parsed = hooksJson.trim() ? JSON.parse(hooksJson) : { hooks: {} };
    const hooks: Record<string, unknown> =
      parsed?.hooks && typeof parsed.hooks === "object" ? parsed.hooks : {};
    const action_count = Object.values(hooks).reduce<number>((total, groups) => {
      if (!Array.isArray(groups)) return total;
      return (
        total +
        groups.reduce<number>((sum, group) => {
          const hooks = group && typeof group === "object" && "hooks" in group ? group.hooks : undefined;
          return sum + (Array.isArray(hooks) ? hooks.length : 0);
        }, 0)
      );
    }, 0);
    return { valid: true, action_count, warnings: [], errors: [] };
  } catch (error) {
    return { valid: false, action_count: 0, warnings: [], errors: [String(error)] };
  }
}

export async function listEffectiveHooks(): Promise<EffectiveHooks> {
  const invoke = getInvoke();
  if (invoke) return invoke<EffectiveHooks>("list_effective_hooks");
  return {
    user_hooks: [],
    project_hooks: [],
    plugin_hooks: [],
    builtin_hooks: [],
    project_hooks_path: null,
    project_hooks_trusted: false,
    project_hooks_exists: false,
    errors: [],
  };
}

export async function getProjectHooksState(
  projectPath?: string | null,
): Promise<ProjectHooksState> {
  const invoke = getInvoke();
  if (invoke) return invoke<ProjectHooksState>("get_project_hooks_state", { projectPath });
  return { hooks_json: "", path: ".deepagent/hooks.json", trusted: false, exists: false };
}

export async function setProjectHooksJson(
  hooksJson: string,
  projectPath?: string | null,
): Promise<ProjectHooksState> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<ProjectHooksState>("set_project_hooks_json", { hooksJson, projectPath });
  }
  return {
    hooks_json: hooksJson,
    path: ".deepagent/hooks.json",
    trusted: false,
    exists: hooksJson.trim().length > 0,
  };
}

export async function setProjectHooksTrusted(
  trusted: boolean,
  projectPath?: string | null,
): Promise<ProjectHooksState> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<ProjectHooksState>("set_project_hooks_trusted", { trusted, projectPath });
  }
  return { hooks_json: "", path: ".deepagent/hooks.json", trusted, exists: false };
}

export async function testHookCommand(
  request: TestHookCommandRequest,
): Promise<TestHookCommandResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<TestHookCommandResult>("test_hook_command", { request });
  return {
    exit_code: 0,
    stdout: "",
    stderr: "",
    outcome: "continued",
    duration_ms: 0,
    stdin_json: JSON.stringify({
      session_id: "test",
      hook_event_name: request.event,
    }),
  };
}

// ---- workspace (active project) -------------------------------------------

/** The active project folder (name + absolute path). */
export async function getWorkspaceInfo(): Promise<WorkspaceInfo> {
  const invoke = getInvoke();
  if (invoke) return invoke<WorkspaceInfo>("workspace_info");
  return { name: "Looker-v2", path: "Looker-v2" };
}

// ---- projects (sidebar: folders → sessions) -------------------------------

/** List all opened projects with session counts. */
export async function listProjects(): Promise<Project[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<Project[]>("list_projects");
  return [];
}

export async function listProjectEnvironments(): Promise<EnvironmentSummary[]> {
  return desktopInvoke()<EnvironmentSummary[]>("list_project_environments");
}

export async function getProjectEnvironment(path: string): Promise<EnvironmentSnapshot> {
  return desktopInvoke()<EnvironmentSnapshot>("get_project_environment", { path });
}

export async function saveProjectEnvironment(path: string, expectedRevision: number, value: ProjectEnvironment) {
  return desktopInvoke()<EnvironmentSnapshot>("save_project_environment", { path, expectedRevision, value });
}

/** The active project path, or null. */
export async function getActiveProject(): Promise<string | null> {
  const invoke = getInvoke();
  if (invoke) return invoke<string | null>("active_project");
  return null;
}

/** Open (add) a project folder; it becomes active. */
export async function addProject(path: string): Promise<Project> {
  const invoke = getInvoke();
  if (invoke) return invoke<Project>("add_project", { path });
  return {
    name: path.split(/[\\/]/).pop() || path,
    path,
    pinned: false,
    session_count: 0,
    updated_at: Date.now(),
  };
}

/** Set the active project. */
export async function setActiveProject(path: string | null): Promise<void> {
  const invoke = getInvoke();
  if (invoke) await invoke("set_active_project", { path });
}

/** Close (remove) a project from the sidebar. */
export async function removeProject(path: string): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("remove_project", { path });
  return true;
}

export async function setProjectPinned(path: string, pinned: boolean): Promise<Project> {
  const invoke = getInvoke();
  if (invoke) return invoke<Project>("set_project_pinned", { path, pinned });
  return {
    name: path.split(/[\\/]/).pop() || path,
    path,
    pinned,
    session_count: 0,
    updated_at: Date.now(),
  };
}

/// Re-bind a project to another folder on disk; its sessions follow it.
export async function setProjectFolder(path: string, newPath: string): Promise<Project> {
  const invoke = getInvoke();
  if (invoke) return invoke<Project>("set_project_folder", { path, newPath });
  return {
    name: newPath.split(/[\\/]/).pop() || newPath,
    path: newPath,
    pinned: false,
    session_count: 0,
    updated_at: Date.now(),
  };
}

export async function renameProject(path: string, name: string): Promise<Project> {
  const invoke = getInvoke();
  if (invoke) return invoke<Project>("rename_project", { path, name });
  return {
    name,
    path,
    pinned: false,
    session_count: 0,
    updated_at: Date.now(),
  };
}

export async function openProjectInFileManager(path: string): Promise<void> {
  const invoke = getInvoke();
  if (invoke) await invoke("open_project_in_file_manager", { path });
}

// ---- git (read-only project/worktree state) -------------------------------

export async function gitProjectStatus(path: string): Promise<GitProjectStatus> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitProjectStatus>("git_project_status", { path });
  return mockGitProjectStatus(path);
}

export async function gitProjectsStatus(paths?: string[]): Promise<GitProjectStatus[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitProjectStatus[]>("git_projects_status", { paths: paths ?? null });
  return (paths ?? []).map(mockGitProjectStatus);
}

export async function gitBranchList(path: string): Promise<GitBranch[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitBranch[]>("git_branch_list", { path });
  return path
    ? [mockGitBranch("main", true), mockGitBranch("feature/git-workbench", false)]
    : [];
}

export async function gitCheckoutBranch(path: string, branch: string): Promise<GitOperationResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitOperationResult>("git_checkout_branch", { path, branch });
  return { ok: true, command: `git switch ${branch}`, stdout: "mock checkout", stderr: "" };
}

export async function gitCreateBranch(
  path: string,
  name: string,
  startPoint?: string | null
): Promise<GitOperationResult> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<GitOperationResult>("git_create_branch", {
      path,
      name,
      startPoint: startPoint ?? null,
    });
  }
  return {
    ok: true,
    command: `git switch -c ${name}${startPoint ? ` ${startPoint}` : ""}`,
    stdout: "mock create branch",
    stderr: "",
  };
}

export async function openSessionInNewWindow(sessionId: string): Promise<void> {
  return openWorkspaceWindow(sessionDeepLink(sessionId));
}

export function automationLink(id: string): string {
  return window.location.origin + window.location.pathname + "#automation=" + encodeURIComponent(id);
}

export function openAutomationWindow(id: string): Promise<void> {
  return openWorkspaceWindow(automationLink(id));
}

export function openDraftWindow(compact = false): Promise<void> {
  return openWorkspaceWindow(window.location.origin + window.location.pathname, compact);
}

type LogicalWindowBounds = {
  width: number;
  height: number;
  minWidth: number;
  minHeight: number;
};

/**
 * Tauri window sizes are logical CSS pixels. Keep the requested design size on
 * a normal display, but fit it to the current display's available logical
 * area when Windows scaling or a smaller resolution leaves less room.
 */
function fitWindowToDisplay(bounds: LogicalWindowBounds): LogicalWindowBounds {
  const displayWidth = Number(window.screen?.availWidth);
  const displayHeight = Number(window.screen?.availHeight);
  if (!Number.isFinite(displayWidth) || !Number.isFinite(displayHeight) || displayWidth <= 0 || displayHeight <= 0) {
    return bounds;
  }

  const horizontalMargin = Math.max(32, Math.round(displayWidth * 0.02));
  const verticalMargin = Math.max(48, Math.round(displayHeight * 0.08));
  const maxWidth = Math.max(1, displayWidth - horizontalMargin);
  const maxHeight = Math.max(1, displayHeight - verticalMargin);
  const minWidth = Math.min(bounds.minWidth, maxWidth);
  const minHeight = Math.min(bounds.minHeight, maxHeight);
  return {
    width: Math.max(minWidth, Math.min(bounds.width, maxWidth)),
    height: Math.max(minHeight, Math.min(bounds.height, maxHeight)),
    minWidth,
    minHeight,
  };
}

async function openWorkspaceWindow(url: string, compact = false): Promise<void> {
  if (typeof window !== "undefined" && (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__) {
    const { WebviewWindow } = await import("@tauri-apps/api/webviewWindow");
    const label = `session-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
    const bounds = fitWindowToDisplay(compact
      ? { width: 680, height: 540, minWidth: 560, minHeight: 420 }
      : { width: 1280, height: 860, minWidth: 900, minHeight: 600 });
    const webview = new WebviewWindow(label, {
      url,
      title: "DeepAgent Studio",
      ...bounds,
      center: true,
      focus: true,
    });
    await new Promise<void>((resolve, reject) => {
      webview.once("tauri://created", () => resolve());
      webview.once("tauri://error", (event) => reject(new Error(String(event.payload))));
    });
    return;
  }
  window.open(url, "_blank", "noopener,noreferrer");
}

export async function openExternalUrl(url: string): Promise<void> {
  if (typeof window !== "undefined" && (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__) {
    const { openUrl } = await import("@tauri-apps/plugin-opener");
    await openUrl(url);
    return;
  }
  window.open(url, "_blank", "noopener,noreferrer");
}

export async function openStudioCanvasWindow(): Promise<void> {
  const url = `${window.location.origin}${window.location.pathname}${window.location.search}#window=canvas`;
  if (typeof window !== "undefined" && (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__) {
    const { WebviewWindow } = await import("@tauri-apps/api/webviewWindow");
    const label = "studio-canvas";
    const existing = await WebviewWindow.getByLabel(label);
    if (existing) {
      await existing.unminimize().catch(() => {});
      await existing.show().catch(() => {});
      await existing.setFocus();
      return;
    }

    const bounds = fitWindowToDisplay({ width: 1280, height: 820, minWidth: 840, minHeight: 560 });
    const webview = new WebviewWindow(label, {
      url,
      title: `DeepAgent Studio · ${i18n.t("chatView.tools.canvas")}`,
      ...bounds,
      center: true,
      decorations: true,
      shadow: true,
      focus: true,
    });
    await new Promise<void>((resolve, reject) => {
      webview.once("tauri://created", () => resolve());
      webview.once("tauri://error", (event) => reject(new Error(String(event.payload))));
    });
    return;
  }
  window.open(url, "_blank", "noopener,noreferrer");
}

// Only the window that opened the debugger should forward its project changes.
// undefined means it hasn't opened one, null is an explicit "no project".
let mobileDebugProjectPath: string | null | undefined;

export async function syncMobileDebugProject(projectPath: string | null): Promise<void> {
  if (mobileDebugProjectPath === undefined || mobileDebugProjectPath === projectPath) return;
  mobileDebugProjectPath = projectPath;
  const { emitTo } = await import("@tauri-apps/api/event");
  if (mobileDebugProjectPath === projectPath) {
    await emitTo("mobile-debug", "mobile-debug:project", projectPath);
  }
}

export async function openMobileDebugWindow(snapshot?: MobileDebugSnapshot): Promise<void> {
  const url = `${window.location.origin}${window.location.pathname}${window.location.search}#window=mobile-debug`;
  if (typeof window !== "undefined" && (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__) {
    mobileDebugProjectPath = snapshot?.projectPath ?? null;
    const { WebviewWindow } = await import("@tauri-apps/api/webviewWindow");
    const label = "mobile-debug";
    // Project selection can change while the debug WebView is starting up.
    const currentSnapshot = () => ({ ...snapshot, projectPath: mobileDebugProjectPath });
    const existing = await WebviewWindow.getByLabel(label);
    if (existing) {
      await existing.unminimize().catch(() => {});
      await existing.show().catch(() => {});
      await existing.setFocus();
      if (snapshot) {
        const { emitTo } = await import("@tauri-apps/api/event");
        await emitTo(label, "mobile-debug:snapshot", currentSnapshot());
      }
      return;
    }

    // A created WebView may still be loading React. Wait for its snapshot listener.
    const { listen, emitTo } = await import("@tauri-apps/api/event");
    let markReady!: () => void;
    const ready = new Promise<void>(resolve => { markReady = resolve; });
    const stop = await listen("mobile-debug:ready", markReady);
    let timer: number | undefined;
    try {
      const bounds = fitWindowToDisplay({ width: 1120, height: 760, minWidth: 820, minHeight: 560 });
      const webview = new WebviewWindow(label, {
        url,
        title: `DeepAgent Studio · ${i18n.t("chatView.tools.mobile_preview")}`,
        ...bounds,
        center: true,
        decorations: true,
        shadow: true,
        focus: true,
      });
      await new Promise<void>((resolve, reject) => {
        webview.once("tauri://created", () => resolve());
        webview.once("tauri://error", (event) => reject(new Error(String(event.payload))));
      });
      await webview.once("tauri://destroyed", () => { mobileDebugProjectPath = undefined; });
      if (snapshot) {
        await Promise.race([ready, new Promise<never>((_, reject) => {
          timer = window.setTimeout(() => reject(new Error(i18n.t("desktopHost.mobileTimeout"))), 15000);
        })]);
        await emitTo(label, "mobile-debug:snapshot", currentSnapshot());
      }
    } finally {
      window.clearTimeout(timer);
      stop();
    }
    return;
  }
  window.open(url, "_blank", "noopener,noreferrer");
}

export async function gitChanges(path: string): Promise<GitChanges> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitChanges>("git_changes", { path });
  return {
    project_path: path,
    repo_root: path || null,
    is_repo: !!path,
    files: [],
    additions: 0,
    deletions: 0,
  };
}

export async function gitDiff(
  path: string,
  filePath: string,
  staged: boolean = false,
  wholeWorktree: boolean = false,
): Promise<GitDiff> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitDiff>("git_diff", { path, filePath, staged, wholeWorktree });
  return {
    project_path: path,
    repo_root: path || null,
    file_path: filePath,
    staged,
    is_repo: !!path,
    text: "",
    truncated: false,
  };
}

export async function workspaceChangeTurns(sessionId: string): Promise<WorkspaceChangeTurn[]> {
  const invoke = getInvoke();
  if (!invoke) return [];
  const turns = await invoke<WorkspaceChangeTurn[]>("workspace_change_turns", { sessionId });
  if (!Array.isArray(turns) || turns.some(t => t.version !== 1)) throw new Error(i18n.t("desktopHost.historyVersion"));
  return turns;
}

export async function workspaceChangeDiff(sessionId: string, checkpointId: string, filePath: string): Promise<WorkspaceChangeDiff> {
  const invoke = getInvoke();
  if (!invoke) return { version: 1, text: "", truncated: false, unavailable_reason: i18n.t("desktopHost.noDiff") };
  const diff = await invoke<WorkspaceChangeDiff>("workspace_change_diff", { sessionId, checkpointId, filePath });
  if (diff.version !== 1) throw new Error(i18n.t("desktopHost.diffVersion"));
  return diff;
}

export async function workspaceChangeUndo(sessionId: string, runId: string): Promise<WorkspaceChangeTurn> {
  const invoke = getInvoke();
  if (!invoke) throw new Error(desktopRequired(i18n.t("desktopHost.undo")));
  const turn = await invoke<WorkspaceChangeTurn>("workspace_change_undo", { sessionId, runId });
  if (turn.version !== 1 || turn.run_id !== runId || !turn.undone) throw new Error(i18n.t("desktopHost.invalidUndo"));
  return turn;
}

export async function gitLog(path: string, limit: number = 200): Promise<GitLogEntry[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitLogEntry[]>("git_log", { path, limit });
  return [
    {
      hash: "mock001",
      full_hash: "mock001",
      parents: [],
      author_name: "DeepAgent",
      author_email: "preview@example.test",
      date: new Date().toISOString(),
      refs: ["HEAD -> main"],
      subject: "Browser preview commit",
      files: [],
    },
  ];
}

export async function gitCommitDiff(
  path: string,
  commit: string,
  filePath: string
): Promise<GitDiff> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitDiff>("git_commit_diff", { path, commit, filePath });
  return {
    project_path: path,
    repo_root: path || null,
    file_path: filePath,
    staged: false,
    is_repo: !!path,
    text: "",
    truncated: false,
  };
}

export async function gitStage(path: string, files: string[]): Promise<GitOperationResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitOperationResult>("git_stage", { path, files });
  return { ok: true, command: "git add", stdout: "", stderr: "" };
}

export async function gitUnstage(path: string, files: string[]): Promise<GitOperationResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitOperationResult>("git_unstage", { path, files });
  return { ok: true, command: "git restore --staged", stdout: "", stderr: "" };
}

export async function gitApplyHunk(
  path: string,
  filePath: string,
  patch: string,
  staged: boolean
): Promise<GitOperationResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitOperationResult>("git_apply_hunk", { path, filePath, patch, staged });
  return {
    ok: true,
    command: staged ? "git apply --cached --reverse" : "git apply --cached",
    stdout: "mock hunk apply",
    stderr: "",
  };
}

export async function gitCommit(path: string, message: string, files?: string[]): Promise<GitOperationResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitOperationResult>("git_commit", { path, message, files: files?.length ? files : null });
  return { ok: true, command: "git commit", stdout: "mock commit", stderr: "" };
}

export async function gitCommitMessageDraft(path: string, instructions?: string): Promise<GitCommitMessageDraft> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitCommitMessageDraft>("git_commit_message_draft", { path, instructions: instructions?.trim() || null });
  if (instructions?.trim()) throw new Error(desktopRequired(i18n.t("desktopHost.draft")));
  return mockGitCommitMessageDraft(path);
}

export async function gitPushPreview(path: string): Promise<GitPushPreview> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitPushPreview>("git_push_preview", { path });
  return mockGitPushPreview(path);
}

export async function gitPushRiskScan(path: string): Promise<GitPushRiskScan> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitPushRiskScan>("git_push_risk_scan", { path });
  return mockGitPushRiskScan(path);
}

export async function gitPush(
  path: string,
  remote?: string | null,
  branch?: string | null
): Promise<GitOperationResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitOperationResult>("git_push", { path, remote: remote ?? null, branch: branch ?? null });
  return { ok: true, command: "git push origin HEAD:main", stdout: "mock push", stderr: "" };
}

export async function gitFetch(path: string, all: boolean = false): Promise<GitOperationResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitOperationResult>("git_fetch", { path, all });
  return { ok: true, command: all ? "git fetch --all --prune" : "git fetch --prune", stdout: "mock fetch", stderr: "" };
}

export async function gitPullUpdate(path: string): Promise<GitOperationResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitOperationResult>("git_pull_update", { path });
  return { ok: true, command: "git pull --ff-only", stdout: "mock update", stderr: "" };
}

export async function gitWorktrees(path: string): Promise<GitWorktree[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitWorktree[]>("git_worktrees", { path });
  return [];
}

export interface GitEndpointSettings {
  direction: "fetch" | "push"; endpoint: string; configured: boolean;
  kind: "https" | "ssh_key" | "ssh_agent"; username: string;
  private_key: string | null; fingerprint: string | null;
}
export interface GitConnectionSettings {
  path: string; name: string; email: string;
  remotes: { name: string; endpoints: GitEndpointSettings[] }[];
}
export interface GitCredentialUpdate {
  remote: string; direction: "fetch" | "push"; kind: GitEndpointSettings["kind"];
  username: string; private_key?: string | null; fingerprint?: string | null; secret?: string | null;
}
export async function gitConnectionSettings(path: string): Promise<GitConnectionSettings> {
  const invoke = getInvoke();
  if (!invoke) return { path, name: "", email: "", remotes: [] };
  return invoke("git_connection_settings", { path });
}
export async function gitInitializeRepository(path: string): Promise<void> {
  const invoke = getInvoke(); if (!invoke) throw new Error(desktopRequired(i18n.t("desktopHost.initRepo")));
  return invoke("git_initialize_repository", { path });
}
export async function gitIdentitySave(path: string, name: string, email: string): Promise<void> {
  const invoke = getInvoke(); if (!invoke) throw new Error(desktopRequired(i18n.t("gitConnection.saveIdentity")));
  return invoke("git_identity_save", { path, name, email });
}
export async function gitCredentialSave(path: string, request: GitCredentialUpdate): Promise<void> {
  const invoke = getInvoke(); if (!invoke) throw new Error(desktopRequired(i18n.t("desktopHost.saveCredential")));
  return invoke("git_credential_save", { path, request });
}
export async function gitCredentialRemove(path: string, remote: string, direction: string): Promise<void> {
  const invoke = getInvoke(); if (!invoke) throw new Error(desktopRequired(i18n.t("desktopHost.credentials")));
  return invoke("git_credential_remove", { path, remote, direction });
}
export async function gitSshHostInspect(path: string, remote: string, direction: string): Promise<{ fingerprint: string }> {
  const invoke = getInvoke(); if (!invoke) throw new Error(desktopRequired(i18n.t("desktopHost.ssh")));
  return invoke("git_ssh_host_inspect", { path, remote, direction });
}

export interface GitIntegrationEntry {
  id: string; origin_run: string; inputs: string[]; state: string; error: string | null;
  candidate: { name: string; path: string; branch: string; baseline: string; revision: string; inputs: string[] } | null;
  attempts: string[];
  frozen?: { id: string; branch: string; baseline: string; inputs: string[] } | null;
  verification_required?: boolean;
  verification?: { run_id?: string | null; revision: string; baseline: string; plan_digest: string; status: string; checks: { name: string; passed: boolean }[] } | null;
  cleanup_state?: string;
  history_sequence?: number;
  history?: { sequence: number; at: number; phase: string; revision: string | null }[];
}
export interface GitRecoveryStatus {
  checkout: { branch: string; previous: string; target: string } | null;
  worktrees: { name: string; path: string; revision: string; managed: boolean; locked: boolean }[];
  outputs: { name: string; revision: string; source_present: boolean; integrated: boolean }[];
  truncated: boolean;
}
export async function gitIntegrationList(path: string): Promise<GitIntegrationEntry[]> {
  const invoke = getInvoke(); return invoke ? invoke("git_integration_list", { path }) : [];
}
export async function gitIntegrationAction(path: string, id: string, action: string, reviewedRevision?: string): Promise<void> {
  const invoke = getInvoke(); if (!invoke) throw new Error(desktopRequired(i18n.t("desktopHost.queue")));
  return invoke("git_integration_action", { path, id, action, reviewedRevision: reviewedRevision ?? null });
}
export async function gitIntegrationValidate(path: string, id: string, reviewedRevision: string, runId: string, onApproval: (request: ApprovalRequest) => void): Promise<GitIntegrationEntry> {
  const invoke = getInvoke(); if (!invoke) throw new Error(desktopRequired(i18n.t("gitIntegration.validateCandidate")));
  const { listen } = await import("@tauri-apps/api/event");
  const unlisten = await listen<RunEventEnvelope<ApprovalRequest>>("chat://approval", event => {
    if (event.payload.run_id === runId) onApproval({ ...event.payload.payload, run_id: runId });
  });
  try { return await invoke("git_integration_validate", { path, id, reviewedRevision, runId }); }
  finally { unlisten(); }
}
export async function gitRecoveryStatus(path: string): Promise<GitRecoveryStatus> {
  const invoke = getInvoke(); return invoke ? invoke("git_recovery_status", { path }) : { checkout: null, worktrees: [], outputs: [], truncated: false };
}
export async function gitRecoveryApply(path: string, action: string, name?: string, revision?: string): Promise<void> {
  const invoke = getInvoke(); if (!invoke) throw new Error(desktopRequired(i18n.t("desktopHost.recover")));
  return invoke("git_recovery_apply", { path, action, name: name ?? null, revision: revision ?? null });
}

/** §6.2 trust: current trust status for a project path. */
export async function projectTrustStatus(path: string): Promise<ProjectTrust> {
  const invoke = getInvoke();
  if (invoke) return invoke<ProjectTrust>("project_trust_status", { path });
  return { project: path, trusted: true, enforced: false };
}

/** §6.2 trust: grant or revoke trust for a project path; returns the new status. */
export async function setProjectTrust(
  path: string,
  trusted: boolean,
): Promise<ProjectTrust> {
  const invoke = getInvoke();
  if (invoke) return invoke<ProjectTrust>("set_project_trust", { path, trusted });
  return { project: path, trusted, enforced: false };
}

/** §6.2 trust: list all explicitly-trusted project roots (for the revoke UI). */
export async function listTrustedProjects(): Promise<string[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<string[]>("list_trusted_projects");
  return [];
}

export async function gitCompareRefs(
  path: string,
  baseRef: string,
  targetRef: string
): Promise<GitRefCompare> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitRefCompare>("git_compare_refs", { path, baseRef, targetRef });
  return mockGitRefCompare(path, baseRef, targetRef);
}

export async function gitRefDiff(
  path: string,
  baseRef: string,
  targetRef: string,
  filePath?: string | null
): Promise<GitDiff> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<GitDiff>("git_ref_diff", {
      path,
      baseRef,
      targetRef,
      filePath: filePath ?? null,
    });
  }
  return {
    project_path: path,
    repo_root: path || null,
    file_path: filePath ?? "",
    staged: false,
    is_repo: !!path,
    text: `diff --git a/${filePath ?? "mock.txt"} b/${filePath ?? "mock.txt"}\n+mock ref diff\n`,
    truncated: false,
  };
}

export async function gitBatchCommitPreview(targets: string[]): Promise<GitBatchCommitPreviewItem[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitBatchCommitPreviewItem[]>("git_batch_commit_preview", { targets });
  return targets.map((projectPath) => ({
    project_path: projectPath,
    repo_root: projectPath || null,
    is_repo: !!projectPath,
    current_branch: "main",
    files_changed: 1,
    staged_files: 1,
    additions: 4,
    deletions: 1,
    ahead: 0,
    behind: 0,
    blocked_reason: projectPath ? null : "not a git repository",
  }));
}

export async function gitBatchCommit(
  targets: GitBatchCommitTarget[],
  message: string,
  stageAll: boolean
): Promise<GitBatchProjectResult[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitBatchProjectResult[]>("git_batch_commit", { targets, message, stageAll });
  return mockGitBatchResults(targets.map((target) => target.project_path), "Committed", true, false);
}

export async function gitBatchPush(targets: string[]): Promise<GitBatchProjectResult[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<GitBatchProjectResult[]>("git_batch_push", { targets });
  return mockGitBatchResults(targets, "Pushed", false, true);
}

export async function gitBatchCommitAndPush(
  targets: GitBatchCommitTarget[],
  message: string,
  stageAll: boolean
): Promise<GitBatchProjectResult[]> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<GitBatchProjectResult[]>("git_batch_commit_and_push", { targets, message, stageAll });
  }
  return mockGitBatchResults(targets.map((target) => target.project_path), "Committed and pushed", true, true);
}

// ---- project map ----------------------------------------------------------

export async function projectMapStatus(projectPath?: string | null): Promise<ProjectMapStatus> {
  const invoke = getInvoke();
  if (invoke) return invoke<ProjectMapStatus>("project_map_status", { projectPath: projectPath ?? null });
  return mockProjectMapOverview().status;
}

export async function projectMapOverview(projectPath?: string | null): Promise<ProjectMapOverview> {
  const invoke = getInvoke();
  if (invoke) return invoke<ProjectMapOverview>("project_map_overview", { projectPath: projectPath ?? null });
  return mockProjectMapOverview();
}

export async function projectMapSearch(
  query: string,
  limit?: number,
  projectPath?: string | null
): Promise<ProjectMapHit[]> {
  const invoke = getInvoke();
  if (invoke)
    return invoke<ProjectMapHit[]>("project_map_search", {
      projectPath: projectPath ?? null,
      query,
      limit: limit ?? null,
    });
  const q = query.trim().toLowerCase();
  return mockProjectMapHits().filter((h) =>
    !q || `${h.name} ${h.file_path ?? ""} ${h.summary}`.toLowerCase().includes(q)
  ).slice(0, limit ?? 20);
}

export async function projectMapNode(
  nodeId: string,
  projectPath?: string | null
): Promise<ProjectMapNode | null> {
  const invoke = getInvoke();
  if (invoke)
    return invoke<ProjectMapNode | null>("project_map_node", {
      projectPath: projectPath ?? null,
      nodeId,
    });
  const hit = mockProjectMapHits().find((h) => h.node_id === nodeId);
  return hit
    ? {
        id: hit.node_id,
        node_type: hit.node_type,
        name: hit.name,
        file_path: hit.file_path,
        line_range: null,
        summary: hit.summary,
        tags: ["mock"],
        complexity: hit.complexity,
        language_notes: null,
      }
    : null;
}

export async function projectMapNeighbors(
  nodeId: string,
  projectPath?: string | null
): Promise<ProjectMapNeighbors> {
  const invoke = getInvoke();
  if (invoke)
    return invoke<ProjectMapNeighbors>("project_map_neighbors", {
      projectPath: projectPath ?? null,
      nodeId,
    });
  const node = await projectMapNode(nodeId, projectPath);
  const hits = mockProjectMapHits().filter((h) => h.node_id !== nodeId);
  return {
    node,
    imports: hits.slice(0, 2).map((node) => ({ edge_type: "imports", direction: "out", node })),
    imported_by: hits.slice(2, 4).map((node) => ({ edge_type: "imports", direction: "in", node })),
    calls: [],
    called_by: [],
    related: [],
  };
}

export async function projectMapGraph(
  limit?: number,
  projectPath?: string | null
): Promise<ProjectMapGraph> {
  const invoke = getInvoke();
  if (invoke)
    return invoke<ProjectMapGraph>("project_map_graph", {
      projectPath: projectPath ?? null,
      limit: limit ?? null,
    });
  const nodes = mockProjectMapHits();
  return {
    nodes,
    edges: nodes.slice(1).map((node, index) => ({
      source: nodes[0].node_id,
      target: node.node_id,
      edge_type: index % 2 === 0 ? "imports" : "contains",
      weight: 0.7,
    })),
  };
}

export async function projectMapImpact(
  target: string,
  projectPath?: string | null
): Promise<ProjectMapImpact> {
  const invoke = getInvoke();
  if (invoke)
    return invoke<ProjectMapImpact>("project_map_impact", {
      projectPath: projectPath ?? null,
      target,
    });
  return {
    target: await projectMapNode(target, projectPath),
    direct: mockProjectMapHits().slice(0, 3),
    indirect: mockProjectMapHits().slice(3, 6),
  };
}

export async function projectMapRefreshDeep(projectPath?: string | null): Promise<ProjectMapRefresh> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<ProjectMapRefresh>("project_map_refresh_deep", {
      projectPath: projectPath ?? null,
    });
  }
  const overview = mockProjectMapOverview();
  return {
    ok: true,
    graph_path: ".understand-anything/knowledge-graph.json",
    files: overview.status.files,
    nodes: overview.status.nodes,
    edges: overview.status.edges,
    duration_ms: 420,
    truncated: false,
    message: i18n.t("projectMap.deepGenerated"),
    status: { ...overview.status, source: "understand-anything" },
  };
}

export async function archiveProjectConversations(
  projectPath: string
): Promise<ArchiveProjectResult> {
  const invoke = getInvoke();
  if (invoke) {
    const result = await invoke<ArchiveProjectResult>("archive_project_conversations", {
      projectPath,
    });
    emitArchiveChanged();
    return result;
  }
  emitArchiveChanged();
  return {
    project_path: projectPath,
    project_name: projectPath.split(/[\\/]/).pop() || projectPath,
    archived_count: 0,
  };
}

export async function archiveConversation(sessionId: string): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) {
    const result = await invoke<boolean>("archive_conversation", { sessionId });
    emitArchiveChanged();
    return result;
  }
  emitArchiveChanged();
  return true;
}

export async function archiveAllConversations(): Promise<number> {
  const invoke = getInvoke();
  if (invoke) {
    const result = await invoke<number>("archive_all_conversations");
    emitArchiveChanged();
    return result;
  }
  emitArchiveChanged();
  return 0;
}

export async function listArchivedConversations(): Promise<ArchivedConversation[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<ArchivedConversation[]>("list_archived_conversations");
  return [];
}

export async function unarchiveConversation(sessionId: string): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) {
    const result = await invoke<boolean>("unarchive_conversation", { sessionId });
    if (result) emitArchiveChanged();
    return result;
  }
  emitArchiveChanged();
  return true;
}

export async function deleteArchivedConversation(sessionId: string): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) {
    const result = await invoke<boolean>("delete_archived_conversation", { sessionId });
    if (result) emitArchiveChanged();
    return result;
  }
  emitArchiveChanged();
  return true;
}

export async function deleteAllArchivedConversations(): Promise<number> {
  const invoke = getInvoke();
  if (invoke) {
    const result = await invoke<number>("delete_all_archived_conversations");
    if (result > 0) emitArchiveChanged();
    return result;
  }
  emitArchiveChanged();
  return 0;
}

// ---- terminal (run commands in the active project) ------------------------

/** Result of a one-shot terminal command (mirrors TerminalResultDto). */
export interface TerminalResult {
  command: string;
  cwd: string;
  exit_code: number | null;
  stdout: string;
  stderr: string;
  blocked: boolean;
}

/** Run a shell command in the active project directory. */
export async function runTerminal(command: string): Promise<TerminalResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<TerminalResult>("run_terminal", { command });
  return {
    command,
    cwd: "",
    exit_code: null,
    stdout: "",
    stderr: "terminal requires the desktop app",
    blocked: false,
  };
}

/** The current working directory for the terminal (active project root). */
export async function terminalCwd(): Promise<string> {
  const invoke = getInvoke();
  if (invoke) return invoke<string>("terminal_cwd");
  return "";
}

export interface LocalPtyHandle {
  pty_id: string;
  cols: number;
  rows: number;
}

export interface PtyReadChunk {
  cursor: number;
  data: number[];
  truncated: boolean;
}

export type TerminalTarget = { kind: "local" } | { kind: "ssh"; connectionId: string };

export type TerminalInputHolder = "runtime" | "user" | "remote_viewer";

export interface TerminalSession {
  sessionId: string;
  runId: string;
  backend: string;
  cols: number;
  rows: number;
  connectionGeneration?: number;
}

export interface TerminalInputLease {
  leaseId: string;
  sessionId: string;
  runId: string;
  holder: TerminalInputHolder;
  epoch: number;
}

/** Transient run binding. Lease tokens never enter model context or history. */
export interface RemoteTerminalBinding {
  version: 2;
  session: TerminalSession;
  lease: TerminalInputLease;
  bracketedPaste: boolean;
  context: string;
}

export async function terminalSessionWatchLease(
  session: TerminalSession,
  onLease: (lease: TerminalInputLease) => void,
): Promise<() => void> {
  if (!getInvoke()) return () => {};
  const { listen } = await import("@tauri-apps/api/event");
  return listen<TerminalInputLease>("terminal://lease", event => {
    if (event.payload.sessionId === session.sessionId) onLease(event.payload);
  });
}

export interface TerminalReadChunk {
  cursor: number;
  data: number[];
  truncated: boolean;
  eof?: boolean;
}

export interface TerminalRecoveryStatus {
  cursor: number;
  /** The child is actually alive, not just retained in the host map. */
  available: boolean;
  /** Input can use the current generation; false may require explicit takeover. */
  controlAvailable: boolean;
}

/** Shared session/lease terminal API; legacy localPty* helpers only control legacy PTYs. */
export async function terminalSessionOpen(
  runId: string,
  cols: number,
  rows: number,
  target: TerminalTarget = { kind: "local" },
  cwd?: string,
): Promise<[TerminalSession, TerminalInputLease]> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("terminal sessions require the desktop app");
  return invoke<[TerminalSession, TerminalInputLease]>("terminal_session_open", {
    runId,
    cols,
    rows,
    target,
    cwd,
  });
}

export async function terminalSessionWrite(
  session: TerminalSession,
  lease: TerminalInputLease,
  data: string,
): Promise<void> {
  const invoke = getInvoke();
  if (invoke) return invoke<void>("terminal_session_write", { session, lease, data });
}

/** Renew before expiry (production TTL: 30 minutes). Never revives an old token.
 * After expiry, use terminalSessionTakeover and discard the old lease instead.
 */
export async function terminalSessionWriteBytes(session: TerminalSession, lease: TerminalInputLease, bytes: Uint8Array): Promise<void> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("terminal sessions require the desktop app");
  if (bytes.length > 64 * 1024) throw new Error("Terminal binary input exceeds 64 KiB");
  return invoke<void>("terminal_session_write_bytes", { session, lease, data: Array.from(bytes) });
}

export async function terminalSessionLock(session: TerminalSession, lease: TerminalInputLease, password: string, hideOutput: boolean): Promise<void> {
  const invoke = getInvoke(); if (!invoke) throw new Error("terminal sessions require the desktop app");
  return invoke<void>("terminal_session_lock", { session, lease, password, hideOutput });
}
export async function terminalSessionUnlock(session: TerminalSession, lease: TerminalInputLease, password: string): Promise<void> {
  const invoke = getInvoke(); if (!invoke) throw new Error("terminal sessions require the desktop app");
  return invoke<void>("terminal_session_unlock", { session, lease, password });
}
export async function terminalSessionLockStatus(session: TerminalSession): Promise<boolean | null> {
  const invoke = getInvoke(); if (!invoke) throw new Error("terminal sessions require the desktop app");
  return invoke<boolean | null>("terminal_session_lock_status", { session });
}

export async function terminalSessionRenew(
  session: TerminalSession,
  lease: TerminalInputLease,
): Promise<void> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("terminal sessions require the desktop app");
  return invoke<void>("terminal_session_renew", { session, lease });
}

export async function terminalSessionRead(
  session: TerminalSession,
  afterCursor: number,
): Promise<TerminalReadChunk> {
  const invoke = getInvoke();
  if (!invoke) return { cursor: afterCursor, data: [], truncated: false };
  return invoke<TerminalReadChunk>("terminal_session_read", { session, afterCursor });
}

/** Readiness only: output is still read exactly once through the byte cursor API.
 * One bounded, server-notified wait is in flight. Its timeout also resynchronizes
 * missed notices without a frequent idle poll or an unbounded webview event queue.
 */
export async function terminalSessionSubscribe(
  session: TerminalSession,
  onWake: () => void,
  onError: (error: unknown) => void,
): Promise<() => void> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("terminal sessions require the desktop app");
  let stopped = false;
  void (async () => {
    let afterRevision = 0;
    try {
      while (!stopped) {
        const notice = await invoke<{ revision: number; closed: boolean }>("terminal_session_wait", { session, afterRevision });
        if (stopped) return;
        afterRevision = notice.revision;
        onWake();
        if (notice.closed) return;
      }
    } catch (error) {
      if (!stopped) onError(error);
    }
  })();
  return () => { stopped = true; };
}

export async function terminalSessionLastCursor(sessionId: string): Promise<number> {
  const invoke = getInvoke();
  if (!invoke) return 0;
  return invoke<number>("terminal_session_last_cursor", { sessionId });
}

/** Query whether the session's cursor still belongs to its live backend generation. */
export async function terminalSessionRecoveryStatus(
  session: TerminalSession,
): Promise<TerminalRecoveryStatus> {
  const invoke = getInvoke();
  if (!invoke) return { cursor: 0, available: false, controlAvailable: false };
  return invoke<TerminalRecoveryStatus>("terminal_session_recovery_status", { session });
}

export async function terminalSessionResize(
  session: TerminalSession,
  lease: TerminalInputLease,
  cols: number,
  rows: number,
): Promise<void> {
  const invoke = getInvoke();
  if (invoke) return invoke<void>("terminal_session_resize", { session, lease, cols, rows });
}

export async function terminalSessionTakeover(
  session: TerminalSession,
  holder: TerminalInputHolder,
): Promise<TerminalInputLease> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("terminal sessions require the desktop app");
  return invoke<TerminalInputLease>("terminal_session_takeover", { session, holder });
}

export async function terminalSessionRelease(
  session: TerminalSession,
  lease: TerminalInputLease,
  nextHolder: TerminalInputHolder,
): Promise<TerminalInputLease> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("terminal sessions require the desktop app");
  return invoke<TerminalInputLease>("terminal_session_release", {
    session,
    lease,
    nextHolder,
  });
}

export async function terminalSessionClose(
  session: TerminalSession,
  lease: TerminalInputLease,
): Promise<void> {
  const invoke = getInvoke();
  if (invoke) return invoke<void>("terminal_session_close", { session, lease });
}

/** Open the user's system terminal in the active project directory. */
export async function openSystemTerminal(): Promise<string> {
  const invoke = getInvoke();
  if (invoke) return invoke<string>("open_system_terminal");
  throw new Error("opening the system terminal requires the desktop app");
}

export async function localPtySpawn(cols: number, rows: number): Promise<LocalPtyHandle> {
  const invoke = getInvoke();
  if (invoke) return invoke<LocalPtyHandle>("local_pty_spawn", { cols, rows });
  return { pty_id: "local-preview", cols, rows };
}

export async function localPtyWrite(ptyId: string, data: string): Promise<void> {
  const invoke = getInvoke();
  if (invoke) return invoke<void>("local_pty_write", { ptyId, data });
}

export async function localPtyRead(ptyId: string): Promise<number[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<number[]>("local_pty_read", { ptyId });
  return [];
}

export async function localPtyReadCursor(
  ptyId: string,
  afterCursor: number,
): Promise<PtyReadChunk> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<PtyReadChunk>("local_pty_read_cursor", {
      ptyId,
      afterCursor,
    });
  }
  return { cursor: afterCursor, data: [], truncated: false };
}

export async function localPtyResize(ptyId: string, cols: number, rows: number): Promise<void> {
  const invoke = getInvoke();
  if (invoke) return invoke<void>("local_pty_resize", { ptyId, cols, rows });
}

export async function localPtyClose(ptyId: string): Promise<void> {
  const invoke = getInvoke();
  if (invoke) return invoke<void>("local_pty_close", { ptyId });
}

/**
 * Open the OS-native "select folder" dialog and return the chosen absolute
 * path, or null if the user cancelled. Only available inside the desktop app.
 */
export async function pickProjectFolder(title = "Select Project Root"): Promise<string | null> {
  if (!isTauri()) return null;
  const mod = await import("@tauri-apps/plugin-dialog");
  const selected = await mod.open({
    directory: true,
    multiple: false,
    title,
  });
  if (typeof selected === "string") return selected;
  return null;
}

export async function createProject(parent: string | null, name: string): Promise<Project> {
  const invoke = getInvoke();
  if (!invoke) throw new Error(desktopRequired(i18n.t("createProject.title")));
  return invoke("create_project", { parent, name });
}

export async function defaultProjectParent(): Promise<string> {
  const invoke = getInvoke();
  if (!invoke) throw new Error(desktopRequired(i18n.t("createProject.title")));
  return invoke("default_project_parent");
}

export interface GitIdentity { name: string; email: string }
export interface GitPreferences {
  branchPrefix: string; confirmBeforePush: boolean; batchStageAll: boolean; commitInstructions: string;
  identity: GitIdentity;
}
export interface LocalGitIdentity { identity: GitIdentity; global: GitIdentity; target: string }
export async function gitPreferences(): Promise<GitPreferences | null> {
  return getInvoke()?.("git_preferences") ?? null;
}
export async function gitPreferencesSave(preferences: GitPreferences): Promise<GitPreferences> {
  const invoke = getInvoke();
  if (!invoke) return preferences;
  return invoke("git_preferences_save", { preferences });
}
export async function gitLocalIdentity(): Promise<LocalGitIdentity> {
  const invoke = getInvoke();
  if (!invoke) throw new Error(desktopRequired(i18n.t("desktopHost.readConfig")));
  return invoke("git_local_identity");
}
export async function gitIdentitySync(expected: LocalGitIdentity, desired: GitIdentity): Promise<void> {
  const invoke = getInvoke();
  if (!invoke) throw new Error(desktopRequired(i18n.t("desktopHost.syncConfig")));
  return invoke("git_identity_sync", { expected, desired });
}

// ---- file preview (office-agent) ------------------------------------------

/**
 * Open the OS-native "open file" dialog filtered to previewable office/text
 * file types, returning the chosen absolute path or null if cancelled. Only
 * available inside the desktop app.
 */
export async function pickPreviewFile(): Promise<string | null> {
  if (!isTauri()) return null;
  const mod = await import("@tauri-apps/plugin-dialog");
  const selected = await mod.open({
    directory: false,
    multiple: false,
    title: "Select a file to preview",
    filters: [
      {
        name: "Office / Text / Image",
        extensions: [
          "docx", "xlsx", "pptx", "pdf",
          "txt", "md", "json", "csv", "tsv", "log", "yaml", "yml", "toml", "xml",
          "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg",
        ],
      },
    ],
  });
  if (typeof selected === "string") return selected;
  return null;
}

/**
 * Open the OS-native "open file" dialog for a local SSH file.
 * Returns the chosen absolute path or null if the user cancelled.
 */
export async function pickSshIdentityFile(kind: "identity" | "certificate" | "config" | "known_hosts" | "xauthority" = "identity"): Promise<string | null> {
  if (!isTauri()) return null;
  const mod = await import("@tauri-apps/plugin-dialog");
  const selected = await mod.open({
    directory: false,
    multiple: false,
    title: {
      config: "Select OpenSSH Config",
      certificate: "Select SSH User Certificate",
      identity: "Select SSH Identity File",
      known_hosts: "Select SSH known_hosts",
      xauthority: "Select Xauthority File",
    }[kind],
  });
  if (typeof selected === "string") return selected;
  return null;
}

/** Read metadata (name / ext / size / classified kind) for a file. */
export async function previewGetMetadata(path: string): Promise<PreviewMetadata> {
  const invoke = getInvoke();
  if (invoke) return invoke<PreviewMetadata>("preview_get_metadata", { path });
  throw new Error("file preview requires the desktop app");
}

/** Open a file for preview: returns metadata + extracted content (text/sheets). */
export async function previewOpenFile(path: string): Promise<PreviewResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<PreviewResult>("preview_open_file", { path });
  throw new Error("file preview requires the desktop app");
}

/** Extract a previewable representation of a file (text/xlsx sheets). */
export async function previewExtractText(path: string): Promise<PreviewResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<PreviewResult>("preview_extract_text", { path });
  throw new Error("file preview requires the desktop app");
}

/** Read an image file as a base64 data URL for direct display in the webview. */
export async function previewReadDataUrl(path: string): Promise<string> {
  const invoke = getInvoke();
  if (invoke) return invoke<string>("preview_read_data_url", { path });
  throw new Error("file preview requires the desktop app");
}

/** Render PDF pages (Tier C degrades to text; pdfium adds page images). */
export async function previewRenderPages(path: string): Promise<PdfRenderResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<PdfRenderResult>("preview_render_pages", { path });
  throw new Error("file preview requires the desktop app");
}

export async function attachmentIngest(input: AttachmentIngestInput): Promise<PersistedAttachment> {
  const invoke = getInvoke();
  if (invoke) return invoke<PersistedAttachment>("attachment_ingest", { input });
  return {
    id: input.id ?? `preview-${Date.now()}`,
    session_id: input.session_id ?? null,
    kind: input.kind,
    name: input.name,
    mime: input.mime,
    size_bytes: input.text?.length ?? 0,
    source: input.source,
    storage_dir: "",
    original_path: input.local_path ?? null,
    extracted_text: input.text ?? null,
    preview: null,
    sha256: null,
    status: "ready",
    message: null,
  };
}

/** Capture the primary display through the native desktop shell. */
export async function skydiveCaptureScreen(): Promise<PersistedAttachment> {
  const invoke = getInvoke();
  if (invoke) return invoke<PersistedAttachment>("skydive_capture_screen");
  throw new Error("native Skydive screen capture requires the desktop app");
}

export async function skydiveVoiceStart(): Promise<void> {
  const invoke = getInvoke();
  if (invoke) return invoke<void>("skydive_voice_start");
  throw new Error("native Skydive voice capture requires the desktop app");
}

export async function skydiveVoiceStop(): Promise<string> {
  const invoke = getInvoke();
  if (invoke) return invoke<string>("skydive_voice_stop");
  throw new Error("native Skydive voice capture requires the desktop app");
}

export async function skydiveVoiceCancel(): Promise<void> {
  const invoke = getInvoke();
  if (invoke) return invoke<void>("skydive_voice_cancel");
  throw new Error("native Skydive voice capture requires the desktop app");
}

export async function attachmentRemove(id: string, sessionId?: string | null): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("attachment_remove", { id, sessionId: sessionId ?? null });
  return true;
}

/** List one directory level from the active/current project. */
export async function listProjectFiles(
  projectPath?: string | null,
  path?: string | null,
): Promise<ProjectFileListResult> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<ProjectFileListResult>("list_project_files", {
      projectPath: projectPath ?? null,
      path: path ?? null,
    });
  }
  return {
    root_path: projectPath ?? "",
    entries: [],
  };
}

/** Recursively fuzzy-search files and folders in the active/current project. */
export async function searchProjectFiles(
  projectPath?: string | null,
  query?: string | null,
  limit = 30,
): Promise<ProjectFileSearchResult> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<ProjectFileSearchResult>("search_project_files", {
      projectPath: projectPath ?? null,
      query: query ?? "",
      limit,
    });
  }
  return {
    root_path: projectPath ?? "",
    entries: [],
  };
}

// ---- recording (office-agent) ---------------------------------------------

export async function audioListInputDevices(): Promise<string[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<string[]>("audio_list_input_devices");
  return [];
}

export async function audioStartRecording(name: string): Promise<RecordingSession> {
  const invoke = getInvoke();
  if (invoke) return invoke<RecordingSession>("audio_start_recording", { name });
  throw new Error("recording requires the desktop app");
}

export async function audioPauseRecording(sessionId: string): Promise<RecordingSession> {
  const invoke = getInvoke();
  if (invoke) return invoke<RecordingSession>("audio_pause_recording", { sessionId });
  throw new Error("recording requires the desktop app");
}

export async function audioResumeRecording(sessionId: string): Promise<RecordingSession> {
  const invoke = getInvoke();
  if (invoke) return invoke<RecordingSession>("audio_resume_recording", { sessionId });
  throw new Error("recording requires the desktop app");
}

export async function audioStopRecording(sessionId: string): Promise<RecordingSession> {
  const invoke = getInvoke();
  if (invoke) return invoke<RecordingSession>("audio_stop_recording", { sessionId });
  throw new Error("recording requires the desktop app");
}

// ---- speech (office-agent) ------------------------------------------------

/** Transcribe a recorded WAV to timestamped segments. */
export async function speechTranscribeFile(wavPath: string): Promise<TranscriptSegment[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<TranscriptSegment[]>("speech_transcribe_file", { wavPath });
  throw new Error("transcription requires the desktop app");
}

/** Whether a speech model is installed (decide whether to prompt a download). */
export async function speechModelInstalled(): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("speech_model_installed");
  return false;
}

/** Whether the local Sherpa-ONNX sidecar engine is installed. */
export async function speechEngineInstalled(): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("speech_engine_installed");
  return false;
}

export async function speechVadInstalled(): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("speech_vad_installed");
  return false;
}

export async function speechSpeakerInstalled(): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("speech_speaker_installed");
  return false;
}

export async function speechSpeakerSegmentationInstalled(): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("speech_speaker_segmentation_installed");
  return false;
}

export async function speechExportTranscript(wavPath: string, format: string): Promise<string> {
  const invoke = getInvoke();
  if (invoke) return invoke<string>("speech_export_transcript", { wavPath, format });
  throw new Error("transcript export requires the desktop app");
}

export async function speechLiveTranscriptSubscribe(
  sessionId: string,
  onSegments: (segments: TranscriptSegment[]) => void,
): Promise<() => void> {
  if (!("__TAURI_INTERNALS__" in window)) return () => {};
  const { listen } = await import("@tauri-apps/api/event");
  return listen<{ session_id: string; segments: TranscriptSegment[] }>("speech://live-transcript", event => {
    if (event.payload.session_id === sessionId) onSegments(event.payload.segments);
  });
}

/** Generate a structured Markdown meeting-minutes document from a transcript. */
export async function speechGenerateMeetingMinutes(
  transcript: string,
  onDelta?: (delta: string) => void,
): Promise<string> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("meeting minutes requires the desktop app");
  const { Channel } = await import("@tauri-apps/api/core");
  const channel = onDelta ? new Channel<string>(onDelta) : null;
  try {
    return await invoke<string>("speech_generate_meeting_minutes", { transcript, onDelta: channel });
  } finally {
    // A late preview fragment must never overwrite the final document.
    if (channel) channel.onmessage = () => {};
  }
}

export async function speechSaveMeetingMinutes(
  recordingPath: string,
  transcript: string,
  markdown: string,
): Promise<void> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<void>("speech_save_meeting_minutes", { recordingPath, transcript, markdown });
  }
  throw new Error("meeting minutes persistence requires the desktop app");
}

// ---- office documents (office-agent) --------------------------------------

/** Read readable text from an office/text file (Tier C, pure Rust). */
export async function officeReadText(path: string): Promise<string> {
  const invoke = getInvoke();
  if (invoke) return invoke<string>("office_read_text", { path });
  throw new Error("office read requires the desktop app");
}

/** Create a .docx from Markdown at an explicit path; returns the path. */
export async function officeCreateDocxFromMarkdown(
  markdown: string,
  title: string | null,
  outPath: string
): Promise<string> {
  const invoke = getInvoke();
  if (invoke)
    return invoke<string>("office_create_docx_from_markdown", { markdown, title, outPath });
  throw new Error("office docx generation requires the desktop app");
}

/** Export Markdown meeting-minutes to a .docx in the recordings folder. */
export async function officeExportMinutesDocx(markdown: string): Promise<string> {
  const invoke = getInvoke();
  if (invoke) return invoke<string>("office_export_minutes_docx", { markdown });
  throw new Error("minutes export requires the desktop app");
}

export async function officeExportMinutesMarkdown(markdown: string): Promise<string> {
  const invoke = getInvoke();
  if (invoke) return invoke<string>("office_export_minutes_markdown", { markdown });
  throw new Error("minutes Markdown export requires the desktop app");
}

// ---- managed runtimes (office-agent) --------------------------------------

export interface WorkspaceToolsReport {
  enabled: boolean;
  free_bytes: number | null;
  writable: boolean | null;
  companions: Record<string, string | null>;
  dependents: Record<string, string[]> | null;
  tools: {
    id: string;
    name: string;
    capability: string;
    target: string;
    requirement: string;
    size_bytes: number;
    version: string | null;
    source: "project" | "system" | "managed" | "missing";
    managed: "installed" | "missing" | "unverified" | "damaged" | "unsupported";
    path_conflict: boolean;
    available: boolean;
    busy: boolean;
  }[];
}

export async function workspaceToolsReport(deep = false): Promise<WorkspaceToolsReport> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("desktop_required");
  return invoke<WorkspaceToolsReport>(deep ? "workspace_tools_diagnose" : "workspace_tools_status");
}

export interface SystemManagementBackup {
  backup_id: string;
  createdAt: number;
  automatic: boolean;
  scope: "global" | "project";
}

export interface SystemManagementBackupList {
  total: number;
  backups: SystemManagementBackup[];
}

export async function systemManagementBackupList(): Promise<SystemManagementBackupList> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("desktop_required");
  return invoke<SystemManagementBackupList>("system_management_backup_list");
}

export async function systemManagementBackupCreate(): Promise<Record<string, unknown>> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("desktop_required");
  return invoke<Record<string, unknown>>("system_management_backup_create");
}

export async function systemManagementBackupValidate(backupId: string): Promise<Record<string, unknown>> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("desktop_required");
  return invoke<Record<string, unknown>>("system_management_backup_validate", { backupId });
}

export async function systemManagementBackupRestore(backupId: string): Promise<Record<string, unknown>> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("desktop_required");
  return invoke<Record<string, unknown>>("system_management_backup_restore", { backupId });
}

export interface SystemIntegrationStatus {
  startup_enabled: boolean;
  path_enabled: boolean;
  path_entry: string;
  supported: boolean;
}

export async function systemIntegrationStatus(): Promise<SystemIntegrationStatus> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("desktop_required");
  return invoke<SystemIntegrationStatus>("system_integration_status");
}

export async function setSystemIntegrationStartup(enabled: boolean): Promise<SystemIntegrationStatus> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("desktop_required");
  return invoke<SystemIntegrationStatus>("system_integration_set_startup", { enabled });
}

export async function setSystemIntegrationPath(enabled: boolean): Promise<SystemIntegrationStatus> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("desktop_required");
  return invoke<SystemIntegrationStatus>("system_integration_set_path", { enabled });
}

export async function changeWorkspaceTools(change: { enabled: boolean } | { action: "repair" | "reinstall"; id: string }) {
  const invoke = getInvoke();
  if (!invoke) throw new Error("desktop_required");
  if ("enabled" in change) await invoke<void>("workspace_tools_set_enabled", { enabled: change.enabled });
  else await invoke<void>(`workspace_tools_${change.action}`, { id: change.id });
  window.dispatchEvent(new CustomEvent(PLUGINS_CHANGED_EVENT));
}

/** List all known managed runtimes and their install status. */
/** Metadata only. No installation status is known until runtimeList resolves. */
export async function runtimeCatalog(): Promise<RuntimeStatus[]> {
  const invoke = getInvoke();
  return invoke ? invoke<RuntimeStatus[]>("runtime_catalog") : [];
}

export function peekRuntimeList(): RuntimeStatus[] | undefined {
  return invokeQuery.peek<RuntimeStatus[]>("runtime_list");
}

export async function runtimeSnapshot(): Promise<RuntimeStatus[] | null> {
  const invoke = getInvoke();
  return invoke ? invoke<RuntimeStatus[] | null>("runtime_list", { cacheOnly: true }) : null;
}

export async function runtimeList(force = false): Promise<RuntimeStatus[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<RuntimeStatus[]>("runtime_list", { force });
  return [];
}

export async function runtimeStatus(id: string): Promise<RuntimeStatus | null> {
  const invoke = getInvoke();
  if (invoke) return invoke<RuntimeStatus | null>("runtime_status", { id });
  return null;
}

export async function runtimeSetDefault(id: string): Promise<void> {
  const invoke = getInvoke();
  if (invoke) return invoke<void>("runtime_set_default", { id });
  throw new Error("runtime defaults require the desktop app");
}

export async function runtimeRoots(): Promise<RuntimeRoots> {
  const invoke = getInvoke();
  if (invoke) return invoke<RuntimeRoots>("runtime_roots");
  return { active_root: "", fallback_roots: [] };
}

export async function runtimeMigrateResources(): Promise<RuntimeStatus[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<RuntimeStatus[]>("runtime_migrate_resources");
  return [];
}

export async function runtimePrepareForUpdate(): Promise<void> {
  const invoke = getInvoke();
  if (invoke) await invoke("runtime_prepare_for_update");
}

/**
 * Download + verify + install a managed runtime into the app data dir.
 * High-risk (downloads + writes a binary/model) — call only after explicit
 * user consent. Progress arrives via the `runtime:progress` event; subscribe
 * with {@link runtimeProgressSubscribe}.
 */
export async function runtimeInstall(id: string): Promise<RuntimeStatus> {
  const invoke = getInvoke();
  if (invoke) return invoke<RuntimeStatus>("runtime_install", { id });
  throw new Error("runtime install requires the desktop app");
}

export async function runtimeCancel(id: string): Promise<boolean> {
  const invoke = getInvoke();
  return invoke ? invoke<boolean>("runtime_cancel", { id }) : false;
}

export async function runtimeUninstall(id: string): Promise<boolean> {
  const invoke = getInvoke();
  if (invoke) return invoke<boolean>("runtime_uninstall", { id });
  return false;
}

/** Subscribe to `runtime:progress` events for a runtime id. Returns an
 *  unlisten function. */
export async function runtimeProgressSubscribe(
  id: string,
  onProgress: (p: RuntimeProgress) => void
): Promise<() => void> {
  if (!isTauri()) return () => {};
  const mod = await import("@tauri-apps/api/event");
  const unlisten = await mod.listen<RuntimeProgress>("runtime:progress", (event) => {
    if (event.payload && event.payload.id === id) onProgress(event.payload);
  });
  return () => unlisten();
}

function mockMcpServers(): McpServer[] {
  return [
    {
      name: "node_repl",
      transport: "stdio",
      enabled: true,
      command: "node",
      args: ["--experimental-repl-await"],
      env: {},
      url: null,
      headers: {},
      source: "user",
      source_plugin_id: null,
      source_plugin_name: null,
      declared_name: null,
      source_path: null,
      read_only: false,
      conflict: null,
    },
  ];
}

function mockMcpConnectionStatus(): McpConnectionStatus[] {
  return [
    {
      name: "node_repl",
      status: "connected",
      error: null,
      tools: [{ name: "eval", description: "Evaluate a JS expression" }],
    },
  ];
}

function mockGitProjectStatus(path: string): GitProjectStatus {
  return {
    project_path: path,
    repo_root: path || null,
    repo_id: path ? `mock:${path}` : null,
    is_repo: !!path,
    current_branch: path ? "main" : null,
    detached_head: false,
    upstream: path ? "origin/main" : null,
    ahead: 0,
    behind: 0,
    has_changes: false,
    files_changed: 0,
    additions: 0,
    deletions: 0,
    rebase_state: null,
    merge_state: false,
    gh_available: false,
  };
}

function mockGitPushPreview(path: string): GitPushPreview {
  return {
    project_path: path,
    repo_root: path || null,
    is_repo: !!path,
    current_branch: path ? "main" : null,
    upstream: path ? "origin/main" : null,
    remote: path ? "origin" : null,
    remote_branch: path ? "main" : null,
    ahead: 1,
    behind: 0,
    commits: [
      {
        hash: "mock001",
        full_hash: "mock001",
        author_name: "DeepAgent",
        date: new Date().toISOString(),
        subject: "Browser preview commit",
      },
    ],
    blocked_reason: path ? null : "not a git repository",
  };
}

function mockGitCommitMessageDraft(path: string): GitCommitMessageDraft {
  return {
    project_path: path,
    repo_root: path || null,
    is_repo: !!path,
    source: path ? "working_tree" : "none",
    title: path ? "chore: update Git Workbench changes" : "",
    body: path
      ? "- Update 2 file(s) (+42, -3)\n- M apps/desktop/src/components/git/GitChangesPanel.tsx (+28, -2)"
      : "",
    files: [],
    blocked_reason: path ? null : "not a git repository",
  };
}

function mockGitPushRiskScan(path: string): GitPushRiskScan {
  return {
    project_path: path,
    repo_root: path || null,
    is_repo: !!path,
    current_branch: path ? "main" : null,
    upstream: path ? "origin/main" : null,
    ahead: path ? 1 : 0,
    scanned_files: path ? 3 : 0,
    risks: path
      ? [
          {
            severity: "low",
            category: "debug_log",
            title: "Debug output added",
            detail: "console.log('debug')",
            file_path: "apps/desktop/src/components/git/GitPushPanel.tsx",
          },
        ]
      : [],
    blocked_reason: path ? null : "not a git repository",
  };
}

function mockGitRefCompare(path: string, baseRef: string, targetRef: string): GitRefCompare {
  return {
    project_path: path,
    repo_root: path || null,
    is_repo: !!path,
    base_ref: baseRef || "main",
    target_ref: targetRef || "feature/git-workbench",
    merge_base: path ? "mock-base" : null,
    ahead: path ? 2 : 0,
    behind: path ? 1 : 0,
    commits: path
      ? [
          {
            side: "target",
            hash: "mock301",
            full_hash: "mock301",
            author_name: "DeepAgent",
            date: new Date().toISOString(),
            subject: "Add branch comparison panel",
          },
          {
            side: "base",
            hash: "mock201",
            full_hash: "mock201",
            author_name: "DeepAgent",
            date: new Date().toISOString(),
            subject: "Upstream fix not in target",
          },
        ]
      : [],
    files: path
      ? [
          {
            path: "apps/desktop/src/components/git/GitProjectsPanel.tsx",
            old_path: null,
            status: "M",
            additions: 36,
            deletions: 4,
          },
        ]
      : [],
    blocked_reason: path ? null : "not a git repository",
  };
}

function mockGitBatchResults(
  targets: string[],
  message: string,
  committed: boolean,
  pushed: boolean
): GitBatchProjectResult[] {
  return targets.map((projectPath) => ({
    project_path: projectPath,
    current_branch: "main",
    ok: true,
    committed,
    pushed,
    skipped: false,
    message,
    commit_result: committed
      ? { ok: true, command: "git commit", stdout: "mock commit", stderr: "" }
      : null,
    push_result: pushed
      ? { ok: true, command: "git push", stdout: "mock push", stderr: "" }
      : null,
  }));
}

function mockGitBranch(name: string, current: boolean): GitBranch {
  return {
    name,
    full_name: `refs/heads/${name}`,
    kind: "local",
    current,
    upstream: name === "main" ? "origin/main" : null,
    ahead: current ? 0 : 1,
    behind: 0,
    commit: "mock",
    subject: current ? "Current browser-preview branch" : "Preview branch",
    worktree_path: null,
  };
}

function mockProjectMapHits(): ProjectMapHit[] {
  return [
    {
      node_id: "file:apps/desktop/src/App.tsx",
      node_type: "file",
      name: "App.tsx",
      file_path: "apps/desktop/src/App.tsx",
      summary: "Application shell, project/session state, and main view routing.",
      complexity: "complex",
      score: 0.95,
    },
    {
      node_id: "file:apps/desktop/src/components/ChatView.tsx",
      node_type: "file",
      name: "ChatView.tsx",
      file_path: "apps/desktop/src/components/ChatView.tsx",
      summary: "Conversation view, composer, tool cards, and side panels.",
      complexity: "complex",
      score: 0.9,
    },
    {
      node_id: "file:crates/deepagent-app-core/src/chat_service.rs",
      node_type: "file",
      name: "chat_service.rs",
      file_path: "crates/deepagent-app-core/src/chat_service.rs",
      summary: "Runs streamed chat sessions and assembles the tool registry.",
      complexity: "complex",
      score: 0.88,
    },
    {
      node_id: "file:crates/deepagent-builtins/src/file_tools.rs",
      node_type: "file",
      name: "file_tools.rs",
      file_path: "crates/deepagent-builtins/src/file_tools.rs",
      summary: "Workspace-confined read/write/edit/list/glob/grep tools.",
      complexity: "moderate",
      score: 0.76,
    },
  ];
}

function mockProjectMapOverview(): ProjectMapOverview {
  return {
    status: {
      status: "ready",
      source: "mock",
      graph_path: null,
      updated_at: Date.now(),
      nodes: 240,
      edges: 510,
      files: 92,
      functions: 118,
      classes: 30,
      last_error: null,
    },
    project_name: "DeepAgent-Studio",
    description: "Mock project map preview.",
    languages: ["typescript", "rust"],
    frameworks: ["react", "tauri"],
    complex_nodes: mockProjectMapHits(),
  };
}

async function mockChatStream(
  prompt: string,
  onEvent: (event: RuntimeEvent) => void
): Promise<string> {
  const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
  onEvent({ type: "run_started", task_id: "mock" });
  onEvent({ type: "turn_started", step: 0 });
  const reply = `I received: "${prompt}". (Configure a provider and chat model in Settings for live responses.)`;
  for (const word of reply.split(" ")) {
    await sleep(35);
    onEvent({ type: "content_delta", text: word + " " });
  }
  onEvent({ type: "run_completed", message: reply });
  return "ses_mock0000000000000000000000000001";
}

export function isTauri(): boolean {
  return getInvoke() !== null;
}

export async function setWindowTranslucent(enable: boolean): Promise<void> {
  const invoke = getInvoke();
  if (!invoke) return;
  try {
    await invoke<void>("set_window_translucent", { enable });
  } catch (e) {
    // Non-fatal — Mica is only available on Windows 11; fall through silently.
    console.warn("set_window_translucent failed:", e);
  }
}

// ---- Mock data (browser/dev fallback) ------------------------------------

const MOCK_COMMANDS: Command[] = [
  { id: "session.new", title: "New Session", description: "Start a fresh conversation.", category: "Session", shortcut: "Ctrl+N" },
  { id: "session.end", title: "End Session", description: "Mark the current session as ended.", category: "Session", shortcut: null },
  { id: "session.refresh", title: "Refresh Sessions", description: "Reload the session list.", category: "Session", shortcut: "Ctrl+R" },
  { id: "view.timeline", title: "Show Timeline", description: "Open the event timeline for the current session.", category: "View", shortcut: "Ctrl+1" },
  { id: "view.metrics", title: "Toggle Metrics Panel", description: "Show or hide session metrics.", category: "View", shortcut: "Ctrl+2" },
  { id: "view.diff", title: "Open Diff View", description: "Open the text diff tool.", category: "View", shortcut: "Ctrl+D" },
  { id: "approvals.review", title: "Review Pending Approvals", description: "Open pending tool approval requests.", category: "Approvals", shortcut: "Ctrl+Shift+A" },
  { id: "mcp.list", title: "List MCP Servers", description: "Open the configured MCP server list.", category: "MCP", shortcut: null },
  { id: "theme.toggle", title: "Toggle Theme", description: "Switch between light and dark UI themes.", category: "View", shortcut: null },
];

function isSubsequence(needle: string, haystack: string): boolean {
  let i = 0;
  for (const hc of haystack) {
    if (i >= needle.length) break;
    if (needle[i] === hc) i++;
  }
  return i >= needle.length;
}

function filterMock(query: string, commands: Command[]): Command[] {
  const q = query.trim().toLowerCase().replace(/\s+/g, "");
  if (!q) return commands;
  return commands.filter((c) =>
    isSubsequence(q, `${c.title} ${c.category}`.toLowerCase())
  );
}

function mockApprovals(): ApprovalRequest[] {
  return [
    {
      call_id: "call_demo_1",
      tool: "shell",
      risk: "high",
      arguments: '{\n  "cmd": "rm -rf ./build"\n}',
      reason: "high-risk tool requires explicit approval",
    },
  ];
}

// Mirrors the skills auto-discovered from `.deepagent/skills/` so the browser
// preview matches what the desktop app shows.
function mockSkills(): Skill[] {
  return [
    { id: "agent-browser", name: "Agent Browser", description: "Browser automation via a CLI using accessibility-tree element refs — navigate, fill forms, click, screenshot, scrape, test web apps.", version: "0.1.0", origin: "workspace", triggers: ["browse a website", "fill a form", "click a button", "take a screenshot", "scrape a page", "extract data from a web page", "test a web app", "web automation"] },
    { id: "code-review-skill", name: "Code Review", description: "Structured code review with severity-classified findings across correctness, security, performance, and maintainability.", version: "0.1.0", origin: "workspace", triggers: ["review code", "review a file", "review a diff", "review a pull request", "audit code quality", "find security issues", "check for performance problems"] },
    { id: "mcp-builder", name: "MCP Builder", description: "Guide for creating high-quality MCP servers that let LLMs interact with external services through well-designed tools.", version: "0.1.0", origin: "workspace", triggers: ["build an mcp server", "create a model context protocol server", "define mcp tools", "write mcp evaluations"] },
    { id: "planning-with-files", name: "Planning With Files", description: "Manus-style persistent markdown planning — task_plan.md, notes.md, deliverable — so working state survives context resets.", version: "0.1.0", origin: "workspace", triggers: ["complex task", "multi-step project", "research task", "planning", "organizing work", "tracking progress"] },
    { id: "rust-backend-review", name: "Rust Backend Review", description: "Focused Rust backend review: ownership, error types, async correctness, unsafe, clippy.", version: "0.1.0", origin: "workspace", triggers: ["review rust code", "audit a rust crate", "check error handling", "review unsafe code"] },
    { id: "ui-ux-pro-max-skill", name: "UI UX Pro Max", description: "UI/UX design intelligence — styles, color palettes, font pairings, product types, UX guidelines, chart types.", version: "0.1.0", origin: "workspace", triggers: ["design a UI", "improve the UX", "pick a color palette", "choose font pairings", "design a landing page", "audit a UI", "build a dashboard"] },
    { id: "webapp-testing", name: "Webapp Testing", description: "Python Playwright toolkit for testing/automating local web apps — e2e tests, screenshots, console logs, UI debugging.", version: "0.1.0", origin: "workspace", triggers: ["test a web app", "write an end-to-end test", "verify frontend behavior", "capture a screenshot", "debug UI interactions", "automate the browser", "check browser console logs"] },
  ];
}

// Mirrors the knowledge entries so the browser preview has something to show.
function mockKnowledge(): KnowledgeEntry[] {
  const now = Date.now();
  return [
    {
      id: "project:powershell-pipe-interrupt",
      title: "PowerShell 管道命令被 ^C 中断",
      kind: "pitfall",
      tags: ["windows", "powershell", "cargo"],
      scope: "project",
      created_at: now,
      updated_at: now,
      source_session: null,
      body: "## 现象\n`cargo test | Select-String` 经常 exit -1，是 UI artifact 不是真失败。\n\n## 解决\n改用 `> out.txt 2>&1` 重定向后再读。",
    },
    {
      id: "global:cargo-offline-tests",
      title: "离线运行 workspace 测试",
      kind: "command",
      tags: ["cargo", "test"],
      scope: "global",
      created_at: now,
      updated_at: now,
      source_session: null,
      body: "运行后端测试：`cargo test --workspace --offline`。",
    },
  ];
}

function mockPreview(query: string): SkillActivation | null {
  const q = query.toLowerCase();
  const skills = mockSkills();
  let best: { skill: Skill; score: number } | null = null;
  for (const skill of skills) {
    let score = 0;
    for (const t of skill.triggers) {
      if (q.includes(t.toLowerCase())) score += 5 + t.split(/\s+/).length;
    }
    if (score > 0 && (!best || score > best.score)) best = { skill, score };
  }
  return best
    ? { id: best.skill.id, body: `# Skill: ${best.skill.name}\n\n${best.skill.description}` }
    : null;
}

// A tiny LCS diff mirroring the Rust implementation, for browser preview.
function mockDiff(oldText: string, newText: string): DiffResult {
  const a = oldText === "" ? [] : oldText.split("\n");
  const b = newText === "" ? [] : newText.split("\n");
  const n = a.length;
  const m = b.length;
  const t: number[][] = Array.from({ length: n + 1 }, () => new Array(m + 1).fill(0));
  for (let i = 1; i <= n; i++)
    for (let j = 1; j <= m; j++)
      t[i][j] = a[i - 1] === b[j - 1] ? t[i - 1][j - 1] + 1 : Math.max(t[i - 1][j], t[i][j - 1]);
  const lines: DiffResult["lines"] = [];
  let added = 0;
  let removed = 0;
  let i = n;
  let j = m;
  const rev: DiffResult["lines"] = [];
  while (i > 0 || j > 0) {
    if (i > 0 && j > 0 && a[i - 1] === b[j - 1]) {
      rev.push({ kind: "context", old_line: i, new_line: j, content: a[i - 1] });
      i--;
      j--;
    } else if (j > 0 && (i === 0 || t[i][j - 1] >= t[i - 1][j])) {
      rev.push({ kind: "added", old_line: null, new_line: j, content: b[j - 1] });
      added++;
      j--;
    } else {
      rev.push({ kind: "removed", old_line: i, new_line: null, content: a[i - 1] });
      removed++;
      i--;
    }
  }
  rev.reverse();
  lines.push(...rev);
  return { lines, added, removed };
}

// ==================== SSH Long-Lived Connection API ====================

export type SshHostKeyPolicy = "strict" | "accept_new";

export type SshAgentProvider = "auto" | "open_ssh" | "pageant";
export interface SshAgentIdentity {
  algorithm: string;
  fingerprint: string;
}
export interface SshAgentProbe {
  provider: Exclude<SshAgentProvider, "auto">;
  state: "available" | "empty" | "unavailable" | "unsupported" | "timed_out" | "error";
  identities: SshAgentIdentity[];
  reason?: string | null;
}

/** Read-only local Agent inspection: never requests a signature or contacts a host. */
export async function sshProbeAgent(provider: SshAgentProvider): Promise<SshAgentProbe[]> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("SSH Agent inspection requires the desktop application.");
  return invoke<SshAgentProbe[]>("ssh_probe_agent", { provider });
}

export interface SshDefaultIdentity {
  name: string;
  path: string;
  state: "available" | "missing" | "unavailable";
  reason?: string | null;
}

export async function sshDiscoverDefaultIdentities(): Promise<SshDefaultIdentity[]> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("SSH identity discovery requires the desktop application.");
  return invoke<SshDefaultIdentity[]>("ssh_discover_default_identities");
}

export interface SshConfigOverrides {
  host?: string;
  port?: number;
  username?: string;
  identity_files?: string[];
  proxy_jump?: string;
}

export interface SshConfigImportedEndpoint {
  host: string;
  port: number;
  username: string;
  identity_files: string[];
  default_identities: boolean;
}

export interface SshConfigImportedConnection {
  alias: string;
  target: SshConfigImportedEndpoint;
  jump?: SshConfigImportedEndpoint | null;
}

export interface SshConfigImportPreview {
  path: string;
  aliases: string[];
  connection?: SshConfigImportedConnection | null;
}

export async function sshPreviewConfigImport(path?: string, alias?: string, overrides: SshConfigOverrides = {}): Promise<SshConfigImportPreview> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("SSH config import requires the desktop application.");
  return invoke<SshConfigImportPreview>("ssh_preview_config_import", { path, alias, overrides });
}


export interface SshProxy {
  mode: "http_connect" | "socks5";
  host: string;
  port: number;
  username?: string | null;
  has_password: boolean;
}
export type SshProxyRequest = { mode: "direct" } | {
  mode: SshProxy["mode"]; host: string; port: number; username?: string; password?: string;
};

export interface SshJumpEndpoint { host: string; port: number; username: string }
export interface SshJump extends SshJumpEndpoint {
  auth_type: SshConnection["auth_type"];
  agent_fingerprint?: string | null;
  key_path?: string | null;
  certificate_path?: string | null;
  has_key_content: boolean;
  has_password: boolean;
  authentication_factors: SshAuthenticationFactor[];
  known_hosts_path?: string | null;
  host_key_policy: SshHostKeyPolicy;
}
export type SshJumpRequest = {mode: "direct"} | (SshJumpEndpoint & {
  mode: "ssh"; auth_type: SshConnection["auth_type"]; key_path?: string; key_content?: string;
  agent_fingerprint?: string;
  certificate_path?: string; password?: string; authentication_factors?: SshAuthenticationFactorRequest[];
  known_hosts_path?: string; host_key_policy?: SshHostKeyPolicy;
});
export type SshRoute = "direct" | SshProxy["mode"] | "jump";

export interface SshAuthenticationFactorRequest {
  id?: string;
  auth_type: "password" | "key_file" | "key_content";
  key_path?: string;
  key_content?: string;
  certificate_path?: string;
  password?: string;
  passphrase?: string;
}

export interface SshAuthenticationFactor {
  id: string;
  auth_type: SshAuthenticationFactorRequest["auth_type"];
  key_path?: string;
  certificate_path?: string;
  has_key_content: boolean;
  has_password: boolean;
  has_passphrase: boolean;
}

export interface SshX11Options { display: string; xauthority_path?: string | null }
export interface SshAdvancedOptions {
  forward_agent: boolean;
  agent_provider: SshAgentProvider;
  allow_legacy_algorithms: boolean;
  x11: SshX11Options | null;
}
export interface SshConnectionDetails {
  transport_generation: number;
  algorithms: { kex: string; host_key: string; cipher: string; client_mac: string; server_mac: string } | null;
  agent_forwarding_enabled: boolean;
  x11_forwarding_enabled: boolean;
}
export interface SshForwardRequest {
  kind: "local" | "remote" | "dynamic";
  bind_host: string;
  bind_port: number;
  target_host: string | null;
  target_port: number | null;
  allow_non_loopback: boolean;
}
export interface SshForwardTask {
  id: string; connection_id: string; transport_generation: number;
  kind: SshForwardRequest["kind"]; bind_host: string; bind_port: number;
  target_host: string | null; target_port: number | null;
  status: "starting" | "running" | "stopped" | "error";
  active_channels: number; completed_channels: number;
  bytes_to_target: number; bytes_from_target: number; events: string[];
}
export interface SshAgentAddRequest {
  provider: SshAgentProvider; key_path: string | null; key_content: string | null; passphrase: string | null;
  lifetime_secs: number; expected_fingerprint: string; authorized: boolean;
}
export interface SshAgentAddResult {
  provider: SshAgentProvider; identity: SshAgentIdentity; already_present: boolean; lifetime_secs: number | null;
}
export async function sshPreviewAgentIdentity(request: SshAgentAddRequest): Promise<SshAgentIdentity> {
  const invoke = getInvoke(); if (!invoke) throw new Error("Agent management requires the desktop app");
  return invoke("ssh_preview_agent_identity", { request });
}
export async function sshAddAgentIdentity(request: SshAgentAddRequest): Promise<SshAgentAddResult> {
  const invoke = getInvoke(); if (!invoke) throw new Error("Agent management requires the desktop app");
  return invoke("ssh_add_agent_identity", { request });
}
export async function sshProbeX11(options: SshX11Options): Promise<{available: boolean; display: string; reason: string | null}> {
  const invoke = getInvoke(); if (!invoke) throw new Error("X11 requires the desktop app");
  return invoke("ssh_probe_x11", { options });
}
export async function sshConnectionDetails(id: string): Promise<SshConnectionDetails> {
  const invoke = getInvoke(); if (!invoke) throw new Error("Connection details require the desktop app");
  return invoke("ssh_connection_details", { id });
}
export async function sshListForwards(id: string, generation: number): Promise<SshForwardTask[]> {
  const invoke = getInvoke(); if (!invoke) throw new Error("Forwarding requires the desktop app");
  return invoke("ssh_list_forwards", { id, generation });
}
export async function sshStartForward(id: string, generation: number, request: SshForwardRequest): Promise<SshForwardTask> {
  const invoke = getInvoke(); if (!invoke) throw new Error("Forwarding requires the desktop app");
  return invoke("ssh_start_forward", { id, generation, request });
}
export async function sshStopForward(id: string, generation: number, taskId: string): Promise<SshForwardTask> {
  const invoke = getInvoke(); if (!invoke) throw new Error("Forwarding requires the desktop app");
  return invoke("ssh_stop_forward", { id, generation, taskId });
}

export interface SshConnectionTiming {
  connect_timeout_secs: number;
  inactivity_timeout_secs: number | null;
  keepalive_interval_secs: number | null;
  keepalive_max: number;
}

export interface SshConnection {
  id: string;
  name: string;
  host: string;
  port: number;
  username: string;
  auth_type: "agent" | "openssh_agent" | "pageant" | "auto_public_key" | "key_file" | "key_content" | "password" | "chain";
  agent_fingerprint?: string | null;
  authentication_factors?: SshAuthenticationFactor[];
  proxy?: SshProxy | null;
  jump?: SshJump | null;
  timing?: SshConnectionTiming;
  advanced?: SshAdvancedOptions;
  key_path?: string;
  has_key_content?: boolean;
  certificate_path?: string;
  known_hosts_path?: string;
  host_key_policy?: SshHostKeyPolicy;
  status: "disconnected" | "connecting" | "connected" | "error";
  last_error?: string;
  latency_ms?: number;
}

export interface SshExecResult {
  exit_code: number;
  stdout: string;
  stderr: string;
  duration_ms: number;
}

export interface SshDirEntry {
  name: string;
  path: string;
  is_dir: boolean;
  is_symlink: boolean;
  size?: number;
  modified_ms?: number;
}

export interface SshDirListing {
  connection_id: string;
  path: string;
  canonical_path: string;
  entries: SshDirEntry[];
}

/** Exact SFTP metadata. Decimal size avoids rounding u64 through JavaScript number. */
export interface RemoteFileMetadata {
  connection_id: string;
  path: string;
  followed_symlinks: boolean;
  kind: "file" | "directory" | "symlink" | "other" | "unknown";
  size_bytes: string | null;
  permissions: number | null;
  uid: number | null;
  gid: number | null;
  user: string | null;
  group: string | null;
  accessed_ms: number | null;
  modified_ms: number | null;
}

export interface RemoteRealpath {
  connection_id: string;
  path: string;
  canonical_path: string;
}

export interface SshTestResult {
  ok: boolean;
  latency_ms?: number;
  banner?: string;
  error?: string;
}

export interface RemoteProbeResult {
  os?: string;
  distro?: string;
  distro_version?: string;
  arch?: string;
  shell?: string;
  user?: string;
  cwd?: string;
  path?: string;
  package_managers: string[];
  commands: Record<string, boolean>;
  runtimes: Record<string, string>;
  probed_at_ms: number;
}

export interface RemotePushFileRequest {
  local_path: string;
  remote_path: string;
  create_parent?: boolean;
  overwrite?: boolean;
  verify_mode?: "none" | "size" | "sha256";
}

export interface RemotePushFileResult {
  ok: boolean;
  remote_path: string;
  bytes: number;
  local_sha256?: string;
  remote_sha256?: string;
  integrity_verified: boolean;
  duration_ms: number;
}

export interface RemoteBundleRequest {
  local_path: string;
  remote_path: string;
  create_parent?: boolean;
  overwrite?: boolean;
  verify_mode?: "none" | "size" | "sha256";
  remove_archive_after_extract?: boolean;
}

export interface RemoteBundleResult {
  ok: boolean;
  remote_path: string;
  remote_archive_path: string;
  remote_manifest_path: string;
  files: number;
  bytes: number;
  local_archive_sha256?: string;
  remote_archive_sha256?: string;
  integrity_verified: boolean;
  extract_verified: boolean;
  duration_ms: number;
}

export interface RemoteRuntimeRequirement {
  name: string;
  version?: string;
}

export interface RemoteRequireRequest {
  commands?: string[];
  runtimes?: RemoteRuntimeRequirement[];
  archives?: string[];
}

export interface RemoteRequireResult {
  package_manager?: string;
  package_managers: string[];
  missing_commands: string[];
  missing_runtimes: string[];
  missing_archive_tools: string[];
  install_commands: string[];
  can_install: boolean;
  probe: RemoteProbeResult;
}

export interface RemoteInstallRequest {
  package_manager?: string;
  commands?: string[];
  runtimes?: RemoteRuntimeRequirement[];
  packages?: string[];
  update_index?: boolean;
}

export interface RemoteInstallResult {
  ok: boolean;
  package_manager?: string;
  commands_run: string[];
  stdout: string;
  stderr: string;
  installed_packages: string[];
  probe?: RemoteProbeResult;
}

export async function sshListConnections(): Promise<SshConnection[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<SshConnection[]>("ssh_list_connections");
  return [];
}

/** Local trust-file contents only; never a remote identity verification verdict. */
export interface SshHostTrustInspection {
  host: string;
  port: number;
  route: SshRoute;
  proxy?: Pick<SshProxy, "mode" | "host" | "port"> | null;
  jump?: SshJumpEndpoint | null;
  known_hosts_path: string;
  keys: { line_number: number; algorithm: string; fingerprint: string }[];
}

export async function sshInspectHostTrust(
  host: string,
  port: number,
  knownHostsPath?: string,
  connectionId?: string,
): Promise<SshHostTrustInspection> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("Host trust inspection requires the desktop app");
  return invoke<SshHostTrustInspection>("ssh_inspect_host_trust", { host, port, knownHostsPath, connectionId });
}

export interface SshHostKeyRecord {
  algorithm: string;
  fingerprint: string;
  source: string;
  trusted_at_ms: number;
  revoked: boolean;
  last_used_at_ms?: number | null;
}

export async function sshListHostKeys(id: string): Promise<SshHostKeyRecord[]> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("Application host trust requires the desktop app");
  return invoke<SshHostKeyRecord[]>("ssh_list_host_keys", { id });
}

export async function sshImportHostTrust(id: string, expected: SshHostTrustInspection): Promise<SshHostKeyRecord[]> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("Application host trust requires the desktop app");
  return invoke<SshHostKeyRecord[]>("ssh_import_host_trust", { id, expected });
}

export async function sshRevokeHostKey(id: string, fingerprint: string): Promise<void> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("Application host trust requires the desktop app");
  return invoke<void>("ssh_revoke_host_key", { id, fingerprint });
}

export interface SshHostKeyRotationRecord {
  revision: number; at_ms: number; algorithm: string; fingerprint: string;
  retired_fingerprints: string[];
}

export type SshHostTrustAction = "trust_verified" | "revoke" | "accept_new" | "known_hosts_import" | "explicit_host_key_rotation";
export interface SshHostTrustAuditRecord {
  revision: number; at_ms: number; action: SshHostTrustAction;
  trusted_fingerprints: string[]; revoked_fingerprints: string[];
  replacement?: { algorithm: string; fingerprint: string };
}
export interface SshHostTrustAudit {
  connection_id: string; host: string; port: number; route: SshRoute;
  proxy?: Pick<SshProxy, "mode" | "host" | "port"> | null;
  jump?: SshJumpEndpoint | null;
  revision: number; records: SshHostTrustAuditRecord[];
  last_used_at_ms?: number | null;
  activity_error?: string | null;
}
export async function sshHostTrustAudit(id: string): Promise<SshHostTrustAudit> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("SSH trust audit requires the desktop app");
  return invoke<SshHostTrustAudit>("ssh_host_trust_audit", { id });
}
export interface SshHostKeyRotationPreview {
  challenge: SshHostKeyChallenge;
  previous_keys: SshHostTrustInspection["keys"];
}
export interface SshHostKeyRotationResult {
  audit: SshHostKeyRotationRecord;
  disconnect_failed_ids: string[];
}
export async function sshBeginHostKeyRotation(id: string): Promise<SshHostKeyRotationPreview> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("SSH key rotation requires the desktop app");
  return invoke<SshHostKeyRotationPreview>("ssh_begin_host_key_rotation", { id });
}
export async function sshConfirmHostKeyRotation(id: string, attemptId: string, challengeId: string): Promise<SshHostKeyRotationResult> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("SSH key rotation requires the desktop app");
  return invoke<SshHostKeyRotationResult>("ssh_confirm_host_key_rotation", { id, attemptId, challengeId });
}

export type SshKnownHostsImportStatus = "ready" | "duplicate" | "existing_trust" | "malformed" | "hashed_host" | "unsupported_pattern" | "cert_authority" | "revoked_marker" | "revoked_source_key" | "source_conflict" | "invalid_endpoint";
export interface SshKnownHostsImportRow {
  line_number: number; host: string | null; port: number | null;
  algorithm: string | null; fingerprint: string | null; status: SshKnownHostsImportStatus;
}
export interface SshKnownHostsImportPreview {
  connection_id: string; host: string; port: number; known_hosts_path: string;
  route: SshRoute;
  proxy?: Pick<SshProxy, "mode" | "host" | "port"> | null;
  jump?: SshJumpEndpoint | null;
  source_sha256: string; rows: SshKnownHostsImportRow[]; importable: number; skipped: number;
}
export interface SshKnownHostsImportResult {
  imported: number; skipped: number; preview: SshKnownHostsImportPreview; disconnect_failed_ids: string[];
}
export async function sshPreviewKnownHostsImport(id: string): Promise<SshKnownHostsImportPreview> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("Application host trust requires the desktop app");
  return invoke<SshKnownHostsImportPreview>("ssh_preview_known_hosts_import", { id });
}
export async function sshImportKnownHosts(id: string, expected: SshKnownHostsImportPreview): Promise<SshKnownHostsImportResult> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("Application host trust requires the desktop app");
  return invoke<SshKnownHostsImportResult>("ssh_import_known_hosts", { id, expected });
}

export async function sshCreateDir(connectionId: string, path: string): Promise<void> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("tauri invoke unavailable");
  return invoke<void>("ssh_create_dir", { connectionId, path });
}

export async function sshCreateFile(connectionId: string, path: string): Promise<void> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("tauri invoke unavailable");
  return invoke<void>("ssh_create_file", { connectionId, path });
}

export async function sshRenamePath(
  connectionId: string,
  oldPath: string,
  newPath: string,
): Promise<void> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("tauri invoke unavailable");
  return invoke<void>("ssh_rename_path", { connectionId, oldPath, newPath });
}

export async function sshRemovePath(connectionId: string, path: string): Promise<void> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("tauri invoke unavailable");
  return invoke<void>("ssh_remove_path", { connectionId, path });
}

function mockProxy(proxy?: SshProxyRequest): SshProxy | undefined {
  return proxy && proxy.mode !== "direct" ? { mode: proxy.mode, host: proxy.host, port: proxy.port, username: proxy.username, has_password: Boolean(proxy.password) } : undefined;
}

function mockAuthenticationFactors(factors?: SshAuthenticationFactorRequest[]): SshAuthenticationFactor[] {
  return (factors ?? []).map((factor, index) => ({
    id: factor.id ?? `mock-factor-${index}`,
    auth_type: factor.auth_type,
    key_path: factor.key_path,
    certificate_path: factor.certificate_path,
    has_key_content: Boolean(factor.key_content),
    has_password: Boolean(factor.password),
    has_passphrase: Boolean(factor.passphrase),
  }));
}

function mockJump(jump?: SshJumpRequest): SshJump | undefined {
  if (!jump || jump.mode === "direct") return undefined;
  return {host:jump.host, port:jump.port, username:jump.username, auth_type:jump.auth_type, agent_fingerprint:jump.agent_fingerprint || undefined,
    key_path:jump.key_path, certificate_path:jump.certificate_path, has_key_content:Boolean(jump.key_content),
    has_password:Boolean(jump.password), authentication_factors:mockAuthenticationFactors(jump.authentication_factors),
    known_hosts_path:jump.known_hosts_path, host_key_policy:jump.host_key_policy ?? "strict"};
}

export async function sshCreateConnection(
  name: string,
  host: string,
  port: number,
  username: string,
  authType: SshConnection["auth_type"],
  keyPath?: string,
  password?: string,
  knownHostsPath?: string,
  hostKeyPolicy: SshHostKeyPolicy = "strict",
  certificatePath?: string,
  keyContent?: string,
  authenticationFactors?: SshAuthenticationFactorRequest[],
  proxy?: SshProxyRequest,
  jump?: SshJumpRequest,
  timing?: SshConnectionTiming,
  agentFingerprint?: string,
  advanced?: SshAdvancedOptions,
): Promise<SshConnection> {
  const invoke = getInvoke();
  if (invoke)
    return invoke<SshConnection>("ssh_create_connection", {
      name,
      host,
      port,
      username,
      authType,
      keyPath,
      password,
      knownHostsPath,
      hostKeyPolicy,
      certificatePath,
      keyContent,
      authenticationFactors,
      proxy,
      jump,
      timing,
      agentFingerprint,
      advanced,
    });
  return { id: "mock", name, host, port, username, auth_type: authType, agent_fingerprint: agentFingerprint || undefined, authentication_factors: mockAuthenticationFactors(authenticationFactors), proxy: mockProxy(proxy), jump: mockJump(jump), timing, advanced, key_path: keyPath, has_key_content: authType === "key_content" && Boolean(keyContent), certificate_path: certificatePath, known_hosts_path: knownHostsPath, host_key_policy: hostKeyPolicy, status: "disconnected" };
}

export async function sshUpdateConnection(
  id: string,
  name: string,
  host: string,
  port: number,
  username: string,
  authType: SshConnection["auth_type"],
  keyPath?: string,
  password?: string,
  knownHostsPath?: string,
  hostKeyPolicy?: SshHostKeyPolicy,
  certificatePath?: string,
  keyContent?: string,
  authenticationFactors?: SshAuthenticationFactorRequest[],
  proxy?: SshProxyRequest,
  jump?: SshJumpRequest,
  timing?: SshConnectionTiming,
  agentFingerprint?: string,
  advanced?: SshAdvancedOptions,
): Promise<SshConnection> {
  const invoke = getInvoke();
  if (invoke)
    return invoke<SshConnection>("ssh_update_connection", {
      id,
      name,
      host,
      port,
      username,
      authType,
      keyPath,
      password,
      knownHostsPath,
      hostKeyPolicy,
      certificatePath,
      keyContent,
      authenticationFactors,
      proxy,
      jump,
      timing,
      agentFingerprint,
      advanced,
    });
  return { id, name, host, port, username, auth_type: authType, agent_fingerprint: agentFingerprint || undefined, authentication_factors: mockAuthenticationFactors(authenticationFactors), proxy: mockProxy(proxy), jump: mockJump(jump), timing, advanced, key_path: keyPath, has_key_content: authType === "key_content" && Boolean(keyContent), certificate_path: certificatePath, known_hosts_path: knownHostsPath, host_key_policy: hostKeyPolicy, status: "disconnected" };
}

export async function sshRemoveConnection(id: string): Promise<void> {
  const invoke = getInvoke();
  if (invoke) return invoke<void>("ssh_remove_connection", { id });
}

export async function sshConnect(id: string): Promise<void> {
  const invoke = getInvoke();
  if (invoke) return invoke<void>("ssh_connect", { id });
}

export interface SshHostKeyChallenge {
  connection_id: string;
  attempt_id: string;
  challenge_id: string;
  host: string;
  port: number;
  username: string;
  role: "target" | "jump";
  route: SshRoute;
  proxy?: Pick<SshProxy, "mode" | "host" | "port"> | null;
  jump?: SshJumpEndpoint | null;
  kind: "unknown_host" | "key_rotation";
  algorithm: string;
  fingerprint: string;
  expires_at_ms: number;
  can_save: boolean;
}

export interface SshAuthenticationPrompt {
  prompt: string;
  echo: boolean;
}

export interface SshAuthenticationChallenge {
  role?: "target" | "jump";
  kind?: "keyboard_interactive" | "private_key";
  connection_id: string;
  attempt_id: string;
  challenge_id: string;
  host: string;
  port: number;
  username: string;
  name: string;
  instructions: string;
  prompts: SshAuthenticationPrompt[];
  expires_at_ms: number;
}

export type SshConnectionAttempt =
  | { status: "connected" }
  | { status: "confirmation_required"; challenge: SshHostKeyChallenge }
  | { status: "authentication_required"; challenge: SshAuthenticationChallenge };
export type SshHostKeyDecision = "once" | "save";

export async function sshBeginConnection(id: string): Promise<SshConnectionAttempt> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("SSH host confirmation requires the desktop app");
  return invoke<SshConnectionAttempt>("ssh_begin_connection", { id });
}

export async function sshRespondHostKey(id: string, attemptId: string, challengeId: string, decision: SshHostKeyDecision): Promise<SshConnectionAttempt> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("SSH host confirmation requires the desktop app");
  return invoke<SshConnectionAttempt>("ssh_respond_host_key", { id, attemptId, challengeId, decision });
}

export async function sshCancelHostKey(id: string, attemptId: string, challengeId: string): Promise<void> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("SSH host confirmation requires the desktop app");
  return invoke<void>("ssh_cancel_host_key", { id, attemptId, challengeId });
}

export async function sshRespondKeyboardInteractive(
  id: string,
  attemptId: string,
  challengeId: string,
  responses: string[],
): Promise<SshConnectionAttempt> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("SSH authentication challenge requires the desktop app");
  return invoke<SshConnectionAttempt>("ssh_respond_keyboard_interactive", {
    id, attemptId, challengeId, responses,
  });
}

export async function sshCancelConnectionAttempt(
  id: string,
  attemptId: string,
  challengeId: string,
): Promise<void> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("SSH authentication challenge requires the desktop app");
  return invoke<void>("ssh_cancel_connection_attempt", { id, attemptId, challengeId });
}

export async function sshDisconnect(id: string): Promise<void> {
  const invoke = getInvoke();
  if (invoke) return invoke<void>("ssh_disconnect", { id });
}

export async function sshStatus(id: string): Promise<SshConnection> {
  const invoke = getInvoke();
  if (invoke) return invoke<SshConnection>("ssh_status", { id });
  return { id: id, name: "", host: "", port: 22, username: "", auth_type: "agent", status: "disconnected" };
}

export async function sshTestConnection(
  id: string,
): Promise<SshTestResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<SshTestResult>("ssh_test_connection", { id });
  return { ok: false, error: "not available in browser preview" };
}

export async function sshExec(
  connectionId: string,
  command: string,
): Promise<SshExecResult> {
  const invoke = getInvoke();
  if (invoke)
    return invoke<SshExecResult>("ssh_exec", { connectionId, command });
  return {
    exit_code: 0,
    stdout: "[browser preview] ssh commands require the desktop app",
    stderr: "",
    duration_ms: 0,
  };
}

export async function sshListDir(
  connectionId: string,
  path: string,
): Promise<SshDirListing> {
  const invoke = getInvoke();
  if (invoke)
    return invoke<SshDirListing>("ssh_list_dir", { connectionId, path });
  return {
    connection_id: connectionId,
    path,
    canonical_path: path,
    entries: [],
  };
}

export async function sshFileMetadata(
  connectionId: string,
  path: string,
  followSymlinks = false,
): Promise<RemoteFileMetadata> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("remote file metadata requires the desktop app");
  return invoke<RemoteFileMetadata>("ssh_file_metadata", { connectionId, path, followSymlinks });
}

export async function sshRealpath(connectionId: string, path: string): Promise<RemoteRealpath> {
  const invoke = getInvoke();
  if (!invoke) throw new Error("remote path resolution requires the desktop app");
  return invoke<RemoteRealpath>("ssh_realpath", { connectionId, path });
}

export async function sshRemoteProbe(
  connectionId: string,
  forceRefresh = false,
): Promise<RemoteProbeResult> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<RemoteProbeResult>("ssh_remote_probe", { connectionId, forceRefresh });
  }
  return {
    package_managers: [],
    commands: {},
    runtimes: {},
    probed_at_ms: Date.now(),
  };
}

export async function sshPushFile(
  connectionId: string,
  request: RemotePushFileRequest,
): Promise<RemotePushFileResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<RemotePushFileResult>("ssh_push_file", { connectionId, request });
  return {
    ok: false,
    remote_path: request.remote_path,
    bytes: 0,
    integrity_verified: false,
    duration_ms: 0,
  };
}

export async function sshPushBundle(
  connectionId: string,
  request: RemoteBundleRequest,
): Promise<RemoteBundleResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<RemoteBundleResult>("ssh_push_bundle", { connectionId, request });
  return {
    ok: false,
    remote_path: request.remote_path,
    remote_archive_path: "",
    remote_manifest_path: "",
    files: 0,
    bytes: 0,
    integrity_verified: false,
    extract_verified: false,
    duration_ms: 0,
  };
}

export async function sshRemoteRequire(
  connectionId: string,
  request: RemoteRequireRequest,
): Promise<RemoteRequireResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<RemoteRequireResult>("ssh_remote_require", { connectionId, request });
  return {
    package_managers: [],
    missing_commands: [],
    missing_runtimes: [],
    missing_archive_tools: [],
    install_commands: [],
    can_install: false,
    probe: {
      package_managers: [],
      commands: {},
      runtimes: {},
      probed_at_ms: Date.now(),
    },
  };
}

export async function sshRemoteInstall(
  connectionId: string,
  request: RemoteInstallRequest,
): Promise<RemoteInstallResult> {
  const invoke = getInvoke();
  if (invoke) return invoke<RemoteInstallResult>("ssh_remote_install", { connectionId, request });
  return {
    ok: false,
    commands_run: [],
    stdout: "",
    stderr: "not available in browser preview",
    installed_packages: [],
  };
}

// ---- SSH PTY streaming (interactive terminal) ----------------------------

export interface SshPtyHandle {
  connection_id: string;
  token: string;
  cols: number;
  rows: number;
}

export async function sshPtySpawn(
  connectionId: string,
  cols: number,
  rows: number,
): Promise<SshPtyHandle> {
  const invoke = getInvoke();
  if (invoke) return invoke<SshPtyHandle>("ssh_pty_spawn", { connectionId, cols, rows });
  return { connection_id: connectionId, token: "", cols, rows };
}

export async function sshPtyWrite(
  connectionId: string,
  data: string,
): Promise<void> {
  const invoke = getInvoke();
  if (invoke) return invoke<void>("ssh_pty_write", { connectionId, data });
}

export async function sshPtyRead(connectionId: string): Promise<number[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<number[]>("ssh_pty_read", { connectionId });
  return [];
}

export async function sshPtyResize(
  connectionId: string,
  cols: number,
  rows: number,
): Promise<void> {
  const invoke = getInvoke();
  if (invoke) return invoke<void>("ssh_pty_resize", { connectionId, cols, rows });
}

export interface SshFileContent {
  connection_id: string;
  path: string;
  size: number | null;
  truncated: boolean;
  is_binary: boolean;
  content: string;
}

export async function sshReadFile(
  connectionId: string,
  path: string,
): Promise<SshFileContent> {
  const invoke = getInvoke();
  if (invoke) return invoke<SshFileContent>("ssh_read_file", { connectionId, path });
  return {
    connection_id: connectionId,
    path,
    size: null,
    truncated: false,
    is_binary: false,
    content: "",
  };
}

export interface SshFileBinary {
  connection_id: string;
  path: string;
  size: number | null;
  truncated: boolean;
  data_base64: string;
}

export async function sshReadFileBase64(
  connectionId: string,
  path: string,
): Promise<SshFileBinary> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<SshFileBinary>("ssh_read_file_base64", { connectionId, path });
  }
  return { connection_id: connectionId, path, size: null, truncated: false, data_base64: "" };
}

// ─── Mobile DevTools API ─────────────────────────────────────────────────────

export async function mobileBackendStatus(): Promise<import("./types").BackendStatusDto[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<import("./types").BackendStatusDto[]>("mobile_backend_status");
  return [];
}

export async function mobileListDevices(): Promise<import("./types").DeviceDto[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<import("./types").DeviceDto[]>("mobile_list_devices");
  return [];
}

export async function mobileDeviceInfo(
  deviceId: string,
): Promise<import("./types").DeviceDto> {
  const invoke = getInvoke();
  if (invoke) return invoke<import("./types").DeviceDto>("mobile_device_info", { deviceId });
  throw new Error("mobile device info requires the desktop app");
}

export async function mobileScreenshot(
  deviceId: string,
): Promise<import("./types").ArtifactRefDto> {
  const invoke = getInvoke();
  if (invoke) return invoke<import("./types").ArtifactRefDto>("mobile_screenshot", { deviceId });
  throw new Error("mobile screenshot requires the desktop app");
}

export async function mobileUiSnapshot(
  deviceId: string,
): Promise<import("./types").UiSnapshot> {
  const invoke = getInvoke();
  if (invoke) return invoke<import("./types").UiSnapshot>("mobile_ui_snapshot", { deviceId });
  throw new Error("mobile UI snapshot requires the desktop app");
}

export async function mobileInstallApp(
  deviceId: string,
  artifactPath: string,
): Promise<void> {
  const invoke = getInvoke();
  if (invoke) return invoke<void>("mobile_install_app", { deviceId, artifactPath });
  throw new Error("mobile install requires the desktop app");
}

export async function mobileLaunchApp(
  deviceId: string,
  pkg: string,
  activity?: string,
): Promise<void> {
  const invoke = getInvoke();
  if (invoke) return invoke<void>("mobile_launch_app", { deviceId, package: pkg, activity });
  throw new Error("mobile launch requires the desktop app");
}

export async function mobileStopApp(
  deviceId: string,
  pkg: string,
): Promise<void> {
  const invoke = getInvoke();
  if (invoke) return invoke<void>("mobile_stop_app", { deviceId, package: pkg });
  throw new Error("mobile stop app requires the desktop app");
}

export async function mobileListAvds(): Promise<import("./types").AvdInfo[]> {
  const invoke = getInvoke();
  if (invoke) return invoke<import("./types").AvdInfo[]>("mobile_list_avds");
  return [];
}

export async function mobileStartEmulator(
  avdName: string,
  args?: string[],
  bootTimeoutMs?: number,
): Promise<string> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<string>("mobile_start_emulator", { avdName, args, bootTimeoutMs });
  }
  throw new Error("mobile start emulator requires the desktop app");
}

export async function mobileStopEmulator(serial: string): Promise<void> {
  const invoke = getInvoke();
  if (invoke) return invoke<void>("mobile_stop_emulator", { serial });
  throw new Error("mobile stop emulator requires the desktop app");
}

export async function mobileUiAction(
  deviceId: string,
  action: import("./types").InputAction,
  snapshotId?: string,
): Promise<import("./types").InputResult> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<import("./types").InputResult>("mobile_ui_action", {
      deviceId,
      snapshotId,
      action,
    });
  }
  throw new Error("mobile UI action requires the desktop app");
}

export async function mobileReadLogs(
  deviceId: string,
  maxLines: number,
  sinceMs?: number,
): Promise<import("./types").LogPage> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<import("./types").LogPage>("mobile_read_logs", {
      deviceId,
      maxLines,
      sinceMs,
    });
  }
  throw new Error("mobile read logs requires the desktop app");
}

export async function mobileStartNetworkCapture(deviceId: string): Promise<void> {
  const invoke = getInvoke();
  if (invoke) return invoke<void>("mobile_start_network_capture", { deviceId });
  throw new Error("mobile network capture requires the desktop app");
}

export async function mobileStopNetworkCapture(deviceId: string): Promise<void> {
  const invoke = getInvoke();
  if (invoke) return invoke<void>("mobile_stop_network_capture", { deviceId });
  throw new Error("mobile network capture requires the desktop app");
}

export async function mobileGetNetworkRecords(
  deviceId: string,
): Promise<import("./types").NetworkRecord[]> {
  const invoke = getInvoke();
  if (invoke) {
    return invoke<import("./types").NetworkRecord[]>("mobile_get_network_records", { deviceId });
  }
  throw new Error("mobile network capture requires the desktop app");
}


