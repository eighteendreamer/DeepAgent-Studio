export const PET_DRAFT_KEY = "deepagent.pet.creation-draft";
export const START_DRAFT_KEY = "deepagent.start.chat-draft";

export function parsePetCommand(text: string): string | null {
  const match = /^\/pet(?:\s+([\s\S]*))?$/u.exec(text.trim());
  return match ? (match[1]?.trim() ?? "") : null;
}
