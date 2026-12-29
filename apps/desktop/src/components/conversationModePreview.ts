import type { PlanProposal, SessionGoal } from "../api";

export type PlanPreview = { runId: string } & (
  | { phase: "drafting" | "planning" }
  | { phase: "review" | "parked" | "executing"; markdown: string; proposalId: string }
);

export type ConversationModePreview = {
  goal?: SessionGoal;
  plan?: PlanPreview;
};

export function goalElapsedMs(goal: SessionGoal, now: number): number {
  return goal.elapsedMs + (goal.resumedAt === null ? 0 : Math.max(0, now - goal.resumedAt));
}

export function settlePlanPreview(
  plan: PlanPreview | undefined,
  runId: string,
  active: boolean,
  proposal: PlanProposal | null,
  dismissedProposalId?: string | null,
): PlanPreview | undefined {
  if (!active) return undefined;
  if (!proposal) return plan?.runId === runId ? { runId, phase: "planning" } : plan;
  if (plan?.phase === "parked" && plan.proposalId === proposal.id) return plan;
  if (dismissedProposalId === proposal.id) {
    return { runId, phase: "parked", markdown: proposal.markdown, proposalId: proposal.id };
  }
  return { runId, phase: "review", markdown: proposal.markdown, proposalId: proposal.id };
}

function normalizePlanExecutionText(value: string): string {
  return value.trim().toLocaleLowerCase().replace(/[\s\u3000]+/g, " ");
}

/**
 * Detect the explicit follow-up used to execute a reviewed plan.
 *
 * This intentionally only accepts short, unambiguous commands. Ordinary
 * follow-up requests must continue through the normal Plan-mode turn so that
 * they can produce a revised plan.
 */
export function isPlanExecutionRequest(text: string, localizedRequest?: string): boolean {
  const normalized = normalizePlanExecutionText(text);
  if (!normalized) return false;
  if (localizedRequest && normalized === normalizePlanExecutionText(localizedRequest)) return true;

  return /^(?:请)?(?:开始|现在)?执行(?:这个|该|此)?(?:方案|计划)[。！!,.，。]?$/u.test(normalized)
    || /^(?:请)?(?:开始|现在)?实施(?:这个|该|此)?(?:方案|计划)[。！!,.，。]?$/u.test(normalized)
    || /^(?:execute|implement|run|start)\s+(?:this|the)?\s*plan[.!?,，。]?$/u.test(normalized);
}

export function updateConversationModePreview(
  previews: ReadonlyMap<string, ConversationModePreview>,
  key: string,
  update: (current: ConversationModePreview) => ConversationModePreview,
): ReadonlyMap<string, ConversationModePreview> {
  const current = previews.get(key);
  const next = update(current ?? {});
  if (next === current || (!current && !next.goal && !next.plan)) return previews;
  const result = new Map(previews);
  if (next.goal || next.plan) result.set(key, next);
  else result.delete(key);
  return result;
}

export function adoptConversationModePreview(
  previews: ReadonlyMap<string, ConversationModePreview>,
  pendingKey: string,
  sessionId: string,
): ReadonlyMap<string, ConversationModePreview> {
  const preview = previews.get(pendingKey);
  if (!preview || pendingKey === sessionId) return previews;
  const result = new Map(previews);
  result.delete(pendingKey);
  result.set(sessionId, preview);
  return result;
}
