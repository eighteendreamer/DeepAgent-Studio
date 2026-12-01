import { memo, useMemo } from "react";
import { PetPreviewCard, readPetPreview } from "../../pet/PetPreviewCard";
import type { ComposerMention, ComposerSkillSelection } from "../../types";
import { deriveTurnSections, groupProcessSections } from "./deriveTurnSections";
import { turnEpoch } from "./processDisclosure";
import { AssistantMessageBubble, UserMessageBubble, UserMessageReadOnlyBubble } from "./MessageBubble";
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
  onResend?: (text: string, skills?: ComposerSkillSelection[], mentions?: ComposerMention[]) => void;
  onOpenUrl?: (url: string) => void;
}

function MessageTurnComponent({
  turn,
  processing,
  busy,
  onResend,
  onOpenUrl,
}: MessageTurnProps) {
  const { processBlocks, assistantContentBlocks, markerBlocks } = useMemo(
    () => deriveTurnSections(turn, processing),
    [turn, processing],
  );
  const sections = useMemo(() => groupProcessSections(processBlocks), [processBlocks]);
  const petPreview = useMemo(() => turn.blocks.reduce<ReturnType<typeof readPetPreview>>(
    (current, block) => block.kind === "tool" ? readPetPreview(block.tool) ?? current : current,
    undefined,
  ), [turn.blocks]);
  const phase = turn.activity?.phase ?? (processing ? "working" : "settled");
  const turnKey = turn.activity?.id ?? turn.user?.id ?? turn.blocks[0]?.id ?? "empty-turn";
  const epoch = onResend ? turnEpoch(phase) : "read-only";
  const { snapshot, setOpen, setDetail } = useTurnDisclosure(turnKey, epoch, !onResend || phase === "working");
  const expanded = snapshot.open;
  const detailsContext = useMemo(() => ({ snapshot, setDetail }), [snapshot, setDetail]);
  const totalMs = turn.runMs ?? totalToolMs(turn);
  const agents = turn.activity?.subagents;
  const hasProcess = processBlocks.length > 0 || !!agents?.length;

  return (
    <div className="flex min-w-0 flex-col gap-4" data-process-turn={turnKey}>
      {turn.user && (onResend ? <UserMessageBubble block={turn.user} busy={busy} onResend={onResend} /> : <UserMessageReadOnlyBubble block={turn.user} />)}
      {(hasProcess || (processing && turn.activity?.progress)) && (
        <div className="flex min-w-0 flex-col gap-1 pb-1">
          <WorkMetaRow
            processing={processing}
            totalMs={totalMs}
            activity={turn.activity}
            collapsible={hasProcess}
            expanded={expanded}
            onToggle={() => setOpen(!expanded)}
          />
          <CollapseBlurPanel open={expanded}>
            <ProcessDetailsContext.Provider value={detailsContext}>
              <div className="flex min-w-0 flex-col gap-1">
                {sections.map((section) => (
                  <ProcessSectionRow key={section.id} section={section} processing={processing} onOpenUrl={onOpenUrl} />
                ))}
                {!!agents?.length && <SubagentGroup agents={agents} />}
              </div>
            </ProcessDetailsContext.Provider>
          </CollapseBlurPanel>
        </div>
      )}
      {processing && (turn.activity?.fileDrafts ??
        (turn.activity?.progress?.kind === "tool_arguments" ? [turn.activity.progress] : []))
        .map(draft => <FileGenerationRow key={`${draft.step ?? 0}:${draft.index ?? 0}`} processing progress={draft} />)}
      {assistantContentBlocks.map((block) => (
        <AssistantMessageBubble
          key={block.id}
          block={block}
          onOpenUrl={onOpenUrl}
          streaming={processing}
        />
      ))}
      {petPreview && <PetPreviewCard key={petPreview.id} preview={petPreview} />}
      {/* One metrics line per turn, rendered here rather than inside a text
          block: while the run continues, the answer text can be reclassified
          into the process timeline, and a block-level footer would blink. */}
      <TurnFooter
        usage={turn.usage}
        totalMs={turn.runMs}
        readOnly={!onResend}
        answer={assistantContentBlocks.map((block) => block.text).join("\n").trim()}
        editedFiles={turn.editedFiles}
      />
      {markerBlocks.map((block) => (
        <SessionMarkerRow key={block.id} block={block} />
      ))}
      {processing && !hasProcess && !turn.activity?.progress && assistantContentBlocks.length === 0 && (
        <div className="flex w-fit items-center gap-2 py-0.5 text-[14px] font-medium text-text-secondary">
          <WorkingOrb active />
          深度探索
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
    previous.onResend === next.onResend &&
    previous.onOpenUrl === next.onOpenUrl &&
    sameTurnBlocks(previous.turn, next.turn),
);
