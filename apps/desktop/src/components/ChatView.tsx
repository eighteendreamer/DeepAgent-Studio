import { HoverInfo } from "./ui/HoverInfo";
import { useState, useEffect, useMemo, useRef, useCallback } from "react";
import { useAppKeyboardShortcuts } from "../keyboardShortcuts";
import type { ReactNode } from "react";
import { FontAwesomeIcon } from "@fortawesome/react-fontawesome";
import { convertFileSrc } from "@tauri-apps/api/core";
import type {
  ChatMessage,
  ComposerAttachment,
  ComposerMention,
  ComposerSkillSelection,
  ContextUsageSnapshot,
  TimelineEntry,
  ApprovalRequest,
  QuestionRequest,
  ProjectMapStatus,
  SubagentSummary,
} from "../types";
import { Composer } from "./Composer";
import { FollowUpPanel } from "./FollowUpPanel";
import { useFollowUpEditor } from "./useFollowUpEditor";
import { loadComposerPreferences, useComposerPreferences } from "./composerPreferences";
import { ComposerGoalBar, PlanReviewActions } from "./ConversationModeCards";
import type { SessionGoal } from "../api";
import { ComposerActivityBar } from "./ComposerActivityBar";
import { collectComposerActivity, conversationTools } from "./composerActivityData";
import { loadChangeTurns, saveUndoneTurn, useChangeTurnsSnapshot } from "./changes/changeQueries";
import { editedFilesFromTools } from "./chat-timeline/editedFiles";
import { ApprovalDialog } from "./ApprovalDialog";
import { AskUserQuestionCard } from "./AskUserQuestionCard";
import { RenameSessionDialog } from "./RenameSessionDialog";
import { EnvironmentInfoMenu } from "./EnvironmentInfoMenu";
import { ProjectMapStatusBadge } from "./project-map/ProjectMapPanel";
import { BottomPanelWorkbench } from "./BottomPanelWorkbench";
import { WorkbenchWindowActions } from "./WorkbenchWindowActions";
import { ChatSessionMenu, type SessionMenuOptions } from "./ChatSessionMenu";
import { TintButton } from "./ui/TintButton";
import { Button } from "./shadcn/button";
import { message as toast } from "./message";
import { useTranslation } from "react-i18next";
import {
  OPEN_AUTOMATION_EVENT,
  previewReadDataUrl,
  projectMapStatus,
  SEND_TO_CHAT_EVENT,
  workspaceChangeUndo,
} from "../api";
import { useGitStatus } from "../hooks/useGitStatus";
import { FloatingGitWorkbench } from "./git/GitWorkbench";
import {
  createPluginTab,
  type PluginConnectionSummary,
  type PluginTab,
  type PluginToolCard,
} from "./plugins/pluginRegistry";
import { usePluginAppCards } from "./plugins/usePluginAppCards";
import { parseMentionContexts, stripUserMarkers } from "./chat-timeline/chatMessageMapper";
import { RightSidebarWorkbench } from "./RightSidebarWorkbench";
import { HistoryPageControl } from "./chat-timeline/HistoryPageControl";
import { ChatTimeline, type SubagentSourceTarget } from "./chat-timeline/ChatTimeline";
import { SubagentWorkbenchContext } from "./chat-timeline/SubagentGroup";
import { useSettledBackgroundSubagents } from "./chat-timeline/useSettledBackgroundSubagents";
import { useTimelineScroll } from "./chat-timeline/useTimelineScroll";
import { SessionUsageBar } from "./SessionUsageBar";
import { browserLinkTarget, resolveMessageTarget } from "./messageTargets";
import { getBrowserSettings, openExternalUrl } from "../api";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "./shadcn/dialog";

const PROJECT_MAP_OPEN_EVENT = "deepagent:open-project-map";
const PROJECT_MAP_TAB_ID = "project-map";
const SUBAGENT_TAB_ID = "subagent-conversation";

interface Props {
  header?: React.ReactNode;
  draft?: { value: string; onChange: (value: string) => void };
  onFollowUp?: (text: string, attachments: ComposerAttachment[], skills: ComposerSkillSelection[], mentions: ComposerMention[], displayText: string, delivery: "queue" | "guide", requestId: string) => Promise<boolean>;
  /** Active session id for per-session UI persistence. */
  sessionId?: string | null;
  envMode: "local" | "remote";
  environmentLoading: boolean;
  selectedConnectionId: string | null;
  onEnvironmentChange: (mode: "local" | "remote", connectionId: string | null) => void;
  messages: ChatMessage[];
  historyOpening?: boolean;
  historyOpenError?: string | null;
  onRetryHistory?: () => void;
  onLoadFullHistory?: () => void;
  hasOlderHistory?: boolean;
  historyLoading?: boolean;
  historyError?: string | null;
  onLoadOlderHistory?: () => void;
  onSend: (
    text: string,
    attachments?: ComposerAttachment[],
    selectedSkills?: ComposerSkillSelection[],
    mentions?: ComposerMention[],
    displayText?: string,
  ) => void;
  /** Fork the current session into a new branch from its latest point. */
  onFork?: () => void;
  /** Rewind the current session to a timeline sequence (destructive). */
  onRewind?: (toSeq: number) => void;
  /** Export the current session transcript. */
  onExport?: (format: "markdown" | "json") => void;
  /** Copy the current session transcript. */
  onCopy?: () => void;
  /** Rename the current session. */
  onRename?: (title: string) => void | Promise<void>;
  /** Open the current session in a new window. */
  onOpenInNewWindow?: () => void;
  sessionMenuOptions?: SessionMenuOptions;
  /** Pin or unpin the current session. */
  onPin?: () => void;
  /** Archive the current session. */
  onArchive?: () => void;
  /** Whether the current session is pinned. */
  pinned?: boolean;
  /** Current session display title. */
  title?: string | null;
  /** The session timeline, used to offer rewind anchors. */
  timeline?: TimelineEntry[];
  /** Head-of-queue tool approval, overlaid on the composer like a question. */
  approval?: ApprovalRequest | null;
  /** Total queued approvals (including the current one). */
  approvalQueueCount?: number;
  /** Resolve the current approval (allow / deny). */
  onApprovalDecision?: (req: ApprovalRequest, approved: boolean, scope?: string) => void;
  /** Head-of-queue question the run is blocked on (`ask_user_question`). */
  question?: QuestionRequest | null;
  /** Total queued questions (including the current one). */
  questionQueueCount?: number;
  /** Answer the current question, or pass `null` to skip it. */
  onQuestionAnswer?: (req: QuestionRequest, answers: Record<string, string> | null) => void;
  /** True while a run is streaming - disables the composer send button. */
  busy?: boolean;
  /** Stop the in-flight run (manual cancel). */
  onStop?: () => void;
  /** Cancellation was accepted and the backend is draining the run. */
  stopping?: boolean;
  /** Current session is in read-only Plan mode. */
  planMode?: boolean | null;
  onExitPlanMode?: () => void;
  goalPreview?: SessionGoal;
  onToggleGoal: () => void;
  onEditGoal: (text: string) => void;
  onRemoveGoal: () => void;
  showPlanReview?: boolean;
  onConfirmPlan: () => void;
  onDismissPlanReview: () => void;
  /** Explicitly selected project path. Empty means the chat is not project-bound. */
  activeProjectPath?: string | null;
  /** Authoritative current chat repository path, supplied independently of global selection. */
  repositoryPath?: string | null;
  /** Incremented by parent when another UI surface asks to open the project map. */
  projectMapOpenSignal?: number;
  /** Latest context usage snapshot for the active session/run. */
  contextUsage?: ContextUsageSnapshot | null;
}

type OfficeContextView = {
  type: string;
  title?: string;
  meta: Array<{ label: string; value: string }>;
  body?: string;
  prompt: string;
};

const OFFICE_FIELD_LABELS = [
  "类型",
  "当前预览文件",
  "文件类型",
  "路径",
  "已导出",
  "内容",
  "提取内容摘要",
];

function parseOfficeContextMessage(content: string): OfficeContextView | null {
  const match = content.match(/<office-context>\s*([\s\S]*?)\s*<\/office-context>\s*([\s\S]*)/);
  if (!match) return null;

  const fields = parseOfficeFields(match[1].trim());
  const type = fields.get("类型") || fields.get("文件类型") || "办公上下文";
  const title = fields.get("当前预览文件");
  const body = fields.get("内容") || fields.get("提取内容摘要");
  const meta = Array.from(fields.entries())
    .filter(([label]) => !["类型", "当前预览文件", "内容", "提取内容摘要"].includes(label))
    .map(([label, value]) => ({ label, value }));

  return {
    type,
    title,
    meta,
    body,
    prompt: match[2].trim(),
  };
}

function parseOfficeFields(context: string): Map<string, string> {
  const compactFields = parseCompactOfficeFields(context);
  if (!context.includes("\n") && compactFields.size > 0) {
    return compactFields;
  }

  const fields = new Map<string, string>();
  const lines = context.replace(/\r\n/g, "\n").split("\n");
  let current: string | null = null;

  for (const rawLine of lines) {
    const line = rawLine.trimEnd();
    const label = OFFICE_FIELD_LABELS.find((candidate) => line.startsWith(`${candidate}:`));
    if (label) {
      current = label;
      fields.set(label, line.slice(label.length + 1).trim());
      continue;
    }
    if (current) {
      const prev = fields.get(current) ?? "";
      fields.set(current, prev ? `${prev}\n${line}` : line.trim());
    }
  }

  if (fields.size > 0) return fields;

  // Also tolerate a compact one-line payload copied from an old plain bubble.
  return compactFields;
}

function parseCompactOfficeFields(context: string): Map<string, string> {
  const fields = new Map<string, string>();
  const hits: Array<{ label: string; start: number; valueStart: number }> = [];

  for (const label of OFFICE_FIELD_LABELS) {
    const needle = `${label}:`;
    let start = context.indexOf(needle);
    while (start >= 0) {
      hits.push({ label, start, valueStart: start + needle.length });
      start = context.indexOf(needle, start + needle.length);
    }
  }

  hits.sort((a, b) => a.start - b.start);
  for (let i = 0; i < hits.length; i++) {
    const hit = hits[i];
    const end = hits[i + 1]?.start ?? context.length;
    const value = context.slice(hit.valueStart, end).trim();
    if (value) fields.set(hit.label, value);
  }

  return fields;
}

function copyText(text: string) {
  if (navigator.clipboard?.writeText) {
    navigator.clipboard
      .writeText(text)
      .then(() => toast.success("已复制"))
      .catch(() => fallbackCopyText(text));
    return;
  }
  fallbackCopyText(text);
}

function fallbackCopyText(text: string) {
  const textarea = document.createElement("textarea");
  textarea.value = text;
  textarea.style.position = "fixed";
  textarea.style.opacity = "0";
  document.body.appendChild(textarea);
  textarea.select();
  try {
    document.execCommand("copy");
    toast.success("已复制");
  } catch {
    toast.error("复制失败");
  } finally {
    document.body.removeChild(textarea);
  }
}

function stripAttachmentContext(content: string): string {
  return content.replace(/\n*<attachments>[\s\S]*?<\/attachments>\s*/g, "").trim();
}

function stripSkillContext(content: string): string {
  return content.replace(/\n*<skill-context\b[^>]*>[\s\S]*?<\/skill-context>\s*/g, "").trim();
}

function stripMentionContext(content: string): string {
  return content.replace(/\n*<context-items>[\s\S]*?<\/context-items>\s*/g, "").trim();
}

function parseSkillContexts(content: string): ComposerSkillSelection[] {
  const skills: ComposerSkillSelection[] = [];
  const contextRegex = /<skill-context\b([^>]*)>/g;
  let match: RegExpExecArray | null;
  while ((match = contextRegex.exec(content)) !== null) {
    const attrs = parseAttachmentAttrs(match[1]);
    const id = attrs.id?.trim();
    const name = attrs.name?.trim();
    if (id && name) skills.push({ id, name });
  }
  return skills;
}

function parseAttachmentContext(content: string): ComposerAttachment[] {
  const match = content.match(/<attachments>\s*([\s\S]*?)\s*<\/attachments>/);
  if (!match) return [];
  const attachments: ComposerAttachment[] = [];
  const blockRegex = /<attachment\s+([^>]*)>([\s\S]*?)<\/attachment>/g;
  let block: RegExpExecArray | null;
  while ((block = blockRegex.exec(match[1])) !== null) {
    const attrs = parseAttachmentAttrs(block[1]);
    const body = block[2];
    const path = body.match(/^path:\s*(.+)$/m)?.[1]?.trim();
    const sizeText = body.match(/^size:\s*(\d+)\s+bytes$/m)?.[1];
    const kind = normalizeAttachmentKind(attrs.kind, attrs.type);
    attachments.push({
      id: `parsed-${attrs.index ?? attachments.length + 1}-${attrs.name ?? "attachment"}`,
      kind,
      name: attrs.name ?? (kind === "image" ? "image" : "attachment"),
      mime: attrs.type ?? (kind === "image" ? "image/*" : "application/octet-stream"),
      size: sizeText ? Number(sizeText) || 0 : 0,
      source: "paste",
      originalPath: path,
      localPath: path,
      status: "ready",
    });
  }
  return attachments;
}

function parseAttachmentAttrs(raw: string): Record<string, string> {
  const attrs: Record<string, string> = {};
  const attrRegex = /(\w+)="([^"]*)"/g;
  let match: RegExpExecArray | null;
  while ((match = attrRegex.exec(raw)) !== null) {
    attrs[match[1]] = match[2];
  }
  return attrs;
}

function normalizeAttachmentKind(
  kind?: string,
  mime?: string
): ComposerAttachment["kind"] {
  if (kind === "image" || kind === "text" || kind === "file") return kind;
  if (mime?.startsWith("image/")) return "image";
  if (mime?.startsWith("text/")) return "text";
  return "file";
}

function attachmentLabel(item: ComposerAttachment): string {
  if (item.status === "processing") return item.kind === "image" ? "识别中" : "处理中";
  if (item.status === "error") return item.error ?? "处理失败";
  if (item.kind === "image") return item.mime || "图片";
  if (item.kind === "text") return "文本";
  return item.mime || "文件";
}

function formatAttachmentSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

function attachmentPath(item: ComposerAttachment): string | null {
  const path = item.originalPath ?? item.localPath;
  return path?.trim() || null;
}

function UserAttachmentCard({ item }: { item: ComposerAttachment }) {
  const [loadedSrc, setLoadedSrc] = useState<string | null>(() => item.dataUrl ?? null);
  const [imageFailed, setImageFailed] = useState(false);
  const path = attachmentPath(item);

  useEffect(() => {
    let cancelled = false;
    setImageFailed(false);

    if (item.kind !== "image") {
      setLoadedSrc(null);
      return () => {
        cancelled = true;
      };
    }

    if (item.dataUrl) {
      setLoadedSrc(item.dataUrl);
      return () => {
        cancelled = true;
      };
    }

    if (!path) {
      setLoadedSrc(null);
      return () => {
        cancelled = true;
      };
    }

    setLoadedSrc(null);
    previewReadDataUrl(path)
      .then((dataUrl) => {
        if (!cancelled && dataUrl) setLoadedSrc(dataUrl);
      })
      .catch(() => {
        const assetSrc = convertFileSrc(path);
        if (!cancelled) setLoadedSrc(assetSrc);
      });

    return () => {
      cancelled = true;
    };
  }, [item.kind, item.dataUrl, path]);

  const imageSrc = item.kind === "image" && !imageFailed ? loadedSrc : null;

  return (
    <HoverInfo content={item.originalPath ?? item.localPath ?? item.name}><div
      className="group/attachment flex min-h-14 max-w-[220px] items-center gap-2 overflow-hidden rounded-xl border border-border-theme bg-elevated-bg px-2 py-2 shadow-sm"

    >
      {imageSrc ? (
        <img
          src={imageSrc}
          alt={item.name}
          className="h-12 w-12 shrink-0 rounded-lg border border-border-theme object-cover"
          onError={() => setImageFailed(true)}
        />
      ) : (
        <div className="flex h-12 w-12 shrink-0 items-center justify-center rounded-lg border border-border-theme bg-sidebar-bg text-text-secondary">
          <FontAwesomeIcon
            icon={["fas", item.kind === "image" ? "image" : item.kind === "text" ? "file-lines" : "file"]}
            className="text-[15px]"
          />
        </div>
      )}
      <div className="min-w-0 flex-1 text-left">
        <div className="truncate text-[12px] font-medium text-text-base">{item.name}</div>
        <div className="truncate text-[11px] text-text-secondary">
          {attachmentLabel(item)}
          {formatAttachmentSize(item.size) ? ` · ${formatAttachmentSize(item.size)}` : ""}
        </div>
      </div>
    </div></HoverInfo>
  );
}

function UserAttachments({ attachments }: { attachments: ComposerAttachment[] }) {
  if (attachments.length === 0) return null;
  return (
    <div className="mb-2 flex max-w-[80%] flex-wrap justify-end gap-2">
      {attachments.map((item) => (
        <UserAttachmentCard key={item.id} item={item} />
      ))}
    </div>
  );
}

export function UserContextChips({
  skills,
  mentions,
}: {
  skills: ComposerSkillSelection[];
  mentions: ComposerMention[];
}) {
  if (skills.length === 0 && mentions.length === 0) return null;
  const mentionIcon = (mention: ComposerMention) => {
    if (mention.kind === "folder") return "folder";
    if (mention.kind === "file") return "file";
    if (mention.kind === "goal") return "bullseye";
    if (mention.kind === "plugin") return "puzzle-piece";
    return "list-check";
  };
  const mentionLabel = (mention: ComposerMention) => {
    if (mention.kind === "goal") return "目标";
    if (mention.kind === "plugin") return mention.name;
    if (mention.kind === "plan_mode") return "计划模式";
    return mention.relPath || mention.name;
  };
  const mentionTitle = (mention: ComposerMention) => {
    if (mention.kind === "goal") return mention.text;
    if (mention.kind === "plugin") return mention.id;
    if (mention.kind === "plan_mode") return "开启计划模式";
    return mention.path;
  };

  return (
    <div className="mb-2 flex max-w-[80%] flex-wrap justify-end gap-1.5">
      {skills.map((skill) => (
        <HoverInfo key={`skill-${skill.id}`} content={`${skill.name} (${skill.id})`}><span
          className="inline-flex max-w-[220px] items-center rounded-md border border-primary/20 bg-primary/10 px-2 py-1 text-[13px] font-medium text-primary"

        >
          <FontAwesomeIcon icon={["fas", "cube"]} className="mr-1.5 text-[11px]" />
          <span className="truncate">{skill.name || skill.id}</span>
        </span></HoverInfo>
      ))}
      {mentions.map((mention, index) => (
        <HoverInfo key={`mention-${index}-${mentionLabel(mention)}`} content={mentionTitle(mention)}><span
          className="inline-flex max-w-[260px] items-center rounded-md border border-border-theme bg-sidebar-bg px-2 py-1 text-[13px] font-medium text-text-base"

        >
          <FontAwesomeIcon icon={["fas", mentionIcon(mention) as any]} className="mr-1.5 text-[11px] text-text-secondary" />
          <span className="truncate">{mentionLabel(mention)}</span>
        </span></HoverInfo>
      ))}
    </div>
  );
}

const USER_SKILL_MARKER = "\uE000";
const USER_MENTION_MARKER = "\uE001";

function UserInlineContent({
  content,
  skills,
  mentions,
}: {
  content: string;
  skills: ComposerSkillSelection[];
  mentions: ComposerMention[];
}) {
  const mentionIcon = (mention: ComposerMention) => {
    if (mention.kind === "folder") return "folder";
    if (mention.kind === "file") return "file";
    if (mention.kind === "goal") return "bullseye";
    if (mention.kind === "plugin") return "puzzle-piece";
    return "list-check";
  };
  const mentionLabel = (mention: ComposerMention) => {
    if (mention.kind === "goal") return "目标";
    if (mention.kind === "plugin") return mention.name;
    if (mention.kind === "plan_mode") return "计划模式";
    return mention.relPath || mention.name;
  };
  const mentionTitle = (mention: ComposerMention) => {
    if (mention.kind === "goal") return mention.text;
    if (mention.kind === "plugin") return mention.id;
    if (mention.kind === "plan_mode") return "开启计划模式";
    return mention.path;
  };
  const renderSkillChip = (skill: ComposerSkillSelection, key: string) => (
    <HoverInfo key={key} content={`${skill.name} (${skill.id})`}><span
      className="mx-0.5 inline-flex max-w-[220px] translate-y-[2px] items-center rounded-md border border-primary/20 bg-primary/10 px-1.5 py-0.5 text-[13px] font-medium leading-none text-primary"

    >
      <FontAwesomeIcon icon={["fas", "cube"]} className="mr-1 text-[11px]" />
      <span className="truncate">{skill.name || skill.id}</span>
    </span></HoverInfo>
  );
  const renderMentionChip = (mention: ComposerMention, key: string) => (
    <HoverInfo key={key} content={mentionTitle(mention)}><span
      className="mx-0.5 inline-flex max-w-[260px] translate-y-[2px] items-center rounded-md border border-border-theme bg-sidebar-bg px-1.5 py-0.5 text-[13px] font-medium leading-none text-text-base"

    >
      <FontAwesomeIcon icon={["fas", mentionIcon(mention) as any]} className="mr-1 text-[11px] text-text-secondary" />
      <span className="truncate">{mentionLabel(mention)}</span>
    </span></HoverInfo>
  );

  const markerRegex = /[\uE000\uE001]/g;
  const hasMarkers = markerRegex.test(content);
  markerRegex.lastIndex = 0;
  if (!hasMarkers) {
    return (
      <>
        {skills.map((skill) => renderSkillChip(skill, `skill-prefix-${skill.id}`))}
        {mentions.map((mention, index) => renderMentionChip(mention, `mention-prefix-${index}`))}
        {content}
      </>
    );
  }

  const nodes: ReactNode[] = [];
  let offset = 0;
  let skillIndex = 0;
  let mentionIndex = 0;
  let index = 0;
  let match: RegExpExecArray | null;
  while ((match = markerRegex.exec(content)) !== null) {
    const text = content.slice(offset, match.index);
    if (text) nodes.push(<span key={`text-${index}`}>{text}</span>);
    if (match[0] === USER_SKILL_MARKER) {
      const skill = skills[skillIndex];
      if (skill) nodes.push(renderSkillChip(skill, `skill-${index}`));
      skillIndex += 1;
    } else if (match[0] === USER_MENTION_MARKER) {
      const mention = mentions[mentionIndex];
      if (mention) nodes.push(renderMentionChip(mention, `mention-${index}`));
      mentionIndex += 1;
    }
    offset = match.index + 1;
    index += 1;
  }
  const tail = content.slice(offset);
  if (tail) nodes.push(<span key="text-tail">{tail}</span>);
  return <>{nodes}</>;
}

export function UserTurn({
  message,
  busy,
  onResend,
}: {
  message: ChatMessage;
  busy: boolean;
  onResend: (text: string, skills?: ComposerSkillSelection[], mentions?: ComposerMention[]) => void;
}) {
  const skills = message.selectedSkills?.length ? message.selectedSkills : parseSkillContexts(message.content);
  const mentions = message.mentions?.length ? message.mentions : parseMentionContexts(message.content);
  const parsedAttachments = parseAttachmentContext(message.content);
  const attachments = message.attachments?.length ? message.attachments : parsedAttachments;
  const visibleContent = stripMentionContext(stripAttachmentContext(stripSkillContext(message.content)));
  const hasVisibleMessage = Boolean(visibleContent || skills.length > 0 || mentions.length > 0);
  const office = parseOfficeContextMessage(visibleContent);
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(visibleContent);

  const submitEdit = () => {
    const text = draft.trim();
    if (!text || busy) return;
    setEditing(false);
    onResend(text, skills, mentions);
  };

  return (
    <div className="flex flex-col items-end mb-8 w-full max-w-4xl mx-auto group">
      {editing ? (
        <div className="w-full max-w-[80%] rounded-2xl rounded-tr-sm bg-sidebar-bg px-4 py-3">
          <textarea
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            rows={1}
            className="block min-h-[1.6em] w-full resize-none bg-transparent text-[15px] leading-relaxed text-text-base outline-none"
            autoFocus
          />
          <div className="mt-2 flex justify-end gap-2">
            <TintButton
              type="button"
              onClick={() => {
                setDraft(visibleContent);
                setEditing(false);
              }}
            >
              取消
            </TintButton>
            <TintButton type="button" className="font-medium" onClick={submitEdit} disabled={busy || !draft.trim()}>
              重发
            </TintButton>
          </div>
        </div>
      ) : (
        <>
          <UserAttachments attachments={attachments} />
          {hasVisibleMessage && (
            <div className="bg-sidebar-bg text-text-base px-4 py-3 rounded-2xl rounded-tr-sm text-[15px] max-w-[80%]">
              {office && !message.selectedSkills?.length && !message.mentions?.length ? (
                <OfficeContextBubble office={office} />
              ) : (
                <UserInlineContent content={visibleContent} skills={skills} mentions={mentions} />
              )}
            </div>
          )}
        </>
      )}
      {!editing && (
        <div className="flex text-text-secondary mt-2 space-x-3 text-sm opacity-0 group-hover:opacity-100 transition-opacity w-full justify-end">
          <HoverInfo content="复制"><button
            type="button"

            aria-label="复制"
            onClick={() => copyText(visibleContent)}
            className="hover:text-text-base"
          >
            <FontAwesomeIcon icon={["far", "copy"]} />
          </button></HoverInfo>
          <HoverInfo content="编辑后重发"><button
            type="button"

            aria-label="编辑后重发"
            onClick={() => setEditing(true)}
            disabled={busy || !visibleContent}
            className="hover:text-text-base disabled:opacity-40"
          >
            <FontAwesomeIcon icon={["fas", "pen"]} />
          </button></HoverInfo>
        </div>
      )}
    </div>
  );
}

function OfficeContextBubble({ office }: { office: OfficeContextView }) {
  return (
    <div className="min-w-0">
      <div className="mb-2 rounded-xl bg-sidebar-bg/55 px-3 py-2">
        <div className="flex flex-wrap items-center gap-2 text-[14px] leading-relaxed">
          <span className="inline-flex shrink-0 items-center rounded-md bg-primary/10 px-2 py-1 text-[13px] font-semibold text-primary">
            <FontAwesomeIcon icon={["far", "file-lines"]} className="mr-1.5 text-[12px]" />
            {office.type}
          </span>
          {office.title && (
            <span className="font-medium text-text-base">
              {office.title}
            </span>
          )}
          {office.body && (
            <span className="whitespace-pre-wrap break-words text-text-base">
              {office.body}
            </span>
          )}
        </div>

        {office.meta.length > 0 && (
          <div className="mt-2 flex flex-wrap gap-1.5">
            {office.meta.map((item) => (
              <span
                key={`${item.label}-${item.value}`}
                className="inline-flex max-w-full items-center rounded-md bg-sidebar-bg/80 px-2 py-0.5 text-[12px] text-text-secondary"
              >
                <span className="mr-1 shrink-0">{item.label}</span>
                <span className="truncate text-text-base">{item.value}</span>
              </span>
            ))}
          </div>
        )}
      </div>

      {office.prompt && (
        <div className="border-t border-border-theme/70 pt-2 text-[14px] leading-relaxed text-text-base">
          {office.prompt}
        </div>
      )}
    </div>
  );
}

export function ChatView({
  header,
  draft,
  sessionId = null,
  envMode,
  environmentLoading,
  selectedConnectionId,
  onEnvironmentChange,
  messages,
  hasOlderHistory = false, historyLoading = false, historyError, onLoadOlderHistory,
  historyOpening = false, historyOpenError, onRetryHistory, onLoadFullHistory,
  onSend,
  onFollowUp,
  onFork,
  onCopy,
  onRename,
  onOpenInNewWindow,
  sessionMenuOptions,
  onPin,
  onArchive,
  pinned = false,
  title = null,
  approval = null,
  approvalQueueCount = 0,
  onApprovalDecision,
  question = null,
  questionQueueCount = 0,
  onQuestionAnswer,
  busy = false,
  onStop,
  stopping = false,
  planMode = false,
  onExitPlanMode,
  goalPreview,
  onToggleGoal,
  onEditGoal,
  onRemoveGoal,
  showPlanReview,
  onConfirmPlan,
  onDismissPlanReview,
  activeProjectPath = null,
  repositoryPath = null,
  projectMapOpenSignal = 0,
  contextUsage = null,
}: Props) {
  const { t } = useTranslation();
  const [localValue, setLocalValue] = useState("");
  const value = draft?.value ?? localValue;
  const setValue = draft?.onChange ?? setLocalValue;
  const queueEdit = useFollowUpEditor(sessionId);
  const inputRuntime = useComposerPreferences();
  const contextUsageFallbackTokens = useMemo(() => {
    // Scan backwards for the first message with a defined promptTokens value.
    // Use !== undefined to distinguish a legitimate 0 from missing usage data.
    for (let i = messages.length - 1; i >= 0; i -= 1) {
      const usage = messages[i]?.usage;
      if (usage?.lastRequest?.promptTokens !== undefined) return usage.lastRequest.promptTokens;
      if (usage?.promptTokens !== undefined) return usage.promptTokens;
    }
    return 0;
  }, [messages]);
  const [isGitWorkbenchOpen, setIsGitWorkbenchOpen] = useState(false);
  const hasConversation = messages.length > 0;
  const gitProjectPath = hasConversation && envMode === "local" ? repositoryPath : null;
  const {
    loading: gitLoading,
    status: gitStatus,
    changes: gitChangesState,
    refresh: refreshGitStatus,
    refreshChanges: refreshGitChanges,
  } = useGitStatus(gitProjectPath, undefined, {
    automatic: false,
    cacheScope: sessionId ? `chat:${sessionId}` : null,
  });
  const [isRenameDialogOpen, setIsRenameDialogOpen] = useState(false);
  const [renameError, setRenameError] = useState<string | null>(null);
  const [isSessionMenuOpen, setIsSessionMenuOpen] = useState(false);
  const [isBottomPanelOpen, setIsBottomPanelOpen] = useState(false);
  const [isRightSidebarOpen, setIsRightSidebarOpen] = useState(false);
  const [selectedConnection, setSelectedConnection] = useState<PluginConnectionSummary | null>(null);
  const [sidebarTabs, setSidebarTabs] = useState<PluginTab[]>([]);
  const [activeSidebarTabId, setActiveSidebarTabId] = useState<string>("new");
  const [subagentSourceTarget, setSubagentSourceTarget] = useState<SubagentSourceTarget>();
  const subagentSelection = sidebarTabs.find((tab) => tab.id === SUBAGENT_TAB_ID)?.subagent;
  const [bottomTabs, setBottomTabs] = useState<PluginTab[]>([]);
  const [activeBottomTabId, setActiveBottomTabId] = useState<string>("new");

  const [mapStatus, setMapStatus] = useState<ProjectMapStatus | null>(null);

  const activity = useMemo(() => collectComposerActivity(messages), [messages]);
  const changesRevision = `${activity.completionKey}:${busy}`;
  const changeTurns = useChangeTurnsSnapshot(sessionId, changesRevision);
  const hasEditedFiles = useMemo(() => editedFilesFromTools(conversationTools(messages)).length > 0, [messages]);
  const [undoingRunId, setUndoingRunId] = useState<string | null>(null);
  const undoPending = useRef(false);
  useEffect(() => {
    if (!sessionId || busy || envMode !== "local" || !hasEditedFiles) return;
    // One cached checkpoint read for completed file-edit turns. Ordinary chat
    // and streamed deltas never scan a repository or request this projection.
    const timer = window.setTimeout(() => {
      void loadChangeTurns(sessionId, `${changesRevision}:0`).catch(error =>
        console.error("read completed file-change summaries", error));
    }, 150);
    return () => window.clearTimeout(timer);
  }, [sessionId, busy, envMode, hasEditedFiles, changesRevision]);
  const undoChanges = useCallback(async (runId: string) => {
    if (!sessionId || busy || undoPending.current) return;
    undoPending.current = true;
    setUndoingRunId(runId);
    try {
      const turn = await workspaceChangeUndo(sessionId, runId);
      saveUndoneTurn(sessionId, changesRevision, turn);
      void refreshGitChanges();
      toast.success("已撤销文件修改");
    } catch (error) {
      toast.error(String(error));
    } finally {
      undoPending.current = false;
      setUndoingRunId(null);
    }
  }, [sessionId, busy, changesRevision, refreshGitChanges]);
  const composerChanges = useMemo(() => activity.editedFiles.map(file => ({ path: file.path, additions: file.lines_added,
    deletions: file.lines_removed, statsAvailable: true })), [activity.editedFiles]);
  const previousGitActivity = useRef<{
    sessionId: string | null | undefined; path: string; completionKey: string; busy: boolean;
  } | null>(null);
  useEffect(() => {
    if (!gitProjectPath) {
      previousGitActivity.current = null;
      return;
    }
    const previous = previousGitActivity.current;
    previousGitActivity.current = { sessionId, path: gitProjectPath, completionKey: activity.completionKey, busy };
    // Seed history without requesting Git. Only newly observed live activity refreshes it.
    if (!previous || previous.sessionId !== sessionId || previous.path !== gitProjectPath) return;
    const toolsFinished = busy && previous.completionKey !== activity.completionKey;
    const runFinished = previous.busy && !busy;
    if (!toolsFinished && !runFinished) return;
    const timer = window.setTimeout(() => { void refreshGitChanges(); }, 400);
    return () => window.clearTimeout(timer);
  }, [activity.completionKey, busy, gitProjectPath, sessionId, refreshGitChanges]);
  useEffect(() => {
    setIsGitWorkbenchOpen(false);
  }, [gitProjectPath]);

  // Follow streamed output at the tail; preserve the anchor while reading history.
  const scrollRef = useRef<HTMLDivElement>(null);
  const [timelineScroller, setTimelineScroller] = useState<HTMLDivElement | null>(null);
  const attachTimelineScroller = useCallback((element: HTMLDivElement | null) => {
    scrollRef.current = element;
    setTimelineScroller(element);
  }, []);
  const timelineContentRef = useRef<HTMLDivElement>(null);
  const composerFrameRef = useRef<HTMLDivElement>(null);
  const planReviewFrameRef = useRef<HTMLDivElement>(null);
  const planReviewVisible = showPlanReview && !busy && !question && !approval;
  const [composerBottomPadding, setComposerBottomPadding] = useState(176);
  const [timelineRailHost, setTimelineRailHost] = useState<HTMLDivElement | null>(null);
  const navigateTimeline = useTimelineScroll(scrollRef, timelineContentRef, messages, composerBottomPadding, sessionId);

  useEffect(() => {
    const frame = planReviewVisible ? planReviewFrameRef.current : composerFrameRef.current;
    if (!frame) return;

    const updatePadding = () => {
      const height = Math.ceil(frame.getBoundingClientRect().height);
      setComposerBottomPadding(Math.max(176, height + 56));
    };

    updatePadding();
    const observer = new ResizeObserver(updatePadding);
    observer.observe(frame);
    return () => observer.disconnect();
  }, [planReviewVisible]);

  const handleOpenBottomPlugin = (c: PluginToolCard) => {
    const tabOptions =
      c.pluginAppId || c.pluginId
        ? { id: c.id ? `${c.id}-${Date.now()}` : undefined, title: c.title }
        : undefined;
    const newTab = createPluginTab(c.type, {
      activeProjectPath,
      envMode,
      selectedConnection,
      t,
    }, tabOptions);
    setBottomTabs([...bottomTabs, newTab]);
    setActiveBottomTabId(newTab.id);
  };

  const [pluginAppCards, refreshPluginAppCards] = usePluginAppCards(isBottomPanelOpen);
  const ensureBrowserPlugin = useCallback(async (notify = true) => {
    const available = (await refreshPluginAppCards()).some(card =>
      card.type === "browser" && card.pluginId === "browser@builtin");
    if (!available && notify) toast.error(t("settings.browser.pluginDisabled"));
    return available;
  }, [refreshPluginAppCards, t]);

  const handleToggleBottomTerminalPanel = async () => {
    if (isBottomPanelOpen) {
      setIsBottomPanelOpen(false);
    } else {
      if (!bottomTabs.some((tab) => tab.type === "terminal")) {
        const terminalCard = (await refreshPluginAppCards()).find((card) => card.type === "terminal");
        if (!terminalCard) {
          toast.error("请先在插件页启用 Terminal");
          return;
        }
        handleOpenBottomPlugin(terminalCard);
      } else {
        const terminalTab = bottomTabs.find((tab) => tab.type === "terminal");
        if (terminalTab) setActiveBottomTabId(terminalTab.id);
      }
      setIsBottomPanelOpen(true);
    }
  };

  const openSubagent = useCallback((agent: SubagentSummary) => {
    if (!sessionId) return;
    setSidebarTabs((tabs) => {
      const index = tabs.findIndex((tab) => tab.id === SUBAGENT_TAB_ID);
      const current = tabs[index];
      const returnTabId = activeSidebarTabId === SUBAGENT_TAB_ID ? current?.subagent?.returnTabId ?? "new" : activeSidebarTabId;
      const tab: PluginTab = current ?? {
        ...createPluginTab("chat", {}, { id: SUBAGENT_TAB_ID, title: t("subagent.title", { defaultValue: "Subagent" }) }),
        icon: ["fas", "robot"],
      };
      const next = { ...tab, subagent: { agent, returnTabId } };
      return index < 0 ? [...tabs, next] : tabs.map((item, i) => i === index ? next : item);
    });
    setActiveSidebarTabId(SUBAGENT_TAB_ID);
    setIsRightSidebarOpen(true);
  }, [activeSidebarTabId, sessionId, t]);
  const selectSidebarTab = (id: string) => {
    if (id === SUBAGENT_TAB_ID && activeSidebarTabId !== SUBAGENT_TAB_ID) {
      setSidebarTabs((tabs) => tabs.map((tab) => tab.subagent
        ? { ...tab, subagent: { ...tab.subagent, returnTabId: activeSidebarTabId } } : tab));
    }
    setActiveSidebarTabId(id);
  };
  const locateSubagent = useCallback((agent: SubagentSummary) => {
    if (window.matchMedia("(max-width: 900px)").matches) setIsRightSidebarOpen(false);
    setSubagentSourceTarget({ parentRunId: agent.parent_run_id, id: agent.id });
  }, []);
  const settledSubagents = useSettledBackgroundSubagents(sessionId, messages, busy);
  const subagentAgents = useMemo(() => {
    if (!subagentSelection) return [];
    for (let i = messages.length - 1; i >= 0; i--) {
      const turn = messages[i].turn;
      if (turn?.id === subagentSelection.agent.parent_run_id && turn.subagents?.length) {
        return turn.subagents.map((agent) => agent.state === "running" ? settledSubagents.get(`${agent.parent_run_id}/${agent.id}`) ?? agent : agent);
      }
    }
    return [subagentSelection.agent];
  }, [messages, subagentSelection, settledSubagents]);
  const subagentWorkbench = useMemo(() => ({ open: openSubagent,
    active: isRightSidebarOpen && activeSidebarTabId === SUBAGENT_TAB_ID ? subagentSelection?.agent : undefined,
    settled: settledSubagents,
  }), [openSubagent, isRightSidebarOpen, activeSidebarTabId, subagentSelection, settledSubagents]);

  const handleOpenSidebarPlugin = (c: PluginToolCard) => {
    const tabOptions =
      c.pluginAppId || c.pluginId
        ? { id: c.id ? `${c.id}-${Date.now()}` : undefined, title: c.title }
        : undefined;
    const newTab = createPluginTab(c.type, {
      activeProjectPath,
      envMode,
      selectedConnection,
      t,
    }, tabOptions);
    setSidebarTabs((tabs) => [...tabs, newTab]);
    setActiveSidebarTabId(newTab.id);
  };

  const closeSidebarTab = (tabId: string) => {
    setSidebarTabs((tabs) => {
      const newTabs = tabs.filter((tab) => tab.id !== tabId);
      setActiveSidebarTabId((current) =>
        current !== tabId ? current : tabId === SUBAGENT_TAB_ID
          ? (newTabs.some((tab) => tab.id === subagentSelection?.returnTabId) ? subagentSelection!.returnTabId : "new")
          : (newTabs.length > 0 ? newTabs[newTabs.length - 1].id : "new"),
      );
      if (newTabs.length === 0 && tabId !== SUBAGENT_TAB_ID) setIsRightSidebarOpen(false);
      return newTabs;
    });
  };

  const openProjectMapSidebar = useCallback(() => {
    setIsRightSidebarOpen(true);
    setSidebarTabs((tabs) => {
      const existingTab = tabs.find((tab) => tab.type === "project_map");
      setActiveSidebarTabId(existingTab?.id ?? PROJECT_MAP_TAB_ID);
      if (existingTab) return tabs;
      return [
        ...tabs,
        {
          id: PROJECT_MAP_TAB_ID,
          type: "project_map",
          title: t("chatView.tools.project_map", { defaultValue: "项目地图" }),
          icon: ["fas", "share-nodes"],
        },
      ];
    });
  }, [t]);

  useEffect(() => {
    if (projectMapOpenSignal > 0) openProjectMapSidebar();
  }, [openProjectMapSidebar, projectMapOpenSignal]);

  useEffect(() => {
    const onOpen = () => openProjectMapSidebar();
    window.addEventListener(PROJECT_MAP_OPEN_EVENT, onOpen);
    return () => window.removeEventListener(PROJECT_MAP_OPEN_EVENT, onOpen);
  }, [openProjectMapSidebar]);

  // Office-agent panels (file preview / recording) inject messages into the
  // active chat via this event - routed through the normal send path so the
  // turn respects the model's context budget and approval flow.
  useEffect(() => {
    const onSendToChat = (e: Event) => {
      const text = (e as CustomEvent<string>).detail;
      if (typeof text === "string" && text.trim()) onSend(text);
    };
    window.addEventListener(SEND_TO_CHAT_EVENT, onSendToChat);
    return () => window.removeEventListener(SEND_TO_CHAT_EVENT, onSendToChat);
  }, [onSend]);

  useEffect(() => {
    let cancelled = false;
    setMapStatus(null);
    if (!activeProjectPath) return;
    projectMapStatus(activeProjectPath)
      .then((next) => {
        if (!cancelled) setMapStatus(next);
      })
      .catch(() => {
        if (!cancelled) setMapStatus(null);
      });
    return () => {
      cancelled = true;
    };
  }, [activeProjectPath]);

  const [externalLink, setExternalLink] = useState<string | null>(null);
  const openMessageTarget = useCallback(async (value: string, fromHistory = false) => {
    const target = resolveMessageTarget(value, activeProjectPath);
    if (!target) {
      toast.error("无法解析链接，请确认文件路径及当前项目目录");
      return;
    }
    if (target.kind === "file" && envMode === "remote") {
      toast.error(t("composer.remoteFileLink"));
      return;
    }
    const type = target.kind === "web" ? "browser" : "file_preview";
    if (target.kind === "web") {
      try {
        const route = browserLinkTarget(target.url, window.location.origin, await getBrowserSettings());
        if (route === "invalid") return toast.error(t("settings.browser.invalidLink"));
        if (route === "system" && !fromHistory) return await openExternalUrl(target.url);
        if (route === "confirm" || !await ensureBrowserPlugin(false)) {
          setExternalLink(target.url);
          return;
        }
      } catch (error) {
        toast.error(String(error));
        return;
      }
    }
    const id = `message-target:${sessionId ?? "new"}:${type}:${target.kind === "web" ? target.url : target.path}`;
    const tab = createPluginTab(type, { activeProjectPath, envMode, selectedConnection, t }, {
      id,
      ...(target.kind === "web" ? { url: target.url } : { filePath: target.path, fileLine: target.line, title: target.path.split("/").pop() }),
    });
    setSidebarTabs(tabs => tabs.some(existing => existing.id === id)
      ? tabs.map(existing => existing.id === id && target.kind === "file" ? tab : existing)
      : [...tabs, tab]);
    setActiveSidebarTabId(id);
    setIsRightSidebarOpen(true);
  }, [activeProjectPath, envMode, selectedConnection, sessionId, t, ensureBrowserPlugin]);

  useEffect(() => {
    const saved = sessionStorage.getItem("workspace-browser-reopen");
    if (!saved) return;
    sessionStorage.removeItem("workspace-browser-reopen");
    const request = JSON.parse(saved);
    if (sessionId && request.sessionId === sessionId) void openMessageTarget(request.url, true);
  }, [sessionId, openMessageTarget]);

  const handleResend = useCallback(
    (text: string, skills?: ComposerSkillSelection[], mentions?: ComposerMention[]) => {
      if (busy) return;
      onSend(stripUserMarkers(text), [], skills, mentions, text);
    },
    [busy, onSend],
  );

  const submit = (
    attachments: ComposerAttachment[] = [],
    selectedSkills: ComposerSkillSelection[] = [],
    mentions: ComposerMention[] = [],
    displayText?: string,
  ) => {
    const text = value;
    if (!text.trim() && attachments.length === 0 && selectedSkills.length === 0 && mentions.length === 0) return;
    if (environmentLoading) {
      toast.warning(t("chatView.environmentLoading"));
      return;
    }
    if (envMode === "remote" && !selectedConnectionId?.trim()) {
      toast.error(t("chatView.selectSshConnection"));
      return;
    }
    onSend(text, attachments, selectedSkills, mentions, displayText);
    setValue("");
  };

  const handleRename = () => {
    setRenameError(null);
    setIsRenameDialogOpen(true);
  };

  const openBrowser = async () => {
    if (!await ensureBrowserPlugin()) return;
    const tab = createPluginTab("browser", { activeProjectPath, envMode, selectedConnection, t });
    setSidebarTabs(tabs => [...tabs, tab]);
    setActiveSidebarTabId(tab.id);
    setIsRightSidebarOpen(true);
  };
  const openChanges = useCallback((runId?: string) => {
    const id = "workspace-changes";
    const changeTarget = { runId: runId ?? "", request: Date.now() };
    setSidebarTabs(tabs => tabs.some(tab => tab.id === id) ? tabs.map(tab => tab.id === id ? { ...tab, changeTarget } : tab) : [
      ...tabs, { ...createPluginTab("changes", {}, { id, title: "变更" }), changeTarget },
    ]);
    setActiveSidebarTabId(id);
    setIsRightSidebarOpen(true);
  }, []);
  const openFiles = () => {
    const tab = createPluginTab("files", { activeProjectPath, envMode, selectedConnection, t });
    setSidebarTabs(tabs => [...tabs, tab]); setActiveSidebarTabId(tab.id); setIsRightSidebarOpen(true);
  };
  useAppKeyboardShortcuts({
    openBrowserTab: openBrowser,
    focusBrowserAddress: async () => {
      if (!await ensureBrowserPlugin()) return;
      const address = Array.from(document.querySelectorAll<HTMLInputElement>("[data-browser-address]")).find(input => input.getClientRects().length);
      if (address && address.getClientRects().length) { address.focus(); address.select(); } else openBrowser();
    },
    toggleBrowserPanel: async () => {
      if (!await ensureBrowserPlugin()) return;
      const existing = sidebarTabs.find(tab => tab.type === "browser");
      if (existing) { setActiveSidebarTabId(existing.id); setIsRightSidebarOpen(!isRightSidebarOpen); } else openBrowser();
    },
    toggleSidePanel: () => setIsRightSidebarOpen(!isRightSidebarOpen),
    toggleTerminal: () => { void handleToggleBottomTerminalPanel(); },
    toggleFileTree: openFiles, searchFiles: openFiles,
    openReviewTab: openChanges,
    renameChat: handleRename,
    close: () => {
      if (isGitWorkbenchOpen) setIsGitWorkbenchOpen(false);
      else if (isRightSidebarOpen) closeSidebarTab(activeSidebarTabId);
      else setIsBottomPanelOpen(false);
    },
  });

  const handleOpenAutomation = () => {
    window.dispatchEvent(new CustomEvent(OPEN_AUTOMATION_EVENT));
  };

  return (
    <div className="w-full h-full min-w-0 overflow-hidden flex flex-col relative">
      <Dialog open={!!externalLink} onOpenChange={open => { if (!open) setExternalLink(null); }}>
        <DialogContent className="max-w-md">
          <DialogHeader>
            <DialogTitle>{t("settings.browser.openOutside")}</DialogTitle>
            <DialogDescription className="break-all">{t("settings.browser.unavailable")} {externalLink && new URL(externalLink).origin}</DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="secondary" onClick={() => setExternalLink(null)}>{t("settings.browser.cancel")}</Button>
            <Button onClick={() => {
              if (externalLink) void openExternalUrl(externalLink).catch(error => toast.error(String(error)));
              setExternalLink(null);
            }}>{t("settings.browser.openOnce")}</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      <RenameSessionDialog
        open={isRenameDialogOpen}
        error={renameError}
        initialValue={title || t("chatView.chat")}
        onClose={() => setIsRenameDialogOpen(false)}
        onConfirm={async (nextTitle) => {
          try {
            await onRename?.(nextTitle);
            setIsRenameDialogOpen(false);
          } catch (error) {
            setRenameError(String(error));
          }
        }}
      />
      <WorkbenchWindowActions
        className={isRightSidebarOpen ? undefined : "h-14"}
        isRightSidebarOpen={isRightSidebarOpen}
        onToggleRightSidebar={() => setIsRightSidebarOpen((open) => !open)}
        isBottomPanelOpen={isBottomPanelOpen}
        onToggleBottomPanel={handleToggleBottomTerminalPanel}
      />

      <BottomPanelWorkbench open={isBottomPanelOpen} onOpenChange={setIsBottomPanelOpen}
        tabs={bottomTabs} activeTabId={activeBottomTabId} onSelectTab={setActiveBottomTabId}
        onCloseTab={tabId => {
          const remaining = bottomTabs.filter(tab => tab.id !== tabId);
          setBottomTabs(remaining);
          if (activeBottomTabId === tabId) setActiveBottomTabId(remaining[remaining.length - 1]?.id ?? "new");
        }} cards={pluginAppCards} onOpenPlugin={handleOpenBottomPlugin}
        renderContext={{ activeProjectPath, envMode, selectedConnectionId, onProjectMapStatusChange: setMapStatus }}>
      {/* Top half: conversation flow & overlay */}
      <RightSidebarWorkbench
        open={isRightSidebarOpen}
        onOpenChange={setIsRightSidebarOpen}
        tabs={sidebarTabs}
        activeTabId={activeSidebarTabId}
        onSelectTab={selectSidebarTab}
        onCloseTab={closeSidebarTab}
        onShowLauncher={() => setActiveSidebarTabId("new")}
        onSelectPlugin={handleOpenSidebarPlugin}
        renderContext={{ activeProjectPath, envMode, selectedConnectionId, sessionId,
          changesProjectPath: gitProjectPath,
          changesRevision,
          onOpenWorkspaceFile: openMessageTarget,
          onProjectMapStatusChange: setMapStatus,
          subagent: subagentSelection ? { agents: subagentAgents, select: openSubagent, locate: locateSubagent } : undefined,
        }}
      >
        <div className="flex min-h-0 min-w-0 flex-1 flex-col">
        <header className="app-chat-header relative flex h-14 w-full flex-shrink-0 items-center justify-between pl-5 pr-6">
          {header ? <div className={isRightSidebarOpen ? "w-full" : "w-full pr-20"}>{header}</div> : <>
          <div className="relative min-w-0 flex-1 pr-28">
            <ChatSessionMenu
              {...sessionMenuOptions}
              title={title}
              pinned={pinned}
              open={isSessionMenuOpen}
              onOpenChange={setIsSessionMenuOpen}
              onPin={onPin}
              onRename={handleRename}
              onArchive={onArchive}
              onCopy={onCopy}
              onFork={onFork}
              onOpenAutomation={handleOpenAutomation}
              onOpenInNewWindow={onOpenInNewWindow}
            />
          </div>
          <div className="flex items-center text-text-secondary">
            <div
              className="absolute top-1/2 z-10 flex -translate-y-1/2 items-center gap-3 text-text-secondary transition-[right] duration-300"
              style={{ right: isRightSidebarOpen ? 16 : 104 }}
            >
              {activeProjectPath && (
                <ProjectMapStatusBadge status={mapStatus} onClick={openProjectMapSidebar} />
              )}
              {hasConversation && !environmentLoading && (
                <EnvironmentInfoMenu
                  envMode={envMode}
                  selectedConnectionId={selectedConnectionId}
                  onOpenChange={(open) => { if (open) void refreshGitStatus(); }}
                  activeProjectPath={gitProjectPath}
                  gitStatus={gitStatus}
                  messages={messages}
                  onOpenGitWorkbench={() => setIsGitWorkbenchOpen(true)}
                  onOpenUrl={openMessageTarget}
                  onEnvironmentChange={(mode, connectionId, connection) => {
                    onEnvironmentChange(mode, connectionId);
                    setSelectedConnection(connection ?? null);
                  }}
                >
                <button
                  type="button"
                  className="flex h-7 w-7 items-center justify-center rounded-md text-text-secondary transition-colors hover:bg-hover-bg hover:text-text-base data-[state=open]:text-text-base"
                  aria-label={t("chatView.environmentInfo")}
                >
                  <FontAwesomeIcon icon={["fas", "sliders"]} className="text-[15px]" />
                </button>
                </EnvironmentInfoMenu>
              )}
            </div>
          </div>
          </>}
        </header>
          <div className="flex min-h-0 min-w-0 flex-1 overflow-hidden">
            <div className="flex-1 flex flex-col relative min-w-0 min-h-0" data-conversation-panel>


        <div
          ref={attachTimelineScroller}
          data-chat-scroll
          className="stable-scrollbar-gutter flex-1 min-h-0 overflow-y-auto px-6 py-4"
          style={{ paddingBottom: composerBottomPadding, overflowAnchor: "none" }}
        >
          <div ref={timelineContentRef}>
            <HistoryPageControl available={hasOlderHistory} loading={historyLoading || historyOpening}
              error={historyOpenError || historyError}
              onLoad={historyOpenError ? onRetryHistory : onLoadOlderHistory}
              onReload={onRetryHistory} onReadFull={onLoadFullHistory} />
            <SubagentWorkbenchContext.Provider value={sessionId ? subagentWorkbench : null}>
            <ChatTimeline
              key={sessionId ?? "pending"}
              messages={messages}
              preserveAnchor={historyLoading}
              busy={busy}
              onOpenUrl={openMessageTarget}
              onOpenChanges={envMode === "local" ? openChanges : undefined}
              onUndoChanges={envMode === "local" && !busy ? undoChanges : undefined}
              undoingRunId={undoingRunId}
              changeTurns={changeTurns}
              onResend={handleResend}
              scrollContainer={timelineScroller}
              railHost={timelineRailHost}
              navigateTo={navigateTimeline}
              sourceTarget={subagentSourceTarget}
            />
            </SubagentWorkbenchContext.Provider>
          </div>
        </div>

        <div ref={setTimelineRailHost}
          className="pointer-events-none absolute left-1 top-4 z-20 flex w-10 items-center"
          style={{ bottom: composerBottomPadding }} />

        {(question || approval || planReviewVisible) && (
          <div
            ref={planReviewVisible ? planReviewFrameRef : undefined}
            className="absolute bottom-6 left-0 z-40 flex w-full flex-col items-center px-6"
            style={{ maxHeight: question ? undefined : "min(440px, calc(100% - 48px))" }}
          >
            {question ? (
              <AskUserQuestionCard
                key={question.question_id}
                request={question}
                queueCount={questionQueueCount}
                onAnswer={(req, answers) => onQuestionAnswer?.(req, answers)}
                onDecline={(req) => onQuestionAnswer?.(req, null)}
              />
            ) : approval ? (
              <ApprovalDialog
                key={approval.call_id}
                request={approval}
                queueCount={approvalQueueCount}
                onApprove={(req, scope) => onApprovalDecision?.(req, true, scope)}
                onReject={(req) => onApprovalDecision?.(req, false)}
              />
            ) : (
              <PlanReviewActions
                onAccept={onConfirmPlan}
                onDismiss={onDismissPlanReview}
                onRevise={() => {
                  onDismissPlanReview();
                  requestAnimationFrame(() => composerFrameRef.current?.querySelector<HTMLTextAreaElement>("textarea.composer-textarea")?.focus());
                }}
              />
            )}
          </div>
        )}

        <SessionUsageBar sessionId={sessionId ?? null} />

        <div className="absolute bottom-6 left-0 w-full px-6 flex justify-center">
          <div ref={composerFrameRef} className={`w-full max-w-4xl relative${planReviewVisible ? " invisible" : ""}`}>
            {hasConversation && <ComposerActivityBar
              key={`${sessionId ?? "pending"}:${gitProjectPath ?? "no-git"}`}
              runActive={busy}
              todos={activity.todos}
              changes={composerChanges}
              gitLoading={gitLoading}
              changesOpen={isRightSidebarOpen && activeSidebarTabId === "workspace-changes"}
              onOpenChanges={openChanges}
            />}
            <div data-composer-follow-ups>
            {(inputRuntime.status === "unsupported" || inputRuntime.status === "error") && <div className="flex h-7 items-center justify-end px-3 text-xs text-text-secondary" role="status">
              <HoverInfo content={inputRuntime.error}><span>{inputRuntime.status === "unsupported" ? "重启应用以启用队列" : "队列暂不可用"}</span></HoverInfo>
              {inputRuntime.status === "error" && <Button size="sm" variant="ghost" onClick={() => void loadComposerPreferences(true).catch(() => {})}>重试</Button>}
            </div>}
            {goalPreview && (
              <ComposerGoalBar key={goalPreview.revision} goal={goalPreview} onToggle={onToggleGoal} onEdit={onEditGoal} onRemove={onRemoveGoal} />
            )}
            <FollowUpPanel sessionId={sessionId} />
            </div>
            <Composer
              onOpenUrl={openMessageTarget}
              queueEdit={queueEdit}
              submissionScope={sessionId}
              value={value}
              onChange={setValue}
              onSubmit={submit}
              onFollowUp={inputRuntime.ready && onFollowUp ? (delivery, attachments, skills, mentions, text, requestId) => onFollowUp(stripUserMarkers(text), attachments, skills, mentions, text, delivery, requestId) : undefined}
              placeholder={t("chatView.requestFollowUp")}
              busy={busy}
              onStop={onStop}
              stopping={stopping}
              planMode={planMode}
              goalModeActive={!!goalPreview && goalPreview.status !== "complete"}
              onExitPlanMode={onExitPlanMode}
              activeProjectPath={activeProjectPath}
              contextUsage={contextUsage}
              contextUsageFallbackTokens={contextUsageFallbackTokens}
              textareaMaxHeight={300}
            />
          </div>
        </div>

            </div>

          </div>
        </div>
      </RightSidebarWorkbench>

      </BottomPanelWorkbench>
        {isGitWorkbenchOpen && gitProjectPath && (
            <FloatingGitWorkbench
              projectPath={gitProjectPath}
              status={gitStatus}
              changes={gitChangesState}
              loading={gitLoading}
              onRefresh={refreshGitStatus}
              onClose={() => setIsGitWorkbenchOpen(false)}
            />
        )}
    </div>
  );
}
