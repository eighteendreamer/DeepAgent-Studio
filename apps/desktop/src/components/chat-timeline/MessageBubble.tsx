import { HoverInfo } from "../ui/HoverInfo";
import { memo, useState } from "react";
import { FontAwesomeIcon } from "@fortawesome/react-fontawesome";
import { convertFileSrc } from "@tauri-apps/api/core";
import type { ComposerMention, ComposerSkillSelection } from "../../types";
import { MarkdownText } from "../MarkdownText";
import { Copy, Download, ListChecks, PanelRightOpen } from "lucide-react";
import { useTranslation } from "react-i18next";
import { GoalTarget } from "../GoalTarget";
import { ImagePreviewTrigger } from "../ImagePreviewTrigger";
import { useMessageEditMotion } from "../ui/useMessageEditMotion";
import { useMessageSendTarget } from "../ui/MessageSendMotionContext";
import { Composer } from "../Composer";
import { UserInlineContent, USER_SKILL_MARKER, USER_MENTION_MARKER } from "../UserMarkdown";
import { stripUserMarkers } from "./chatMessageMapper";
import type { ChatBlock } from "./timelineTypes";
import { ExpandableText } from "../shadcn/arc/expandable-text";
import { parseProposedPlan, summarizeProposedPlan } from "./proposedPlan";

const USER_BUBBLE_STYLE = "overflow-hidden rounded-2xl rounded-tr-sm bg-gray-100 px-4 py-3";
const USER_BUBBLE_READ = `absolute right-0 top-0 w-max ${USER_BUBBLE_STYLE}`;
const USER_MESSAGE_COLLAPSED_LINES = 10;

function AttachmentPreviews({ block }: { block: Extract<ChatBlock, { kind: "user" }> }) {
  if (block.attachments.length === 0) return null;
  return (
    <div className="mb-2 flex max-w-[80%] flex-wrap justify-end gap-2 self-end">
      {block.attachments.map((attachment) => {
        const imageSrc =
          attachment.kind === "image"
            ? attachment.dataUrl || (attachment.localPath ? convertFileSrc(attachment.localPath) : "")
            : "";
        if (imageSrc) {
          return (
            <ImagePreviewTrigger
              key={attachment.id}
              src={imageSrc}
              alt={attachment.name}
              triggerClassName="max-h-20 max-w-[120px] rounded-xl border border-border-theme shadow-sm"
              imageClassName="max-h-20 max-w-[120px] object-contain"
            />
          );
        }
        return (
          <HoverInfo key={attachment.id} content={attachment.name}><span
            className="inline-flex max-w-[260px] items-center rounded-xl border border-border-theme bg-white px-3 py-2 text-[12px] text-text-secondary shadow-sm"

          >
            <FontAwesomeIcon icon={["fas", "paperclip"]} className="mr-2 text-[11px]" />
            <span className="truncate">{attachment.name}</span>
          </span></HoverInfo>
        );
      })}
    </div>
  );
}

export function UserMessageReadOnlyBubble({ block }: { block: Extract<ChatBlock, { kind: "user" }> }) {
  const { t } = useTranslation();
  return (
    <div className="flex min-w-0 flex-col items-end gap-1">
      <span className="px-1 text-[11px] text-text-secondary">{t("subagent.assignment", { defaultValue: "Task from the parent agent" })}</span>
      <div className={`${USER_BUBBLE_STYLE} max-w-[90%] whitespace-pre-wrap break-words text-[14px] leading-relaxed text-text-base`}>
        <ExpandableText lines={USER_MESSAGE_COLLAPSED_LINES} moreLabel={t("userMessage.expand")} lessLabel={t("userMessage.collapse")}>
          <UserInlineContent content={block.text} skills={block.selectedSkills} mentions={block.mentions} />
        </ExpandableText>
      </div>
    </div>
  );
}

export const UserMessageBubble = memo(function UserMessageBubble({
  onOpenUrl,
  block,
  busy,
  onResend,
}: {
  block: Extract<ChatBlock, { kind: "user" }>;
  busy: boolean;
  onOpenUrl?: (url:string)=>void;
  onResend: (text: string, skills?: ComposerSkillSelection[], mentions?: ComposerMention[]) => void;
}) {
  const { t } = useTranslation();
  const goal = block.mentions.find((mention) => mention.kind === "goal");
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState("");
  const { slotRef, shellRef, compactRef, editorRef, textareaRef, actionsRef, editButtonRef } =
    useMessageEditMotion(editing, draft);
  const bubbleRef = useMessageSendTarget(block.source.id ?? block.id);
  const hasVisibleMessage = Boolean(block.text || block.selectedSkills.length > 0 || block.mentions.length > 0);

  const initialDraft = /[\uE000\uE001]/.test(block.text) ? block.text :
    USER_SKILL_MARKER.repeat(block.selectedSkills.length) +
    USER_MENTION_MARKER.repeat(block.mentions.filter(m => m.kind !== "plan_mode" && m.kind !== "goal").length) + block.text;
  const startEdit = () => {
    setDraft(stripUserMarkers(initialDraft));
    setEditing(true);
  };

  return (
    <div ref={bubbleRef} className="group flex w-full flex-col items-end">
      <AttachmentPreviews block={block} />
      <div ref={slotRef} data-user-message-layout className="relative w-full">
        <div ref={shellRef} data-message-edit-shell data-state={editing ? "open" : "closed"}
          className="morph-menu-shell absolute right-0 top-0 overflow-hidden">
          <div ref={compactRef} data-user-message-id={block.source.id ?? block.id} aria-hidden={editing}
            className={hasVisibleMessage ? `${USER_BUBBLE_READ} text-[15px] leading-relaxed text-text-base` : "absolute right-0 top-0 h-0 w-0 overflow-hidden"}>
            {hasVisibleMessage && <ExpandableText lines={USER_MESSAGE_COLLAPSED_LINES} className="whitespace-pre-wrap" moreLabel={t("userMessage.expand")} lessLabel={t("userMessage.collapse")}>
              <UserInlineContent content={block.text} skills={block.selectedSkills} mentions={block.mentions} onOpenUrl={onOpenUrl}/>
            </ExpandableText>}
          </div>
          <div ref={editorRef} aria-hidden={!editing} className="absolute right-0 top-0 bg-gray-100 p-3.5" style={{ opacity: 0 }}>
            {editing ? <Composer
              onOpenUrl={onOpenUrl}
              inlineEdit={{draft:initialDraft, skills:block.selectedSkills, mentions:block.mentions,
                textarea:textareaRef, cancel:()=>setEditing(false)}}
              value={draft} onChange={setDraft} textareaMaxHeight={144} busy={busy}
              onSubmit={(_, skills, mentions, display) => {
                if (busy) return;
                setEditing(false);
                onResend(display ?? draft, skills, mentions);
              }}
            /> : <textarea ref={textareaRef} hidden readOnly />}
          </div>
        </div>
            <div ref={actionsRef} aria-hidden={editing}
              className="absolute bottom-0 right-0 flex h-6 items-center text-[11.5px] text-text-secondary">
              <button
                ref={editButtonRef}
                type="button"
                disabled={busy}
                tabIndex={editing ? -1 : 0}
                onClick={startEdit}
                className="rounded-md px-1.5 py-0.5 opacity-0 transition group-hover:opacity-90 focus-visible:opacity-100 hover:bg-gray-100 hover:text-text-base disabled:opacity-50"
              >
                编辑
              </button>
            </div>
      </div>
      {goal && !editing && (
        <span data-user-goal className="-mt-1 inline-flex items-center gap-1.5 text-xs text-text-secondary">
          <GoalTarget aria-hidden="true" className="size-3.5" />{t("composer.goal.sent")}
        </span>
      )}
    </div>
  );
}, (prev, next) => {
  const a = prev.block, b = next.block;
  return prev.busy === next.busy && prev.onResend === next.onResend && prev.onOpenUrl === next.onOpenUrl &&
    a.id === b.id && a.source.id === b.source.id && a.text === b.text &&
    (a.attachments === b.attachments || (!a.attachments.length && !b.attachments.length)) &&
    (a.mentions === b.mentions || (!a.mentions.length && !b.mentions.length)) &&
    (a.selectedSkills === b.selectedSkills || (!a.selectedSkills.length && !b.selectedSkills.length));
});

export function AssistantMessageBubble({
  block,
  onOpenUrl,
  onOpenPlanPreview,
  streaming,
}: {
  block: Extract<ChatBlock, { kind: "assistant" }>;
  onOpenUrl?: (url: string) => void;
  onOpenPlanPreview?: (markdown: string) => void;
  streaming?: boolean;
}) {
  const { t } = useTranslation();
  const parsed = parseProposedPlan(block.text);
  const summary = summarizeProposedPlan(parsed.plan);
  const [copied, setCopied] = useState(false);
  const renderMarkdown = (text: string, key: string) => text.trim() ? (
    <div key={key} data-app-surface="copy" className="min-w-0 max-w-full text-text-base">
      <MarkdownText text={text} tone={block.tone} onOpenUrl={onOpenUrl} streaming={streaming} />
    </div>
  ) : null;
  if (parsed.hasPlan && block.tone !== "error") {
    const copyPlan = async () => {
      try {
        await navigator.clipboard.writeText(parsed.plan);
        setCopied(true);
        window.setTimeout(() => setCopied(false), 1200);
      } catch {
        setCopied(false);
      }
    };
    const downloadPlan = () => {
      const blob = new Blob([parsed.plan], { type: "text/markdown;charset=utf-8" });
      const url = URL.createObjectURL(blob);
      const anchor = document.createElement("a");
      anchor.href = url;
      anchor.download = "plan.md";
      anchor.click();
      URL.revokeObjectURL(url);
    };
    return (
      <>
        {renderMarkdown(parsed.before, "before-plan")}
        <section data-assistant-plan data-app-surface="card" className="min-w-0 overflow-hidden rounded-xl border border-border-theme bg-elevated-bg">
          <div className="flex items-center gap-2 border-b border-border-theme px-3.5 py-2 text-xs text-text-secondary">
            <ListChecks aria-hidden="true" className="size-4 shrink-0" />
            <span className="min-w-0 flex-1 truncate">{t(parsed.active ? "composer.plan.drafting" : "composer.plan.proposal")}</span>
            <div className="flex shrink-0 items-center gap-0.5">
              <button type="button" aria-label="下载计划" onClick={downloadPlan}
                className="rounded-md p-1.5 hover:bg-hover-bg hover:text-text-base">
                <Download aria-hidden="true" className="size-3.5" />
              </button>
              <button type="button" aria-label={copied ? "已复制计划" : "复制计划"} onClick={() => void copyPlan()}
                className="rounded-md p-1.5 hover:bg-hover-bg hover:text-text-base">
                <Copy aria-hidden="true" className="size-3.5" />
              </button>
              <button type="button" aria-label="在侧边面板中打开计划"
                onClick={() => onOpenPlanPreview?.(parsed.plan)}
                disabled={!onOpenPlanPreview}
                className="rounded-md p-1.5 hover:bg-hover-bg hover:text-text-base disabled:cursor-not-allowed disabled:opacity-40">
                <PanelRightOpen aria-hidden="true" className="size-3.5" />
              </button>
            </div>
          </div>
          <div className="min-h-0 px-3.5 py-3">
            <h3 className="truncate text-[15px] font-semibold leading-6 text-text-base">{summary.title}</h3>
            {summary.description && (
              <p className="mt-1.5 line-clamp-3 text-[13px] leading-5 text-text-secondary">{summary.description}</p>
            )}
          </div>
        </section>
        {renderMarkdown(parsed.after, "after-plan")}
      </>
    );
  }
  return (
    <div className="group/message flex min-w-0 max-w-full flex-col">
      <div data-app-surface="copy" className="min-w-0 max-w-full text-text-base">
        <MarkdownText text={block.text} tone={block.tone} onOpenUrl={onOpenUrl} streaming={streaming} />
      </div>
    </div>
  );
}
