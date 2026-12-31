import { memo, useMemo } from "react";
import { PetPreviewCard, readPetPreview } from "../../pet/PetPreviewCard";
import type { ComposerMention, ComposerSkillSelection, WorkspaceChangeTurn } from "../../types";
import { deriveTurnSections } from "./deriveTurnSections";
import { turnEpoch } from "./processDisclosure";
import { proposedPlan, AssistantMessageBubble, UserMessageBubble, UserMessageReadOnlyBubble } from "./MessageBubble";
import { ProcessSectionRow } from "./ProcessSectionRow";
import { SessionMarkerRow } from "./SessionMarkerRow";
import type { Turn } from "./timelineTypes";
import { TurnFooter } from "./TurnFooter";
import { WorkMetaRow } from "./WorkMetaRow";
import { SubagentGroup } from "./SubagentGroup";
import { WorkingOrb } from "./WorkingOrb";
import { CollapseBlurPanel } from "./CollapseBlurPanel";
import { FileGenerationRow } from "./FileGenerationRow";
import { ProcessDetailsContext, useTurnDisclosure } from "./ProcessDisclosureContext";
import { completedEditedFiles } from "./editedFiles";
import { useTranslation } from "react-i18next";

function totalToolMs(turn: Turn): number {
  return turn.blocks.reduce((sum, block) => {
    if (block.kind !== "tool") return sum;
    return sum + (block.tool.durationMs ?? 0);
  }, 0);
}

interface MessageTurnProps {
  turn: Turn;
  processing: boolean;
  busy: boolean;
  onFork?: () => void;
  reviewMarkdown?: string;
  onResend?: (text: string, skills?: ComposerSkillSelection[], mentions?: ComposerMention[]) => void;
  onOpenUrl?: (url: string) => void;
  onOpenPlanPreview?: (markdown: string) => void;
  onOpenChanges?: (runId: string, path?: string) => void;
  onUndoChanges?: (runId: string) => void;
  undoing?: boolean;
  change?: WorkspaceChangeTurn;
}

function MessageTurnComponent({
  turn,
  processing,
  busy,
  onFork,
  reviewMarkdown,
  onResend,
  onOpenUrl,
  onOpenPlanPreview,
  onOpenChanges,
  onUndoChanges,
  undoing,
  change,
}: MessageTurnProps) {
  const { t } = useTranslation();
  const { processBlocks, assistantContentBlocks, markerBlocks, orderedBlocks } = useMemo(
    () => deriveTurnSections(turn, processing),
    [turn, processing],
  );
  const petPreview = useMemo(() => turn.blocks.reduce<ReturnType<typeof readPetPreview>>(
    (current, block) => block.kind === "tool" ? readPetPreview(block.tool) ?? current : current,
    undefined,
  ), [turn.blocks]);
  const phase = turn.activity?.phase ?? (processing ? "working" : "settled");
  // While a proposal is actionable its full text lives in the review card.
  const proposal = reviewMarkdown && assistantContentBlocks[assistantContentBlocks.length - 1];
  const reviewing = proposal && proposal.tone !== "error" && proposedPlan(proposal.text) === reviewMarkdown?.trim() ? proposal : undefined;
  const turnKey = turn.activity?.id ?? turn.user?.id ?? turn.blocks[0]?.id ?? "empty-turn";
  const epoch = onResend ? turnEpoch(phase) : "read-only";
  const { snapshot, setOpen, setDetail } = useTurnDisclosure(turnKey, epoch, !onResend || phase !== "settled");
  const expanded = snapshot.open;
  const detailsContext = useMemo(() => ({ snapshot, setDetail }), [snapshot, setDetail]);
  const totalMs = turn.runMs ?? totalToolMs(turn);
  const processItemCount = processBlocks.length;
  const processToolCount = processBlocks.filter((block) => block.kind === "tool").length;
  const agents = turn.activity?.subagents;
  const hasProcess = processBlocks.length > 0 || !!agents?.length;
  const editedFiles = useMemo(
    () => completedEditedFiles(processing, change, turn.editedFiles),
    [change, processing, turn.editedFiles],
  );

  return (
    <div className="flex min-w-0 flex-col gap-3" data-process-turn={turnKey}>
      {turn.user && (onResend ? <UserMessageBubble block={turn.user} busy={busy} onResend={onResend} onOpenUrl={onOpenUrl} /> : <UserMessageReadOnlyBubble block={turn.user} />)}
      {(hasProcess || (processing && turn.activity?.progress)) && (
        <div className="flex min-w-0 flex-col gap-1 pb-1">
          <WorkMetaRow
            processing={processing}
            totalMs={totalMs}
            itemCount={processItemCount}
            toolCount={processToolCount}
            activity={turn.activity}
            collapsible={hasProcess}
            expanded={expanded}
            onToggle={() => setOpen(!expanded)}
          />
        </div>
      )}
      <div className="message-action-region flex min-w-0 flex-col gap-3">
        <ProcessDetailsContext.Provider value={detailsContext}>
          <div className="flex min-w-0 flex-col">
            {/* Classification controls disclosure, never chronology or React parents. */}
            {orderedBlocks.map((block, index) => block === reviewing ? null : (() => {
              // `assistantContentBlocks` also contains the inferred final item
              // from legacy parts that predate the explicit phase field.
              const finalAnswer = block.kind === "assistant" &&
                (block.phase === "final" || assistantContentBlocks.includes(block));
              const isLast = index === orderedBlocks.length - 1;
              return (
                <div
                  key={block.id}
                  data-codex-slot={finalAnswer ? "agentMessage" : block.kind}
                  className={finalAnswer ? "codex-final-item" : "codex-work-item"}
                >
                  <CollapseBlurPanel
                    open={expanded || finalAnswer || (block.kind === "assistant" && assistantContentBlocks.includes(block))}
                    className={`${!isLast && block.kind === "assistant" ? "pb-3" : !isLast ? "pb-1" : ""} ${!finalAnswer ? "codex-work-panel" : ""}`.trim() || undefined}
                  >
                    {block.kind === "assistant" ? (
                      <AssistantMessageBubble block={block} onOpenUrl={onOpenUrl} onOpenPlanPreview={onOpenPlanPreview} streaming={processing && isLast} />
                    ) : block.kind === "tool_draft" ? (
                      <FileGenerationRow processing={processing} progress={block.progress} />
                    ) : (
                      <ProcessSectionRow section={{ id: `${block.kind}-${block.id}`,
                        kind: block.kind === "reasoning" ? "reasoning" : "execution", blocks: [block] }}
                        processing={processing && isLast} onOpenUrl={onOpenUrl} />
                    )}
                  </CollapseBlurPanel>
                </div>
              );
            })())}
            {!!agents?.length && <CollapseBlurPanel open={expanded}><SubagentGroup agents={agents} /></CollapseBlurPanel>}
          </div>
        </ProcessDetailsContext.Provider>
        {petPreview && <PetPreviewCard key={petPreview.id} preview={petPreview} />}
        {/* Metrics belong to the whole turn, independently of its text segments. */}
        <TurnFooter
          onFork={reviewing || processing ? undefined : onFork}
          usage={turn.usage}
          totalMs={turn.runMs}
          feedbackRunId={!processing && onResend ? turn.activity?.id : undefined}
          readOnly={!onResend}
          answer={assistantContentBlocks.map((block) => block === reviewing ? "" : proposedPlan(block.text) ?? block.text).join("\n").trim()}
          editedFiles={editedFiles}
          onOpenChanges={onOpenChanges && turn.activity?.id ? (path) => onOpenChanges(turn.activity!.id, path) : undefined}
          onUndoChanges={!processing && onUndoChanges && change?.available && !change.running
            ? () => onUndoChanges(change.run_id) : undefined}
          undoing={undoing}
          undone={change?.undone}
        />
      </div>
      {markerBlocks.map((block) => (
        <SessionMarkerRow key={block.id} block={block} />
      ))}
      {processing && !hasProcess && !turn.activity?.progress && assistantContentBlocks.length === 0 && (
        <div className="flex w-fit items-center gap-2 py-0.5 text-[14px] font-medium text-text-secondary">
          <WorkingOrb active />
          {t("chatTimeline.deepExplore")}
        </div>
      )}
    </div>
  );
}

function sameTurnBlocks(previous: Turn, next: Turn): boolean {
  return previous.user === next.user &&
    previous.activity === next.activity &&
    previous.usage === next.usage &&
    previous.runMs === next.runMs &&
    previous.editedFiles === next.editedFiles &&
    previous.blocks.length === next.blocks.length &&
    previous.blocks.every((block, index) => block === next.blocks[index]);
}

export const MessageTurn = memo(
  MessageTurnComponent,
  (previous, next) =>
    previous.processing === next.processing &&
    previous.busy === next.busy &&
    previous.onFork === next.onFork &&
    previous.reviewMarkdown === next.reviewMarkdown &&
    previous.onResend === next.onResend &&
    previous.onOpenUrl === next.onOpenUrl &&
    previous.onOpenPlanPreview === next.onOpenPlanPreview &&
    previous.onOpenChanges === next.onOpenChanges &&
    previous.onUndoChanges === next.onUndoChanges &&
    previous.undoing === next.undoing &&
    previous.change === next.change &&
    sameTurnBlocks(previous.turn, next.turn),
);
