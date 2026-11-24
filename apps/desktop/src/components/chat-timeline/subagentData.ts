import type { SubagentSummary } from "../../types";

export function mergeSubagentEvent(
  current: SubagentSummary[] | undefined,
  type: string,
  event: Record<string, unknown>,
  parentRunId: string,
): SubagentSummary[] | undefined {
  if (event.parent_run_id !== parentRunId || typeof event.id !== "string") return current;
  const index = current?.findIndex((agent) => agent.id === event.id) ?? -1;
  if (type === "subagent_started") {
    if (typeof event.description !== "string" || typeof event.agent_type !== "string") return current;
    const running: SubagentSummary = {
      id: event.id, parent_run_id: parentRunId, description: event.description, agent_type: event.agent_type, state: "running",
    };
    if (index < 0) return [...(current ?? []), running];
    return current!.map((agent, i) => i === index ? running : agent);
  }
  if (!current || index < 0 || current[index].state !== "running") return current;
  const state = type === "subagent_cancelled" ? "cancelled"
    : type === "subagent_completed" && (event.state === "succeeded" || event.state === "failed") ? event.state : null;
  if (!state) return current;
  return current.map((agent, i) => i === index ? {
    ...agent, state,
    summary: typeof event.summary === "string" ? event.summary : undefined,
    duration_ms: typeof event.duration_ms === "number" ? event.duration_ms : undefined,
  } : agent);
}
