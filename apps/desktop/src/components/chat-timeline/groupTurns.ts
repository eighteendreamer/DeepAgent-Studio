import type { ChatBlock, Turn } from "./timelineTypes";
import { editedFilesFromTools } from "./editedFiles";

// Immutable blocks already have an identity cache in the message mapper.
// Preserve the corresponding turn so streaming the tail doesn't rerender every
// visible historical row. Weak keys release evicted conversations naturally.
const turnCache = new WeakMap<ChatBlock, Turn>();

function reuseTurn(turn: Turn): Turn {
  const key = turn.user ?? turn.blocks[0];
  if (!key) return turn;
  const previous = turnCache.get(key);
  if (previous && previous.user === turn.user && previous.blocks.length === turn.blocks.length
    && previous.blocks.every((block, index) => block === turn.blocks[index])) return previous;
  if (!turn.editedFiles?.length) {
    turn.editedFiles = editedFilesFromTools(turn.blocks.flatMap(block => block.kind === "tool" ? [block.tool] : []));
  }
  turnCache.set(key, turn);
  return turn;
}

export function groupTurns(blocks: ChatBlock[]): Turn[] {
  const turns: Turn[] = [];
  let current: Turn | null = null;

  for (const block of blocks) {
    if (block.kind === "user") {
      if (current) turns.push(reuseTurn(current));
      current = { user: block, blocks: [], activity: block.source.turn, runMs: block.source.runMs };
      continue;
    }
    if (!current) current = { blocks: [] };
    current.blocks.push(block);
    if (block.kind === "assistant" && block.source.turn) current.activity = block.source.turn;
    if (block.kind === "assistant") {
      // Last writer wins: the mapper stamps every text segment of the turn with
      // the message's current usage, so the newest one is the live total.
      current.usage = block.usage ?? current.usage;
      current.runMs = block.runMs ?? current.runMs;
      current.editedFiles = block.source.editedFiles ?? current.editedFiles;
    }
  }

  if (current) turns.push(reuseTurn(current));
  return turns;
}

export function stableTurnKey(turn: Turn, fallbackIndex: number): string {
  return turn.activity?.id ?? turn.user?.id ?? turn.blocks[0]?.id ?? `turn-${fallbackIndex}`;
}
