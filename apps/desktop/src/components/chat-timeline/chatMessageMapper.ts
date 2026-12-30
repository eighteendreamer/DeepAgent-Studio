import type {
  ChatMessage,
  ComposerAttachment,
  ComposerMention,
  ComposerSkillSelection,
  MessagePart,
} from "../../types";
import type { ChatBlock } from "./timelineTypes";

const USER_SKILL_MARKER = "\uE000";
const USER_MENTION_MARKER = "\uE001";
const messageBlockCache = new WeakMap<
  ChatMessage,
  { messageIndex: number; blocks: ChatBlock[] }
>();

function parseAttachmentAttrs(raw: string): Record<string, string> {
  const attrs: Record<string, string> = {};
  const attrRegex = /([a-zA-Z0-9_-]+)="([^"]*)"/g;
  let match: RegExpExecArray | null;
  while ((match = attrRegex.exec(raw)) !== null) {
    attrs[match[1]] = match[2]
      .replace(/&quot;/g, '"')
      .replace(/&lt;/g, "<")
      .replace(/&gt;/g, ">")
      .replace(/&amp;/g, "&");
  }
  return attrs;
}

function unescapeXmlText(value: string): string {
  return value
    .replace(/&quot;/g, '"')
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&amp;/g, "&");
}

function restoreDraft(text: string, positions: {offset: number; marker: string}[]) {
  if (!positions.length) return text;
  let cursor = 0, result = "";
  for (const [index, {offset, marker}] of positions.sort((a,b) => a.offset - b.offset).entries()) {
    const end = offset - index;
    if (!Number.isSafeInteger(end) || end < cursor || end > text.length) return text;
    result += text.slice(cursor, end) + marker;
    cursor = end;
  }
  return result + text.slice(cursor);
}

export function stripUserContext(content: string): string {
  const positions: {offset: number; marker: string}[] = [];
  // Consume exactly the separators added by the composer, never user whitespace.
  const text = content.replace(/^(?:<skill-context\b[^>]*>[\s\S]*?<\/skill-context>(?:\n\n|$))*(?:<context-items>[\s\S]*?<\/context-items>(?:\n\n|$)|<context-items><context-item index="\d+" kind="plugin" [^>]+>[^<]*<\/context-item><\/context-items>)?/, prefix => {
    for (const match of prefix.matchAll(/<(skill-context|context-item)\s([^>]*)>/g)) {
      const attrs = parseAttachmentAttrs(match[2]);
      positions.push({offset: Number(attrs.offset), marker: match[1] === "skill-context" ? USER_SKILL_MARKER : USER_MENTION_MARKER});
    }
    return "";
  }).replace(/(?:^|\n\n)<attachments>[\s\S]*?<\/attachments>$/, "");
  return restoreDraft(text, positions);
}

export function stripUserMarkers(content: string): string {
  return content.replace(new RegExp(`[${USER_SKILL_MARKER}${USER_MENTION_MARKER}]`, "g"), "");
}

export function parseSkillContexts(content: string): ComposerSkillSelection[] {
  const skills: ComposerSkillSelection[] = [];
  const contextRegex = /<skill-context\b([^>]*)>/g;
  let match: RegExpExecArray | null;
  while ((match = contextRegex.exec(content)) !== null) {
    const attrs = parseAttachmentAttrs(match[1]);
    const id = attrs.id || attrs.name;
    if (id) skills.push({ id, name: attrs.name || id });
  }
  return skills;
}

export function parseMentionContexts(content: string): ComposerMention[] {
  const match = content.match(/<context-items>\s*([\s\S]*?)\s*<\/context-items>/);
  if (!match) return [];
  const mentions: ComposerMention[] = [];
  const itemRegex = /<context-item\b([^>]*)>([\s\S]*?)<\/context-item>/g;
  let item: RegExpExecArray | null;
  while ((item = itemRegex.exec(match[1])) !== null) {
    const attrs = parseAttachmentAttrs(item[1]);
    const kind = attrs.kind;
    if (kind === "plan_mode") {
      mentions.push({ kind: "plan_mode" });
      continue;
    }
    if (kind === "plugin") {
      if (attrs.id) mentions.push({ kind, id: attrs.id, name: attrs.name || attrs.id });
      continue;
    }
    if (kind === "goal") {
      const text = unescapeXmlText(item[2].trim());
      if (text) mentions.push({ kind: "goal", text });
      continue;
    }
    if (kind === "file" || kind === "folder") {
      const relPath = unescapeXmlText(attrs.path ?? "");
      const path = unescapeXmlText(attrs.absolute_path ?? relPath);
      if (!relPath && !path) continue;
      const normalized = relPath || path.replace(/\\/g, "/");
      const name = normalized.split(/[\\/]/).filter(Boolean).pop() ?? normalized;
      mentions.push({
        kind,
        path,
        relPath: normalized,
        name,
        isDir: kind === "folder",
      });
    }
  }
  return mentions;
}

export function parseAttachmentContext(content: string): ComposerAttachment[] {
  const match = content.match(/<attachments>\s*([\s\S]*?)\s*<\/attachments>/);
  if (!match) return [];
  const attachments: ComposerAttachment[] = [];
  const itemRegex = /<attachment\b([^>]*)>([\s\S]*?)<\/attachment>/g;
  let block: RegExpExecArray | null;
  while ((block = itemRegex.exec(match[1])) !== null) {
    const attrs = parseAttachmentAttrs(block[1]);
    const kind = attrs.kind === "image" || attrs.kind === "file" || attrs.kind === "text" ? attrs.kind : "file";
    attachments.push({
      id: `parsed-${attrs.index ?? attachments.length + 1}-${attrs.name ?? "attachment"}`,
      kind,
      name: attrs.name || "attachment",
      mime: attrs.mime || "",
      size: Number(attrs.size ?? 0),
      source: "picker",
      localPath: attrs.path,
      extractedText: unescapeXmlText(block[2].trim()),
      status: "ready",
    });
  }
  return attachments;
}

function mapAssistantPart(part: MessagePart, messageIndex: number, partIndex: number, message: ChatMessage): ChatBlock | null {
  const messageKey = message.id ?? `m${messageIndex}`;
  if (part.kind === "compact_boundary") {
    return {
      kind: "compaction",
      id: `${messageKey}-p${partIndex}-compaction`,
      tokensBefore: part.tokensBefore,
      tokensAfter: part.tokensAfter,
      strategy: part.strategy,
      summary: part.summary,
    };
  }
  if (part.kind === "memories") {
    return {
      kind: "memories",
      id: `${messageKey}-p${partIndex}-memories`,
      count: part.count,
      ids: part.ids ?? [],
      latencyMs: part.latencyMs ?? 0,
    };
  }
  if (part.kind === "reasoning") {
    if (!part.text.trim()) return null;
    return { kind: "reasoning", id: `${messageKey}-p${partIndex}-reasoning`, text: part.text };
  }
  if (part.kind === "tool") {
    return { kind: "tool", id: part.timelineId ? `${messageKey}-${part.timelineId}` : `tool-${part.tool.call_id || `${messageKey}-${partIndex}`}`, tool: part.tool };
  }
  if (part.kind === "tool_draft") {
    return { kind: "tool_draft", id: `${messageKey}-${part.timelineId}`, progress: part.progress };
  }
  if (!part.text.trim()) return null;
  const finalAnswer = message.turn?.finalAnswer?.trim();
  const hasLaterText = message.parts?.slice(partIndex + 1).some((candidate) =>
    candidate.kind === "text" && candidate.text.trim());
  const inferredFinal = message.turn?.phase === "settled" && message.turn.finalAnswer !== null && !hasLaterText;
  return {
    kind: "assistant",
    id: `${messageKey}-p${partIndex}-assistant`,
    text: part.text,
    phase: part.phase ?? (finalAnswer && part.text.trim() === finalAnswer || inferredFinal ? "final" : "commentary"),
    tone: part.tone ?? message.tone,
    usage: message.usage,
    runMs: message.runMs,
    source: message,
  };
}

function mapMessageToBlocks(message: ChatMessage, messageIndex: number): ChatBlock[] {
  const messageKey = message.id ?? `m${messageIndex}`;
  if (message.role === "user") {
    const text = stripUserContext(message.content);
    return [
      {
        kind: "user",
        id: `${messageKey}-user`,
        text,
        attachments: message.attachments?.length ? message.attachments : parseAttachmentContext(message.content),
        selectedSkills: message.selectedSkills?.length ? message.selectedSkills : parseSkillContexts(message.content),
        mentions: message.mentions?.length ? message.mentions : parseMentionContexts(message.content),
        source: message,
      },
    ];
  }

  if (message.parts?.length) {
    const mapped = message.parts
      .map((part, partIndex) => mapAssistantPart(part, messageIndex, partIndex, message))
      .filter((block): block is ChatBlock => block !== null);
    if (mapped.length > 0) return mapped;
  }

  const blocks: ChatBlock[] = [];
  if (message.reasoning?.trim()) {
    blocks.push({ kind: "reasoning", id: `${messageKey}-reasoning`, text: message.reasoning });
  }
  for (const tool of message.tools ?? []) {
    blocks.push({ kind: "tool", id: `tool-${tool.call_id}`, tool });
  }
  if (message.content?.trim()) {
    blocks.push({
      kind: "assistant",
      id: `${messageKey}-assistant`,
      text: message.content,
      phase: "final",
      tone: message.tone,
      usage: message.usage,
      runMs: message.runMs,
      source: message,
    });
  }
  return blocks;
}

export function chatMessagesToBlocks(messages: ChatMessage[], offset = 0): ChatBlock[] {
  const blocks: ChatBlock[] = [];
  messages.forEach((message, index) => {
    const messageIndex = offset + index;
    const cached = messageBlockCache.get(message);
    if (cached && (message.id || cached.messageIndex === messageIndex)) {
      blocks.push(...cached.blocks);
      return;
    }
    const mapped = mapMessageToBlocks(message, messageIndex);
    messageBlockCache.set(message, { messageIndex, blocks: mapped });
    blocks.push(...mapped);
  });
  return blocks;
}
