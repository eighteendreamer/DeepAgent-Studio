import type { EditedFile, ToolCall, WorkspaceChangeTurn } from "../../types";

const receipts = new WeakMap<ToolCall, EditedFile | null>();

/** Project confirmed tool receipts, never streamed arguments or failed writes.
 * These same receipts exist in live events and persisted conversation parts. */
function fileReceipt(tool: ToolCall): EditedFile | null {
  if (receipts.has(tool)) return receipts.get(tool)!;
  let file: EditedFile | null = null;
  if (tool.status === "ok" && (tool.toolKind === "file_change" ||
    ["write_file", "edit_file", "multi_edit", "apply_patch"].includes(tool.name))) {
    const output = tool.output as Record<string, unknown> | undefined;
    const path = tool.filePath || (typeof output?.path === "string" ? output.path : "");
    // Older or third-party tools may have no counts. Do not invent zeroes.
    if (path && Number.isSafeInteger(output?.lines_added) && Number(output?.lines_added) >= 0 &&
      Number.isSafeInteger(output?.lines_removed) && Number(output?.lines_removed) >= 0) {
      file = { path, lines_added: Number(output!.lines_added), lines_removed: Number(output!.lines_removed) };
    }
  }
  receipts.set(tool, file);
  return file;
}

export function editedFilesFromTools(tools: ToolCall[]): EditedFile[] {
  const files = new Map<string, EditedFile>();
  const seen = new Set<string>();
  for (const tool of tools) {
    if (seen.has(tool.call_id)) continue;
    seen.add(tool.call_id);
    const receipt = fileReceipt(tool);
    if (!receipt) continue;
    const key = receipt.path.replace(/\\/g, "/");
    const previous = files.get(key);
    files.set(key, previous ? { ...previous,
      lines_added: previous.lines_added + receipt.lines_added,
      lines_removed: previous.lines_removed + receipt.lines_removed,
    } : receipt);
  }
  return [...files.values()];
}

/** Timeline summaries use the backend's final checkpoint, never live tool receipts. */
export function completedEditedFiles(
  processing: boolean,
  change: WorkspaceChangeTurn | undefined,
  fallback: EditedFile[] | undefined,
): EditedFile[] {
  if (processing || change?.running) return [];
  if (!change?.available) return fallback ?? [];
  return change.files.map(file => ({
    path: file.path,
    lines_added: file.additions ?? 0,
    lines_removed: file.deletions ?? 0,
    statsAvailable: file.additions !== null && file.deletions !== null,
  }));
}
