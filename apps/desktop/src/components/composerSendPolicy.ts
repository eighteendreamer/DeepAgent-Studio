export type FollowUpBehavior = "queue" | "guide";
export const LONG_PROMPT_CHARACTERS = 1000;

export function isProtectedLongPrompt(text: string, protection: boolean): boolean {
  return protection && Array.from(text).length >= LONG_PROMPT_CHARACTERS;
}

/** Local product policy: explicit long-text send takes precedence over inversion. */
export function composerEnterAction(input: {
  key: string; text: string; protection: boolean; busy: boolean; behavior: FollowUpBehavior;
  ctrlKey?: boolean; metaKey?: boolean; shiftKey?: boolean; altKey?: boolean; composing?: boolean;
}): "newline" | "send" | FollowUpBehavior | null {
  if (input.key !== "Enter" || input.composing) return null;
  const explicit = Boolean(input.ctrlKey || input.metaKey);
  const protectedText = isProtectedLongPrompt(input.text, input.protection);
  if (input.altKey || (input.shiftKey && !explicit) || (protectedText && !explicit)) return "newline";
  if (!input.busy) return "send";
  const invert = protectedText ? explicit && input.shiftKey : explicit;
  return invert ? input.behavior === "queue" ? "guide" : "queue" : input.behavior;
}
