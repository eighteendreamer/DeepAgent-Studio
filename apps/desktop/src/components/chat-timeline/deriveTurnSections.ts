import type { ChatBlock, ProcessSection, Turn, TurnSections } from "./timelineTypes";

/** Answer metadata controls copy/disclosure only. Every block keeps its slot. */
function findFinalAssistantContentIndex(blocks: ChatBlock[]): number {
  for (let index = blocks.length - 1; index >= 0; index -= 1) {
    const block = blocks[index];
    if (block.kind === "assistant" && block.phase === "final" && block.text.trim()) return index;
  }
  let lastContent = -1;
  for (let index = blocks.length - 1; index >= 0; index -= 1) {
    const block = blocks[index];
    if (block.kind === "assistant" && block.text.trim()) {
      lastContent = index;
      break;
    }
  }
  if (lastContent === -1) return -1;
  for (let index = lastContent + 1; index < blocks.length; index += 1) {
    const block = blocks[index];
    if (block.kind === "tool_draft" || block.kind === "reasoning" ||
      (block.kind === "tool" && block.tool.meta?.isHook !== true)) {
      return -1;
    }
  }
  return lastContent;
}

export function deriveTurnSections(turn: Turn, _isProcessing: boolean): TurnSections {
  const processBlocks: ChatBlock[] = [];
  const assistantContentBlocks: Extract<ChatBlock, { kind: "assistant" }>[] = [];
  const markerBlocks: TurnSections["markerBlocks"] = [];
  const finalAssistantContentIndex = findFinalAssistantContentIndex(turn.blocks);
  const finalAnswer = turn.activity?.finalAnswer?.trim();
  const inferFinalAnswer = !finalAnswer && turn.activity?.finalAnswer !== null;
  const candidate = turn.blocks[finalAssistantContentIndex];
  const hasLaterTool = turn.blocks.slice(finalAssistantContentIndex + 1)
    .some(block => block.kind === "tool" && block.tool.meta?.isHook !== true);
  const finalBlock = finalAnswer && !hasLaterTool && candidate?.kind === "assistant" && candidate.text.trim() === finalAnswer
    ? candidate
    : undefined;

  turn.blocks.forEach((block, index) => {
    if (block.kind === "compaction" || block.kind === "memories") {
      markerBlocks.push(block);
      return;
    }
    if (block.kind === "assistant") {
      if (block.phase === "final" || (inferFinalAnswer ? index === finalAssistantContentIndex : block === finalBlock)) {
        assistantContentBlocks.push(block);
      } else {
        processBlocks.push(block);
      }
      return;
    }
    processBlocks.push(block);
  });

  if (finalAnswer && !finalBlock) {
    const source = turn.user?.source ?? turn.blocks.find((block) => block.kind === "assistant")?.source;
    if (source) {
      assistantContentBlocks.push({
        kind: "assistant",
        id: `${turn.activity!.id}-final`,
        text: finalAnswer,
        tone: turn.blocks.find((block) => block.kind === "assistant")?.tone,
        phase: "final",
        source,
      });
    }
  }

  const orderedBlocks = turn.blocks.filter(block => block.kind !== "compaction" && block.kind !== "memories");
  // A recovered authoritative answer may not have a streamed part.
  orderedBlocks.push(...assistantContentBlocks.filter(block => !turn.blocks.includes(block)));
  return { processBlocks, assistantContentBlocks, markerBlocks, orderedBlocks };
}

export function groupProcessSections(blocks: ChatBlock[]): ProcessSection[] {
  const sections: ProcessSection[] = [];
  for (const block of blocks) {
    const kind: ProcessSection["kind"] =
      block.kind === "reasoning" ? "reasoning" : block.kind === "assistant" ? "output" : "execution";
    const last = sections[sections.length - 1];
    if (last && last.kind === kind) {
      last.blocks.push(block);
      continue;
    }
    sections.push({ id: `${kind}-${block.id}`, kind, blocks: [block] });
  }
  return sections;
}
