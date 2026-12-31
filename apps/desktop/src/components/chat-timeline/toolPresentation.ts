import type { ToolCall } from "../../types";
import stripAnsi from "strip-ansi";
import i18n from "../../i18n";

// Historical PTY results contain terminal protocol, not ordinary text. New
// shared-terminal results are projected server-side; this also covers replay.
const terminalText = (value: string): string => stripAnsi(value).replace(/\r\n?/g, "\n")
  .replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f]/g, "");

type RecordValue = Record<string, unknown>;
export type FileChange = { before: string; after: string; startLine?: number; scope: string };
export type ToolPresentation = {
  kind: string;
  label: string;
  target: string;
  description: string;
  raw: string;
  matches: string[];
  skillBody?: string;
  entries?: { name: string; directory: boolean }[];
  read?: { text: string; startLine: number; truncated: boolean };
  command?: { command: string; stdout: string; stderr: string; exitCode?: number };
  /** Structured process tools expose only their final stdout/stderr in the detail view. */
  finalOnly?: boolean;
  changes: FileChange[];
};

function record(value: unknown): RecordValue {
  if (typeof value === "string") {
    try { return record(JSON.parse(value)); } catch { return {}; }
  }
  return value && typeof value === "object" && !Array.isArray(value) ? value as RecordValue : {};
}
const string = (value: unknown): string => typeof value === "string" ? value : "";
const number = (value: unknown): number | undefined =>
  typeof value === "number" && Number.isFinite(value) ? value : undefined;
const compact = (value: string) => value.replace(/\s+/g, " ").trim().slice(0, 180);
function rawText(value: unknown): string {
  if (value == null) return "";
  if (typeof value === "string") {
    try { return JSON.stringify(JSON.parse(value), null, 2); } catch { return value; }
  }
  return JSON.stringify(value, null, 2);
}

/** One presentation projection for both section titles and individual tools.
 * Raw tool output remains available, but never becomes a navigation title. */
export function presentTool(tool: ToolCall, details = true): ToolPresentation {
  // Large serialized records can contain complete files or terminal logs.
  const headerRecord = (value: unknown) =>
    !details && typeof value === "string" && value.length > 4096 ? {} : record(value);
  const args = headerRecord(tool.args);
  const data = headerRecord(tool.output ?? tool.detail);
  const meta = record(tool.meta);
  const name = tool.name.toLowerCase();
  const processProgram = string(data.program) || string(data.executable) || string(args.program) || string(args.executable);
  const processArgs = Array.isArray(data.args) ? data.args.filter((value): value is string => typeof value === "string")
    : Array.isArray(args.args) ? args.args.filter((value): value is string => typeof value === "string") : [];
  const processCommand = processProgram ? [processProgram, ...processArgs].join(" ") : "";
  const command = string(data.command) || string(args.command) || string(args.cmd) || string(args.script) || string(meta.command) || processCommand;
  const structuredProcessResult = tool.toolKind === "command_execution" &&
    (data.stdout != null || data.stderr != null || data.exit_code != null || data.program != null || data.executable != null);
  // Old records classify these as command_execution. Their schemas describe
  // operations, not a shell command; never hide their structured result in an
  // empty terminal specialization.
  const remote = ["remote_require", "remote_install", "remote_probe"].includes(name);
  const target = name === "screen_capture" ? string(data.window_title) || string(args.window_title) : "";
  const path = target || tool.filePath || string(data.path) || string(args.path) || string(args.file_path) || string(meta.path);
  const kind = remote ? "remote" : name === "skill" ? "skill" : name === "list_dir" || name === "glob" ? "directory"
    : name === "read_file" ? "read" : tool.toolKind === "file_change" || ["write_file", "edit_file", "multi_edit", "apply_patch"].includes(name) ? "change"
    : ["bash", "shell"].includes(name) || structuredProcessResult || (tool.toolKind === "command_execution" && command.trim()) ? "command"
    : tool.toolKind === "command_execution" ? "tool"
    : tool.toolKind || "tool";
  const labels: Record<string, string> = {
    skill: i18n.t("chatTimeline.toolLabels.skill"), directory: i18n.t("chatTimeline.toolLabels.directory"), read: i18n.t("chatTimeline.toolLabels.read"), change: i18n.t("chatTimeline.toolLabels.change"),
    command: i18n.t("chatTimeline.toolLabels.command"), search: i18n.t("chatTimeline.toolLabels.search"), git: i18n.t("chatTimeline.toolLabels.git"), planning: i18n.t("chatTimeline.toolLabels.planning"), agent: i18n.t("chatTimeline.toolLabels.agent"),
  };
  const result: ToolPresentation = {
    kind, label: name === "write_file" ? i18n.t("chatTimeline.toolLabels.writeFile") : labels[kind] || tool.name, target: compact(path), description: "",
    raw: details ? rawText(tool.output ?? tool.detail ?? args) : "", changes: [],
    matches: details && Array.isArray(data.matches) ? data.matches.filter((v): v is string => typeof v === "string") : [],
    finalOnly: structuredProcessResult,
  };
  if (remote) {
    const requested = [args.commands, args.packages, args.archives].flatMap(value =>
      Array.isArray(value) ? value.filter((item): item is string => typeof item === "string") : []);
    if (Array.isArray(args.runtimes)) for (const runtime of args.runtimes.map(record)) {
      if (string(runtime.name)) requested.push(string(runtime.name) + (string(runtime.version) ? "@" + string(runtime.version) : ""));
    }
    result.target = compact([...new Set(requested)].join(" · "));
    result.description = i18n.t("chatTimeline.remoteSsh") + " · " + ({ remote_require: i18n.t("chatTimeline.remoteActions.require"), remote_install: i18n.t("chatTimeline.remoteActions.install"), remote_probe: i18n.t("chatTimeline.remoteActions.probe") }[name]);
  } else if (name === "workspace_browser") {
    const browserLabels: Record<string, string> = {
      navigate: i18n.t("chatTimeline.browserActions.navigate"), snapshot: i18n.t("chatTimeline.browserActions.snapshot"), click: i18n.t("chatTimeline.browserActions.click"), fill: i18n.t("chatTimeline.browserActions.fill"),
      scroll: i18n.t("chatTimeline.browserActions.scroll"), screenshot: i18n.t("chatTimeline.browserActions.screenshot"),
      webmcp_list_tools: i18n.t("chatTimeline.browserActions.listTools"), webmcp_call_tool: i18n.t("chatTimeline.browserActions.callTool"),
    };
    result.label = browserLabels[string(args.action)] ?? i18n.t("chatTimeline.browserActions.browser");
    result.target = compact(string(args.url) || string(args.target) ||
      (string(args.action).startsWith("webmcp_") ? [string(data.origin), string(data.name)].filter(Boolean).join(" · ") : ""));
  } else if (kind === "skill") {
    result.target = compact(string(data.name) || string(data.id) || string(args.name) || string(args.skill));
    if (details) result.skillBody = string(data.body) || undefined;
  } else if (details && name === "list_dir" && Array.isArray(data.entries)) {
    result.entries = data.entries.map(record).filter(entry => typeof entry.name === "string")
      .map(entry => ({ name: string(entry.name), directory: entry.dir === true }));
  } else if (kind === "read") {
    if (data.unchanged_stub === true) result.description = i18n.t("chatTimeline.readUnchanged");
    else if (!details) {
      const start = Math.max(1, number(data.offset) ?? number(args.offset) ?? 1);
      let count = number(data.returned_lines);
      // Older results carry only an offset. Bound line counting to small previews.
      if (!count && data.offset != null && typeof data.content === "string" && data.content.length <= 4096) {
        count = data.content.split("\n").length;
      }
      if (count && count > 0) result.description = i18n.t("chatTimeline.lineRange", { start, end: start + count - 1, partial: data.truncated ? i18n.t("chatTimeline.partialContent") : "" });
    } else if (typeof data.content === "string") {
      const startLine = Math.max(1, number(data.offset) ?? number(args.offset) ?? 1);
      const lines = data.content.split("\n");
      // read_file uses cat -n prefixes. Only remove them when every number
      // matches the actual returned range, preserving tabs inside the source.
      const numbered = lines.every((line, i) => Number(/^\s*(\d+)\t/.exec(line)?.[1]) === startLine + i);
      result.read = { text: numbered ? lines.map(line => line.replace(/^\s*\d+\t/, "")).join("\n") : data.content,
        startLine, truncated: data.truncated === true };
      result.description = i18n.t("chatTimeline.lineRange", { start: startLine, end: startLine + Math.max(0, lines.length - 1), partial: data.truncated ? i18n.t("chatTimeline.partialContent") : "" });
    }
  } else if (kind === "command") {
    result.target = compact(command);
    if (details && command.trim()) result.command = { command, stdout: terminalText(string(data.stdout)), stderr: terminalText(string(data.stderr) || string(data.error)), exitCode: number(data.exit_code) };
    if (result.command && !result.command.stdout && !result.command.stderr && !Object.keys(data).length && tool.output != null) {
      result.command.stdout = terminalText(rawText(tool.output));
    }
  } else if (details && kind === "change" && tool.status === "ok") {
    const preview = record(record(meta.client_metadata).file_change);
    if (preview.version === 1 && typeof preview.before === "string" && typeof preview.after === "string") {
      result.changes = [{ before: preview.before, after: preview.after, startLine: number(preview.start_line), scope: i18n.t("chatTimeline.changeScopes.current") }];
    } else if (preview.omitted === true) {
      result.description = i18n.t("chatTimeline.changeDescriptions.tooLarge");
    } else {
      const edits = name === "multi_edit" && Array.isArray(args.edits) ? args.edits.map(record) : [args];
      result.changes = edits.flatMap(edit => typeof edit.old === "string" && typeof edit.new === "string"
        ? [{ before: edit.old, after: edit.new, scope: i18n.t("chatTimeline.changeScopes.replacement") }] : []);
      result.description = result.changes.length ? i18n.t("chatTimeline.changeDescriptions.history") : i18n.t("chatTimeline.changeDescriptions.noBefore");
    }
  }
  if (!result.target) result.target = compact(string(args.pattern) || string(args.query) || string(args.url));
  if (result.matches.length) result.description = i18n.t("chatTimeline.matchCount", { count: result.matches.length });
  return result;
}

/** Protect the existing quadratic diff service, including old unbounded args. */
export function canPreviewChange(change: FileChange): boolean {
  return change.before.length + change.after.length <= 128 * 1024 &&
    change.before.split("\n").length <= 1200 && change.after.split("\n").length <= 1200;
}
