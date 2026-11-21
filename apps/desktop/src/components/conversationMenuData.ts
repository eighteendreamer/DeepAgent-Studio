import type { ChatMessage, ToolCall } from "../types";
import { conversationTools } from "./composerActivityData";

export type OutputItem =
  | { kind: "url"; label: string }
  | { kind: "file"; label: string; action: "write" | "edit" }
  | { kind: "image"; label: string; source: "tool" | "url" };

type ChangeCounts = { additions: number; deletions: number };
type FileResult = { path?: string; counts?: ChangeCounts };

const IMAGE_EXT_PATTERN = /\.(png|jpe?g|gif|webp|svg|bmp|ico|tiff?|avif)(?:[?#]|$)/i;
const URL_PATTERN = /\b(?:https?:\/\/)?(?:localhost|127\.0\.0\.1)(?::\d+)?(?:\/[^\s<>"'`)]*)?|\bhttps?:\/\/[^\s<>"'`)]+/gi;
const MAX_OUTPUT_ITEMS = 15;
const FILE_TOOLS = new Set(["write_file", "edit_file", "multi_edit"]);
// Transcript updates replace changed messages and tool calls. Cache only by
// object identity so replayed or replaced calls are never confused by call ID.
const fileResults = new WeakMap<ToolCall, FileResult>();
const toolUrls = new WeakMap<ToolCall, string[]>();
const messageUrls = new WeakMap<ChatMessage, string[]>();

function countLines(value: unknown): number {
  if (typeof value !== "string" || !value) return 0;
  let lines = 1;
  for (let i = 0; i < value.length - 1; i++) {
    if (value.charCodeAt(i) === 10) lines++;
  }
  return lines;
}

function getFileResult(tool: ToolCall): FileResult | undefined {
  if (tool.status !== "ok" || !tool.args || !FILE_TOOLS.has(tool.name)) return;
  const cached = fileResults.get(tool);
  if (cached) return cached;
  let args: unknown;
  try { args = JSON.parse(tool.args); } catch { /* Unparseable historical arguments. */ }
  const result: FileResult = {};
  if (args && typeof args === "object") {
    const data = args as Record<string, unknown>;
    if (typeof data.path === "string" && data.path) result.path = data.path;
    const counts = { additions: 0, deletions: 0 };
    if (tool.name === "write_file") {
      // The tool arguments don't include the overwritten file's prior contents.
      counts.additions = countLines(data.content);
    } else {
      const edits: unknown[] = tool.name === "edit_file" ? [data] : Array.isArray(data.edits) ? data.edits : [];
      for (const edit of edits) {
        if (!edit || typeof edit !== "object") continue;
        const values = edit as Record<string, unknown>;
        counts.additions += countLines(values.new);
        counts.deletions += countLines(values.old);
      }
    }
    result.counts = counts;
  }
  fileResults.set(tool, result);
  return result;
}

function appendUrls(text: string | undefined, urls: string[]) {
  if (!text) return;
  for (const match of text.matchAll(URL_PATTERN)) {
    const url = match[0].replace(/[),.;\]}"']+$/, "");
    if (url) urls.push(url);
  }
}

function appendToolUrls(tool: ToolCall, urls: string[]) {
  let cached = toolUrls.get(tool);
  if (!cached) {
    cached = [];
    appendUrls(tool.detail, cached);
    appendUrls(tool.args, cached);
    toolUrls.set(tool, cached);
  }
  for (const url of cached) urls.push(url);
}

function getMessageUrls(message: ChatMessage): string[] {
  const cached = messageUrls.get(message);
  if (cached) return cached;
  const urls: string[] = [];
  appendUrls(message.content, urls);
  for (const part of message.parts ?? []) {
    if (part.kind === "text" || part.kind === "reasoning") appendUrls(part.text, urls);
    if (part.kind === "tool") appendToolUrls(part.tool, urls);
  }
  for (const tool of message.tools ?? []) appendToolUrls(tool, urls);
  messageUrls.set(message, urls);
  return urls;
}

export function collectConversationMenuData(messages: ChatMessage[], includeChanges: boolean) {
  const chatChanges = { additions: 0, deletions: 0 };
  const outputItems: OutputItem[] = [];
  const seen = new Set<string>();
  const add = (item: OutputItem) => {
    const key = `${item.kind}:${item.label}`;
    if (outputItems.length >= MAX_OUTPUT_ITEMS || seen.has(key)) return;
    seen.add(key);
    outputItems.push(item);
  };

  // Files take precedence over automatically extracted references.
  for (const tool of conversationTools(messages)) {
    const file = getFileResult(tool);
    if (!file) continue;
    if (includeChanges && file.counts) {
      chatChanges.additions += file.counts.additions;
      chatChanges.deletions += file.counts.deletions;
    }
    if (file.path) add(IMAGE_EXT_PATTERN.test(file.path)
      ? { kind: "image", label: file.path, source: "tool" }
      : { kind: "file", label: file.path, action: tool.name === "write_file" ? "write" : "edit" });
  }
  for (const message of messages) {
    if (outputItems.length >= MAX_OUTPUT_ITEMS) break;
    for (const url of getMessageUrls(message)) {
      add(IMAGE_EXT_PATTERN.test(url) ? { kind: "image", label: url, source: "url" } : { kind: "url", label: url });
      if (outputItems.length >= MAX_OUTPUT_ITEMS) break;
    }
  }
  return { chatChanges, outputItems };
}
