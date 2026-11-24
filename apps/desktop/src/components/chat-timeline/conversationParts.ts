import type { ConversationPart, MessagePart } from "../../types";

export function mapConversationPart(p: ConversationPart): MessagePart {
  if (p.kind === "compact_boundary") {
    return {
      kind: "compact_boundary",
      tokensBefore: p.tokens_before,
      tokensAfter: p.tokens_after,
      strategy: p.strategy,
      summary: p.summary,
    };
  }
  if (p.kind === "memories") {
    return {
      kind: "memories",
      count: p.count,
      ids: p.ids ?? [],
      latencyMs: p.latency_ms ?? 0,
    };
  }
  if (p.kind === "tool") {
    return {
      kind: "tool",
      tool: {
        call_id: p.call_id,
        name: p.name,
        args: p.args,
        status:
          p.status === "ok"
            ? "ok"
            : p.status === "error"
            ? "error"
            : p.status === "blocked"
            ? "blocked"
            : "running",
        durationMs: p.duration_ms ?? undefined,
        detail: p.detail ?? undefined,
        output: p.output ?? undefined,
        images: p.images,
        toolKind: p.tool_kind ?? undefined,
        filePath: p.file_path ?? undefined,
        summary: p.summary ?? undefined,
        meta: p.meta ?? undefined,
      },
    };
  }
  if (p.kind === "reasoning") return { kind: "reasoning", text: p.text };
  return { kind: "text", text: p.text };
}
