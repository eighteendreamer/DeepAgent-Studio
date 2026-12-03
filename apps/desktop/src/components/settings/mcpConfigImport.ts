import type { McpServer } from "../../types";

/** Only editable configuration fields cross between form and JSON modes. */
export function serializeMcpConfigDraft(server: McpServer): string {
  return JSON.stringify({
    name: server.name, type: server.transport, enabled: server.enabled,
    ...(server.transport === "stdio" ? { command: server.command, args: server.args } : { url: server.url }),
    env: server.env, headers: server.headers,
    ...(server.cwd != null ? { cwd: server.cwd } : {}),
    ...(server.response_limit_bytes != null ? { response_limit_bytes: server.response_limit_bytes } : {}),
  }, null, 2);
}

export type McpImportError = "invalidJson" | "invalidShape" | "invalidField" | "unsupportedTransport";

export class McpConfigImportError extends Error {
  constructor(public readonly reason: McpImportError) {
    super(reason);
  }
}

function object(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

const fields = new Set([
  "name", "type", "transport", "enabled", "command", "args", "env", "cwd", "url", "headers",
  "response_limit_bytes",
]);

function connection(value: unknown, name: string): McpServer {
  if (!object(value)) throw new McpConfigImportError("invalidShape");
  if (Object.keys(value).some(key => !fields.has(key))) {
    throw new McpConfigImportError("invalidField");
  }
  for (const key of ["name", "command", "cwd", "url"] as const) {
    if (value[key] != null && typeof value[key] !== "string") {
      throw new McpConfigImportError("invalidField");
    }
  }
  if (value.enabled !== undefined && typeof value.enabled !== "boolean") {
    throw new McpConfigImportError("invalidField");
  }
  if (value.type !== undefined && value.transport !== undefined && value.type !== value.transport) {
    throw new McpConfigImportError("invalidField");
  }
  const transport = value.type ?? value.transport ?? (value.command ? "stdio" : "http");
  if (transport !== "stdio" && transport !== "http" && transport !== "sse") {
    throw new McpConfigImportError("unsupportedTransport");
  }
  if (transport === "stdio" ? !value.command : !value.url) {
    throw new McpConfigImportError("invalidField");
  }
  if (value.args !== undefined && (!Array.isArray(value.args) || value.args.some(arg => typeof arg !== "string"))) {
    throw new McpConfigImportError("invalidField");
  }
  const stringMap = (key: "env" | "headers"): Record<string, string> => {
    if (value[key] === undefined) return {};
    if (!object(value[key]) || Object.values(value[key]).some(item => typeof item !== "string")) {
      throw new McpConfigImportError("invalidField");
    }
    return Object.fromEntries(Object.entries(value[key])) as Record<string, string>;
  };
  const budget = value.response_limit_bytes;
  if (budget != null && (!Number.isSafeInteger(budget) || (budget as number) < 1 || (budget as number) > 64 * 1024 * 1024)) {
    throw new McpConfigImportError("invalidField");
  }
  return {
    name: name.trim(),
    transport,
    enabled: value.enabled !== false,
    command: (value.command as string | null | undefined) ?? null,
    args: (value.args as string[] | undefined) ?? [],
    env: stringMap("env"),
    cwd: (value.cwd as string | null | undefined) ?? null,
    url: (value.url as string | null | undefined) ?? null,
    headers: stringMap("headers"),
    ...(budget != null ? { response_limit_bytes: budget as number } : {}),
    source: "user",
    read_only: false,
  };
}

/** Project pasted configuration onto the existing user-server DTO; no IO or saving. */
export function parseMcpConfigImport(text: string, fallbackName = ""): McpServer[] {
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    // Native parse errors can quote credentials from the pasted document.
    throw new McpConfigImportError("invalidJson");
  }
  if (!object(value)) throw new McpConfigImportError("invalidShape");
  let configs = value;
  if (Object.prototype.hasOwnProperty.call(value, "mcpServers")) {
    if (Object.keys(value).length !== 1 || !object(value.mcpServers)) {
      throw new McpConfigImportError("invalidShape");
    }
    configs = value.mcpServers;
  } else if (typeof value.command === "string" || typeof value.url === "string") {
    return [connection(value, typeof value.name === "string" ? value.name : fallbackName)];
  }
  const entries = Object.entries(configs);
  if (!entries.length || entries.some(([name]) => !name.trim())) {
    throw new McpConfigImportError("invalidShape");
  }
  const names = new Set(entries.map(([name]) => name.trim()));
  if (names.size !== entries.length) throw new McpConfigImportError("invalidShape");
  return entries.map(([name, config]) => connection(config, name));
}
