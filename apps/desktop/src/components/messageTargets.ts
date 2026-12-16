export type MessageTarget = { kind: "web"; url: string } | { kind: "file"; path: string; line?: number };

export function isLocalHost(hostname: string): boolean {
  const host = hostname.toLowerCase().replace(/\.$/, "");
  return host === "localhost" || host.endsWith(".localhost") || host === "[::1]"
    || /^127(?:\.\d{1,3}){3}$/.test(host) || /^\[::ffff:7f[0-9a-f]{2}:[0-9a-f]{1,4}\]$/.test(host);
}

/** Only for user-initiated links. Native tool navigation stays in the workspace. */
export function browserLinkTarget(input: string, appOrigin: string, settings: import("../api").WorkspaceBrowserSettings) {
  const url = new URL(input);
  const host = url.hostname.replace(/\.$/, "");
  if (!["http:", "https:"].includes(url.protocol) || url.username || url.password ||
    url.origin === appOrigin || ["asset.localhost", "ipc.localhost", "tauri.localhost"].includes(host)) return "invalid";
  const target = isLocalHost(host) ? settings.policy?.local_links : settings.policy?.web_links;
  if (target === "system") return "system";
  return settings.enabled ? "builtin" : "confirm";
}

const FILE_EXTENSION = /\.(?:html?|svg|md|markdown|txt|json|ya?ml|toml|xml|csv|tsv|pdf|docx?|xlsx?|pptx?|png|jpe?g|gif|webp|rs|[cm]?js|jsx|tsx?|css|scss|vue|svelte|py|java|kt|go|sql|sh|ps1|c|cpp|h)$/i;
// Markdown encodes Windows separators as %5C before the URL transform runs.
const ABSOLUTE_PATH = /^(?:[a-z]:(?:[\\/]|%5c)|\/|\\\\|%5c%5c)/i;
const LOCATION = /(?::(\d+)(?::\d+)?|#L(\d+)(?:-L?\d+)?)$/i;

export function fileReferencePath(value: string): string {
  return value.replace(LOCATION, "");
}

/** Deliberately recognizes paths, not arbitrary inline code or URI schemes. */
export function isFileReference(input: string): boolean {
  if (!input || input.startsWith("//") || /[\u0000-\u001f<>]/.test(input)) return false;
  if (/^file:\/\//i.test(input)) return true;
  const path = fileReferencePath(input);
  if (ABSOLUTE_PATH.test(path)) return true;
  return !/^[a-z][a-z\d+.-]*:/i.test(path) && FILE_EXTENSION.test(path);
}

function normalizePath(input: string): string {
  const path = input.replace(/\\/g, "/");
  const prefix = path.startsWith("//") ? "//" : path.startsWith("/") ? "/" : "";
  const parts: string[] = [];
  for (const part of path.slice(prefix.length).split("/")) {
    if (!part || part === ".") continue;
    if (part === "..") {
      if (parts.length && !/^[a-z]:$/i.test(parts[parts.length - 1])) parts.pop();
    } else parts.push(part);
  }
  return prefix + parts.join("/");
}

/** No filesystem work happens here; preview reads only after an explicit click. */
export function resolveMessageTarget(input: string, projectPath?: string | null): MessageTarget | null {
  const trimmed = input.trim();
  const value = trimmed.startsWith("//") ? `https:${trimmed}` : trimmed;
  if (/^https?:\/\//i.test(value)) {
    try {
      const url = new URL(value);
      return url.username || url.password ? null : { kind: "web", url: url.href };
    } catch { return null; }
  }
  if (!isFileReference(value)) return null;
  const location = LOCATION.exec(value);
  const line = Number(location?.[1] ?? location?.[2]);
  let path = location ? value.slice(0, location.index) : value;
  if (/^file:\/\//i.test(path)) {
    try {
      const url = new URL(path);
      path = decodeURIComponent(url.pathname);
      if (url.hostname) path = `//${url.hostname}${path}`;
      else path = path.replace(/^\/([a-z]:\/)/i, "$1");
    } catch { return null; }
  } else {
    try { path = decodeURIComponent(path); } catch { /* Literal percent in a filename. */ }
  }
  if (/[\u0000-\u001f<>]/.test(path)) return null;
  if (!ABSOLUTE_PATH.test(path)) {
    if (!projectPath || !ABSOLUTE_PATH.test(projectPath)) return null;
    path = `${projectPath}/${path}`;
  }
  return { kind: "file", path: normalizePath(path), ...(Number.isSafeInteger(line) && line > 0 ? { line } : {}) };
}
