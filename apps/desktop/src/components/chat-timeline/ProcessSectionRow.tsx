import { memo } from "react";
import { useTranslation } from "react-i18next";
import { Brain, Terminal, type LucideIcon } from "lucide-react";
import type { ChatBlock, ProcessSection } from "./timelineTypes";
import { MarkdownText } from "../MarkdownText";
import { ProcessToolRow } from "./ProcessToolRow";
import { CollapseBlurPanel, CollapseChevron } from "./CollapseBlurPanel";
import { useProcessDetail } from "./ProcessDisclosureContext";
import { Button } from "../shadcn/button";
import { reasoningPreview, useProcessViewMode } from "./processViewMode";

function sectionTitle(section: ProcessSection, t: (key: string, options?: Record<string, unknown>) => string): string {
  if (section.kind === "reasoning") return t("chatTimeline.thinking");
  return t("chatTimeline.operationCount", { count: section.blocks.length });
}

function sectionIcon(section: ProcessSection): LucideIcon {
  if (section.kind === "reasoning") return Brain;
  return Terminal;
}

function blockHasError(block: ChatBlock): boolean {
  return block.kind === "tool" && (block.tool.status === "error" || block.tool.status === "blocked");
}

function ProcessBlockDetail({ block, onOpenUrl, streaming }: { block: ChatBlock; onOpenUrl?: (target: string) => void; streaming?: boolean }) {
  if (block.kind === "reasoning") {
    return <MarkdownText text={block.text} streaming={streaming} className="text-[13.5px] text-text-secondary" onOpenUrl={onOpenUrl} />;
  }
  if (block.kind === "assistant") {
    return <MarkdownText text={block.text} tone={block.tone} className="text-[13.5px]" onOpenUrl={onOpenUrl} />;
  }
  if (block.kind === "tool") {
    return <ProcessToolRow tool={block.tool} />;
  }
  return null;
}

/** Assistant narration between tool calls reads as prose, so it is laid out
 * flat instead of behind a collapsible header of its own. */
function ProcessOutputRow({ section, onOpenUrl }: { section: ProcessSection; onOpenUrl?: (target: string) => void }) {
  return (
    <div className="flex min-w-0 flex-col gap-1 px-1 py-0.5" data-codex-item="agentMessage" data-codex-phase="commentary">
      {section.blocks.map((block) => (
        <ProcessBlockDetail key={block.id} block={block} onOpenUrl={onOpenUrl} />
      ))}
    </div>
  );
}

function ProcessCollapsibleRow({
  section,
  processing,
  onOpenUrl,
}: {
  section: ProcessSection;
  processing: boolean;
  onOpenUrl?: (target: string) => void;
}) {
  const hasError = section.blocks.some(blockHasError);
  const active = processing && section.blocks.some((block) => block.kind === "tool" && block.tool.status === "running");
  const mode = useProcessViewMode();
  const thought = section.kind === "reasoning" ? section.blocks[0] : undefined;
  const [open, toggle] = useProcessDetail(section.id, !!thought && processing && mode === "detailed");
  const { t } = useTranslation();
  const preview = !open && mode !== "compact" && thought?.kind === "reasoning"
    ? reasoningPreview(thought.text, processing) : "";
  const canOpen = section.blocks.length > 0;
  const title = sectionTitle(section, t);
  const Icon = sectionIcon(section);

  return (
    <div className="min-w-0" data-codex-item={section.kind === "reasoning" ? "reasoning" : "work"} data-codex-phase="commentary">
      <Button
        variant="ghost"
        aria-expanded={open && canOpen}
        type="button"
        onClick={() => canOpen && toggle()}
        className={`group h-auto w-full min-w-0 justify-start gap-1.5 rounded-md px-1 py-0.5 text-left text-[13.5px] font-medium leading-6 transition ${
          hasError ? "text-orange-700 dark:text-orange-400" : "text-text-secondary hover:bg-hover-bg hover:text-text-base"
        }`}
      >
        <Icon size={14} className="shrink-0 opacity-75" />
        <span className={`inline-flex shrink-0 items-center gap-1 ${active && !hasError ? "text-primary" : ""}`}>
          <span>{title}</span>
          <CollapseChevron open={open && canOpen} />
        </span>
        {preview && <span data-reasoning-preview className="min-w-0 truncate text-[12px] font-normal">{preview}</span>}
      </Button>
      <CollapseBlurPanel
      open={open && canOpen}
      innerClassName={`ml-5 mt-1 border-l border-border-theme/80 pl-3 ${
        section.kind === "reasoning" ? "max-h-72 overflow-y-auto" : ""
      }`}
    >
        <div className="flex min-w-0 flex-col gap-0.5">
          {section.blocks.map((block) => (
            <ProcessBlockDetail key={block.id} block={block} onOpenUrl={onOpenUrl} streaming={processing} />
          ))}
        </div>
      </CollapseBlurPanel>
    </div>
  );
}

export const ProcessSectionRow = memo(function ProcessSectionRow({
  section,
  processing,
  onOpenUrl,
}: {
  section: ProcessSection;
  processing: boolean;
  onOpenUrl?: (target: string) => void;
}) {
  const onlyBlock = section.blocks.length === 1 ? section.blocks[0] : undefined;
  if (onlyBlock?.kind === "tool") return <ProcessToolRow tool={onlyBlock.tool} />;
  if (section.kind === "output") return <ProcessOutputRow section={section} onOpenUrl={onOpenUrl} />;
  return <ProcessCollapsibleRow section={section} processing={processing} onOpenUrl={onOpenUrl} />;
}, (prev, next) => {
  if (prev.section.id !== next.section.id || prev.section.kind !== next.section.kind ||
    prev.section.blocks.length !== 1 || next.section.blocks.length !== 1) return false;
  const a = prev.section.blocks[0];
  const b = next.section.blocks[0];
  if (a.kind === "tool" && b.kind === "tool") return a.tool === b.tool;
  return a.kind === "reasoning" && b.kind === "reasoning" && a.text === b.text &&
    prev.processing === next.processing && prev.onOpenUrl === next.onOpenUrl;
});
