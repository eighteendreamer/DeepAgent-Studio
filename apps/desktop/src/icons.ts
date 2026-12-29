import { createElement } from "react";
import { File, FileText, Folder, Image, ListChecks, Puzzle, type LucideIcon, type LucideProps } from "lucide-react";
import type { ComposerAttachmentKind, ComposerMention } from "./types";
import { GoalTarget } from "./components/GoalTarget";

export const mentionIcons = {
  file: FileText,
  folder: Folder,
  goal: GoalTarget,
  plan_mode: ListChecks,
  plugin: Puzzle,
} satisfies Record<ComposerMention["kind"], LucideIcon>;

const attachmentIcons = { file: File, text: FileText, image: Image } satisfies Record<ComposerAttachmentKind, LucideIcon>;

export function MentionIcon({ kind, ...props }: LucideProps & { kind: ComposerMention["kind"] }) {
  return createElement(mentionIcons[kind], props);
}

export function AttachmentIcon({ kind, ...props }: LucideProps & { kind: ComposerAttachmentKind }) {
  return createElement(attachmentIcons[kind], props);
}
