type Invoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;

// Only display queries. Runtime detection here is for the settings list;
// runtime_status, actual installs and execution never consume these snapshots.
const TTL = new Map([
  ["list_skills", 300_000], ["list_plugins", 300_000], ["harness_models_list", 300_000],
  ["runtime_list", 300_000], ["runtime_catalog", 300_000], ["runtime_roots", 300_000],
  ["kb_summaries", 60_000], ["get_usage_statistics", 30_000],
]);
const READS = new Set([
  ...TTL.keys(),
  // Browser policy events can arrive while an older IPC read is still pending.
  // get_browser_settings must never share an earlier revision across events.
  "get_settings", "get_personalization", "get_web_search_settings",
  "harness_providers_list", "harness_active_models", "harness_model_selection",
  "list_sessions", "list_projects", "get_active_project", "list_mcp_servers",
  "get_sidebar_preferences",
  "list_archived_conversations", "get_session_usage_totals",
  "get_permission_rules", "get_permission_preset_visibility", "get_tool_search_mode",
  "get_tool_search_threshold", "get_skill_catalog_enabled", "get_skill_catalog_char_budget",
  "get_skill_install_ai_review_enabled", "get_skill_install_ai_review_model", "get_hooks_json",
  "get_plan_review", "get_session_goal", "ssh_list_connections", "desktop_notification_settings",
]);
// Live session and approval state must stay authoritative.
const VOLATILE_READS = new Set(["get_plan_review", "get_session_goal", "list_sessions", "get_session_usage_totals"]);

// Local design: bounded, short-lived snapshots of explicitly safe local reads.
// Mutations fence before AND after execution; late reads cannot revive old data.
// Terminal/event I/O does not invalidate unrelated settings on every keystroke.
const MUTATION = /^(?:set_(?!window_)|save_|clear_|update_|remove_|delete_|create_|rename_|archive_|unarchive_|rewind_|fork_|add_project|install_|uninstall_|enable_|disable_|apply_|reset_|plugin_|reload_plugins$|runtime_(?:install|uninstall)|harness_(?:model|provider|models)_(?:save|delete|remove|set|connect|fetch|select)|ssh_(?:create|update|remove|connect|disconnect|import)|desktop_notification_save)/;
const CATALOG_WRITE = /^(?:reload_skills|skill_market_install|commit_plugin_install|workspace_tools_(?:set_enabled|repair|reinstall)|runtime_(?:migrate_resources|prepare_for_update|set_default)|kb_(?:save|delete|reload|accept_draft|discard_draft))$/;

export function createQueryDispatcher(transport: Invoke, options: { cacheTtlMs?: number; now?: () => number } = {}) {
  const pending = new Map<string, Promise<unknown>>();
  const snapshots = new Map<string, { value: unknown; expires: number }>();
  const now = options.now ?? Date.now;
  const invalidate = () => { pending.clear(); snapshots.clear(); };
  const expire = (command: string) => {
    for (const key of snapshots.keys()) if (key.startsWith(command + "{")) snapshots.delete(key);
  };
  function peek<T>(command: string): T | undefined {
    const cached = snapshots.get(command + "{}");
    return cached && cached.expires > now() ? cached.value as T : undefined;
  }
  function dispatch<T>(command: string, args?: Record<string, unknown>): Promise<T> {
    const rescan = command === "kb_summaries" && args?.rescan;
    if (!READS.has(command) || rescan) {
      if (!rescan && !MUTATION.test(command) && !CATALOG_WRITE.test(command)) return transport<T>(command, args);
      invalidate();
      return transport<T>(command, args).finally(invalidate);
    }
    // Do not retain search strings or unbounded graph projections.
    if (command === "kb_summaries" && (args?.query || args?.graph)) return transport<T>(command, args);
    // Whitelisted queries have only scalar arguments; order-independent keys
    // keep callers of the same query together without retaining credentials.
    const key = command + JSON.stringify(args ?? {}, Object.keys(args ?? {}).sort());
    // A successful disk read, scan or manual refresh represents the same list.
    // Keep pending requests separate: a cache-only miss cannot satisfy a scan.
    const snapshotKey = command === "runtime_list" ? "runtime_list{}" : key;
    if (command === "runtime_list" && args?.force) {
      snapshots.delete(snapshotKey);
      for (const k of pending.keys()) if (k.startsWith("runtime_list{") && k !== key) pending.delete(k);
    }
    const cached = snapshots.get(snapshotKey);
    if (cached && cached.expires > now()) return Promise.resolve(cached.value as T);
    snapshots.delete(snapshotKey);
    const existing = pending.get(key);
    if (existing) return existing as Promise<T>;
    if (pending.size >= 128) pending.clear();
    const ttl = options.cacheTtlMs ?? TTL.get(command) ?? 30_000;
    const request = transport<T>(command, args).then(value => {
      if (pending.get(key) === request && ttl > 0 && !VOLATILE_READS.has(command) && !(command === "runtime_list" && value == null)) {
        if (snapshots.size >= 128) snapshots.delete(snapshots.keys().next().value!);
        snapshots.set(snapshotKey, { value, expires: now() + ttl });
      }
      return value;
    }).finally(() => {
      if (pending.get(key) === request) pending.delete(key);
    });
    pending.set(key, request);
    return request;
  }
  return Object.assign(dispatch, { invalidate, expire, peek });
}

// One boundary for the legacy API and the harness registry. Lazy import keeps
// browser-only previews independent of native IPC until a call is requested.
export const invoke = createQueryDispatcher(async <T>(command: string, args?: Record<string, unknown>) => {
  const core = await import("@tauri-apps/api/core");
  return core.invoke<T>(command, args);
});

if (typeof window !== "undefined" && window.addEventListener) {
  for (const event of ["focus", "deepagent:plugins-changed", "deepagent:settings-changed", "workspace-browser://settings-changed"]) {
    window.addEventListener(event, invoke.invalidate);
  }
}
