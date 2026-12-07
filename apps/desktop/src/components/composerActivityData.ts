import type { ChatMessage, SessionDetail, ToolCall } from "../types";
import type { ComposerTodo } from "./ComposerActivityBar";
import { editedFilesFromTools } from "./chat-timeline/editedFiles";

/** Existing chats use their persisted path; names and stale details cannot identify a repository. */
export function resolveChatRepositoryPath(
  sessionId: string | null,
  detail: SessionDetail | null,
  selectedProjectPath: string | null,
): string | null {
  if (!sessionId) return selectedProjectPath;
  if (detail?.summary.id !== sessionId) return null;
  return detail.project_path?.trim() ? detail.project_path : null;
}

const messageTools = new WeakMap<ChatMessage, ToolCall[]>();

/** Ordered parts are authoritative; legacy tools only fill missing call IDs. */
function toolsForMessage(message: ChatMessage): ToolCall[] {
  const cached = messageTools.get(message);
  if (cached) return cached;
  const ordered = (message.parts ?? []).flatMap(part => part.kind === "tool" ? [part.tool] : []);
  const ids = new Set(ordered.map(tool => tool.call_id));
  const tools = [...(message.tools ?? []).filter(tool => !ids.has(tool.call_id)), ...ordered];
  messageTools.set(message, tools);
  return tools;
}

export function conversationTools(messages: ChatMessage[]): ToolCall[] {
  return messages.flatMap(toolsForMessage);
}

function parseSnapshot(value: unknown, callId: string): ComposerTodo[] | null {
  if (typeof value !== "object" || value === null) return null;
  const todos = (value as { todos?: unknown }).todos;
  if (!Array.isArray(todos)) return null;
  const items: ComposerTodo[] = [];
  for (const [index, raw] of todos.entries()) {
    if (!raw || typeof raw.content !== "string" || !raw.content.trim()) return null;
    const status = raw.status === "pending" ? "pending"
      : ["in_progress", "in-progress", "inprogress"].includes(raw.status) ? "in_progress"
      : ["completed", "complete", "done"].includes(raw.status) ? "completed" : null;
    if (!status) return null;
    items.push({
      id: `${callId}:${index}`,
      text: status === "in_progress" && typeof raw.active_form === "string" && raw.active_form.trim()
        ? raw.active_form.trim() : raw.content.trim(),
      status,
    });
  }
  return items;
}

type MessageActivity = { todos: ComposerTodo[] | null; completed: string };
const messageActivities = new WeakMap<ChatMessage, MessageActivity>();
const completedTools = new WeakMap<ToolCall, { key: string; todos: ComposerTodo[] | null }>();

function completedTool(tool: ToolCall) {
  const cached = completedTools.get(tool);
  if (cached) return cached;
  let todos: ComposerTodo[] | null = null;
  if (tool.status === "ok" && (tool.name === "todo_write" || tool.name === "task_list")) {
    todos = parseSnapshot(tool.output, tool.call_id);
    // Older recordings kept arguments but not the successful output.
    if (todos === null && tool.output == null && tool.name === "todo_write" && tool.args) {
      try { todos = parseSnapshot(JSON.parse(tool.args), tool.call_id); } catch { /* malformed legacy recording */ }
    }
  }
  const completed = { key: JSON.stringify([tool.call_id, tool.status]), todos };
  completedTools.set(tool, completed);
  return completed;
}

function activityForMessage(message: ChatMessage): MessageActivity {
  const cached = messageActivities.get(message);
  if (cached) return cached;
  const keys: string[] = [];
  let todos: ComposerTodo[] | null = null;
  for (const tool of toolsForMessage(message)) {
    if (tool.status === "running") continue;
    const complete = completedTool(tool);
    keys.push(complete.key);
    if (complete.todos !== null) todos = complete.todos;
  }
  const activity = { completed: keys.join(","), todos };
  messageActivities.set(message, activity);
  return activity;
}

export function collectComposerActivity(messages: ChatMessage[]) {
  let todos: ComposerTodo[] = [];
  let tools: ToolCall[] = [];
  let terminalFiles: ChatMessage["editedFiles"];
  const completed: string[] = [];
  for (const message of messages) {
    if (message.role === "user") { todos = []; tools = []; terminalFiles = undefined; }
    tools.push(...toolsForMessage(message));
    if (message.editedFiles?.length) terminalFiles = message.editedFiles;
    const activity = activityForMessage(message);
    if (activity.completed) completed.push(activity.completed);
    if (activity.todos !== null) todos = activity.todos;
  }
  return { todos, completionKey: `[${completed.join(",")}]`, editedFiles: terminalFiles ?? editedFilesFromTools(tools) };
}
