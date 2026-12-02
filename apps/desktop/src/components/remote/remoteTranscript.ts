import type { RuntimeEvent } from "../../api";
import type { MessagePart } from "../../types";
import { upsertTimelineTool } from "../chat-timeline/orderedToolParts";

/** Project remote events onto the same ordered parts used by the main transcript. */
export function projectRemoteTranscript(parts: MessagePart[], event: RuntimeEvent): MessagePart[] {
  if (event.type === "content_delta") {
    const text = String(event.text ?? event.content ?? event.delta ?? "");
    if (!text) return parts;
    const last = parts[parts.length - 1];
    return last?.kind === "text"
      ? [...parts.slice(0, -1), { ...last, text: last.text + text }]
      : [...parts, { kind: "text", text }];
  }
  if (event.type === "tool_started") {
    const name = String(event.tool_name ?? event.name ?? "tool");
    const callId = String(event.call_id ?? `${name}-${parts.length}`);
    const input = event.input ?? event.arguments ?? {};
    return upsertTimelineTool(parts, callId, {
      name, args: typeof input === "string" ? input : JSON.stringify(input), status: "running",
      summary: typeof event.summary === "string" ? event.summary : undefined,
      toolKind: typeof event.tool_kind === "string" ? event.tool_kind : undefined,
    });
  }
  if (event.type === "tool_completed") {
    const callId = String(event.call_id ?? "");
    const pending = [...parts].reverse().find(part => part.kind === "tool" && part.tool.status === "running");
    const target = callId || (pending?.kind === "tool" ? pending.tool.call_id : "");
    if (!target) return parts;
    return upsertTimelineTool(parts, target, {
      status: event.ok === false ? "error" : "ok", output: event.output,
      detail: typeof event.error === "string" ? event.error : undefined,
      durationMs: typeof event.duration_ms === "number" ? event.duration_ms : undefined,
    });
  }
  return parts;
}
