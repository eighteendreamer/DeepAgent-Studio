type Invoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;

// Explicit, side-effect-free local reads only. No probes, downloads, permission
// decisions, terminal I/O, model calls or writes can share an execution.
const READS = new Set([
  // Browser policy events can arrive while an older IPC read is still pending.
  // get_browser_settings must never share an earlier revision across events.
  "get_settings", "get_personalization", "get_web_search_settings",
  "harness_providers_list", "harness_models_list", "harness_active_models", "harness_model_selection",
  "list_sessions", "list_projects", "get_active_project", "list_plugins", "list_mcp_servers",
  "get_sidebar_preferences",
  "list_archived_conversations", "get_usage_statistics", "get_session_usage_totals",
  "get_permission_rules", "get_permission_preset_visibility", "get_tool_search_mode",
  "get_tool_search_threshold", "get_skill_catalog_enabled", "get_skill_catalog_char_budget",
  "get_skill_install_ai_review_enabled", "get_skill_install_ai_review_model", "get_hooks_json",
  "get_plan_review", "get_session_goal", "ssh_list_connections", "desktop_notification_settings",
]);
// Runtime state is never a settled settings snapshot. Model/approval decisions
// continue to read authoritative state, even within one navigation interval.
const VOLATILE_READS = new Set(["get_plan_review", "get_session_goal", "list_sessions", "get_session_usage_totals"]);

// Local design: bounded, short-lived snapshots of explicitly safe local reads.
// Mutations fence before AND after execution; late reads cannot revive old data.
// Terminal/event I/O does not invalidate unrelated settings on every keystroke.
const MUTATION = /^(?:set_(?!window_)|save_|clear_|update_|remove_|delete_|create_|rename_|archive_|unarchive_|rewind_|fork_|add_project|install_|uninstall_|enable_|disable_|apply_|reset_|plugin_|reload_plugins$|runtime_(?:install|uninstall)|harness_(?:model|provider|models)_(?:save|delete|remove|set|connect|fetch|select)|ssh_(?:create|update|remove|connect|disconnect|import)|desktop_notification_save)/;
export function createQueryDispatcher(transport: Invoke, options: { cacheTtlMs?: number; now?: () => number } = {}): Invoke & { invalidate: () => void } {
  const pending = new Map<string, Promise<unknown>>();
  const snapshots = new Map<string, { value: unknown; expires: number }>();
  const now = options.now ?? Date.now;
  const ttl = options.cacheTtlMs ?? 30_000;
  let revision = 0;
  const invalidate = () => { revision++; pending.clear(); snapshots.clear(); };
  function dispatch<T>(command: string, args?: Record<string, unknown>): Promise<T> {
    if (!READS.has(command)) {
      if (!MUTATION.test(command)) return transport<T>(command, args);
      invalidate();
      return transport<T>(command, args).finally(invalidate);
    }
    // Whitelisted queries have only scalar arguments; order-independent keys
    // keep callers of the same query together without retaining credentials.
    const key = command + JSON.stringify(args ?? {}, Object.keys(args ?? {}).sort());
    const cached = snapshots.get(key);
    if (cached && cached.expires > now()) return Promise.resolve(cached.value as T);
    snapshots.delete(key);
    const existing = pending.get(key);
    if (existing) return existing as Promise<T>;
    if (pending.size >= 128) pending.clear();
    const started = revision;
    const request = transport<T>(command, args).then(value => {
      if (started === revision && ttl > 0 && !VOLATILE_READS.has(command)) {
        if (snapshots.size >= 128) snapshots.delete(snapshots.keys().next().value!);
        snapshots.set(key, { value, expires: now() + ttl });
      }
      return value;
    }).finally(() => {
      if (pending.get(key) === request) pending.delete(key);
    });
    pending.set(key, request);
    return request;
  }
  return Object.assign(dispatch, { invalidate });
}

// One boundary for the legacy API and the harness registry. Lazy import keeps
// browser-only previews independent of native IPC until a call is requested.
export const invoke = createQueryDispatcher(async <T>(command: string, args?: Record<string, unknown>) => {
  const core = await import("@tauri-apps/api/core");
  return core.invoke<T>(command, args);
});

if (typeof window !== "undefined" && window.addEventListener) {
  for (const event of ["focus", "deepagent:settings-changed", "workspace-browser://settings-changed"]) {
    window.addEventListener(event, invoke.invalidate);
  }
}
