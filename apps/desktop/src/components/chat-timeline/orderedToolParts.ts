import type { MessagePart, ToolCall } from "../../types";
import type { TurnActivity } from "./processDisclosure";

/** Anchor the already-sanitized progress at its first event, not after all work. */
export function syncFileDraftParts(
  parts: MessagePart[], activity: TurnActivity | undefined, eventType: string,
): MessagePart[] {
  if (eventType === "model_attempt_reset") {
    return parts.map(part => part.kind === "tool_draft"
      ? {...part,progress:{...part.progress,complete:false,retry:activity?.progress?.retry}} : part);
  }
  if (eventType === "model_request_started" && !activity?.progress?.retry) {
    return parts.filter(part => part.kind !== "tool_draft");
  }
  const progress = activity?.progress;
  if (activity?.phase === "settled" || eventType !== "model_tool_progress" ||
    progress?.kind !== "tool_arguments" ||
    !["write_file", "edit_file", "multi_edit"].includes(progress.name ?? "")) return parts;
  // A late progress packet must not resurrect a tool's draft after execution.
  const timelineId = `draft-${progress.step ?? 0}-${progress.index ?? 0}`;
  if (parts.some(part => part.kind === "tool" &&
    (part.timelineId === timelineId || (progress.callId && part.tool.call_id === progress.callId)))) return parts;
  const index = parts.findIndex(part => part.kind === "tool_draft" && part.timelineId === timelineId);
  const display = activity?.fileDrafts?.find(draft => draft.step === progress.step && draft.index === progress.index) ?? progress;
  const draft: MessagePart = { kind: "tool_draft", timelineId, progress: display };
  if (index < 0) return [...parts, draft];
  return parts.map((part, i) => i === index ? draft : part);
}

/** Rewind invalid model prose while retaining bounded, explicitly pending previews. */
export function rewindModelAttemptParts(parts: MessagePart[], snapshot: MessagePart[]): MessagePart[] {
  return [
    ...snapshot.map(part => {
      if (part.kind === "tool_draft") {
        return parts.find(current => current.kind === "tool_draft" && current.timelineId === part.timelineId) ?? part;
      }
      return part.kind === "tool" ? {...part,tool:{...part.tool}} : {...part};
    }),
    ...parts.slice(snapshot.length).filter(part =>
      part.kind === "tool_draft" || part.kind === "compact_boundary" || part.kind === "memories"),
  ];
}

/** Live events and replay share the same in-place draft → execution transition. */
export function upsertTimelineTool(
  parts: MessagePart[], callId: string, patch: Partial<ToolCall>,
): MessagePart[] {
  let index = parts.findIndex(part => part.kind === "tool" && part.tool.call_id === callId);
  if (index < 0) {
    index = parts.findIndex(part => part.kind === "tool_draft" && part.progress.callId === callId);
  }
  if (index < 0) {
    // Older providers may only supply the name until tool_started. Consume one
    // matching draft, never every parallel call with the same tool name.
    index = parts.findIndex(part => part.kind === "tool_draft" &&
      (!part.progress.callId || patch.status === "blocked") && part.progress.name === patch.name);
  }
  const previous = parts[index];
  const part: MessagePart = {
    kind: "tool",
    timelineId: previous?.kind === "tool" || previous?.kind === "tool_draft" ? previous.timelineId : undefined,
    tool: {
      name: "tool", args: "", status: "running",
      ...(previous?.kind === "tool" ? previous.tool : {}), ...patch, call_id: callId,
    },
  };
  return index < 0 ? [...parts, part] : parts.map((old, i) => i === index ? part : old);
}
