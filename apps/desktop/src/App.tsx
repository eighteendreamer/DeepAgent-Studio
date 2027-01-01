import { startHandoff } from "./splash/handoff";
import { useSystemTray } from "./useSystemTray";
import { observeActions, recordAction } from "./uiDiagnostics";
import { mapConversationPart } from "./components/chat-timeline/conversationParts";
import { DictationStatus } from "./components/DictationStatus";
import { mergeSubagentEvent } from "./components/chat-timeline/subagentData";
import { rewindModelAttemptParts, syncFileDraftParts, upsertTimelineTool } from "./components/chat-timeline/orderedToolParts";
import {
  adoptConversationModePreview,
  isPlanExecutionRequest,
  settlePlanPreview,
  updateConversationModePreview,
  type ConversationModePreview,
} from "./components/conversationModePreview";
import { summarizeWebSearch } from "./components/chat-timeline/webSearchSummary";
import { Activity, lazy, Suspense, useCallback, useDeferredValue, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode, type RefObject } from "react";
import { SurfaceVisibility } from "./components/ui/SurfaceVisibility";
import { useAppKeyboardShortcuts } from "./keyboardShortcuts";
import { createTranscriptFrame } from "./components/chat-timeline/transcriptFrame";
import { CHAT_SHORTCUT_IDS } from "./keyboardShortcutDefaults";
import { SettingsView } from "./components/SettingsView";
import { CreateProjectDialog } from "./components/CreateProjectDialog";
import { loadGitUiSettings } from "./components/git/gitSettings";
import { listHarnessProviders } from "./harnessModelsApi";
import { DEFAULT_SETTINGS_CATEGORY, SettingsSidebar } from "./components/SettingsSidebar";
import { ResizablePanel, ResizablePanels } from "./components/arc/resizable-panels/resizable-panels";
import { MessageSendMotionContext, useMessageSendMotionController } from "./components/ui/MessageSendMotionContext";
import { OpenModelSettingsContext } from "./components/ModelSettingsContext";
import { ProcessStoreContext } from "./components/chat-timeline/ProcessDisclosureContext";
import {
  advanceTurnActivity,
  projectTurnProgress,
  ProcessDisclosureStore,
} from "./components/chat-timeline/processDisclosure";
import { useTranslation } from "react-i18next";
import i18n from "./i18n";
import {
  ARCHIVE_CHANGED_EVENT,
  CREATE_AUTOMATION_CHAT_EVENT,
  OPEN_AUTOMATION_EVENT,
  archiveAllConversations,
  archiveConversation,
  getSessionDetail,
  signalSplashReady,
  listSessions,
  listActiveRuns,
  runEvents,
  waitForRunEvents,
  listProjects,
  getActiveProject,
  setActiveProject,
  syncMobileDebugProject,
  addProject,
  createProject,
  archiveProjectConversations,
  openProjectInFileManager,
  pickProjectFolder,
  renameProject,
  removeProject,
  setProjectPinned,
  setProjectFolder,
  setSessionPinned,
  clearProviderCredentials,
  runChat,
  RunCompletionError,
  cancelRun,
  resolveApproval,
  listenQuestions,
  respondQuestion,
  stopChat,
  getPlanMode,
  getPlanReview,
  getSessionGoal,
  controlSessionGoal,
  setPlanMode as setSessionPlanMode,
  forkSession,
  rewindSession,
  exportTranscript,
  saveTranscriptFile,
  openSessionInNewWindow,
  openDraftWindow,
  renameSession,
} from "./api";
import type { ActiveRun, GoalControl, GoalRunInput, PlanProposal, RuntimeEvent, SessionGoal, SshConnection, StoredRunEvent } from "./api";
import type {
  ApprovalRequest,
  ChatMessage,
  ConversationUsageBuckets,
  ComposerAttachment,
  ComposerMention,
  ComposerSkillSelection,
  ContextUsageSnapshot,
  ConversationMessage,
  EditedFile,
  MessagePart,
  PersistedAttachment,
  Project,
  QuestionRequest,
  RunAttachment,
  SessionDetail,
  SessionSummary,
  ToolCall,
  TokenUsageRequest,
} from "./types";
import { DesktopUpdateController } from "./components/DesktopUpdateController";
import { AppContextMenu } from "./components/AppContextMenu";
import { TrustDialog } from "./components/TrustDialog";
import { DASSkydivePanel } from "./components/DASSkydivePanel";
import { Sidebar } from "./components/Sidebar";
import { AppNavigationRail } from "./components/AppNavigationRail";
import { deferredPage, PagePlaceholder } from "./components/DeferredPage";
import { changeSidebarPreferences, loadSidebarPreferences, useSidebarPreferences } from "./components/sidebarPreferences";
import { SidebarSectionDialog } from "./components/SidebarSectionDialog";
import { sessionDeepLink, sessionWorkingDirectory, openSessionTarget } from "./api";
import { writeClipboardText } from "./clipboard";
import {
  clearQuestionSession,
  enqueueQuestion,
  questionsForSession,
  removeQuestion,
} from "./questionQueue";
import { CustomTitleBar } from "./components/CustomTitleBar";
import { message } from "./components/message";
import { FOLLOW_UP_STARTED, submitFollowUp } from "./followUpApi";
import { useComposerPreferences } from "./components/composerPreferences";
import { parsePetCommand } from "./pet/command";

import { resolveChatRepositoryPath } from "./components/composerActivityData";
import { canApplyHistoryPage, mergeSessionHistory, prependHistoryMessages } from "./sessionHistory";
import { createSessionPrefetch } from "./sessionPrefetch";
import { createSessionPinController } from "./sessionPinController";
import { invoke as queryDispatcher } from "./queryDispatcher";
import { preloadMarkdownRenderers } from "./components/MarkdownText";
import { ChatView } from "./components/ChatView";
import { RemoteEmptyState } from "./components/remote/RemoteEmptyState";
import { RemoteSidebar } from "./components/remote/RemoteSidebarShell";
import { CustomizeSidebar, WorkspaceSidebar } from "./components/WorkspaceSidebar";
import { pluginMoreMenuPages, renderPluginMenuPage } from "./components/plugins/pluginRegistry";
import type { PluginPageId } from "./components/plugins/pluginTypes";
import { usePluginContributions } from "./hooks/usePluginContributions";

const StartView = lazy(() =>
  import("./components/StartView").then((module) => ({ default: module.StartView })),
);
const SkillsView = deferredPage<object>(() => import("./components/SkillsView").then(module => ({ default: module.SkillsView })), "sidebar.skills");
const KnowledgeView = deferredPage<object>(() => import("./components/KnowledgeView").then(module => ({ default: module.KnowledgeView })), "sidebar.knowledge");
const PluginsView = deferredPage<NonNullable<React.ComponentProps<typeof import("./components/PluginsView").PluginsView>>>(() => import("./components/PluginsView").then(module => ({ default: module.PluginsView })), "sidebar.plugins");
const AutomationView = deferredPage<import("./components/AutomationView").AutomationProps>(() => import("./components/AutomationView").then(module => ({ default: module.AutomationView })), "sidebar.automation");
const DatabaseView = deferredPage<import("./components/database/DatabaseView").DatabaseProps>(
  () => import("./components/database/DatabaseView"), "sidebar.database",
);
const auxiliaryViewLoaders: Record<string, () => Promise<unknown>> = {
  skills: SkillsView.preload, knowledge: KnowledgeView.preload,
  plugins: PluginsView.preload, automation: AutomationView.preload, database: DatabaseView.preload,
};
function preloadSurface(id: string) {
  void auxiliaryViewLoaders[id]?.().catch(() => {});
}
const FeedbackDialog = lazy(() => import("./components/feedback/FeedbackDialog"));
const SearchModal = lazy(() =>
  import("./components/SearchModal").then((module) => ({ default: module.SearchModal })),
);
const OnboardingWizard = lazy(() =>
  import("./components/OnboardingWizard").then((module) => ({ default: module.OnboardingWizard })),
);
const RemoteView = deferredPage<React.ComponentProps<typeof import("./components/remote/RemoteView").RemoteView>>(
  () => import("./components/remote/RemoteView").then(module => ({ default: module.RemoteView })), "remote.tabTerminal",
);

type View = "start" | "chat" | "skills" | "knowledge" | "plugins" | "automation" | "remote" | "settings" | "database" | PluginPageId;

const LEFT_SIDEBAR_OPEN_KEY = "deepagent:left-sidebar-open";
const DISMISSED_PLAN_REVIEWS_STORAGE_KEY = "deepagent:plan-review-dismissed:v1";
const STREAM_RENDER_INTERVAL_MS = 40;

function loadDismissedPlanReviews(): Map<string, string> {
  try {
    const raw = window.localStorage.getItem(DISMISSED_PLAN_REVIEWS_STORAGE_KEY);
    if (!raw) return new Map();
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return new Map();
    return new Map(
      Object.entries(parsed).filter(
        (entry): entry is [string, string] =>
          typeof entry[0] === "string" && typeof entry[1] === "string" && entry[1].length > 0,
      ),
    );
  } catch {
    return new Map();
  }
}

function saveDismissedPlanReviews(reviews: ReadonlyMap<string, string>): void {
  try {
    window.localStorage.setItem(
      DISMISSED_PLAN_REVIEWS_STORAGE_KEY,
      JSON.stringify(Object.fromEntries(reviews)),
    );
  } catch {
    // The in-memory state still suppresses the prompt during this mount.
  }
}

function HistoryFrame({ immediate, title, children }: { immediate: boolean; title: string; children: ReactNode }) {
  // Defer only the initial mount. Later events and edits always use current props.
  const ready = useDeferredValue(true, false);
  return immediate || ready ? children : <PagePlaceholder title={title} />;
}

function runUiTransition(update: () => void) {
  // Navigation state must not wait for a document snapshot or transition animation.
  update();
}

function readLeftSidebarOpen(): boolean {
  if (typeof window === "undefined") return true;
  return window.localStorage.getItem(LEFT_SIDEBAR_OPEN_KEY) !== "false";
}

interface DirectoryControl {
  openCustomize: () => void;
  toggle: () => void;
  dismiss: () => void;
  closeIfCompact: () => void;
}

/** Owns the directory collapse so toggling it does not re-render the session list or the chat. */
function DirectoryFrame({ control, customizing, sidebar, main, overlaySize, mainRef, sidebarRef }: {
  control: RefObject<DirectoryControl>;
  customizing: boolean;
  sidebar: ReactNode;
  main: ReactNode;
  overlaySize: number;
  mainRef: RefObject<HTMLElement | null>;
  sidebarRef: RefObject<HTMLDivElement | null>;
}) {
  const { t } = useTranslation();
  const [isCompactLayout, setIsCompactLayout] = useState(() => window.matchMedia("(max-width: 740px)").matches);
  const [directoryOpen, setDirectoryOpen] = useState(() => !isCompactLayout && readLeftSidebarOpen());
  const [customizeOpen, setCustomizeOpen] = useState(!isCompactLayout);
  const isSidebarOpen = sidebar !== null && (customizing ? customizeOpen : directoryOpen);
  const setIsSidebarOpen = customizing ? setCustomizeOpen : setDirectoryOpen;
  const compactRef = useRef(isCompactLayout);
  compactRef.current = isCompactLayout;
  const dismiss = useCallback(() => {
    setIsSidebarOpen(false);
    requestAnimationFrame(() => document.querySelector<HTMLButtonElement>('[data-sidebar-toggle="titlebar"]')?.focus());
  }, [setIsSidebarOpen]);
  const toggle = useCallback(() => setIsSidebarOpen(open => !open), [setIsSidebarOpen]);
  control.current = {
    openCustomize: () => setCustomizeOpen(true),
    toggle: sidebar === null ? () => {} : toggle,
    dismiss,
    closeIfCompact: () => { if (compactRef.current) setIsSidebarOpen(false); },
  };

  useEffect(() => {
    const media = window.matchMedia("(max-width: 740px)");
    let disposed = false;
    let generation = 0;
    let nativeWindow: Promise<import("@tauri-apps/api/window").Window> | undefined;
    const resize = () => {
      const request = ++generation;
      const compact = media.matches;
      if (compact === compactRef.current) return;
      const apply = () => {
        if (disposed || request !== generation || media.matches !== compact) return;
        setIsCompactLayout(compact);
        setDirectoryOpen(!compact && readLeftSidebarOpen());
        setCustomizeOpen(!compact);
      };
      if ("__TAURI_INTERNALS__" in window) {
        // Windows reports a tiny but still "visible" WebView while minimized.
        // That native lifecycle event must not become a responsive drawer action.
        nativeWindow ??= import("@tauri-apps/api/window").then(module => module.getCurrentWindow());
        void nativeWindow.then(async current => {
          if (!await current.isMinimized()) apply();
        }).catch(error => console.error("directory viewport state", error));
      } else apply();
    };
    media.addEventListener("change", resize);
    window.addEventListener("focus", resize);
    document.addEventListener("visibilitychange", resize);
    return () => {
      disposed = true;
      generation++;
      media.removeEventListener("change", resize);
      window.removeEventListener("focus", resize);
      document.removeEventListener("visibilitychange", resize);
    };
  }, []);

  useEffect(() => {
    const mainSurface = mainRef.current;
    if (mainSurface) mainSurface.inert = isCompactLayout && isSidebarOpen;
    if (!isCompactLayout || !isSidebarOpen) return;
    const frame = requestAnimationFrame(() => sidebarRef.current?.querySelector<HTMLButtonElement>("button")?.focus());
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !event.defaultPrevented) dismiss();
    };
    window.addEventListener("keydown", escape);
    return () => {
      if (mainSurface) mainSurface.inert = false;
      cancelAnimationFrame(frame);
      window.removeEventListener("keydown", escape);
    };
  }, [isCompactLayout, isSidebarOpen, dismiss, mainRef, sidebarRef]);

  useEffect(() => {
    if (!isCompactLayout) window.localStorage.setItem(LEFT_SIDEBAR_OPEN_KEY, String(directoryOpen));
  }, [directoryOpen, isCompactLayout]);

  return <ResizablePanels className={sidebar === null ? "app-content-frame app-full-width" : "app-content-frame"} label={t("appNotice.panels")} overlay={isCompactLayout ? 0 : undefined}
    initialPaneWidth={sidebar === null ? undefined : overlaySize}>
    <ResizablePanel id="app-directory-panel" label={t("appNotice.directory")} defaultSize={overlaySize} minSize={200} maxSize={360}
      overlaySize={overlaySize} collapsible collapsed={!isSidebarOpen}
      onCollapsedChange={collapsed => { if (sidebar === null) return; if (collapsed) dismiss(); else setIsSidebarOpen(true); }} className="app-sidebar-panel">
      {sidebar}
    </ResizablePanel>
    <ResizablePanel id="app-main-panel" label={t("appNotice.main")} defaultSize={Math.max(360, window.innerWidth - 56 - overlaySize)} minSize={360} className="app-main-panel">
      {main}
    </ResizablePanel>
  </ResizablePanels>;
}

interface SessionCompletedPayload {
  run_id: string;
  session_id: string | null;
  status: "completed" | "cancelled" | "failed" | string;
  error?: string | null;
}

interface SessionTitleUpdatedPayload {
  session_id: string;
  title: string;
}

function mapPersistedAttachment(attachment: PersistedAttachment): ComposerAttachment {
  return {
    id: attachment.id,
    kind: attachment.kind,
    name: attachment.name,
    mime: attachment.mime,
    size: attachment.size_bytes,
    source: attachment.source,
    localPath: attachment.original_path ?? undefined,
    originalPath: attachment.original_path ?? undefined,
    extractedText: attachment.extracted_text ?? undefined,
    storageDir: attachment.storage_dir,
    sha256: attachment.sha256 ?? undefined,
    backendMessage: attachment.message ?? undefined,
    status: attachment.status,
    error: attachment.status === "error" ? attachment.message ?? undefined : undefined,
  };
}

function asObjectRecord(value: unknown): Record<string, unknown> | undefined {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : undefined;
}

function toolResultImages(content: unknown) {
  return Array.isArray(content) ? content.flatMap((value) => {
    const part = asObjectRecord(value);
    if (part?.type !== "image") return [];
    const image = asObjectRecord(part.attachment);
    if (image?.kind !== "image" || typeof image.id !== "string" || typeof image.path !== "string") return [];
    return [{ id: image.id, path: image.path, kind: "image" as const }];
  }) : undefined;
}

function mapUsageBuckets(usage: ConversationUsageBuckets): TokenUsageRequest {
  return {
    promptTokens: usage.prompt_tokens,
    completionTokens: usage.completion_tokens,
    reasoningTokens: usage.reasoning_tokens,
    totalTokens: usage.prompt_tokens + usage.completion_tokens,
    cacheHitTokens: usage.prompt_cache_hit_tokens,
    cacheMissTokens: Math.max(0, usage.prompt_tokens - usage.prompt_cache_hit_tokens),
  };
}

// Immutable source identity keeps historical rows stable across page prepends.
// Weak keys release the mapping when the current session window is discarded.
const conversationMessageCache = new WeakMap<ConversationMessage, ChatMessage>();
const historyProjection = new WeakMap<ConversationMessage[], ChatMessage[]>();
function mapConversationToChatMessages(conversation: ConversationMessage[]): ChatMessage[] {
  const existing = historyProjection.get(conversation);
  if (existing) return existing;
  const mapped: ChatMessage[] = [];
  conversation.forEach((m) => {
    const cached = conversationMessageCache.get(m);
    if (cached) { mapped.push(cached); return; }
    const attachments = m.attachments?.map(mapPersistedAttachment);
    const parts = m.parts.map(mapConversationPart);
    const message: ChatMessage = {
      id: m.id,
      turn: m.turn ? {
        id: m.turn.id,
        phase: "settled",
        generation: 0,
        finalAnswer: m.turn.final_answer ?? undefined,
        subagents: m.turn.subagents,
      } : undefined,
      role: m.role,
      content: m.content,
      attachments,
      usage: m.usage
        ? {
            ...mapUsageBuckets(m.usage.turn_total ?? {
              prompt_tokens: m.usage.prompt_tokens,
              completion_tokens: m.usage.completion_tokens,
              reasoning_tokens: m.usage.reasoning_tokens,
              total_tokens: m.usage.total_tokens,
              prompt_cache_hit_tokens: m.usage.prompt_cache_hit_tokens,
              prompt_cache_miss_tokens: m.usage.prompt_cache_miss_tokens,
            }),
            lastRequest: mapUsageBuckets(m.usage.last_request ?? {
              prompt_tokens: m.usage.prompt_tokens,
              completion_tokens: m.usage.completion_tokens,
              reasoning_tokens: m.usage.reasoning_tokens,
              total_tokens: m.usage.total_tokens,
              prompt_cache_hit_tokens: m.usage.prompt_cache_hit_tokens,
              prompt_cache_miss_tokens: m.usage.prompt_cache_miss_tokens,
            }),
            costUsd: m.usage.cost_usd,
          }
        : undefined,
      runMs: m.usage?.duration_ms,
      parts,
    };
    conversationMessageCache.set(m, message);
    mapped.push(message);
  });
  historyProjection.set(conversation, mapped);
  return mapped;
}

function replayRunEvents(base: ChatMessage[], events: StoredRunEvent[], runId: string, locallyOwned = false): ChatMessage[] {
  if (locallyOwned) return base;
  const next: ChatMessage[] = base.map((message) => ({
    ...message,
    parts: message.parts?.map((part) => part.kind === "tool"
      ? { ...part, tool: { ...part.tool } }
      : { ...part }),
  })) as ChatMessage[];
  const ensureAssistant = () => {
    const last = next[next.length - 1];
    if (last?.role === "assistant" && last.turn?.id === runId) {
      if (last.turn.phase !== "working") {
        next[next.length - 1] = {
          ...last,
          turn: { ...last.turn, phase: "working" },
        };
      }
      return next[next.length - 1];
    }
    const assistant: ChatMessage = {
      id: `${runId}:recovered`,
      role: "assistant",
      content: "",
      parts: [],
      turn: { id: runId, phase: "working", generation: 0 },
    };
    next.push(assistant);
    return assistant;
  };
  const dataObject = (value: unknown): Record<string, unknown> =>
    value && typeof value === "object" ? value as Record<string, unknown> : {};
  const appendPart = (kind: "text" | "reasoning", text: string) => {
    if (!text) return;
    const assistant = ensureAssistant();
    const parts = assistant.parts ? [...assistant.parts] : [];
    const last = parts[parts.length - 1];
    if (last?.kind === kind) {
      parts[parts.length - 1] = { ...last, text: last.text + text };
    } else {
      parts.push(kind === "text" ? { kind, text } : { kind, text });
    }
    assistant.parts = parts;
    if (kind === "text") assistant.content += text;
  };
  const upsertTool = (patch: Partial<ToolCall> & { call_id: string; name?: string }) => {
    const assistant = ensureAssistant();
    assistant.parts = upsertTimelineTool(assistant.parts ?? [], patch.call_id, patch);
  };
  let subagentActivity: ChatMessage["turn"];
  for (const event of events) {
    const data = dataObject(event.data);
    if (["model_request_started","model_attempt_reset","model_tool_progress","tool_started","tool_blocked","verification_started","reasoning_delta_batch","content_delta_batch"].includes(event.event_type)) {
      const assistant = ensureAssistant();
      assistant.turn = projectTurnProgress(assistant.turn,event.event_type,data,event.timestamp);
      assistant.parts = syncFileDraftParts(assistant.parts ?? [], assistant.turn, event.event_type);
      if (event.event_type === "model_request_started") {
        assistant.replayAttemptBaseParts = [...assistant.parts];
      } else if (event.event_type === "model_attempt_reset" && assistant.replayAttemptBaseParts) {
        assistant.parts = rewindModelAttemptParts(assistant.parts, assistant.replayAttemptBaseParts);
        assistant.content = assistant.parts.flatMap(part => part.kind === "text" ? [part.text] : []).join("");
      }
    }
    if (event.event_type === "subagent_started" || event.event_type === "subagent_completed" || event.event_type === "subagent_cancelled") {
      const assistant = ensureAssistant();
      const activity = assistant.turn!;
      const subagents = mergeSubagentEvent(activity.subagents, event.event_type, data, runId);
      if (subagents !== activity.subagents) {
        subagentActivity = { ...activity, subagents };
        assistant.turn = subagentActivity;
      }
      continue;
    }
    if (event.event_type === "content_delta_batch") {
      appendPart("text", typeof data.text === "string" ? data.text : "");
    } else if (event.event_type === "reasoning_delta_batch") {
      appendPart("reasoning", typeof data.text === "string" ? data.text : "");
    } else if (event.event_type === "tool_started") {
      const callId = typeof data.call_id === "string" ? data.call_id : `tool:${event.sequence}`;
      upsertTool({
        call_id: callId,
        name: typeof data.name === "string" ? data.name : "tool",
        args: data.arguments ? JSON.stringify(data.arguments, null, 2) : "",
        status: "running",
        toolKind: typeof data.tool_kind === "string" ? data.tool_kind : undefined,
        filePath: typeof data.file_path === "string" ? data.file_path : undefined,
        summary: typeof data.summary === "string" ? data.summary : undefined,
        meta: asObjectRecord(data.meta),
      });
    } else if (event.event_type === "tool_completed") {
      const callId = typeof data.call_id === "string" ? data.call_id : `tool:${event.sequence}`;
      upsertTool({
        call_id: callId,
        name: typeof data.name === "string" ? data.name : "tool",
        status: data.ok === false ? "error" : "ok",
        durationMs: typeof data.duration_ms === "number" ? data.duration_ms : undefined,
        detail: typeof data.summary === "string" ? data.summary : undefined,
        output: data.output,
        toolKind: typeof data.tool_kind === "string" ? data.tool_kind : undefined,
        filePath: typeof data.file_path === "string" ? data.file_path : undefined,
        summary: typeof data.summary === "string" ? data.summary : undefined,
        meta: asObjectRecord(data.meta),
      });
    }
  }
  if (subagentActivity) {
    for (let index = next.length - 1; index >= 0; index -= 1) {
      if (next[index].role === "user" && next[index].turn?.id === runId) {
        next[index].turn = subagentActivity;
        break;
      }
    }
  }
  return next;
}

function escapeXmlAttr(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/"/g, "&quot;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;");
}

// Record offsets in the displayed UTF-16 draft, including the one-unit chips.
// This also preserves the order of adjacent file and skill references.
function draftPositions(display: string) {
  const skills: number[] = [], mentions: number[] = [];
  for (const match of display.matchAll(/[\uE000\uE001]/g)) {
    (match[0] === "\uE000" ? skills : mentions).push(match.index);
  }
  return {skills, mentions};
}

function buildSkillContext(skill: ComposerSkillSelection, offset?: number): string {
  const position = offset === undefined ? "" : ` offset="${offset}"`;
  return `<skill-context id="${escapeXmlAttr(skill.id)}" name="${escapeXmlAttr(skill.name)}"${position}>
Please use the ${skill.name} skill.
</skill-context>`;
}

function normalizeSkillSelections(
  selectedSkills?: ComposerSkillSelection | ComposerSkillSelection[] | null,
): ComposerSkillSelection[] {
  if (!selectedSkills) return [];
  return Array.isArray(selectedSkills) ? selectedSkills : [selectedSkills];
}

function buildSkillContexts(skills: ComposerSkillSelection[], offsets: number[]): string {
  return skills.map((skill,i) => buildSkillContext(skill, offsets[i])).join("\n\n");
}

function buildMentionContexts(mentions: ComposerMention[], offsets: number[]): string {
  const blocks = mentions.filter((mention) => mention.kind !== "plan_mode" && mention.kind !== "goal").map((mention, index) => {
    const position = offsets[index] === undefined ? "" : ` offset="${offsets[index]}"`;
    if (mention.kind === "plugin") {
      return `<context-item index="${index + 1}" kind="plugin" id="${escapeXmlAttr(mention.id)}" name="${escapeXmlAttr(mention.name)}"${position}>Use this plugin's available capabilities when relevant to the request.</context-item>`;
    }
    const kind = mention.kind === "folder" ? "folder" : "file";
    const relPath = mention.relPath || mention.name;
    const lines = [
      `<context-item index="${index + 1}" kind="${kind}" path="${escapeXmlAttr(relPath)}" absolute_path="${escapeXmlAttr(mention.path)}"${position}>`,
      kind === "folder"
        ? "The user selected this folder as relevant context. Inspect it with file tools as needed; do not assume every file is already inlined."
        : "The user selected this file as relevant context. Read it with file tools if details are needed.",
      "</context-item>",
    ];
    return lines.join("\n");
  });

  return blocks.length ? ["<context-items>", blocks.join("\n\n"), "</context-items>"].join("\n") : "";
}

function buildPromptWithAttachments(text: string, attachments: ComposerAttachment[] = []): string {
  if (attachments.length === 0) return text;
  const blocks = attachments.map((attachment, index) => {
    const lines = [
      `<attachment index="${index + 1}" name="${attachment.name}" type="${attachment.mime}" kind="${attachment.kind}">`,
      `source: ${attachment.source}`,
      `size: ${attachment.size} bytes`,
    ];
    if (attachment.originalPath) {
      lines.push(`path: ${attachment.originalPath}`);
    }
    if (attachment.sha256) {
      lines.push(`sha256: ${attachment.sha256}`);
    }
    if (attachment.extractedText) {
      lines.push("", attachment.extractedText);
    } else {
      lines.push("", "Binary or unsupported file content was not read. Use file tools if deeper inspection is needed.");
    }
    lines.push("</attachment>");
    return lines.join("\n");
  });
  return [text || "\u8bf7\u67e5\u770b\u9644\u4ef6\u5185\u5bb9\u3002", "", "<attachments>", blocks.join("\n\n"), "</attachments>"].join("\n");
}

// Mount inside the wizard's Suspense boundary: on first launch the blank
// loading cover must not count as the main window's first usable frame.
function SplashReady() {
  useLayoutEffect(startHandoff, []);
  // The main window starts hidden behind the startup splash. Report readiness
  // once the first render has committed. Two rAFs mean the frame was painted,
  // but a hidden WebView may throttle rAF entirely, so a short timer races it;
  // whichever fires first sends the signal.
  useEffect(() => {
    let sent = false;
    let second = 0;
    const send = () => {
      if (sent) return;
      sent = true;
      void signalSplashReady().catch(() => {
        // The 8s fallback on the Rust side still reveals the window.
      });
    };
    const first = requestAnimationFrame(() => {
      second = requestAnimationFrame(send);
    });
    const timer = window.setTimeout(send, 50);
    return () => {
      sent = true;
      cancelAnimationFrame(first);
      cancelAnimationFrame(second);
      window.clearTimeout(timer);
    };
  }, []);
  return null;
}

export function App() {
  const messageSendMotion = useMessageSendMotionController();
  const sidebarPreferences = useSidebarPreferences((state) => state.preferences);
  const [sectionDialogFor, setSectionDialogFor] = useState<{ session: string | null } | null>(null);
  const pendingNewChatSectionRef = useRef<string | null>(null);
  useEffect(() => { void loadSidebarPreferences().catch((error) => message.error(i18n.t("appNotice.sidebarFailed", { error: String(error) }))); }, []);
  const [processDisclosureStore] = useState(() => new ProcessDisclosureStore());
  const { t } = useTranslation();
  const requestedSessionIdRef = useRef<string | null>(null);
  if (requestedSessionIdRef.current === null && typeof window !== "undefined") {
    const raw = window.location.hash.startsWith("#")
      ? window.location.hash.slice(1)
      : window.location.hash;
    const params = new URLSearchParams(raw);
    requestedSessionIdRef.current = params.get("session");
  }

  const [showOnboarding, setShowOnboarding] = useState(
    () => !localStorage.getItem("onboarding_complete")
  );
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const sessionsRef = useRef(sessions);
  sessionsRef.current = sessions;
  const [pinSession] = useState(() => createSessionPinController({
    read: () => sessionsRef.current, update: setSessions, persist: setSessionPinned,
  }));
  const [projects, setProjects] = useState<Project[]>([]);
  const [activeProjectPath, setActiveProjectPath] = useState<string | null>(null);
  useEffect(() => {
    void syncMobileDebugProject(activeProjectPath).catch(error => console.error("同步移动调试项目失败", error));
  }, [activeProjectPath]);
  const [projectMapOpenSignal, setProjectMapOpenSignal] = useState(0);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [detail, setDetail] = useState<SessionDetail | null>(null);
  const detailRef = useRef(detail);
  detailRef.current = detail;
  const historyRequest = useRef<SessionDetail | null>(null);
  const historyEpoch = useRef(0);
  const [historyOpen, setHistoryOpen] = useState<{ id: string; loading: boolean; error?: string } | null>(null);
  const [historyLoad, setHistoryLoad] = useState<{ base: SessionDetail; loading: boolean; error?: string } | null>(null);

  const [sessionPrefetch] = useState(() => createSessionPrefetch(async (id) => {
    const next = await getSessionDetail(id);
    const texts = (next.conversation ?? []).slice(-12).flatMap(message => [
      message.content,
      message.turn?.final_answer ?? "",
      ...message.parts.flatMap(part => "text" in part ? [part.text] : []),
    ]);
    // Renderer preparation is independent of history/auxiliary state recovery.
    void preloadMarkdownRenderers(texts).catch(() => {
      console.warn("history markdown renderer preload failed");
    });
    return next;
  }));
  const [view, setView] = useState<View>("start");
  const [visitedViews, setVisitedViews] = useState<View[]>([]);
  const [automationSlot, setAutomationSlot] = useState<HTMLDivElement | null>(null);
  const [databaseSlot, setDatabaseSlot] = useState<HTMLDivElement | null>(null);
  const [recentTasks, setRecentTasks] = useState<{ id: string; title: string }[]>([]);
  const [taskRequest, setTaskRequest] = useState<{ id: string; run?: import("./api").ScheduledRun } | null>(null);
  const taskChats = useRef(new Map<string, string>());
  const [selectedRun, setSelectedRun] = useState<{task:string;session:string} | null>(null);
  const taskId = view === "automation" ? taskRequest?.id : undefined;
  const plugins = usePluginContributions();
  const pluginMenuPages = useMemo(() => pluginMoreMenuPages(plugins), [plugins]);
  const activePluginPage = pluginMenuPages.find(page => page.id === view);
  const isPluginMenuView = view.startsWith("plugin:");
  const [frame, setFrame] = useState(() => createTranscriptFrame([]));
  const frameRef = useRef(frame);
  const messagesRef = useRef<ChatMessage[]>([]);
  const setMessages = useCallback((next: ChatMessage[], textOnly = false) => {
    messagesRef.current = next;
    if (textOnly && frameRef.current.publishText(next)) return;
    if (frameRef.current.initial === next && frameRef.current.read() === next) return;
    frameRef.current = createTranscriptFrame(next);
    setFrame(frameRef.current);
  }, []);
  // FIFO queue of tool-approval requests awaiting the user's decision.
  const [approvals, setApprovals] = useState<ApprovalRequest[]>([]);
  // FIFO queues of `ask_user_question` sets, isolated by session. The backend
  // waits for an answer indefinitely, so switching conversations hides a
  // queue without losing it; a card leaves its own queue only when answered,
  // skipped, cancelled, or completed.
  const [questionsBySession, setQuestionsBySession] = useState<
    Map<string, readonly QuestionRequest[]>
  >(() => new Map());
  // True while an agent run is streaming. Used to gate new submissions (you
  // can't send a new message mid-output) and to show a busy send button. The
  // run itself is async on the backend, so the UI never freezes — approvals,
  // scrolling and navigation stay responsive while this is true.
  const [runningSessionIds, setRunningSessionIds] = useState<Set<string>>(() => new Set());
  const [stoppingRunIds, setStoppingRunIds] = useState<Set<string>>(() => new Set());
  const [planMode, setPlanMode] = useState<boolean | null>(false);
  const [modePreviews, setModePreviews] = useState<ReadonlyMap<string, ConversationModePreview>>(() => new Map());
  const dismissedPlanReviewsRef = useRef<Map<string, string>>(loadDismissedPlanReviews());
  const rememberDismissedPlanReview = useCallback((sessionId: string, proposalId: string) => {
    dismissedPlanReviewsRef.current.set(sessionId, proposalId);
    saveDismissedPlanReviews(dismissedPlanReviewsRef.current);
  }, []);
  const updateModePreview = useCallback((key: string, update: (current: ConversationModePreview) => ConversationModePreview) => {
    setModePreviews((previous) => updateConversationModePreview(previous, key, update));
  }, []);
  const goalRequests = useRef(new Map<string, symbol>());
  const updateSessionGoal = useCallback(async (id: string, request: () => Promise<SessionGoal | null>) => {
    const token = Symbol();
    goalRequests.current.set(id, token);
    try {
      const goal = await request();
      if (goalRequests.current.get(id) === token) {
        updateModePreview(id, (current) => ({ ...current, goal: goal ?? undefined }));
      }
    } finally {
      if (goalRequests.current.get(id) === token) goalRequests.current.delete(id);
    }
  }, [updateModePreview]);
  const refreshSessionGoal = useCallback((id: string) => {
    void updateSessionGoal(id, () => getSessionGoal(id)).catch((error) => console.error("Cannot load session goal", error));
  }, [updateSessionGoal]);
  // The session id of the in-flight run, set as soon as the backend announces
  // it (session_registered) — used for the manual stop button and to navigate
  // into the still-running session.
  const [activePendingRunKey, setActivePendingRunKey] = useState<string | null>(null);
  const runSession = selectedRun?.task === taskId ? selectedRun?.session : undefined;
  const taskChatKey = taskId ? runSession ?? taskChats.current.get(taskId) ?? null : null;
  const taskChatReady = !!taskId && taskChatKey === (activePendingRunKey ?? activeId);
  const chatVisible = view === "chat" || taskChatReady;

  useEffect(() => {
    if (["skills", "knowledge", "plugins", "automation", "settings", "database"].includes(view)) {
      setVisitedViews(current => current.includes(view) ? current : [...current, view]);
    }
  }, [view]);

  // The in-flight transcript, kept per-session in a ref so it SURVIVES
  // navigation. Leaving and returning to a running session restores its live
  // messages from here (not a lossy DB/timeline reload). Keyed by session id;
  // a not-yet-registered new run uses the "__pending__" key until its id is
  // known, then it is migrated.
  const liveTranscripts = useRef<Map<string, ChatMessage[]>>(new Map());
  const [contextUsageByKey, setContextUsageByKey] = useState<Map<string, ContextUsageSnapshot>>(
    () => new Map()
  );
  // Always-current activeId, readable from inside the long-lived run handler.
  const activeIdRef = useRef<string | null>(null);
  // A remembered sidebar selection is not necessarily an open conversation.
  const visibleSessionIdRef = useRef<string | null>(null);
  visibleSessionIdRef.current = chatVisible && !activePendingRunKey ? activeId : null;
  const activePendingRunKeyRef = useRef<string | null>(null);
  const activeRunIdsRef = useRef<Map<string, string>>(new Map());
  useEffect(() => observeActions(view, () => {
    const session = activePendingRunKeyRef.current ?? visibleSessionIdRef.current;
    return session ? activeRunIdsRef.current.get(session) : null;
  }), [view]);
  const activeRunMissesRef = useRef<Map<string, number>>(new Map());
  const activeRunUpdatedAtRef = useRef<Map<string, number>>(new Map());
  // Exclusive cursors for durable run-event replay after a WebView reload.
  const activeRunEventCursorsRef = useRef<Map<string, number>>(new Map());
  const planModeChangeKeys = useRef(new Set<string>());
  const preflightAbortControllersRef = useRef<Map<string, AbortController>>(new Map());
  const runPhaseRef = useRef<Map<string, "preparing" | "starting" | "admitted">>(new Map());
  const projectSelectionRef = useRef<Promise<boolean> | null>(null);
  const navigationIntentRef = useRef(0);

  const [navState, setNavState] = useState({
    history: [] as { activeId: string | null; view: View; startAction?: "new-chat" }[],
    index: -1,
  });
  // 聊天页外层 key 只在真实导航时切换，避免 pending 会话注册为真实 id 时整页重挂载。
  const [chatFrameKey, setChatFrameKey] = useState("chat:initial");
  // A task owns its manual conversation, never the last selected sidebar chat.
  useLayoutEffect(() => {
    if (view !== "automation") return;
    const key = taskChatKey;
    const pending = key?.startsWith("__pending__:") ? key : null;
    const session = pending ? null : key ?? null;
    activePendingRunKeyRef.current = pending;
    setActivePendingRunKey(pending);
    activeIdRef.current = session;
    setActiveId(session);
    setChatFrameKey(`chat:${key ?? taskId ?? "pending"}`);
    setMessages(key ? liveTranscripts.current.get(key) ?? [] : []);
  }, [view, taskId, runSession]);

  const showScheduledRun = useCallback((task:string,run:import("./api").ScheduledRun | null) => {
    if (task !== taskId) return;
    setSelectedRun(old => run ? old?.session === run.sessionId && old.task===task ?
      old : {task,session:run.sessionId} : null);
    if (!run) return;
    const {sessionId,runId,finished} = run;
    if (!finished && !activeRunIdsRef.current.has(sessionId)) {
      activeRunIdsRef.current.set(sessionId,runId);
      setRunningSessionIds(old => new Set([...old,sessionId]));
    }
  }, [taskId]);

  // Load projects + sessions + the active project on startup. A WebView reload
  // does not restart the Rust runtime, so discover unfinished backend runs before
  // choosing the initial view and reattach the UI to their session.
  useEffect(() => {
    listProjects().then(setProjects).catch(() => setProjects([]));
    getActiveProject().then(setActiveProjectPath).catch(() => {});
    void Promise.allSettled([listSessions(), listActiveRuns()]).then(([sessionsResult, runsResult]) => {
      const nextSessions = sessionsResult.status === "fulfilled" ? sessionsResult.value : [];
      const activeRuns: ActiveRun[] = runsResult.status === "fulfilled" ? runsResult.value : [];
      const activeRunMap = new Map(activeRuns.map((run) => [run.session_id, run.run_id]));
      activeRunIdsRef.current = activeRunMap;
      setRunningSessionIds(new Set(activeRunMap.keys()));
      setSessions(nextSessions);

      const requested = requestedSessionIdRef.current;
      const automationId = new URLSearchParams(window.location.hash.slice(1)).get("automation");
      if (automationId) {
        setTaskRequest({ id: automationId });
        setView("automation");
        setNavState({ history: [{ activeId: null, view: "automation" }], index: 0 });
        return;
      }
      const requestedMatch = nextSessions.find((session) => session.id === requested) ?? null;
      const activeRequested = requested && activeRunMap.has(requested) ? requested : null;
      const recoveredSessionId = activeRequested ?? activeRuns[0]?.session_id ?? null;
      const initialId = recoveredSessionId ?? requestedMatch?.id ?? nextSessions[0]?.id ?? null;
      if (!initialId) return;

      const shouldOpenChat = Boolean(activeRunMap.has(initialId) || requestedMatch);
      setActiveId(initialId);
      if (shouldOpenChat) {
        setChatFrameKey(`chat:${initialId}`);
      }
      setNavState({
        history: [{ activeId: initialId, view: shouldOpenChat ? "chat" : "start" }],
        index: 0,
      });
      if (shouldOpenChat) {
        setView("chat");
      }
    });
  }, []);

  // A completed wizard needs a stored provider key, even if chat has no model.
  // A key saved midway through the wizard does not complete the remaining steps.
  useEffect(() => {
    if (!localStorage.getItem("onboarding_complete")) return;
    let active = true;
    listHarnessProviders()
      .then((providers) => {
        if (!active || providers.some(provider => provider.enabled && provider.hasApiKey)) return;
        localStorage.removeItem("onboarding_complete");
        setShowOnboarding(true);
      })
      .catch(() => {
        // Backend unreachable (e.g. browser preview): keep the local flag.
      });
    return () => { active = false; };
  }, []);

  const activeSessionRevision = sessions.find(session => session.id === activeId)?.updated_at ?? 0;
  useEffect(() => {
    // Speculative work only: no visible state, no plan-mode admission, no toast.
    if (view === "start" && activeId && !activePendingRunKey) {
      sessionPrefetch.warm(activeId, activeSessionRevision);
    }
  }, [activeId, activeSessionRevision, view, activePendingRunKey, sessionPrefetch]);

  useEffect(() => {
    activeIdRef.current = activeId;
    historyEpoch.current += 1;
    if (!chatVisible || (!activeId && !activePendingRunKey)) {
      setDetail(null);
      setPlanMode(false);
      return;
    }
    // A new run still carries the previous activeId until session_registered.
    // Keep its explicitly requested mode, never hydrate the old conversation.
    if (activePendingRunKey) {
      setDetail(null);
      return;
    }
    if (!activeId) return;
    let cancelled = false;
    if (activeRunIdsRef.current.has(activeId)) sessionPrefetch.invalidate(activeId);
    if (!sessionPrefetch.peek(activeId, activeSessionRevision)) setHistoryOpen({ id: activeId, loading: true });
    const epoch = historyEpoch.current;
    sessionPrefetch.take(activeId, activeSessionRevision)
      .then((next) => {
        if (cancelled || historyEpoch.current !== epoch) return;
        setDetail(next);
        if (next.summary.id === activeId && !activePendingRunKeyRef.current) {
          setMessages(liveTranscripts.current.get(activeId) ?? mapConversationToChatMessages(next.conversation ?? []));
        }
        setHistoryOpen(null);
        const snapshot = next.context_usage;
        if (snapshot) {
          setContextUsageByKey((prev) => {
            // A live event may have arrived while the detail request was in
            // flight. Restore only an absent buffer, never overwrite it.
            if (prev.has(activeId)) return prev;
            const restored = new Map(prev);
            restored.set(activeId, snapshot);
            return restored;
          });
        }
      })
      .catch(error => {
        if (!cancelled && historyEpoch.current === epoch) setHistoryOpen({ id: activeId, loading: false, error: String(error) });
      });
    setPlanMode(null);
    const sessionId = activeId;
    getPlanReview(sessionId)
      .then(({ active: next, proposal }) => {
        if (cancelled) return;
        setPlanMode(next);
        if (activeRunIdsRef.current.has(sessionId)) return;
        updateModePreview(sessionId, (current) => ({
          ...current,
          plan: next && proposal
            ? settlePlanPreview(
              current.plan,
              proposal.id,
              true,
              proposal,
              dismissedPlanReviewsRef.current.get(sessionId) ?? null,
            )
            : next ? current.plan : undefined,
        }));
      })
      .catch(() => {
        if (cancelled) return;
        setPlanMode(null);
        // Auxiliary display state is optional while browsing history. Unknown
        // is not false; the backend still checks it when a run is submitted.
      });
    return () => { cancelled = true; };
  }, [activeId, view, chatVisible, activePendingRunKey, updateModePreview]);

  useEffect(() => {
    if (chatVisible && activeId && !activePendingRunKey) {
      refreshSessionGoal(activeId);
    }
  }, [activeId, view, chatVisible, activePendingRunKey, refreshSessionGoal]);


  useEffect(() => {
    activePendingRunKeyRef.current = activePendingRunKey;
  }, [activePendingRunKey]);

  // Populate the chat view when the active session changes. Two sources:
  // 1. If this session has a live (in-flight or just-finished) transcript in
  //    the ref, restore it verbatim — leaving and returning to a RUNNING
  //    session shows exactly what was streaming, no lossy reload.
  // 2. Otherwise load the reconstructed, styled conversation from the backend
  //    (tool cards / reasoning / text), so a past session looks as it did live.
  useEffect(() => {
    if (!chatVisible || !activeId) return;

    // A brand-new run is seeding/streaming under a pending key while `activeId`
    // still points at the previously-active (global-latest) session. Don't load
    // that old session's conversation over the pending transcript — the run's
    // `session_registered` event will set the real id and re-run this effect.
    if (activePendingRunKeyRef.current) return;

    const live = liveTranscripts.current.get(activeId);
    if (live) {
      setMessages(live);
      return;
    }

    if (!detail || detail.summary.id !== activeId) return;
    const mapped = mapConversationToChatMessages(detail.conversation ?? []);
    // Don't clobber a live transcript that appeared while loading.
    if (!liveTranscripts.current.get(activeId)) {
      setMessages(mapped);
    }
  }, [view, chatVisible, activeId, detail]);

  const loadOlderHistory = useCallback(async () => {
    const base = detailRef.current;
    const cursor = base?.history_page?.older_cursor;
    if (!base || !cursor || historyRequest.current === base) return;
    const sessionId = base.summary.id;
    const epoch = historyEpoch.current;
    const live = liveTranscripts.current.get(sessionId);
    const isBusy = () => historyEpoch.current !== epoch || activeRunIdsRef.current.has(sessionId) || !!activePendingRunKeyRef.current;
    if (!canApplyHistoryPage(base, detailRef.current, activeIdRef.current, isBusy())) return;
    historyRequest.current = base;
    setHistoryLoad({ base, loading: true });
    try {
      const older = await getSessionDetail(sessionId, cursor);
      if (!canApplyHistoryPage(base, detailRef.current, activeIdRef.current, isBusy())
        || liveTranscripts.current.get(sessionId) !== live) return;
      const merged = mergeSessionHistory(base, older);
      if (live) {
        const combined = prependHistoryMessages(mapConversationToChatMessages(older.conversation ?? []), live);
        liveTranscripts.current.set(sessionId, combined);
      }
      setDetail(merged);
    } catch (error) {
      if (canApplyHistoryPage(base, detailRef.current, activeIdRef.current, isBusy())) {
        setHistoryLoad({ base, loading: false, error: String(error) });
      }
    } finally {
      if (historyRequest.current === base) historyRequest.current = null;
      setHistoryLoad(previous => previous?.base === base && previous.loading ? null : previous);
    }
  }, []);

  const reloadHistory = useCallback(async (full = false) => {
    const id = activeIdRef.current;
    if (!id || activeRunIdsRef.current.has(id) || activePendingRunKeyRef.current) return;
    const epoch = ++historyEpoch.current;
    setHistoryOpen({ id, loading: true });
    try {
      sessionPrefetch.invalidate(id);
      const next = await getSessionDetail(id, undefined, !full);
      if (activeIdRef.current !== id || historyEpoch.current !== epoch
        || activeRunIdsRef.current.has(id) || activePendingRunKeyRef.current) return;
      liveTranscripts.current.delete(id);
      setDetail(next);
      setHistoryOpen(null);
    } catch (error) {
      if (activeIdRef.current === id && historyEpoch.current === epoch) {
        setHistoryOpen({ id, loading: false, error: String(error) });
      }
    } finally {
      if (historyEpoch.current === epoch) {
        setHistoryOpen(previous => previous?.id === id && previous.loading ? null : previous);
      }
    }
  }, []);

  // The active project's display name (folder name), for the StartView header.
  const activeProjectName = useMemo(() => {
    const p = projects.find((p) => p.path === activeProjectPath);
    return p?.name ?? "";
  }, [projects, activeProjectPath]);
  const activeSession = useMemo(
    () => sessions.find((s) => s.id === activeId) ?? null,
    [activeId, sessions]
  );

  // Header title bound strictly to the current session identity. A brand-new run
  // streams under a pending key while `activeId` still points at the previously
  // active (startup-preselected) session; showing that old session's title (or a
  // stale `detail` left over from the prior session) is the "old title flashes on
  // a new chat" bug. Fall back to `detail` only when it belongs to `activeId`.
  const headerTitle = useMemo<string | null>(() => {
    if (activePendingRunKey) return null;
    if (activeSession?.title) return activeSession.title;
    if (detail && detail.summary.id === activeId) return detail.summary.title;
    return null;
  }, [activePendingRunKey, activeSession, detail, activeId]);

  const navigateTo = useCallback((newActiveId: string | null, newView: View, startAction?: "new-chat") => {
    navigationIntentRef.current++;
    pendingNewChatSectionRef.current = null;
    if (newActiveId === activeId && newView === view && navState.history[navState.index]?.startAction === startAction) {
      return;
    }

    const history = newView === "chat" && newActiveId && !activeRunIdsRef.current.has(newActiveId)
      ? sessionPrefetch.peek(newActiveId, sessions.find(s => s.id === newActiveId)?.updated_at ?? 0)
      : undefined;
    runUiTransition(() => {
      activeIdRef.current = newActiveId;
      setActiveId(newActiveId);
      setView(newView);
      if (newView === "chat") {
        setChatFrameKey(`chat:${newActiveId ?? "pending"}`);
      }
      if (history) setDetail(history);
      setMessages(newView === "chat" && newActiveId
        ? liveTranscripts.current.get(newActiveId) ?? (history ? mapConversationToChatMessages(history.conversation ?? []) : [])
        : []);
      activePendingRunKeyRef.current = null;
      setActivePendingRunKey(null);
      setNavState((prev) => {
        const newHistory = prev.index < 0 ? [{ activeId, view }] : prev.history.slice(0, prev.index + 1);
        newHistory.push({ activeId: newActiveId, view: newView, startAction });
        return { history: newHistory, index: newHistory.length - 1 };
      });
    });
  }, [activeId, view, sessionPrefetch, sessions, navState]);

  useEffect(() => {
    const reopen = (event: Event) => {
      const url = (event as CustomEvent<string>).detail;
      if (view !== "settings" || !/^https?:\/\//i.test(url)) return;
      if (!activeId) { message.error(t("settings.browser.noSession")); return; }
      sessionStorage.setItem("workspace-browser-reopen", JSON.stringify({sessionId:activeId, url}));
      navigateTo(activeId, "chat");
    };
    window.addEventListener("deepagent:reopen-browser", reopen);
    return () => window.removeEventListener("deepagent:reopen-browser", reopen);
  }, [activeId,navigateTo,view,t]);

  const goBack = useCallback(() => {
    navigationIntentRef.current++;
    pendingNewChatSectionRef.current = null;
    runUiTransition(() => {
      activePendingRunKeyRef.current = null;
      setActivePendingRunKey(null);
      setNavState((prev) => {
        if (prev.index > 0) {
          const item = prev.history[prev.index - 1];
          activeIdRef.current = item.activeId;
          setActiveId(item.activeId);
          setView(item.view);
          if (item.view === "chat") {
            setChatFrameKey(`chat:${item.activeId ?? "pending"}`);
          }
          setMessages([]);
          return { ...prev, index: prev.index - 1 };
        }

        // Fallback: if there's no history to go back to, just return to the start view
        activeIdRef.current = null;
        setActiveId(null);
        setView("start");
        setMessages([]);
        return prev;
      });
    });
  }, []);

  const goForward = useCallback(() => {
    navigationIntentRef.current++;
    pendingNewChatSectionRef.current = null;
    runUiTransition(() => {
      activePendingRunKeyRef.current = null;
      setActivePendingRunKey(null);
      setNavState((prev) => {
        if (prev.index < prev.history.length - 1) {
          const item = prev.history[prev.index + 1];
          activeIdRef.current = item.activeId;
          setActiveId(item.activeId);
          setView(item.view);
          if (item.view === "chat") {
            setChatFrameKey(`chat:${item.activeId ?? "pending"}`);
          }
          setMessages([]);
          return { ...prev, index: prev.index + 1 };
        }
        return prev;
      });
    });
  }, []);

  const onSelect = useCallback(
    (id: string) => {
      navigateTo(id, "chat");
    },
    [navigateTo]
  );

  // Switch the active project (agent ops + new sessions attach here).
  const onSelectProject = useCallback((path: string | null) => {
    navigationIntentRef.current++;
    const previous = projectSelectionRef.current;
    const selection = (async () => {
      if (previous) await previous;
      try {
        await setActiveProject(path);
        setActiveProjectPath(path);
        return true;
      } catch (error) {
        message.error(i18n.t("appNotice.switchFailed", { error: String(error) }));
        return false;
      }
    })();
    projectSelectionRef.current = selection;
    void selection.then(() => {
      if (projectSelectionRef.current === selection) projectSelectionRef.current = null;
    });
    return selection;
  }, []);

  // New drafts inherit a conversation's persisted path, never its display name
  // or the unrelated global project selection. Keep the conversation visible
  // until the backend has accepted the new draft's directory.
  const onNewChat = useCallback(async (projectPath?: string | null): Promise<boolean> => {
    const request = ++navigationIntentRef.current;
    try {
      let path = projectPath;
      if (path === undefined) {
        path = activeProjectPath;
        if (view === "chat" && activeId) {
          const cached = detailRef.current;
          const session = cached?.summary.id === activeId ? cached
            : await sessionPrefetch.take(activeId, sessions.find(item => item.id === activeId)?.updated_at ?? 0);
          if (session.summary.id !== activeId) throw new Error(i18n.t("appNotice.sessionMismatch"));
          path = session.project_path?.trim() ? session.project_path : null;
        }
      }
      if (navigationIntentRef.current !== request) return false;
      const selection = onSelectProject(path);
      const selectionIntent = navigationIntentRef.current;
      if (!(await selection) || navigationIntentRef.current !== selectionIntent) return false;
      navigateTo(null, "start", "new-chat");
      return true;
    } catch (error) {
      if (navigationIntentRef.current === request) message.error(i18n.t("appNotice.createFailed", { error: String(error) }));
      return false;
    }
  }, [activeProjectPath, activeId, view, sessions, sessionPrefetch, navigateTo, onSelectProject]);

  const onNewSectionChat = useCallback(async (sectionId: string) => {
    if (await onNewChat()) pendingNewChatSectionRef.current = sectionId;
  }, [onNewChat]);

  // Reload the sessions + projects lists (after a run/fork changes them).
  const refreshSessions = useCallback(() => {
    queryDispatcher.invalidate();
    return Promise.all([
      listSessions().then(setSessions),
      listProjects().then(setProjects),
    ]).catch(() => {});
  }, []);

  // Reconcile the renderer with runs that continue in Rust after a WebView
  // reload. SQLite is the durable source of truth; the backend revision wait
  // only wakes this cursor-based replay loop. Ordinary history browsing remains
  // event- and navigation-driven. Two consecutive misses avoid clearing a
  // live run during a short SQLite/event race.
  useEffect(() => {
    if (runningSessionIds.size === 0) return;
    let disposed = false;
    let inFlight = false;

    const pollActiveRuns = async () => {
      if (disposed || inFlight) return;
      inFlight = true;
      try {
        const observed = await listActiveRuns();
        if (disposed) return;

        const observedMap = new Map(observed.map((run) => [run.session_id, run.run_id]));
        const observedUpdatedAt = new Map(observed.map((run) => [run.session_id, run.updated_at]));
        const previousMap = new Map(activeRunIdsRef.current);
        const effectiveMap = new Map(observedMap);
        const finalizedSessionIds: string[] = [];
        const changedSessionIds = observed
          .filter((run) => activeRunUpdatedAtRef.current.get(run.session_id) !== run.updated_at)
          .map((run) => run.session_id);

        for (const [sessionId, runId] of previousMap) {
          if (observedMap.has(sessionId)) {
            activeRunMissesRef.current.delete(sessionId);
            continue;
          }
          const misses = (activeRunMissesRef.current.get(sessionId) ?? 0) + 1;
          if (misses >= 2) {
            activeRunMissesRef.current.delete(sessionId);
            finalizedSessionIds.push(sessionId);
          } else {
            activeRunMissesRef.current.set(sessionId, misses);
            effectiveMap.set(sessionId, runId);
          }
        }

        for (const sessionId of observedMap.keys()) {
          activeRunMissesRef.current.delete(sessionId);
        }
        // Keep finalizing runs observable until their last transcript is committed.
        // Changing runningSessionIds here disposes this effect during the detail IPC.
        for (const [sessionId, runId] of effectiveMap) {
          activeRunIdsRef.current.set(sessionId, runId);
        }

        // Rehydrate the visible transcript from the durable run ledger. The
        // live `chat://event` listener belongs to the old WebView after a
        // refresh, so polling the run state alone is insufficient. Each run is
        // replayed once from its session projection, then only its new event
        // suffix is fetched by sequence.
        const recovered = await Promise.all(
          observed.filter((run) => {
            const transcript = liveTranscripts.current.get(run.session_id);
            const tail = transcript?.[transcript.length - 1];
            return !runPhaseRef.current.has(run.run_id) &&
              !(tail?.turn?.id === run.run_id && tail.turn.phase === "settled");
          }).map(async (run) => {
            const previousCursor = activeRunEventCursorsRef.current.get(run.run_id);
            let base = liveTranscripts.current.get(run.session_id);
            const baseline = base;
            if (!base && previousCursor === undefined) {
              try {
                const detail = await getSessionDetail(run.session_id);
                // The current run's partial assistant projection overlaps the
                // ledger prefix. Rebuild that run once, keeping older turns.
                base = mapConversationToChatMessages(detail.conversation ?? [])
                  .filter(message => message.role !== "assistant" || message.turn?.id !== run.run_id);
              } catch {
                base = [];
              }
            }
            const events = await runEvents(
              run.run_id,
              previousCursor === undefined ? undefined : Math.max(0, previousCursor),
            );
            const messages = replayRunEvents(base ?? [], events, run.run_id, runPhaseRef.current.has(run.run_id));
            const cursor = events.length ? Math.max(...events.map((event) => event.sequence)) : previousCursor ?? 0;
            return { runId: run.run_id, sessionId: run.session_id, messages, baseline, cursor };
          })
        );
        if (disposed) return;
        for (const result of recovered) {
          // A live callback or a newer run may have taken ownership during IPC.
          // Only advance the durable cursor together with its accepted projection.
          if (runPhaseRef.current.has(result.runId) ||
            activeRunIdsRef.current.get(result.sessionId) !== result.runId ||
            liveTranscripts.current.get(result.sessionId) !== result.baseline) continue;
          activeRunEventCursorsRef.current.set(result.runId, result.cursor);
          liveTranscripts.current.set(result.sessionId, result.messages);
          if (activeIdRef.current === result.sessionId) {
            messagesRef.current = result.messages;
            setMessages(result.messages);
          }
        }

        // The persisted conversation is authoritative after a reload. Refresh
        // active sessions and sessions whose run just reached a terminal state.
        const detailIds = [...new Set([...changedSessionIds, ...finalizedSessionIds])]
          .filter((sessionId) => !runPhaseRef.current.has(effectiveMap.get(sessionId) ?? ""));
        const details = await Promise.all(
          detailIds.map(async (sessionId) => {
            try {
              return { sessionId, detail: await getSessionDetail(sessionId) };
            } catch {
              return { sessionId, detail: null };
            }
          })
        );
        if (disposed) return;
        for (const result of details) {
          const sessionId = result.sessionId;
          if (activeRunIdsRef.current.get(sessionId) !== (effectiveMap.get(sessionId) ?? previousMap.get(sessionId))) continue;
          if (!result.detail) {
            // Keep a just-finished run under observation until its final
            // persisted conversation can be read successfully.
            if (finalizedSessionIds.includes(sessionId)) {
              const runId = previousMap.get(sessionId);
              if (runId) {
                activeRunMissesRef.current.set(sessionId, 1);
              }
            }
            continue;
          }
          if (observedUpdatedAt.has(sessionId)) {
            activeRunUpdatedAtRef.current.set(sessionId, observedUpdatedAt.get(sessionId)!);
          } else {
            activeRunUpdatedAtRef.current.delete(sessionId);
          }
          if (finalizedSessionIds.includes(sessionId)) {
            activeRunIdsRef.current.delete(sessionId);
            liveTranscripts.current.delete(sessionId);
          }
          if (activeIdRef.current === sessionId) {
            setDetail(result.detail);
            if (finalizedSessionIds.includes(sessionId)) {
              const settled = mapConversationToChatMessages(result.detail.conversation ?? []);
              messagesRef.current = settled;
              setMessages(settled);
            }
          }
        }
        const next = new Set(activeRunIdsRef.current.keys());
        setRunningSessionIds(previous =>
          next.size === previous.size && [...next].every(id => previous.has(id)) ? previous : next);
        if (finalizedSessionIds.length > 0) {
          for (const sessionId of finalizedSessionIds) {
            const runId = previousMap.get(sessionId);
            if (runId) activeRunEventCursorsRef.current.delete(runId);
          }
          await refreshSessions();
        }
      } catch {
        // A transient IPC/database failure must not make a live run look done.
      } finally {
        inFlight = false;
      }
    };

    const waitForAnyRun = async () => {
      const runIds = [...new Set(activeRunIdsRef.current.values())]
        .filter((runId) => !runPhaseRef.current.has(runId));
      if (runIds.length === 0) {
        return false;
      }
      await Promise.race(
        runIds.map((runId) =>
          waitForRunEvents(runId, activeRunEventCursorsRef.current.get(runId), 30_000),
        ),
      ).catch(() => {
        // A renderer refresh can cancel an in-flight invoke. The next loop
        // iteration will establish a fresh durable cursor.
      });
      return true;
    };

    const reconcile = async () => {
      await pollActiveRuns();
      while (!disposed) {
        if (!await waitForAnyRun()) break;
        if (!disposed) await pollActiveRuns();
      }
    };

    void reconcile();
    return () => {
      disposed = true;
    };
  }, [runningSessionIds, refreshSessions]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    import("@tauri-apps/api/event")
      .then((mod) =>
        mod.listen<SessionCompletedPayload>("session://completed", (event) => {
          const payload = event.payload;
          if (
            payload.session_id &&
            (!activeRunIdsRef.current.has(payload.session_id) ||
              activeRunIdsRef.current.get(payload.session_id) === payload.run_id)
          ) {
            activeRunIdsRef.current.delete(payload.session_id);
            activeRunMissesRef.current.delete(payload.session_id);
            activeRunUpdatedAtRef.current.delete(payload.session_id);
            setRunningSessionIds((prev) => {
              const next = new Set(prev);
              next.delete(payload.session_id as string);
              return next;
            });
          }
          if (payload.session_id) {
            if (visibleSessionIdRef.current === payload.session_id) {
              refreshSessionGoal(payload.session_id);
            }
            setQuestionsBySession((prev) =>
              clearQuestionSession(prev, payload.session_id as string)
            );
          }
          refreshSessions();
        })
      )
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [refreshSessions]);

  useEffect(() => {
    window.addEventListener(ARCHIVE_CHANGED_EVENT, refreshSessions);
    return () => window.removeEventListener(ARCHIVE_CHANGED_EVENT, refreshSessions);
  }, [refreshSessions, refreshSessionGoal]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    import("@tauri-apps/api/event")
      .then((mod) =>
        mod.listen<SessionTitleUpdatedPayload>("session://title-updated", (event) => {
          const payload = event.payload;
          setSessions((prev) =>
            prev.map((session) =>
              session.id === payload.session_id ? { ...session, title: payload.title } : session
            )
          );
          setDetail((prev) =>
            prev && prev.summary.id === payload.session_id
              ? { ...prev, summary: { ...prev.summary, title: payload.title } }
              : prev
          );
          refreshSessions();
        })
      )
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [refreshSessions]);

  useEffect(() => {
    const onOpenAutomation = () => navigateTo(activeIdRef.current, "automation");
    const openLinkedTask = () => {
      const id = new URLSearchParams(window.location.hash.slice(1)).get("automation");
      if (id) { setTaskRequest({ id }); onOpenAutomation(); }
    };
    window.addEventListener("hashchange", openLinkedTask);
    let stale = false;
    let sequence = 0;
    const stop = "__TAURI_INTERNALS__" in window && import("@tauri-apps/api/event").then(({listen}) =>
      listen<[string,string]>("deepagent:open-scheduled-run", async ({payload:[id,runId]})=>{
        const request = ++sequence;
        try {
          const run = await (await import("./api")).getScheduledRun(id,runId);
          if (!stale && request===sequence) {
            setTaskRequest({id,run});
            onOpenAutomation();
          }
        } catch { if (!stale && request===sequence) { setTaskRequest({id}); onOpenAutomation(); } }
      }));
    window.addEventListener(OPEN_AUTOMATION_EVENT, onOpenAutomation);
    return () => {
      window.removeEventListener("hashchange", openLinkedTask);
      stale = true;
      if (stop) void stop.then(unlisten=>unlisten()).catch(()=>{});
      window.removeEventListener(OPEN_AUTOMATION_EVENT, onOpenAutomation);
    };
  }, [navigateTo]);

  // Open the native folder picker, then open the chosen folder as a project,
  // make it active, and refresh the project list.
  const openProjectFolder = useCallback(async (path: string) => {
    const project = await addProject(path);
    setActiveProjectPath(project.path);
    setProjects(await listProjects());
  }, []);
  const onAddProject = useCallback(() => {
    pickProjectFolder().then(path => path ? openProjectFolder(path) : undefined)
      .catch(error => message.error(i18n.t("appNotice.openProjectFailed", { error: String(error) })));
  }, [openProjectFolder]);
  const onCreateProject = useCallback(async (parent: string | null, name: string) => {
    const project = await createProject(parent, name);
    setActiveProjectPath(project.path);
    setProjects(await listProjects());
  }, []);
  const [createProjectOpen, setCreateProjectOpen] = useState(false);
  const [skydiveOpen, setSkydiveOpen] = useState(false);
  useEffect(() => { void loadGitUiSettings().catch(error => console.warn("Load Git preferences failed", error)); }, []);

  // Close (remove) a project from the sidebar; its sessions stay in the DB.
  // Refresh the project list and the active-project pointer afterwards.
  const onRemoveProject = useCallback((path: string) => {
    removeProject(path)
      .then(() => Promise.all([listProjects(), getActiveProject(), listSessions()]))
      .then(([ps, active, nextSessions]) => {
        setProjects(ps);
        setActiveProjectPath(active);
        setSessions(nextSessions);
        if (activeId && !nextSessions.some((s) => s.id === activeId)) {
          setActiveId(null);
          setDetail(null);
          setMessages([]);
          setView("start");
        }
        message.success(i18n.t("appNotice.removed"));
      })
      .catch((err) => {
        message.error(i18n.t("appNotice.removeFailed", { error: String(err) }));
      });
  }, [activeId]);

  const onPinSession = useCallback(
    (sessionId: string, pinned: boolean) => {
      pinSession(sessionId, pinned)
        .then(() => {
          message.success(pinned ? i18n.t("appNotice.pinned") : i18n.t("appNotice.unpinned"));
        })
        .catch((err) => {
          message.error(i18n.t("appNotice.pinFailed", { error: String(err) }));
        });
    },
    [pinSession]
  );

  const onArchiveSession = useCallback(
    (sessionId: string) => {
      archiveConversation(sessionId)
        .then((archived) => {
          refreshSessions();
          if (activeId === sessionId) {
            setActiveId(null);
            setDetail(null);
            setMessages([]);
            setView("start");
          }
          message.success(archived ? i18n.t("appNotice.archived") : i18n.t("appNotice.alreadyArchived"));
        })
        .catch((err) => {
          message.error(i18n.t("appNotice.archiveFailed", { error: String(err) }));
        });
    },
    [activeId, refreshSessions]
  );

  const onArchiveAllSessions = useCallback(() => {
    archiveAllConversations()
      .then((archivedCount) => {
        refreshSessions();
        if (activeId) {
          setActiveId(null);
          setDetail(null);
          setMessages([]);
          setView("start");
        }
        message.success(
          archivedCount > 0 ? i18n.t("appNotice.archiveCount", { count: archivedCount }) : i18n.t("appNotice.noChats")
        );
      })
      .catch((err) => {
        message.error(i18n.t("appNotice.archiveFailed", { error: String(err) }));
      });
  }, [activeId, refreshSessions]);

  const onArchiveSection = useCallback(async (sectionId: string) => {
    const membership = useSidebarPreferences.getState().preferences.session_sections;
    const ids = sessions.filter((session) => membership[session.id] === sectionId).map((session) => session.id);
    const results = await Promise.allSettled(ids.map((id) => archiveConversation(id)));
    await refreshSessions();
    if (ids.some((id, index) => id === activeIdRef.current && results[index].status === "fulfilled")) {
      setDetail(null);
      navigateTo(null, "start");
    }
    const errors = results.filter((result) => result.status === "rejected");
    if (errors.length) throw new Error(i18n.t("appNotice.partialArchive", {
      error: errors.map((result) => String(result.reason)).join("\n"),
    }));
    message.success(ids.length ? i18n.t("appNotice.archiveCount", { count: ids.length }) : i18n.t("appNotice.noChats"));
  }, [sessions, refreshSessions, navigateTo]);

  const onPinProject = useCallback(
    (path: string, pinned: boolean) => {
      setProjectPinned(path, pinned)
        .then(() => refreshSessions())
        .then(() => {
          message.success(pinned ? i18n.t("appNotice.projectPinned") : i18n.t("appNotice.projectUnpinned"));
        })
        .catch((err) => {
          message.error(i18n.t("appNotice.pinFailed", { error: String(err) }));
        });
    },
    [refreshSessions]
  );

  const onOpenProject = useCallback((path: string) => {
    openProjectInFileManager(path).catch((err) => {
      message.error(i18n.t("appNotice.openFailed", { error: String(err) }));
    });
  }, []);

  const onOpenProjectMap = useCallback((path: string) => {
    onSelectProject(path);
    setProjectMapOpenSignal((n) => n + 1);
    if (view !== "chat" && view !== "start") {
      setView("start");
    }
  }, [view, onSelectProject]);

  const onEditProject = useCallback(
    async (path: string, name: string, folder: string) => {
      const moved = folder !== path;
      if (moved) await setProjectFolder(path, folder);
      await renameProject(folder, name);
      if (moved && activeProjectPath === path) {
        await setActiveProject(folder);
        setActiveProjectPath(folder);
      }
      await refreshSessions();
      message.success(i18n.t("appNotice.updated"));
    },
    [activeProjectPath, refreshSessions]
  );

  const onArchiveProject = useCallback(
    (path: string, name: string) => {
      archiveProjectConversations(path)
        .then((result) => {
          refreshSessions();
          const activeSession = sessions.find((s) => s.id === activeId);
          if (activeSession?.project === name) {
            setActiveId(null);
            setDetail(null);
            setMessages([]);
            setView("start");
          }
          message.success(
            result.archived_count > 0
              ? i18n.t("appNotice.archiveCount", { count: result.archived_count })
              : i18n.t("appNotice.noChats")
          );
        })
        .catch((err) => {
          message.error(i18n.t("appNotice.archiveFailed", { error: String(err) }));
        });
    },
    [activeId, refreshSessions, sessions]
  );

  // Log out: delete the stored API key from encrypted SQLite, clear the local
  // onboarding flag, and return to the login (onboarding) screen.
  const onLogout = useCallback(() => {
    clearProviderCredentials()
      .then(() => {
        localStorage.removeItem("onboarding_complete");
        setFeedback(undefined);
        setShowOnboarding(true);
        message.success(i18n.t("appNotice.loggedOut"));
      }).catch(error => message.error(i18n.t("appNotice.logoutFailed", { error: String(error) })));
  }, []);

  const updateSessionPlanMode = useCallback(async (sessionId: string, requested: boolean) => {
    if (planModeChangeKeys.current.has(sessionId)) return false;
    planModeChangeKeys.current.add(sessionId);
    try {
      const active = await setSessionPlanMode(sessionId, requested);
      if (visibleSessionIdRef.current === sessionId) setPlanMode(active);
      return true;
    } catch (error) {
      message.error(i18n.t(requested ? "appNotice.planOnFailed" : "appNotice.planOffFailed", { error: String(error) }));
      return false;
    } finally {
      planModeChangeKeys.current.delete(sessionId);
    }
  }, []);

  const [petDraft, setPetDraft] = useState(false);
  const openPetDraft = useCallback(() => {
    setPetDraft(true);
    navigateTo(null, "start");
  }, [navigateTo]);

  // SSH selections belong to a conversation. A restored remote session must
  // never silently reuse the last server chosen in a different conversation.
  const [environments, setEnvironments] = useState(() => new Map<string, {
    mode: "local" | "remote"; connectionId: string | null;
  }>());
  const selectEnvironment = useCallback((id: string, mode: "local" | "remote", connectionId: string | null) => {
    setEnvironments(previous => new Map(previous).set(id, { mode, connectionId }));
  }, []);
  const selectedEnvironment = activeId ? environments.get(activeId) : undefined;
  const sessionMode = sessions.find(session => session.id === activeId)?.mode ??
    (detail?.summary.id === activeId ? detail?.summary.mode : undefined);
  const chatEnvMode = selectedEnvironment?.mode ??
    (activeId && !sessionMode ? undefined : sessionMode === "remote" ? "remote" : "local");
  const chatConnectionId = selectedEnvironment?.connectionId ?? null;

  const onSubmit = useCallback(
    async (
      input: string | { newChat: string } | { skydiveSession: string; text: string; signal: AbortSignal },
      attachments: ComposerAttachment[] = [],
      envMode?: "local" | "remote",
      connectionId?: string | null,
      selectedSkills?: ComposerSkillSelection | ComposerSkillSelection[] | null,
      mentions: ComposerMention[] = [],
      displayText?: string,
      approvedPlan?: PlanProposal,
      resumeGoal?: string,
      followUpBehavior?: "queue" | "guide",
      followUpId?: string,
    ) => {
      const skydive = typeof input !== "string" && "skydiveSession" in input ? input : null;
      const newChat = typeof input !== "string" && "newChat" in input;
      const text = typeof input === "string" ? input : newChat ? input.newChat : input.text;
      const trimmedText = text.trim();
      const sendAnimation = followUpBehavior === undefined ? messageSendMotion.take(displayText ?? text) : null;
      const petDescription = parsePetCommand(trimmedText);
      if (petDescription !== null && followUpBehavior === undefined) {
        const reference = attachments.find(attachment => attachment.kind === "image" && attachment.status === "ready")?.originalPath;
        if (attachments.length && (!reference || attachments.length !== 1)) {
          message.warning(t("desktopPet.creation.oneImage"));
          return;
        }
        if (!petDescription && !reference) {
          message.warning(t("desktopPet.creation.needDescription"));
          return;
        }
        setPetDraft(false);
      }
      const positions = draftPositions(displayText ?? "");
      const skillContext = buildSkillContexts(normalizeSkillSelections(selectedSkills), positions.skills);
      const mentionContext = buildMentionContexts(mentions, positions.mentions);
      const contextBlocks = [skillContext, mentionContext].filter((block) => block.trim().length > 0);
      const body = petDescription !== null ? trimmedText : text;
      const promptText = petDescription !== null ? body : [...contextBlocks, body].filter(Boolean).join("\n\n");
      if (!promptText.trim() && attachments.length === 0) return;
      const projectSelection = projectSelectionRef.current;
      if (projectSelection && !(await projectSelection)) return;
      if (skydive?.signal.aborted) return false;
      const ownerTask = !newChat && view === "automation" ? taskRequest?.id : undefined;
      const continueId = !newChat && (view === "chat" || ownerTask) ? activeId : null;
      if (continueId && !chatEnvMode) {
        message.warning(t("chatView.environmentLoading"));
        return false;
      }
      const storedEnvMode = continueId ? chatEnvMode : localStorage.getItem("envMode");
      const effectiveEnvMode: "local" | "remote" =
        (petDescription !== null && view === "start") ? "local" : envMode ?? (storedEnvMode === "remote" ? "remote" : "local");
      // A voice turn must never become a persisted follow-up or a remote terminal task.
      if (skydive && (effectiveEnvMode === "remote" || (continueId && activeRunIdsRef.current.has(continueId)))) {
        return false;
      }
      const storedConnectionId = continueId ? chatConnectionId : localStorage.getItem("ssh_connection_id");
      const effectiveConnectionId =
        effectiveEnvMode === "remote"
          ? connectionId === undefined
            ? storedConnectionId
            : connectionId
          : null;
      // Block new submissions while a run is streaming — you can't start a new
      // message until the current output finishes.
      if (effectiveEnvMode === "remote" && !effectiveConnectionId?.trim()) {
        message.error(t("chatView.selectSshConnection"));
        return false;
      }
      if (followUpBehavior !== undefined && !continueId) {
        message.warning(i18n.t("appNotice.followUpPending"));
        return false;
      }
      if (continueId && planModeChangeKeys.current.has(continueId)) return false;
      if (continueId && (followUpBehavior !== undefined || activeRunIdsRef.current.has(continueId))) {
        sendAnimation?.cancel();
        try {
          const goal = mentions.find(mention => mention.kind === "goal");
          const queuedPrompt = buildPromptWithAttachments(promptText, attachments.filter(item => item.kind !== "image"));
          recordAction("chat", "follow_up", activeRunIdsRef.current.get(continueId));
          await submitFollowUp(continueId, {
            id: followUpId ?? globalThis.crypto.randomUUID(),
            prompt: queuedPrompt,
            editor: { prefix: promptText.slice(0, promptText.length - body.length), text: body, suffix: queuedPrompt.slice(promptText.length) },
            behavior: followUpBehavior ?? useComposerPreferences.getState().preferences.follow_up_behavior,
            target_run_id: activeRunIdsRef.current.get(continueId),
            env_mode: effectiveEnvMode, connection_id: effectiveConnectionId,
            attachments: attachments.filter(item => item.kind === "image" && item.originalPath).map(item => ({ type: "image" as const, id: item.id, path: item.originalPath!, media_type: item.mime || null, sha256: item.sha256 ?? null })),
            initial_plan_mode: mentions.some(mention => mention.kind === "plan_mode"),
            goal_input: goal ? { type: "start", objective: goal.text } : undefined,
            overrides: {}, display: { text: displayText ?? body, attachments: attachments.map(({ id, kind, name, mime, size, originalPath, sha256, status }) => ({ id, kind, name, mime, size, originalPath, sha256, status })) },
          });
          return true;
        } catch (error) { message.error(i18n.t("appNotice.followUpFailed", { error: String(error) })); return false; }
      }
      if (approvedPlan && !continueId) return;
      if (!continueId && activePendingRunKey) return;
      // Capture the draft section for this run; later navigation cannot redirect it.
      const newSessionSectionId = continueId ? null : pendingNewChatSectionRef.current;
      if (!continueId) pendingNewChatSectionRef.current = null;
      let sectionAssignmentStarted = false;
      const assignNewSessionSection = (sid: string) => {
        if (!sid || !newSessionSectionId || sectionAssignmentStarted) return;
        sectionAssignmentStarted = true;
        void changeSidebarPreferences({ type: "set_section", session_id: sid, section_id: newSessionSectionId })
          .catch((error) => message.error(i18n.t("appNotice.sectionFailed", { error: String(error) })));
      };
      const goal = mentions.find((mention) => mention.kind === "goal");
      const goalInput: GoalRunInput | undefined = goal
        ? { type: "start", objective: goal.text }
        : resumeGoal ? { type: "resume", revision: resumeGoal } : undefined;
      const currentMode = continueId ? modePreviews.get(continueId) : undefined;
      const parkedPlan = currentMode?.plan?.phase === "parked" || currentMode?.plan?.phase === "review"
        ? currentMode.plan
        : undefined;
      const planForExecution = approvedPlan ?? (
        continueId
        && parkedPlan
        && isPlanExecutionRequest(trimmedText, t("composer.plan.executionRequest"))
          ? { id: parkedPlan.proposalId, markdown: parkedPlan.markdown }
          : undefined
      );
      const requestedPlanMode = !goalInput && !planForExecution && mentions.some((mention) => mention.kind === "plan_mode");
      if (goal && (currentMode?.plan || (continueId && planMode !== false)
          || mentions.some((mention) => mention.kind === "plan_mode"))) return;
      if ((requestedPlanMode || planForExecution) && currentMode?.goal && currentMode.goal.status !== "complete") return;

      // Wall-clock start of this run, for the "total time" footer metric.
      const runStart = Date.now();
      let modelAttemptBaseParts: MessagePart[] | null = null;
      let observedTerminal: RuntimeEvent["type"] | null = null;
      let settledErrorReported = false;

      // The run's session key for the live transcript. Until the backend
      // announces the real id (session_registered), a new run buffers under a
      // pending key; continuations use the existing id directly.
      const runId =
        globalThis.crypto?.randomUUID?.() ??
        `run_${Date.now()}_${Math.random().toString(16).slice(2)}`;
      const pendingKey = `__pending__:${runId}`;
      if (ownerTask && !continueId) taskChats.current.set(ownerTask, pendingKey);
      let runKey = continueId ?? pendingKey;
      if (requestedPlanMode || planForExecution) {
        updateModePreview(runKey, () => ({
          plan: planForExecution
            ? { runId, phase: "executing", markdown: planForExecution.markdown, proposalId: planForExecution.id }
            : { runId, phase: "drafting" },
        }));
      }
      activeRunIdsRef.current.set(runKey, runId);
      const preflightController = new AbortController();
      const abortSkydive = () => preflightController.abort();
      skydive?.signal.addEventListener("abort", abortSkydive, { once: true });
      preflightAbortControllersRef.current.set(runId, preflightController);
      runPhaseRef.current.set(runId, "preparing");
      if (continueId) {
        setRunningSessionIds((prev) => {
          const next = new Set(prev);
          next.add(continueId);
          return next;
        });
      } else {
        activePendingRunKeyRef.current = pendingKey;
        setActivePendingRunKey(pendingKey);
        setChatFrameKey(`chat:${pendingKey}`);
      }

      // Adopt the run's real session id: move the pending transcript and context
      // buffers onto it and register it for navigation. The view only follows the
      // new id while the user is still on the frame that started the run
      // (`activePendingRunKeyRef` is cleared by navigation), so a late event can
      // never drag them into a different conversation.
      let loggedSkills = false;
      const adoptSession = (sid: string) => {
        if (!sid) return;
        if (!loggedSkills) {
          loggedSkills = true;
          for (const skill of normalizeSkillSelections(selectedSkills)) {
            recordAction("chat", "select_skill", runId, { skill: skill.id });
          }
        }
        if (ownerTask && taskChats.current.get(ownerTask) === pendingKey) taskChats.current.set(ownerTask, sid);
        if (!continueId && runKey !== sid) selectEnvironment(sid, effectiveEnvMode, effectiveConnectionId);
        assignNewSessionSection(sid);
        if (runKey !== sid) {
          flushTranscriptRender();
          const buf = liveTranscripts.current.get(runKey);
          if (buf) {
            liveTranscripts.current.delete(runKey);
            liveTranscripts.current.set(sid, buf);
          }
          setContextUsageByKey((prev) => {
            const snapshot = prev.get(runKey);
            if (!snapshot) return prev;
            const next = new Map(prev);
            next.delete(runKey);
            next.set(sid, snapshot);
            return next;
          });
          if (requestedPlanMode) {
            const previousKey = runKey;
            setModePreviews((previous) => adoptConversationModePreview(previous, previousKey, sid));
          }
          runKey = sid;
          activeRunIdsRef.current.delete(pendingKey);
          activeRunIdsRef.current.set(sid, runId);
        }
        setRunningSessionIds((prev) => {
          if (prev.has(sid)) return prev;
          const next = new Set(prev);
          next.add(sid);
          return next;
        });
        const stillOnSubmittingFrame = activePendingRunKeyRef.current === pendingKey;
        if (stillOnSubmittingFrame) {
          activePendingRunKeyRef.current = null;
          setActivePendingRunKey((current) => (current === pendingKey ? null : current));
          activeIdRef.current = sid;
          setActiveId(sid);
          if (ownerTask) {
            refreshSessions();
            return;
          }
          setNavState((prev) => {
            const last = prev.history[prev.index];
            if (last && last.activeId === sid && last.view === "chat") return prev;
            const newHistory = prev.history.slice(0, prev.index + 1);
            newHistory.push({ activeId: sid, view: "chat" });
            return { history: newHistory, index: newHistory.length - 1 };
          });
        }
        refreshSessions();
      };

      // Seed the transcript: continuations append to the existing one; a fresh
      // run starts clean. Stored in the ref so it survives navigation.
      const prior: ChatMessage[] = continueId
        ? liveTranscripts.current.get(continueId) ?? messagesRef.current
        : [];
      const userContent = buildPromptWithAttachments(
        promptText,
        attachments.filter((a) => a.kind !== "image"),
      );
      const visibleUserContent = displayText ?? body;
      const displaySkills = normalizeSkillSelections(selectedSkills);
      const seeded: ChatMessage[] = [
        ...prior,
        {
          id: `${runId}:user`,
          turn: { id: runId, phase: "working", generation: 0, startedAt: runStart },
          role: "user",
          content: visibleUserContent,
          attachments,
          selectedSkills: displaySkills,
          mentions,
        },
        {
          id: `${runId}:assistant`,
          turn: { id: runId, phase: "working", generation: 0, startedAt: runStart, progress: { kind: "waiting" } },
          role: "assistant",
          content: "",
          parts: [],
        },
      ];
      liveTranscripts.current.set(runKey, seeded);
      sendAnimation?.bind(`${runId}:user`, continueId ? chatFrameKey : `chat:${pendingKey}`);
      setMessages(seeded);

      if (view !== "chat" && !ownerTask) {
        runUiTransition(() => {
          setView("chat");
          setNavState((prev) => {
            const newHistory = prev.history.slice(0, prev.index + 1);
            newHistory.push({ activeId, view: "chat" });
            return { history: newHistory, index: newHistory.length - 1 };
          });
        });
      }

      // Apply an update to the run's transcript (in the ref) and, only if that
      // session is the one currently on screen, mirror it to `messages`. This
      // is what lets a run keep streaming into its buffer while the user is on
      // a different page — and show up intact when they return.
      let renderTimer: number | null = null;
      let pendingRenderKey: string | null = null;
      let textOnly = true;
      const isTranscriptVisible = (key: string) =>
        activePendingRunKeyRef.current === key ||
        (visibleSessionIdRef.current === key && activeIdRef.current === key);
      const flushTranscriptRender = () => {
        if (renderTimer !== null) {
          window.clearTimeout(renderTimer);
          renderTimer = null;
        }
        const key = pendingRenderKey;
        const publishText = textOnly;
        textOnly = true;
        pendingRenderKey = null;
        if (!key || !isTranscriptVisible(key)) return;
        const latest = liveTranscripts.current.get(key);
        if (latest) {
          setMessages(latest, publishText);
        }
      };
      const scheduleTranscriptRender = (key: string, immediate: boolean, delta = false) => {
        pendingRenderKey = key;
        textOnly = textOnly && delta && !immediate;
        if (!isTranscriptVisible(key)) return;
        if (immediate) {
          flushTranscriptRender();
        } else if (renderTimer === null) {
          renderTimer = window.setTimeout(flushTranscriptRender, STREAM_RENDER_INTERVAL_MS);
        }
      };
      const updateTranscript = (
        fn: (prev: ChatMessage[]) => ChatMessage[],
        immediate = false,
        delta = false,
      ) => {
        const key = runKey;
        const current = liveTranscripts.current.get(key) ?? [];
        if (current[current.length - 1]?.turn?.id !== runId) return;
        const updated = fn(current);
        if (updated === current) return;
        const activity = updated[updated.length - 1]?.turn;
        if (activity) {
          for (let index = updated.length - 1; index >= 0; index -= 1) {
            if (updated[index].role !== "user") continue;
            if (updated[index].turn !== activity) updated[index] = { ...updated[index], turn: activity };
            break;
          }
        }
        liveTranscripts.current.set(key, updated);
        scheduleTranscriptRender(key, immediate, delta);
      };

      // --- ordered-parts helpers ------------------------------------------
      // An assistant turn is an ordered list of parts (reasoning / tool / text)
      // appended in the EXACT order events stream in, so the UI preserves
      // chronology (reasoning before a tool that came after it, etc.) instead
      // of grouping all tools above all text.
      const mutateParts = (
        fn: (parts: MessagePart[]) => MessagePart[],
        phase?: "working" | "answering" | "settled",
        reset = false,
        delta = false,
      ) => {
        updateTranscript((prev) => {
          const next = [...prev];
          const lastIdx = next.length - 1;
          if (lastIdx < 0 || next[lastIdx].role !== "assistant") return prev;
          const msg = next[lastIdx];
          const parts = fn(msg.parts ? [...msg.parts] : []);
          const nextPhase = phase === "answering" &&
            parts.some((part) => part.kind === "tool" && part.tool.status === "running")
            ? "working" : phase;
          next[lastIdx] = {
            ...msg,
            parts,
            turn: nextPhase ? advanceTurnActivity(msg.turn, nextPhase, reset) : msg.turn,
          };
          return next;
        }, false, delta);
      };

      // Append a streaming text/reasoning delta. Extends the last part when it
      // is the same kind (a continuous stream), else opens a new part — so a
      // tool call between two text bursts splits them into separate segments.
      const appendDelta = (kind: "reasoning" | "text", delta: string) => {
        if (!delta) return;
        mutateParts((parts) => {
          const last = parts[parts.length - 1];
          if (last && last.kind === kind) {
            parts[parts.length - 1] = { ...last, text: last.text + delta } as MessagePart;
          } else {
            parts.push(
              kind === "reasoning"
                ? { kind: "reasoning", text: delta }
                : { kind: "text", text: delta }
            );
          }
          return parts;
        }, kind === "reasoning" ? "working" : "answering", false, true);
      };

      // Insert or update a tool part keyed by call_id, preserving its position.
      const upsertTool = (callId: string, patch: Partial<ToolCall> & { name?: string }) => {
        mutateParts((parts) => upsertTimelineTool(parts, callId, patch),
          patch.status === "running" || patch.status === "blocked" ? "working" : undefined);
      };

      // Fold each physical request into the turn aggregate, while retaining the
      // newest request as a separate projection. This mirrors DeepSeek Harness:
      // attempt usage is summed for the completed turn and the last sample is
      // kept for context-pressure consumers. A tool loop therefore has the
      // same footer before and after session replay.
      const addUsage = (u: {
        prompt: number;
        completion: number;
        reasoning: number;
        cacheHit: number;
        cacheMiss: number;
      }) => {
        updateTranscript((prev) => {
          const next = [...prev];
          const lastIdx = next.length - 1;
          if (lastIdx < 0 || next[lastIdx].role !== "assistant") return prev;
          const msg = next[lastIdx];
          const cur = msg.usage ?? {
            promptTokens: 0,
            completionTokens: 0,
            reasoningTokens: 0,
            totalTokens: 0,
            cacheHitTokens: 0,
            cacheMissTokens: 0,
          };
          next[lastIdx] = {
            ...msg,
            usage: {
              promptTokens: cur.promptTokens + u.prompt,
              completionTokens: cur.completionTokens + u.completion,
              reasoningTokens: cur.reasoningTokens + u.reasoning,
              totalTokens: cur.totalTokens + u.prompt + u.completion,
              cacheHitTokens: cur.cacheHitTokens + u.cacheHit,
              cacheMissTokens: cur.cacheMissTokens + u.cacheMiss,
              lastRequest: {
                promptTokens: u.prompt,
                completionTokens: u.completion,
                reasoningTokens: u.reasoning,
                totalTokens: u.prompt + u.completion,
                cacheHitTokens: u.cacheHit,
                cacheMissTokens: u.cacheMiss,
              },
            },
          };
          return next;
        });
      };

      // Finalize the assistant turn once the run ends. Marks the tone on text
      // parts (for errors) and ensures the authoritative final message is
      // present if the stream produced no visible text (e.g. tool-only turn).
      const finalize = (finalContent: string, tone?: "normal" | "error", editedFiles?: EditedFile[]) => {
        updateTranscript((prev) => {
          const next = [...prev];
          const lastIdx = next.length - 1;
          if (lastIdx < 0 || next[lastIdx].role !== "assistant") return prev;
          const msg = next[lastIdx];
          const parts = (msg.parts ?? []).filter(part => part.kind !== "tool_draft");
          // Only `tool_completed` closes a tool card, and a run can end without
          // one (cancelled mid-tool, dropped event stream, a tool that never
          // returns). Without this the card spins forever on a finished run.
          for (let i = 0; i < parts.length; i += 1) {
            const part = parts[i];
            if (part.kind === "tool" && part.tool.status === "running") {
              parts[i] = {
                ...part,
                tool: {
                  ...part.tool,
                  status: "error",
                  detail: i18n.t("appNotice.toolNoResult"),
                },
              };
            }
          }
          const fin = finalContent.trim();
          const streamedText = parts
            .filter((p) => p.kind === "text")
            .map((p) => (p as { text: string }).text)
            .join("")
            .trim();
          const lastTextIndex = parts.reduce((last, part, index) => part.kind === "text" ? index : last, -1);
          const lastText = parts[lastTextIndex];
          const finalAlreadyPresent = lastText?.kind === "text" && lastText.text.trim() === fin &&
            !parts.slice(lastTextIndex + 1).some((part) => part.kind === "tool" && part.tool.meta?.isHook !== true);

          if (tone === "error") {
            // Append the error as its own trailing text part.
            parts.push({ kind: "text", text: fin, tone: "error" });
          } else if (!finalAlreadyPresent && fin.length > 0) {
            // Reconcile the authoritative answer even after earlier narration.
            parts.push({ kind: "text", text: fin });
          } else if (streamedText.length === 0 && fin.length === 0) {
            // The provider completed without any visible content. Keep the turn
            // explicit instead of leaving a blank assistant block on screen.
            parts.push({
              kind: "text",
              text: i18n.t("appNotice.noContent"),
              tone: "error",
            });
          }

          // Keep a flat `content` mirror for transcript/export and copy.
          const content =
            parts
              .filter((p) => p.kind === "text")
              .map((p) => (p as { text: string }).text)
              .join("\n")
              .trim() || fin;

          next[lastIdx] = {
            ...msg,
            parts,
            content,
            turn: {
              ...advanceTurnActivity(msg.turn, "settled")!,
              finalAnswer: fin || parts.reduce<string | undefined>((text, part) => part.kind === "text" ? part.text : text, undefined),
            },
            runMs: Date.now() - runStart,
            editedFiles: editedFiles && editedFiles.length > 0 ? editedFiles : undefined,
            ...(tone ? { tone } : {}),
          };
          return next;
        }, true);
      };

      // Cancellation is a distinct terminal state. Do not turn the streamed
      // prefix into an assistant error message: it remains interrupted output,
      // not a completed answer. Preserve visible text/reasoning in order, drop
      // unexecuted drafts, and close any still-running tool card explicitly.
      // Historical desktop recovery reads the same durable run-event prefix.
      const finalizeCancelled = (editedFiles?: EditedFile[]) => {
        updateTranscript((prev) => {
          const next = [...prev];
          const lastIdx = next.length - 1;
          if (lastIdx < 0 || next[lastIdx].role !== "assistant") return prev;
          const msg = next[lastIdx];
          const parts = (msg.parts ?? [])
            .filter((part) =>
              part.kind === "tool" || part.kind === "compact_boundary" ||
              part.kind === "memories" || part.kind === "reasoning" || part.kind === "text")
            .map((part) => {
              if (part.kind !== "tool" || part.tool.status !== "running") return part;
              return {
                ...part,
                tool: {
                  ...part.tool,
                  status: "error" as const,
                  detail: i18n.t("appNotice.toolStopped"),
                },
              };
            });
          // 已流式输出的思考与正文是用户看过的内容，中断时必须保留——
          // 只把 running 工具标记为部分执行，其余原文原样留存。
          const streamedReasoning = parts.flatMap(p => p.kind === "reasoning" ? [p.text] : []).join("");
          const streamedContent = parts.flatMap(p => p.kind === "text" ? [p.text] : []).join("");
          next[lastIdx] = {
            ...msg,
            parts,
            content: streamedContent ?? "",
            reasoning: streamedReasoning,
            tone: undefined,
            editedFiles: editedFiles && editedFiles.length > 0 ? editedFiles : undefined,
            turn: {
              ...advanceTurnActivity(msg.turn, "settled")!,
              finalAnswer: undefined,
            },
            runMs: Date.now() - runStart,
          };
          return next;
        }, true);
      };

      // A cancelled/settled turn can still report a later persistence failure
      // through session://completed. Keep the execution result (including its
      // cancelled tool cards) and append one explicit storage diagnostic rather
      // than silently discarding the rejected completion promise.
      const appendSettledRunError = (detail: string) => {
        if (settledErrorReported) return;
        settledErrorReported = true;
        const text = i18n.t("appNotice.stoppedUnsaved", { error: detail });
        updateTranscript((prev) => {
          const next = [...prev];
          const lastIdx = next.length - 1;
          if (lastIdx < 0 || next[lastIdx].role !== "assistant") return prev;
          const msg = next[lastIdx];
          const parts = [...(msg.parts ?? []), { kind: "text" as const, text, tone: "error" as const }];
          next[lastIdx] = {
            ...msg,
            parts,
            content: parts
              .filter((part): part is Extract<MessagePart, { kind: "text" }> => part.kind === "text")
              .map((part) => part.text)
              .join("\n")
              .trim(),
            tone: "error",
            turn: {
              ...advanceTurnActivity(msg.turn, "settled")!,
              finalAnswer: text,
            },
            runMs: Date.now() - runStart,
          };
          return next;
        }, true);
      };

      // Summarize a tool's JSON output into a short one-line detail string.
      const summarize = (toolName: string, output: unknown): string => {
        if (output == null) return "";
        if (typeof output === "string") return output.slice(0, 200);
        try {
          const o = output as Record<string, unknown>;
          if (toolName === "web_search") return summarizeWebSearch(o);
          if (typeof o.error === "string") return o.error.slice(0, 200);
          if (Array.isArray(o.results)) return `${o.results.length} result(s)`;
          if (typeof o.count === "number") return `${o.count} result(s)`;
          if (typeof o.path === "string") return String(o.path);
          const s = JSON.stringify(output);
          return s.length > 200 ? s.slice(0, 200) + "…" : s;
        } catch {
          return "";
        }
      };

      const onEvent = (event: RuntimeEvent) => {
        if (["model_request_started","model_attempt_reset","model_tool_progress","tool_started","tool_blocked","verification_started","reasoning_delta","content_delta"].includes(event.type)) {
          updateTranscript((previous) => {
            const last = previous[previous.length-1];
            if (last?.role !== "assistant") return previous;
            const turn = projectTurnProgress(last.turn,event.type,event,Date.now());
            if (turn === last.turn) return previous;
            const parts = syncFileDraftParts(last.parts ?? [], turn, event.type);
            return [...previous.slice(0,-1),{...last,turn,parts}];
          });
        }
        switch (event.type) {
          case "run_started":
            if (goalInput && runKey !== pendingKey) refreshSessionGoal(runKey);
            break;
          case "turn_started":
          case "verification":
          case "run_awaiting_approval":
            mutateParts((parts) => parts, "working");
            break;
          case "model_request_started": {
            mutateParts((parts) => parts, "working");
            const current = liveTranscripts.current.get(runKey) ?? [];
            const last = current[current.length - 1];
            modelAttemptBaseParts =
              last?.role === "assistant"
                ? (last.parts ?? []).map((part) =>
                    part.kind === "tool"
                      ? { ...part, tool: { ...part.tool } }
                      : { ...part },
                  )
                : [];
            break;
          }
          case "model_attempt_reset":
            mutateParts((parts) => parts, "working", true);
            if (modelAttemptBaseParts) {
              const snapshot = modelAttemptBaseParts;
              mutateParts((parts) => rewindModelAttemptParts(parts, snapshot));
            }
            break;
          case "model_request_completed":
            modelAttemptBaseParts = null;
            break;
          case "session_registered": {
            // Reconciliation only: with the session id decided before the run was
            // spawned, `start_chat_v2`'s acknowledgement already adopted it. This
            // event still matters for hosts that ignore the ack, and it must not
            // move a view the user has since navigated away from.
            adoptSession(String(event.session_id ?? ""));
            break;
          }
          case "subagent_started":
          case "subagent_completed":
          case "subagent_cancelled":
            updateTranscript((prev) => {
              const last = prev[prev.length - 1];
              if (last?.role !== "assistant" || !last.turn) return prev;
              const subagents = mergeSubagentEvent(last.turn.subagents, event.type, event, runId);
              if (subagents === last.turn.subagents) return prev;
              return [...prev.slice(0, -1), { ...last, turn: { ...last.turn, subagents } }];
            });
            break;
          case "reasoning_delta":
            // Live Thinking-Mode trace.
            appendDelta("reasoning", String(event.text ?? ""));
            break;
          case "content_delta":
            // Live visible content (token-by-token).
            appendDelta("text", String(event.text ?? ""));
            break;
          case "responses_web_search_call": {
            const callId = String(event.call_id ?? "web_search");
            const status = String(event.status ?? "in_progress");
            const completed = status === "completed";
            upsertTool(callId, {
              name: "web_search",
              status: completed ? "ok" : "running",
              toolKind: "search",
              summary: completed
                ? t("chat.nativeWebSearchCompleted", { count: Number(event.queries_count ?? 0) })
                : t("chat.nativeWebSearchStatus", { status }),
              detail: completed ? String(event.action_type ?? "search") : status,
              meta: {
                native: true,
                actionType: event.action_type,
                queriesCount: Number(event.queries_count ?? 0),
              },
            });
            break;
          }
          case "responses_stream_event":
            // Diagnostics-only metadata; visible text/reasoning/search states
            // arrive through their dedicated projections above.
            break;
          case "tool_started":
            upsertTool(String(event.call_id ?? ""), {
              name: String(event.name ?? "tool"),
              args: event.arguments ? JSON.stringify(event.arguments, null, 2) : "",
              status: "running",
              toolKind: typeof event.tool_kind === "string" ? event.tool_kind : undefined,
              filePath: typeof event.file_path === "string" ? event.file_path : undefined,
              summary: typeof event.summary === "string" ? event.summary : undefined,
              meta: asObjectRecord(event.meta),
            });
            break;
          case "tool_completed":
            upsertTool(String(event.call_id ?? ""), {
              name: String(event.name ?? "tool"),
              status: event.ok ? "ok" : "error",
              durationMs:
                typeof event.duration_ms === "number" ? event.duration_ms : undefined,
              detail:
                typeof event.summary === "string"
                  ? event.summary
                  : summarize(String(event.name ?? "tool"), event.output),
              output: event.output,
              images: event.ok ? toolResultImages(event.content) : undefined,
              toolKind: typeof event.tool_kind === "string" ? event.tool_kind : undefined,
              filePath: typeof event.file_path === "string" ? event.file_path : undefined,
              summary: typeof event.summary === "string" ? event.summary : undefined,
              meta: asObjectRecord(event.meta),
            });
            break;
          case "tool_blocked":
            // Approval requests are handled via the dialog; only hard denials
            // mark the card blocked here.
            if (!event.needs_approval) {
              // Match by name when no call_id is provided on the event.
              upsertTool(String(event.name ?? "tool"), {
                name: String(event.name ?? "tool"),
                status: "blocked",
                detail: String(event.reason ?? ""),
              });
            }
            break;
          case "hook_started":
            mutateParts((parts) => parts, "working");
            // Successful hooks are protocol plumbing, not assistant/tool output.
            // Claude Code keeps exit-0 hook stdout/stderr out of the normal
            // transcript; only completion errors are surfaced below.
            break;
          case "hook_completed": {
            const outcome = String(event.outcome ?? "");
            const stderr = String(event.stderr ?? "").trim();
            const stdout = String(event.stdout ?? "").trim();
            const shouldSurface = outcome === "blocked" || outcome === "error" || stderr.length > 0;
            if (!shouldSurface) break;
            upsertTool(String(event.id ?? "hook"), {
              name: `hook:${String(event.event ?? "Hook")}`,
              status: outcome === "blocked" || outcome === "error" ? "error" : "ok",
              durationMs:
                typeof event.duration_ms === "number" ? event.duration_ms : undefined,
              detail: stderr || outcome,
              output: {
                exit_code: event.exit_code,
                outcome,
                stdout: outcome === "blocked" || outcome === "error" ? stdout : "",
                stderr,
              },
              toolKind: "command_execution",
              summary: `Hook ${String(event.event ?? "Hook")}: ${outcome || "completed"}`,
              meta: {
                isHook: true,
                hookEvent: String(event.event ?? "Hook"),
                command: String(event.command ?? ""),
                exit_code: event.exit_code,
                outcome,
              },
            });
            break;
          }
          case "context_compacted": {
            // A history snip is plumbing, not a conversation boundary; only a real
            // compaction earns a row. The row rides the current assistant turn so
            // streaming keeps appending where it did before.
            const strategy = String(event.strategy ?? "");
            if (!strategy || strategy === "history_snip") break;
            mutateParts((parts) => [
              ...parts,
              {
                kind: "compact_boundary",
                tokensBefore: Number(event.tokens_before ?? 0),
                tokensAfter: Number(event.tokens_after ?? 0),
                strategy,
                // The live event carries the summary only once the compaction
                // has actually written one; metrics-only records have none.
                summary: String(event.summary ?? ""),
              },
            ]);
            break;
          }
          case "relevant_memories_injected": {
            const count = Number(event.count ?? 0);
            if (count <= 0) break;
            mutateParts((parts) => [
              ...parts,
              {
                kind: "memories",
                count,
                ids: Array.isArray(event.ids) ? event.ids.map((id) => String(id)) : [],
                latencyMs: Number(event.latency_ms ?? 0),
              },
            ]);
            break;
          }
          case "context_usage": {
            const snapshot = event.snapshot as ContextUsageSnapshot | undefined;
            if (snapshot) {
              setContextUsageByKey((prev) => {
                const next = new Map(prev);
                next.set(runKey, snapshot);
                return next;
              });
            }
            break;
          }
          case "usage": {
            // The occupancy panel belongs to the backend snapshot: every
            // answered request re-publishes `context_usage` with the provider's
            // own numbers. Recomputing it here gave the same figure two owners,
            // and the frontend one invented a window when it had no snapshot.
            addUsage({
              prompt: Number(event.prompt_tokens ?? 0),
              completion: Number(event.completion_tokens ?? 0),
              reasoning: Number(event.reasoning_tokens ?? 0),
              cacheHit: Number(event.prompt_cache_hit_tokens ?? 0),
              cacheMiss: Math.max(0, Number(event.prompt_tokens ?? 0) - Number(event.prompt_cache_hit_tokens ?? 0)),
            });
            break;
          }
          case "cost_recorded": {
            // Side calls belong to the session ledger, not this turn's
            // sampling-loop cost. SessionUsageBar refreshes them separately.
            if (String(event.origin ?? "run") !== "side_call") {
              // The run's cost was persisted. Update only the costUsd field without
              // touching any token counts (which were already delivered via "usage").
              updateTranscript((prev) => {
                const next = [...prev];
                const lastIdx = next.length - 1;
                if (lastIdx < 0 || next[lastIdx].role !== "assistant") return prev;
                const msg = next[lastIdx];
                const costUsd = typeof event.cost_usd === "number" ? event.cost_usd : undefined;
                next[lastIdx] = {
                  ...msg,
                  usage: msg.usage ? { ...msg.usage, costUsd } : undefined,
                };
                return next;
              });
            }
            break;
          }
          case "run_completed":
            observedTerminal = "run_completed";
            // Reconcile streamed content with the authoritative final message.
            finalize(
              String(event.message ?? ""),
              undefined,
              event.edited_files as EditedFile[] | undefined
            );
            break;
          case "run_failed":
            observedTerminal = "run_failed";
            finalize(`run failed: ${String(event.reason ?? "unknown error")}`, "error");
            break;
          case "run_cancelled": {
            observedTerminal = "run_cancelled";
            const editedFiles = Array.isArray(event.edited_files)
              ? (event.edited_files as EditedFile[])
              : undefined;
            finalizeCancelled(editedFiles);
            break;
          }
          default:
            break;
        }
      };

      const finishRun = () => {
        if (goalInput && runKey !== pendingKey) refreshSessionGoal(runKey);
        if (requestedPlanMode || planForExecution) {
          const finishedKey = runKey;
          if (requestedPlanMode && finishedKey === pendingKey) {
            updateModePreview(finishedKey, (current) => ({ ...current, plan: undefined }));
          } else if (requestedPlanMode || planForExecution) {
            void getPlanReview(finishedKey)
              .then(({ active, proposal }) => {
                const running = activeRunIdsRef.current.get(finishedKey);
                if (running && running !== runId) return;
                if (visibleSessionIdRef.current === finishedKey) setPlanMode(active);
                updateModePreview(finishedKey, (current) => ({
                  ...current,
                  plan: settlePlanPreview(current.plan, runId, active, proposal),
                }));
              })
              .catch(() => updateModePreview(finishedKey, (current) => ({
                ...current,
                plan: settlePlanPreview(current.plan, runId, true, null),
              })));
          }
        }
        preflightAbortControllersRef.current.delete(runId);
        runPhaseRef.current.delete(runId);
        scheduleTranscriptRender(runKey, true);
        setStoppingRunIds((prev) => {
          if (!prev.has(runId)) return prev;
          const next = new Set(prev);
          next.delete(runId);
          return next;
        });
        if (activeRunIdsRef.current.get(runKey) === runId) {
          setRunningSessionIds((prev) => {
            const next = new Set(prev);
            next.delete(runKey);
            return next;
          });
          activeRunIdsRef.current.delete(runKey);
        }
        if (activePendingRunKeyRef.current === pendingKey) {
          activePendingRunKeyRef.current = null;
        }
        setActivePendingRunKey((current) => (current === pendingKey ? null : current));
        setApprovals((prev) => prev.filter((a) => a.run_id !== runId));
        if (ownerTask && taskChats.current.get(ownerTask) === pendingKey) taskChats.current.delete(ownerTask);
        if (activeRunIdsRef.current.get(pendingKey) === runId) activeRunIdsRef.current.delete(pendingKey);
        // Keep the finished session's live transcript in memory so returning
        // to it preserves streamed reasoning deltas. The DB replay currently
        // reconstructs tool cards and final messages, but tool-call reasoning
        // only exists in the live stream. Only clear the temporary pending key.
        if (pendingKey !== runKey) {
          liveTranscripts.current.delete(pendingKey);
        }
      };

      const imageAttachments = attachments.filter((attachment) => attachment.kind === "image");
      const runAttachments: RunAttachment[] = imageAttachments
        .filter((attachment) => !!attachment.originalPath)
        .map((attachment) => ({
          type: "image" as const,
          id: attachment.id,
          path: attachment.originalPath as string,
          media_type: attachment.mime || null,
          sha256: attachment.sha256 ?? null,
        }));

      if (preflightController.signal.aborted) {
        finalizeCancelled();
        finishRun();
        return;
      }
      runPhaseRef.current.set(runId, "starting");
      const completion = runChat(
        userContent,
        onEvent,
        (request) => {
          mutateParts((parts) => parts, "working");
          // Queue the approval request; the dialog shows the head of the queue.
          setApprovals((prev) => [...prev, request]);
        },
        continueId,
        runId,
        effectiveEnvMode,
        effectiveConnectionId,
        [],
        null,
        requestedPlanMode,
        runAttachments,
        (sid) => {
          runPhaseRef.current.set(runId, "admitted");
          adoptSession(sid);
        },
        preflightController.signal,
        planForExecution?.id,
        goalInput,
        skydive?.skydiveSession,
      )
        .then((newSessionId) => {
          if (newSessionId && runKey === pendingKey) adoptSession(newSessionId);
          // The run created (or continued) a session under the active project;
          // refresh the sidebar lists and focus that session.
          refreshSessions();
          if (!requestedPlanMode && !planForExecution && newSessionId && visibleSessionIdRef.current === newSessionId) {
            getPlanMode(newSessionId)
              .then((next) => {
                if (visibleSessionIdRef.current !== newSessionId) return;
                const running = activeRunIdsRef.current.get(newSessionId);
                if (running && running !== runId) return;
                setPlanMode(next);
                updateModePreview(newSessionId, (current) => !next && current.plan
                  ? { ...current, plan: undefined } : current);
              })
              .catch(() => {
                if (visibleSessionIdRef.current !== newSessionId) return;
                setPlanMode(null);
              });
          }
          return true;
        })
        .catch((err) => {
          const transcript = liveTranscripts.current.get(runKey) ?? [];
          const last = transcript[transcript.length - 1];
          if (last?.turn?.phase !== "settled") {
            finalize(`error: ${String(err)}`, "error");
          } else if (
            err instanceof RunCompletionError &&
            err.status === "failed" &&
            observedTerminal !== "run_failed"
          ) {
            appendSettledRunError(err.message);
          }
          return false;
        })
        .finally(() => {
          skydive?.signal.removeEventListener("abort", abortSkydive);
          mutateParts((parts) => parts, "settled");
          finishRun();
        });
      if (skydive) return completion;
    },
    [activeId, view, taskRequest, refreshSessions, activePendingRunKey, messageSendMotion, chatFrameKey, modePreviews, planMode, updateModePreview, refreshSessionGoal, t, chatEnvMode, chatConnectionId, selectEnvironment]
  );

  useEffect(() => {
    const onCreateAutomation = (event: Event) => {
      const prompt = (event as CustomEvent<string>).detail;
      if (typeof prompt === "string" && prompt.trim()) void onSubmit({ newChat: prompt });
    };
    window.addEventListener(CREATE_AUTOMATION_CHAT_EVENT, onCreateAutomation);
    return () => window.removeEventListener(CREATE_AUTOMATION_CHAT_EVENT, onCreateAutomation);
  }, [onSubmit]);

  const onChatSend = useCallback(
    (
      text: string,
      attachments?: ComposerAttachment[],
      selectedSkills?: ComposerSkillSelection[],
      mentions?: ComposerMention[],
      displayText?: string,
    ) =>
      onSubmit(
        text,
        attachments,
        view === "automation" && !activeId ? "local" : undefined,
        undefined,
        selectedSkills,
        mentions,
        displayText,
      ),
    [onSubmit, view, activeId],
  );

  useEffect(() => {
    const started = (event: Event) => {
      const { sessionId, runId } = (event as CustomEvent<{ sessionId: string; runId: string }>).detail;
      activeRunIdsRef.current.set(sessionId, runId);
      setRunningSessionIds(previous => new Set([...previous, sessionId]));
    };
    window.addEventListener(FOLLOW_UP_STARTED, started);
    return () => window.removeEventListener(FOLLOW_UP_STARTED, started);
  }, []);

  const modePreviewKey = activePendingRunKey ?? activeId;
  const modePreview = modePreviewKey ? modePreviews.get(modePreviewKey) : undefined;
  const changeActiveGoal = (type: "pause" | "clear" | "edit", objective?: string) => {
    if (!activeId || activePendingRunKey || !modePreview?.goal) return;
    const { revision } = modePreview.goal;
    const control: GoalControl = type === "edit"
      ? { type, revision, objective: objective ?? "" }
      : { type, revision };
    void updateSessionGoal(activeId, () => controlSessionGoal(activeId, control)).catch((error) => {
      message.error(t("composer.goal.changeFailed", { error: String(error) }));
      refreshSessionGoal(activeId);
    });
  };
  const toggleActiveGoal = () => {
    const goal = modePreview?.goal;
    if (goal?.status === "active") changeActiveGoal("pause");
    if (goal?.status === "paused" || goal?.status === "blocked") {
      void onSubmit(t("composer.goal.resume"), [], undefined, undefined, [], [], undefined, undefined, goal.revision);
    }
  };
  const dismissPlanReview = () => {
    if (!modePreviewKey || modePreview?.plan?.phase !== "review") return;
    const plan = modePreview.plan;
    rememberDismissedPlanReview(modePreviewKey, plan.proposalId);
    updateModePreview(modePreviewKey, (current) => current.plan?.runId === plan.runId && current.plan.phase === "review"
      ? { ...current, plan: { ...plan, phase: "parked" } }
      : current);
  };
  const revisePlan = () => {
    if (!modePreviewKey || (modePreview?.plan?.phase !== "review" && modePreview?.plan?.phase !== "parked")) return;
    updateModePreview(modePreviewKey, (current) => current.plan ? { ...current, plan: undefined } : current);
    requestAnimationFrame(() => document.querySelector<HTMLTextAreaElement>("textarea.composer-textarea")?.focus());
  };
  const confirmPlan = () => {
    if (!activeId || activePendingRunKey || modePreview?.plan?.phase !== "review" || activeRunIdsRef.current.has(activeId)) return;
    void onSubmit(t("composer.plan.accept"), [], undefined, undefined, [], [], t("composer.plan.accept"), {
      id: modePreview.plan.proposalId,
      markdown: modePreview.plan.markdown,
    });
  };
  const exitPlan = async () => {
    if (!activeId || activePendingRunKey || activeRunIdsRef.current.has(activeId)) return;
    if (await updateSessionPlanMode(activeId, false)) {
      updateModePreview(activeId, (current) => ({ ...current, plan: undefined }));
    }
  };

  const chatMessages = frame.initial;
  const activeQuestions = questionsForSession(questionsBySession, activeId);
  const activeContextUsage =
    contextUsageByKey.get(activeId ?? "") ??
    contextUsageByKey.get(activePendingRunKey ?? "") ??
    null;
  const activeRunKey =
    activeId && runningSessionIds.has(activeId) ? activeId : activePendingRunKey;
  const activeRunId = activeRunKey ? activeRunIdsRef.current.get(activeRunKey) ?? null : null;
  const activeRunIsStopping = activeRunId !== null && stoppingRunIds.has(activeRunId);

  // Manually stop the in-flight run. The backend propagates one cancellation
  // signal through the model stream, active tools, and the agent loop.
  const onStopRun = useCallback(() => {
    const key =
      activeId && runningSessionIds.has(activeId)
        ? activeId
        : activePendingRunKeyRef.current;
    const runId = key ? activeRunIdsRef.current.get(key) : null;
    recordAction("chat", "stop", runId);
    const onCancelError = (error: unknown) => {
      message.error(t("composer.cancelFailed", { error: String(error) }));
    };
    if (runId) {
      const phase = runPhaseRef.current.get(runId);
      const preflightController = preflightAbortControllersRef.current.get(runId);
      if (phase === "preparing" || phase === "starting") {
        // The run is visible to the UI but may not have reached AppCore's
        // admission table yet. Abort this run's local signal;
        // runChat will forward it to cancel_run if admission
        // races this click.
        preflightController?.abort();
        if (activeRunIdsRef.current.get(key ?? "") === runId) {
          setStoppingRunIds((prev) => new Set(prev).add(runId));
        }
        message.info(t("composer.stopping"));
        if (activeId) setQuestionsBySession((prev) => clearQuestionSession(prev, activeId));
        return;
      }
      void cancelRun(runId).then((ack) => {
        if (ack.accepted) {
          if (activeRunIdsRef.current.get(key ?? "") === runId) {
            setStoppingRunIds((prev) => new Set(prev).add(runId));
          }
          message.info(t("composer.stopping"));
          if (activeId) setQuestionsBySession((prev) => clearQuestionSession(prev, activeId));
        } else onCancelError(t("composer.cancelNotFound"));
      }).catch(onCancelError);
    } else if (activeId && runningSessionIds.has(activeId)) {
      void stopChat(activeId).then((accepted) => {
        if (accepted) {
          const currentRunId = activeRunIdsRef.current.get(activeId);
          if (currentRunId) setStoppingRunIds((prev) => new Set(prev).add(currentRunId));
          message.info(t("composer.stopping"));
          setQuestionsBySession((prev) => clearQuestionSession(prev, activeId));
        }
        else onCancelError(t("composer.cancelNotFound"));
      }).catch(onCancelError);
    }
  }, [runningSessionIds, activeId, t]);

  // Resolve the head-of-queue approval (allow/deny), then dequeue it.
  const onApprovalDecision = useCallback(
    (request: ApprovalRequest, approved: boolean, scope?: string) => {
      resolveApproval(request.call_id, approved, scope)
        .then(() => {
          setApprovals((prev) => prev.filter((a) => a.call_id !== request.call_id));
        })
        .catch((error) => {
          // A refused grant leaves the run parked on the same question, so the
          // card stays up with the reason instead of vanishing.
          message.error(t("approvalDialog.grantRefused", { error: String(error) }));
        });
    },
    [t]
  );

  // Subscribe once for the whole app: every run entry point can ask a question,
  // while the payload's session id keeps the UI queue isolated.
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    listenQuestions((request) => {
      if (disposed) return;
      if (!request.session_id) {
        console.warn("dropping ask_user_question without a session id", request.question_id);
        return;
      }
      setQuestionsBySession((prev) => enqueueQuestion(prev, request));
    })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  // Answer (or skip) a question, then dequeue it. A failed IPC keeps the card:
  // the run is still blocked on this exact answer.
  const onQuestionAnswer = useCallback(
    async (request: QuestionRequest, answers: Record<string, string> | null) => {
      try {
        await respondQuestion(request.session_id, request.question_id, answers ?? undefined);
      } catch (error) {
        console.error("respond question failed:", error);
        message.error(i18n.t("appNotice.answerRetry"));
        return;
      }
      setQuestionsBySession((prev) =>
        removeQuestion(prev, request.session_id, request.question_id)
      );
    },
    []
  );

  // Fork the active session at its latest sequence into a new branch, then
  // switch to it.
  const onForkSession = useCallback(async (sessionId = activeId) => {
    // Silent-return + swallowed rejection made the Fork button appear dead
    // (manual acceptance M-16). Every early exit and failure now surfaces.
    if (!sessionId) {
      message.warning(i18n.t("appNotice.forkLoading"));
      return;
    }
    try {
      const sourceDetail = detail?.summary.id === sessionId ? detail : await getSessionDetail(sessionId);
      const lastSeq =
        sourceDetail.timeline.length > 0
          ? sourceDetail.timeline[sourceDetail.timeline.length - 1].sequence
          : 0;
      const res = await forkSession(sessionId, lastSeq);
      refreshSessions();
      navigateTo(res.new_session_id, "chat");
      message.success(i18n.t("appNotice.forkCreated"));
    } catch (error) {
      console.error("fork_session failed", error);
      message.error(i18n.t("appNotice.forkFailed", { error: String(error) }));
    }
  }, [activeId, detail, refreshSessions, navigateTo]);

  // Rewind the active session to a timeline sequence (destructive truncate),
  // then reload its detail.
  const onRewindSession = useCallback(
    async (toSeq: number, sessionId = activeId) => {
      if (!sessionId) return;
      try {
        // A busy/failed rewind must leave the streaming view untouched.
        await rewindSession(sessionId, toSeq);
        sessionPrefetch.invalidate(sessionId);
        if (detailRef.current?.summary.id === sessionId) {
          historyEpoch.current += 1;
          detailRef.current = null;
        }
        liveTranscripts.current.delete(sessionId);
        if (activeIdRef.current === sessionId) setMessages([]);
        const [nextDetail] = await Promise.all([
          getSessionDetail(sessionId),
          refreshSessions(),
        ]);
        if (activeIdRef.current === sessionId) {
          setDetail(nextDetail);
          setMessages(mapConversationToChatMessages(nextDetail.conversation ?? []));
        }
      } catch (error) {
        // keep current screen state if rewind fails, but never silently
        console.error("rewind_session failed", error);
        message.error(i18n.t("appNotice.rollbackFailed", { error: String(error) }));
      }
    },
    [activeId, refreshSessions]
  );

  // Export the active session transcript and trigger a browser/Tauri download.
  const onExportSession = useCallback(
    async (format: "markdown" | "json", sessionId = activeId) => {
      if (!sessionId) return;
      try {
        const transcript = await exportTranscript(sessionId, format);
        const rawTitle = sessions.find((session) => session.id === sessionId)?.title ?? "";
        const safeTitle = rawTitle
          .trim()
          .replace(/[<>:"/\\|?*\u0000-\u001F]/g, "_")
          .slice(0, 80);
        const suggestedName = `${safeTitle || `session-${sessionId}`}.${transcript.extension}`;
        const savedPath = await saveTranscriptFile(transcript, suggestedName);
        if (!savedPath) return;
        message.success(format === "json" ? i18n.t("appNotice.jsonExported") : i18n.t("appNotice.chatExported"));
      } catch (err) {
        message.error(i18n.t("appNotice.exportFailed", { error: String(err) }));
      }
    },
    [activeId, sessions]
  );

  const onCopySession = useCallback((sessionId = activeId) => {
    if (!sessionId) return;
    exportTranscript(sessionId, "markdown")
      .then(async (transcript) => {
        await writeClipboardText(transcript.content);
        message.success(i18n.t("appNotice.chatCopied"));
      })
      .catch((err) => {
        message.error(i18n.t("changes.copyFailed", { error: String(err) }));
      });
  }, [activeId]);

  const onRenameSession = useCallback(
    async (title: string, sessionId = activeId) => {
      if (!sessionId) return;
      try {
        const summary = await renameSession(sessionId, title);
        setSessions((prev) =>
          prev.map((session) => (session.id === summary.id ? summary : session))
        );
        setDetail((prev) => (prev?.summary.id === summary.id ? { ...prev, summary } : prev));
        await refreshSessions();
        const latest = await getSessionDetail(sessionId);
        if (activeIdRef.current === sessionId) setDetail(latest);
        message.success(i18n.t("appNotice.renamed"));
      } catch (err) {
        message.error(i18n.t("appNotice.renameFailed", { error: String(err) }));
        throw err;
      }
    },
    [activeId, refreshSessions]
  );

  const onOpenSessionInNewWindow = useCallback((sessionId = activeId) => {
    if (!sessionId) return;
    openSessionInNewWindow(sessionId)
      .catch((err) => {
        message.error(i18n.t("appNotice.windowFailed", { error: String(err) }));
      });
  }, [activeId]);

  const sessionMenuOptions = (id: string) => ({
    projects,
    sections: sidebarPreferences.sections,
    sectionId: sidebarPreferences.session_sections[id],
    unread: !!sidebarPreferences.unread[id],
    defaultOpenTarget: sidebarPreferences.default_open_target,
    onSetUnread: (unread: boolean) => {
      void changeSidebarPreferences({ type: "set_unread", session_id: id, unread }).catch((error) => message.error(String(error)));
    },
    onOpenProject: (path: string) => { onSelectProject(path); },
    onSetSection: (section_id: string | null) => {
      void changeSidebarPreferences({ type: "set_section", session_id: id, section_id }).catch((error) => message.error(String(error)));
    },
    onCreateSection: () => setSectionDialogFor({ session: id }),
    onCopyDeepLink: () => {
      void writeClipboardText(sessionDeepLink(id)).then(() => message.success(i18n.t("appNotice.linkCopied"))).catch((error) => message.error(String(error)));
    },
    onCopyDirectory: () => {
      void sessionWorkingDirectory(id).then(writeClipboardText).then(() => message.success(i18n.t("appNotice.cwdCopied"))).catch((error) => message.error(String(error)));
    },
    onOpenTarget: (target: string) => { void openSessionTarget(id, target).catch((error) => message.error(String(error))); },
  });

  const directoryControl = useRef<DirectoryControl>({ openCustomize() {}, toggle() {}, dismiss() {}, closeIfCompact() {} });
  const mainSurfaceRef = useRef<HTMLElement>(null);
  const sidebarRegionRef = useRef<HTMLDivElement>(null);
  const [isSearchOpen, setIsSearchOpen] = useState(false);

  // Settings State
  const [activeSettingsCategory, setActiveSettingsCategory] = useState(DEFAULT_SETTINGS_CATEGORY);
  const openModelSettings = useCallback(() => {
    setActiveSettingsCategory("models");
    navigateTo(activeId, "settings");
  }, [activeId, navigateTo]);
  const [openSshCreateRequest, setOpenSshCreateRequest] = useState(0);

  // Remote Connection State
  const [remoteConnection, setRemoteConnection] = useState<SshConnection | null>(null);
  const [remoteConnectRequestId, setRemoteConnectRequestId] = useState<string | null>(null);

  const onSelectSettingsCategory = useCallback((categoryId: string) => {
    runUiTransition(() => {
      setActiveSettingsCategory(categoryId);
    });
  }, []);
  useEffect(() => {
    const openResources = () => {
      setActiveSettingsCategory("resources");
      navigateTo(activeId, "settings");
    };
    window.addEventListener("deepagent:open-resources", openResources);
    return () => window.removeEventListener("deepagent:open-resources", openResources);
  }, [activeId, navigateTo]);
  const openPluginSettings = useCallback((pluginId: string, pageId: string) => {
    setActiveSettingsCategory(`plugin:${pluginId}:${pageId}`);
  }, []);

  const recentChats = useRef<string[]>([]);
  const cyclingTo = useRef<string | null>(null);
  useEffect(() => {
    if (view !== "chat" || !activeId) return;
    if (cyclingTo.current !== activeId) {
      recentChats.current = [activeId, ...recentChats.current.filter(id => id !== activeId)];
    }
    cyclingTo.current = null;
  }, [activeId, view]);
  const selectRecentChat = (delta: number) => {
    const available = new Set(sessions.map(session => session.id));
    const recent = recentChats.current.filter(id => available.has(id));
    if (!recent.length) return;
    const index = view === "chat" && activeId ? recent.indexOf(activeId) : -1;
    const next = recent[index < 0 ? 0 : (index + delta + recent.length) % recent.length];
    cyclingTo.current = next;
    onSelect(next);
  };
  const selectChatAt = (index: number) => { if (sessions[index]) onSelect(sessions[index].id); };
  const selectAdjacentChat = (delta: number) => {
    if (!sessions.length) return;
    const index = view === "chat" ? sessions.findIndex(session => session.id === activeId) : -1;
    selectChatAt(index < 0 ? (delta > 0 ? 0 : sessions.length - 1) : (index + delta + sessions.length) % sessions.length);
  };

  const [feedback, setFeedback] = useState<{ session: string | null; run?: string } | null>();
  const openFeedback = useCallback((run?: string) => {
    const session = visibleSessionIdRef.current;
    setFeedback(previous => previous ?? { session, run });
  }, []);
  useEffect(() => {
    const fromTurn = (event: Event) => openFeedback((event as CustomEvent<string>).detail);
    window.addEventListener("deepagent:feedback-turn", fromTurn);
    return () => window.removeEventListener("deepagent:feedback-turn", fromTurn);
  }, [openFeedback]);
  const selectConversation = (id: string) => {
    if (sidebarPreferences.unread[id]) {
      void changeSidebarPreferences({ type: "set_unread", session_id: id, unread: false })
        .catch(error => message.error(String(error)));
    }
    onSelect(id);
    directoryControl.current.closeIfCompact();
  };
  useSystemTray(showOnboarding, sessions, action => {
    setIsSearchOpen(false);
    if (action === "feedback") { openFeedback(); return; }
    setFeedback(previous => previous === undefined ? undefined : null);
    if (action === "new") {
      directoryControl.current.closeIfCompact();
      void onNewChat();
    } else selectConversation(action.session);
  });
  useAppKeyboardShortcuts({
    feedback: () => openFeedback(),
    goBack, goForward, toggleSidebar: () => directoryControl.current.toggle(), newChat: onNewChat,
    archiveChat: () => { if (activeId && view === "chat") onArchiveSession(activeId); },
    togglePin: () => { if (activeSession && view === "chat") onPinSession(activeSession.id, !activeSession.pinned); },
    openNewWindow: () => { if (activeId && view === "chat") onOpenSessionInNewWindow(activeId); },
    openFolder: () => { void onAddProject(); },
    settings: () => navigateTo(activeId, "settings"),
    keyboardShortcuts: () => { setActiveSettingsCategory("shortcuts"); navigateTo(activeId, "settings"); },
    showShortcuts: () => { setActiveSettingsCategory("shortcuts"); navigateTo(activeId, "settings"); },
    searchChats: () => setIsSearchOpen(true),
    search: () => setIsSearchOpen(true),
    newQuickChat: () => { void openDraftWindow(true).catch(error => message.error(String(error))); },
    newWindow: () => { void openDraftWindow().catch(error => message.error(String(error))); },
    nextChat: () => selectAdjacentChat(1), prevChat: () => selectAdjacentChat(-1),
    nextRecentChat: () => selectRecentChat(1), prevRecentChat: () => selectRecentChat(-1),
    ...Object.fromEntries(CHAT_SHORTCUT_IDS.map((id, index) => [id, () => selectChatAt(index)])),
    goToSkill: () => navigateTo(activeId, "skills"),
    mcp: () => { setActiveSettingsCategory("mcp"); navigateTo(activeId, "settings"); },
    personality: () => { setActiveSettingsCategory("personalize"); navigateTo(activeId, "settings"); },
    manageAutomations: () => navigateTo(activeId, "automation"),
    copyAsMarkdown: () => { if (activeId) onCopySession(activeId); },
    copyDeeplink: () => {
      if (activeId) void writeClipboardText(sessionDeepLink(activeId)).then(() => message.success(i18n.t("appNotice.linkCopied"))).catch(error => message.error(String(error)));
    },
    copySessionId: () => {
      if (activeId) void writeClipboardText(activeId).then(() => message.success(i18n.t("appNotice.idCopied"))).catch(error => message.error(String(error)));
    },
    copyWorkingDirectory: () => {
      if (activeId) void sessionWorkingDirectory(activeId).then(writeClipboardText).then(() => message.success(i18n.t("appNotice.cwdCopied"))).catch(error => message.error(String(error)));
    },
  }, !showOnboarding);

  const newChatSelected = view === "start" && navState.history[navState.index]?.startAction === "new-chat";
  const canGoBack = navState.index > 0;
  const canGoForward = navState.index < navState.history.length - 1;
  const activeChatBusy = Boolean(
    activePendingRunKey || (activeId && runningSessionIds.has(activeId))
  );
  const viewFrameKey =
    chatVisible
      ? chatFrameKey
      : view === "settings"
        ? `settings:${activeSettingsCategory}`
        : view;
  useLayoutEffect(() => { messageSendMotion.setFrame(viewFrameKey); }, [messageSendMotion, viewFrameKey]);

  // A chat frame still waiting for its session has no session identity at all:
  // `activeId` belongs to whatever conversation the user was looking at before
  // they started this run, so handing it to the frame makes session-scoped
  // surfaces (the usage bar above all) read the wrong ledger.
  const chatSessionId =
    activePendingRunKey !== null && chatFrameKey === `chat:${activePendingRunKey}`
      ? null
      : activeId;

  const closeCompactSidebar = () => directoryControl.current.closeIfCompact();
  const navigateFromRail = (next: View) => { navigateTo(activeId, next); closeCompactSidebar(); };
  const customizeView = view === "plugins" || view === "skills" ? view : null;
  const renderChat = (task?: import("./components/AutomationView").TaskChatOptions) => (
      <HistoryFrame title={headerTitle ?? t("sidebar.newChat")}
        immediate={!chatSessionId || activeChatBusy || !!approvals.length || !!activeQuestions.length || modePreview?.plan?.phase === "review"}>
      <ProcessStoreContext.Provider value={processDisclosureStore}>
      <ChatView
        transcriptFrame={frame}
        header={task?.header}
        draft={task?.draft}
        sessionId={chatSessionId}
        envMode={chatEnvMode ?? "local"}
        environmentLoading={!!chatSessionId && !chatEnvMode}
        selectedConnectionId={chatConnectionId}
        onEnvironmentChange={(mode, id) => {
          if (chatSessionId) selectEnvironment(chatSessionId, mode, id);
        }}
        repositoryPath={resolveChatRepositoryPath(chatSessionId, detail, activeProjectPath)}
        messages={task && !(detail?.summary.id === chatSessionId && detail?.history_page?.older_cursor)
          ? [...task.intro, ...chatMessages] : chatMessages}
        historyOpening={historyOpen?.id === chatSessionId && historyOpen.loading}
        historyOpenError={historyOpen?.id === chatSessionId ? historyOpen.error : null}
        onRetryHistory={() => reloadHistory()}
        onLoadFullHistory={() => reloadHistory(true)}
        hasOlderHistory={!!detail?.history_page?.older_cursor && detail.summary.id === chatSessionId && !activeChatBusy}
        historyLoading={historyLoad?.base === detail && historyLoad.loading}
        historyError={historyLoad?.base === detail ? historyLoad.error : null}
        onLoadOlderHistory={loadOlderHistory}
        onSend={onChatSend}
        onFollowUp={async (text, attachments, skills, mentions, display, delivery, requestId) => await onSubmit(text, attachments, undefined, undefined, skills, mentions, display, undefined, undefined, delivery, requestId) === true}
        onFork={onForkSession}
        onRewind={onRewindSession}
        onExport={onExportSession}
        onCopy={onCopySession}
        onRename={onRenameSession}
        onOpenInNewWindow={onOpenSessionInNewWindow}
        sessionMenuOptions={activeId ? sessionMenuOptions(activeId) : undefined}
        onPin={() => {
          if (activeSession) onPinSession(activeSession.id, !activeSession.pinned);
        }}
        onArchive={() => {
          if (activeSession) onArchiveSession(activeSession.id);
        }}
        pinned={activeSession?.pinned ?? false}
        title={headerTitle}
        timeline={detail?.timeline ?? []}
        approval={approvals[0] ?? null}
        approvalQueueCount={approvals.length}
        onApprovalDecision={onApprovalDecision}
        question={activeQuestions[0] ?? null}
        questionQueueCount={activeQuestions.length}
        onQuestionAnswer={onQuestionAnswer}
        busy={activeChatBusy}
        onStop={onStopRun}
        stopping={activeRunIsStopping}
        planMode={modePreview?.plan ? true : planMode}
        onExitPlanMode={exitPlan}
        goalPreview={planMode === true || modePreview?.plan ? undefined : modePreview?.goal}
        onToggleGoal={toggleActiveGoal}
        onEditGoal={(text) => changeActiveGoal("edit", text)}
        onRemoveGoal={() => changeActiveGoal("clear")}
        showPlanReview={modePreview?.plan?.phase === "review"}
        planMarkdown={modePreview?.plan?.phase === "review" ? modePreview.plan.markdown : undefined}
        onConfirmPlan={confirmPlan}
        onDismissPlanReview={dismissPlanReview}
        onRevisePlan={revisePlan}
        activeProjectPath={activeProjectPath}
        projectMapOpenSignal={projectMapOpenSignal}
        contextUsage={activeContextUsage}
      />
      </ProcessStoreContext.Provider>
      </HistoryFrame>
  );

  return (
    <div className="bg-sidebar-bg text-text-base font-sans h-screen w-full overflow-hidden flex flex-col relative"
      style={"__TAURI_INTERNALS__" in window ? { minWidth: 320, minHeight: 320 } : undefined}>
      <AppContextMenu />
      <CreateProjectDialog
        open={createProjectOpen}
        onClose={() => setCreateProjectOpen(false)}
        onCreate={onCreateProject}
        onOpenFolder={openProjectFolder}
        onManageRemote={connectionId => {
          if (connectionId) {
            setRemoteConnectRequestId(connectionId);
            navigateFromRail("remote");
          } else {
            setActiveSettingsCategory("connections");
            setOpenSshCreateRequest(request => request + 1);
            navigateFromRail("settings");
          }
        }}
      />
      <DASSkydivePanel open={skydiveOpen} onClose={() => setSkydiveOpen(false)} onSubmit={onSubmit} />
      <DictationStatus />
      <SidebarSectionDialog open={sectionDialogFor !== null} onClose={() => setSectionDialogFor(null)}
        onCreate={(name) => changeSidebarPreferences({ type: "create_section", name, session_id: sectionDialogFor?.session ?? null })}/>
      <TrustDialog projectPath={activeProjectPath} />
      <DesktopUpdateController />
      <CustomTitleBar
        onToggleSidebar={view === "knowledge" ? undefined : () => directoryControl.current.toggle()}
        canGoBack={canGoBack}
        canGoForward={canGoForward}
        onBack={goBack}
        onForward={goForward}
      />

      <div
        className="app-workspace"
        data-active-surface={view}
        aria-hidden={showOnboarding || undefined}
        inert={showOnboarding || undefined}
      >
        {feedback !== undefined && !showOnboarding && <Suspense fallback={null}>
          <FeedbackDialog request={feedback} sessions={sessions} close={() => setFeedback(null)} />
        </Suspense>}
        <AppNavigationRail activeSurface={newChatSelected ? "new-chat" : view} onFeedback={() => openFeedback()}
          onHome={() => navigateFromRail("start")}
          onNewChat={() => { onNewChat(); closeCompactSidebar(); }}
          onOpenSearch={() => { setIsSearchOpen(true); closeCompactSidebar(); }}
          onOpenCustomize={() => {
            if (!customizeView) navigateFromRail("plugins");
            directoryControl.current.openCustomize();
          }}
          onOpenKnowledge={() => navigateFromRail("knowledge")} onOpenAutomation={() => navigateFromRail("automation")}
          onOpenRemote={() => navigateFromRail("remote")}
          onOpenDatabase={() => navigateFromRail("database")}
          onOpenSkydive={() => setSkydiveOpen(true)}
          onOpenSettings={() => navigateFromRail("settings")} onPrepareSurface={preloadSurface} onLogout={onLogout}
          pluginPages={pluginMenuPages} onOpenPluginPage={navigateFromRail} />
        <DirectoryFrame control={directoryControl} customizing={!!customizeView}
          overlaySize={view === "settings" ? 232 : view === "remote" ? 256 : view === "automation" ? 304 : 240}
          mainRef={mainSurfaceRef} sidebarRef={sidebarRegionRef}
          sidebar={view === "knowledge" ? null : <div ref={sidebarRegionRef} id="app-context-sidebar" className="app-sidebar-region">
          {customizeView && <CustomizeSidebar active={customizeView}
            onSelect={navigateFromRail} onPrepare={preloadSurface}
            onCollapse={() => directoryControl.current.dismiss()} />}
          {view === "database" && <WorkspaceSidebar
            title={t("sidebar.database")}
            onCollapse={() => directoryControl.current.dismiss()}>
            <div className="flex min-h-0 flex-1 flex-col" ref={setDatabaseSlot} />
          </WorkspaceSidebar>}
          {view === "automation" && <div className="h-full w-full min-w-0" ref={setAutomationSlot} />}
          {view !== "settings" && view !== "remote" && view !== "automation" && view !== "database" && !customizeView && (
            <div className="flex h-full w-full flex-shrink-0 overflow-hidden">
              <Sidebar
                recentTasks={recentTasks}
                onOpenTask={id => { setTaskRequest({ id }); navigateFromRail("automation"); }}
                sessions={sessions}
                projects={projects}
                activeProjectPath={activeProjectPath}
                activeId={activeId}
                newChatSelected={newChatSelected}
                onPrepareSession={session => {
                  if (!activeRunIdsRef.current.has(session.id)) sessionPrefetch.warm(session.id, session.updated_at ?? 0);
                }}
                onSelect={selectConversation}
                sessionMenuOptions={sessionMenuOptions}
                onSelectProject={onSelectProject}
                onNewChat={(path) => { void onNewChat(path); closeCompactSidebar(); }}
                onNewSectionChat={onNewSectionChat}
                onArchiveSection={onArchiveSection}
                onCreateProject={() => setCreateProjectOpen(true)}
                onPinSession={onPinSession}
                onArchiveSession={onArchiveSession}
                sessionActions={{
                  rename: (id, title) => onRenameSession(title, id),
                  copy: onCopySession,
                  fork: (id) => { void onForkSession(id); },
                  openInNewWindow: onOpenSessionInNewWindow,
                  automation: (id) => navigateTo(id, "automation"),
                }}
                onArchiveAllSessions={onArchiveAllSessions}
                onRemoveProject={onRemoveProject}
                onPinProject={onPinProject}
                onOpenProject={onOpenProject}
                onOpenProjectMap={onOpenProjectMap}
                onEditProject={onEditProject}
                onAddProjectSection={() => setSectionDialogFor({ session: null })}
                onArchiveProject={onArchiveProject}
                onCollapse={() => directoryControl.current.dismiss()}
                runningSessionIds={runningSessionIds}
              />
            </div>
          )}
          {view === "settings" && (
            <div className="flex h-full w-full min-w-0 overflow-hidden">
              <Suspense fallback={<div className="h-full w-full bg-sidebar-bg" />}>
                <SettingsSidebar
                  onBack={goBack}
                  activeCategoryId={activeSettingsCategory}
                  onSelectCategory={onSelectSettingsCategory}
                />
              </Suspense>
            </div>
          )}
          {view === "remote" && (
            <div className="flex h-full w-full min-w-0 overflow-hidden">
              <RemoteSidebar
                selected={remoteConnection}
                connectRequestId={remoteConnectRequestId}
                onConnectRequestHandled={() => setRemoteConnectRequestId(null)}
                onSelect={connection => {
                  setRemoteConnection(connection);
                  setRemoteConnectRequestId(null);
                }}
              />
            </div>
          )}
        </div>}
          main={<main
          ref={mainSurfaceRef}
          className="app-main-surface relative flex flex-1 overflow-hidden"
        >
          <MessageSendMotionContext.Provider value={messageSendMotion}>
          <OpenModelSettingsContext.Provider value={openModelSettings}>
          <Suspense fallback={view === "remote" ? <RemoteEmptyState /> : <PagePlaceholder title={t(`sidebar.${view}`, { defaultValue: t("sidebar.home") })} />}>
            {view !== "chat" && view !== "automation" && (
              <Activity mode={view === "start" ? "visible" : "hidden"}>
              <div key="start" data-surface="start" hidden={view !== "start"} className="view-frame">
                <StartView
                  petDraft={petDraft}
                  onCancelPetDraft={() => setPetDraft(false)}
                  projectName={activeProjectName}
                  activeProjectPath={activeProjectPath}
                  projectMapOpenSignal={projectMapOpenSignal}
                  projects={projects}
                  onSelectProject={onSelectProject}
                  onAddProject={onAddProject}
                  onSubmit={onSubmit}
                />
              </div>
              </Activity>
            )}
            {view === "chat" && (
              <div key={viewFrameKey} data-surface="chat" className="view-frame">
                {renderChat()}
              </div>
            )}
            {(view === "skills" || visitedViews.includes("skills")) && (
              <div key="skills" data-surface="skills" hidden={view !== "skills"} className={view === "skills" ? "view-frame" : "hidden"}>
                <SurfaceVisibility.Provider value={view === "skills"}>
                <SkillsView />
                </SurfaceVisibility.Provider>
              </div>
            )}
            {(view === "knowledge" || visitedViews.includes("knowledge")) && (
              <div key="knowledge" data-surface="knowledge" hidden={view !== "knowledge"} className={view === "knowledge" ? "view-frame" : "hidden"}>
                <SurfaceVisibility.Provider value={view === "knowledge"}>
                <KnowledgeView key={activeProjectPath} />
                </SurfaceVisibility.Provider>
              </div>
            )}
            {(view === "plugins" || visitedViews.includes("plugins")) && (
              <div key="plugins" data-surface="plugins" hidden={view !== "plugins"} className={view === "plugins" ? "view-frame" : "hidden"}>
                <SurfaceVisibility.Provider value={view === "plugins"}>
                <PluginsView onOpenSettingsPage={openPluginSettings} />
                </SurfaceVisibility.Provider>
              </div>
            )}
            {(view === "automation" || visitedViews.includes("automation")) && (
              <div key="automation" data-surface="automation" hidden={view !== "automation"} className={view === "automation" ? "view-frame" : "hidden"}>
                <AutomationView sidebar={automationSlot} active={view === "automation"} projects={projects}
                  selectedId={taskRequest?.id ?? ""}
                  requestedRun={taskRequest?.run}
                  onSelect={id => { setTaskRequest(id ? { id } : null); closeCompactSidebar(); }}
                  copyActions={taskChatReady && chatSessionId ? {
                    ...sessionMenuOptions(chatSessionId), onCopy: () => onCopySession(chatSessionId),
                  } : undefined}
                  renderChat={renderChat} messages={taskChatReady ? chatMessages : []} onRecent={setRecentTasks}
                  showRun={showScheduledRun} chatReady={taskChatReady} />
              </div>
            )}
            {view === "remote" && (
              <div key={viewFrameKey} data-surface="remote" className="view-frame">
                {remoteConnection?.status === "connected"
                  ? <RemoteView key={remoteConnection.id} connection={remoteConnection} />
                  : <RemoteEmptyState connection={remoteConnection} />}
              </div>
            )}
            {(view === "database" || visitedViews.includes("database")) && (
              <div key="database" data-surface="database" hidden={view !== "database"} className={view === "database" ? "view-frame" : "hidden"}>
                <SurfaceVisibility.Provider value={view === "database"}>
                  <DatabaseView sidebar={databaseSlot} onSelect={closeCompactSidebar} />
                </SurfaceVisibility.Provider>
              </div>
            )}
            {isPluginMenuView && (
              <div key={viewFrameKey} data-surface={view} className="view-frame">
                {activePluginPage ? (
                  renderPluginMenuPage(activePluginPage, activeProjectPath)
                ) : (
                  <p role="status" className="m-auto px-6 text-sm text-text-secondary">
                    {t("sidebar.pluginPageUnavailable")}
                  </p>
                )}
              </div>
            )}
            {(view === "settings" || visitedViews.includes("settings")) && (
              <div key="settings" data-surface="settings" hidden={view !== "settings"} className={view === "settings" ? "view-frame" : "hidden"}>
                <SettingsView
                  activeCategoryId={activeSettingsCategory}
                  contextUsage={view === "settings" && activeSettingsCategory === "appearance" ? activeContextUsage : undefined}
                  onOpenResources={() => onSelectSettingsCategory("resources")}
                  projects={projects}
                  onAddProject={openProjectFolder}
                  visible={view === "settings"}
                  onCreatePet={openPetDraft}
                  openSshCreateRequest={openSshCreateRequest}
                />
              </div>
            )}
          </Suspense>
          </OpenModelSettingsContext.Provider>
          </MessageSendMotionContext.Provider>
        </main>}
        />
      </div>

      {/* Overlays */}
      {isSearchOpen && (
        <Suspense fallback={null}>
          <SearchModal
            isOpen={isSearchOpen}
            onClose={() => setIsSearchOpen(false)}
            sessions={sessions}
            projects={projects}
            onSelectSession={onSelect}
          />
        </Suspense>
      )}

      <Suspense
        fallback={showOnboarding && (
          <div
            className="onboarding-overlay onboarding-suspense-cover absolute top-8 inset-x-0 bottom-0 z-50"
            aria-busy="true"
          />
        )}
      >
        {showOnboarding && (
          <OnboardingWizard
            onComplete={() => {
              setShowOnboarding(false);
              refreshSessions();
            }}
          />
        )}
        <SplashReady />
      </Suspense>
</div>
  );
}
