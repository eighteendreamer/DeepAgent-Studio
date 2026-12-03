type Invoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;

// Explicit, side-effect-free local reads only. No probes, downloads, permission
// decisions, terminal I/O, model calls or writes can share an execution.
const READS = new Set([
  "get_settings", "get_personalization", "get_browser_settings", "get_web_search_settings",
  "harness_providers_list", "harness_models_list", "harness_active_models", "harness_model_selection",
  "list_sessions", "list_projects", "get_active_project", "list_plugins", "list_mcp_servers",
  "get_sidebar_preferences",
  "list_archived_conversations", "get_usage_statistics", "get_session_usage_totals",
]);

/** Share in-flight reads, never retain settled responses. A mutation fences
 * reads on both sides, including requests issued while the write was pending.
 * This reduces duplicate IPC/DB work without a second settings/data cache.
 */
export function createQueryDispatcher(transport: Invoke): Invoke {
  const pending = new Map<string, Promise<unknown>>();
  return function dispatch<T>(command: string, args?: Record<string, unknown>): Promise<T> {
    if (!READS.has(command)) {
      pending.clear();
      return transport<T>(command, args).finally(() => pending.clear());
    }
    // Whitelisted queries have only scalar arguments; order-independent keys
    // keep callers of the same query together without retaining credentials.
    const key = command + JSON.stringify(args ?? {}, Object.keys(args ?? {}).sort());
    const existing = pending.get(key);
    if (existing) return existing as Promise<T>;
    if (pending.size >= 128) pending.clear();
    const request = transport<T>(command, args).finally(() => {
      if (pending.get(key) === request) pending.delete(key);
    });
    pending.set(key, request);
    return request;
  };
}

// One boundary for the legacy API and the harness registry. Lazy import keeps
// browser-only previews independent of native IPC until a call is requested.
export const invoke = createQueryDispatcher(async <T>(command: string, args?: Record<string, unknown>) => {
  const core = await import("@tauri-apps/api/core");
  return core.invoke<T>(command, args);
});
