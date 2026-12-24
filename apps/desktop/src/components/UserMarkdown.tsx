import { useThreadText } from "./settings/appearancePreferences";
import { lazy, memo, Suspense } from "react";
import type { ReactNode } from "react";
import { FontAwesomeIcon } from "@fortawesome/react-fontawesome";
import type { ComposerMention, ComposerSkillSelection } from "../types";
import { HoverInfo } from "./ui/HoverInfo";
import { openExternalUrl } from "../api";
import { message } from "./message";

const RenderMarkdown = lazy(() => import("./UserMarkdownBody"));

export function hasUserMarkdown(text: string) {
  return /https?:\/\/|(^|\n) {0,3}(?:#{1,6} |[-*+] |\d+[.)] |>|~~~|\|? *:?-{3,} *\|)|\*\*|__|\x60|~~|\]\(|(?:^|\s)[*_][^*_\n]+[*_](?:\s|$)/i.test(text);
}

function openWeb(url: string) {
  if (!/^https?:\/\//i.test(url)) return;
  void openExternalUrl(url).catch(error => message.error(String(error)));
}

const UserMarkdown = memo(function UserMarkdown({text, inline = false, onOpenUrl = openWeb}: {
  text: string; inline?: boolean; onOpenUrl?: (url: string) => void;
}) {
  const display = useThreadText(text);
  if (display !== text || !hasUserMarkdown(text)) return <>{display}</>;
  return <Suspense fallback={<span className="whitespace-pre-wrap">{text}</span>}>
    <RenderMarkdown text={text} inline={inline} onOpenUrl={onOpenUrl}/>
  </Suspense>;
});

export const USER_SKILL_MARKER = "\uE000";
export const USER_MENTION_MARKER = "\uE001";

function mentionIcon(mention: ComposerMention): "folder" | "file" | "bullseye" | "list-check" | "puzzle-piece" {
  if (mention.kind === "folder") return "folder";
  if (mention.kind === "file") return "file";
  if (mention.kind === "goal") return "bullseye";
  if (mention.kind === "plugin") return "puzzle-piece";
  return "list-check";
}

function mentionLabel(mention: ComposerMention): string {
  if (mention.kind === "goal") return "目标";
  if (mention.kind === "plugin") return mention.name;
  if (mention.kind === "plan_mode") return "计划模式";
  return mention.relPath || mention.name;
}

function mentionTitle(mention: ComposerMention): string | undefined {
  if (mention.kind === "goal") return mention.text;
  if (mention.kind === "plugin") return mention.id;
  if (mention.kind === "plan_mode") return "开启计划模式";
  return mention.path;
}

function renderSkillChip(skill: ComposerSkillSelection, key: string) {
  return (
    <HoverInfo key={key} content={`${skill.name} (${skill.id})`}><span
      className="mx-0.5 inline-flex max-w-[220px] translate-y-[2px] items-center rounded-md border border-primary/20 bg-primary/10 px-1.5 py-0.5 text-[13px] font-medium leading-none text-primary"

    >
      <FontAwesomeIcon icon={["fas", "cube"]} className="mr-1 text-[11px]" />
      <span className="truncate">{skill.name || skill.id}</span>
    </span></HoverInfo>
  );
}

function renderMentionChip(mention: ComposerMention, key: string) {
  if (mention.kind === "goal" || mention.kind === "plan_mode") return null;
  return (
    <HoverInfo key={key} content={mentionTitle(mention)}><span
      className="mx-0.5 inline-flex max-w-[260px] translate-y-[2px] items-center rounded-md border border-gray-300 bg-gray-50 px-1.5 py-0.5 text-[13px] font-medium leading-none text-text-base"

    >
      <FontAwesomeIcon icon={["fas", mentionIcon(mention)]} className="mr-1 text-[11px] text-text-secondary" />
      <span className="truncate">{mentionLabel(mention)}</span>
    </span></HoverInfo>
  );
}

export function UserInlineContent({
  onOpenUrl,
  content,
  skills,
  mentions,
}: {
  content: string;
  onOpenUrl?: (url:string)=>void;
  skills: ComposerSkillSelection[];
  mentions: ComposerMention[];
}) {
  const markerRegex = /[\uE000\uE001]/g;
  const hasMarkers = markerRegex.test(content);
  markerRegex.lastIndex = 0;
  if (!hasMarkers) {
    return (
      <>
        {skills.map((skill) => renderSkillChip(skill, `skill-prefix-${skill.id}`))}
        {mentions.map((mention, index) => renderMentionChip(mention, `mention-prefix-${index}`))}
        <UserMarkdown text={content} onOpenUrl={onOpenUrl}/>
      </>
    );
  }

  const nodes: ReactNode[] = [];
  let offset = 0;
  let skillIndex = 0;
  let mentionIndex = 0;
  let index = 0;
  let match: RegExpExecArray | null;
  while ((match = markerRegex.exec(content)) !== null) {
    const text = content.slice(offset, match.index);
    if (text) nodes.push(<UserMarkdown inline key={`text-${index}`} text={text} onOpenUrl={onOpenUrl}/>);
    if (match[0] === USER_SKILL_MARKER) {
      const skill = skills[skillIndex];
      if (skill) nodes.push(renderSkillChip(skill, `skill-${index}`));
      skillIndex += 1;
    } else if (match[0] === USER_MENTION_MARKER) {
      const mention = mentions[mentionIndex];
      if (mention) nodes.push(renderMentionChip(mention, `mention-${index}`));
      mentionIndex += 1;
    }
    offset = match.index + 1;
    index += 1;
  }
  const tail = content.slice(offset);
  if (tail) nodes.push(<UserMarkdown inline key="text-tail" text={tail} onOpenUrl={onOpenUrl}/>);
  return <>{nodes}</>;
}
