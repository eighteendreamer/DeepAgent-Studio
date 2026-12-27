const PLAN_OPEN = "<proposed_plan>";
const PLAN_CLOSE = "</proposed_plan>";

export type ProposedPlanParse = {
  before: string;
  plan: string;
  after: string;
  hasPlan: boolean;
  active: boolean;
};

function trailingPartialMarker(text: string, marker: string): number | null {
  const maxLength = Math.min(text.length, marker.length - 1);
  for (let length = maxLength; length > 0; length -= 1) {
    if (text.endsWith(marker.slice(0, length))) return text.length - length;
  }
  return null;
}

/**
 * Parses the proposed-plan stream as it arrives.
 *
 * A complete opening marker is enough to enter plan mode. The closing marker
 * returns the remaining text to normal assistant rendering. Partial markers
 * at the stream boundary stay inside the plan container instead of flashing
 * as markdown while the next delta is in flight.
 */
export function parseProposedPlan(text: string): ProposedPlanParse {
  const openIndex = text.indexOf(PLAN_OPEN);
  if (openIndex < 0) {
    const partialOpenIndex = trailingPartialMarker(text, PLAN_OPEN);
    if (partialOpenIndex === null) {
      return { before: text, plan: "", after: "", hasPlan: false, active: false };
    }
    return {
      before: text.slice(0, partialOpenIndex),
      plan: "",
      after: "",
      hasPlan: true,
      active: true,
    };
  }

  const contentStart = openIndex + PLAN_OPEN.length;
  const closeIndex = text.indexOf(PLAN_CLOSE, contentStart);
  if (closeIndex < 0) {
    const content = text.slice(contentStart);
    const partialCloseIndex = trailingPartialMarker(content, PLAN_CLOSE);
    return {
      before: text.slice(0, openIndex),
      plan: partialCloseIndex === null ? content : content.slice(0, partialCloseIndex),
      after: "",
      hasPlan: true,
      active: true,
    };
  }

  return {
    before: text.slice(0, openIndex),
    plan: text.slice(contentStart, closeIndex),
    after: text.slice(closeIndex + PLAN_CLOSE.length),
    hasPlan: true,
    active: false,
  };
}
