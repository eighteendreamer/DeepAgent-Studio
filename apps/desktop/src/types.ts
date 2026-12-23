// DTOs mirroring deepagent-app-core::dto (the kernel↔UI contract).

export interface SessionSummary {
  id: string;
  project?: string;
  title: string | null;
  mode: string;
  created_at: number;
  updated_at: number;
  ended: boolean;
  pinned: boolean;
}

export interface SessionSearchHit {
  session: SessionSummary;
  sequence: number;
  role: string | null;
  timestamp: number;
  snippet: string;
}

export interface SessionSearchReport {
  version: 1;
  validation?: "matching_histories" | "all_histories";
  complete: boolean;
  results: SessionSearchHit[];
  unavailable: { session_id: string; kind: "corrupt" | "missing" | "unreadable" | "busy" | "deferred" }[];
}

export interface SessionUiPrefs {
  env_panel_auto_open: boolean;
}

export interface SidebarSection { id: string; name: string; pinned?: boolean }
export interface SidebarPreferences {
  version: number;
  revision: number;
  sections: SidebarSection[];
  unread: Record<string, boolean>;
  session_sections: Record<string, string>;
  default_open_target: string;
}
export type SidebarPreferenceAction =
  | { type: "set_unread"; session_id: string; unread: boolean }
  | { type: "set_section"; session_id: string; section_id: string | null }
  | { type: "create_section"; name: string; session_id: string | null }
  | { type: "set_section_pinned"; section_id: string; pinned: boolean }
  | { type: "rename_section"; section_id: string; name: string }
  | { type: "remove_section"; section_id: string }
  | { type: "set_open_target"; target: string };

export interface TimelineEntry {
  sequence: number;
  timestamp: number;
  kind: string;
  icon: string;
  label: string;
  detail: string | null;
  duration_ms: number | null;
}

export interface SessionStats {
  event_count: number;
  messages: number;
  tool_calls: number;
  tool_successes: number;
  tool_failures: number;
  total_tool_ms: number;
  tool_success_rate: number | null;
  duration_ms: number;
}

export interface SessionHistoryPage {
  older_cursor: string | null;
  generation: number;
  through_bytes: number;
  first_sequence: number;
  last_sequence: number;
  stats_scope: "window";
}

export interface SessionDetail {
  history_page?: SessionHistoryPage;
  version?: number;
  project_path?: string | null;
  summary: SessionSummary;
  timeline: TimelineEntry[];
  stats: SessionStats;
  conversation?: ConversationMessage[];
  context_usage?: ContextUsageSnapshot;
}

export interface RuntimeLogEntry {
  id: number;
  ts_ms: number;
  level: string;
  category: string;
  event: string;
  run_id: string | null;
  session_id: string | null;
  task_id: string | null;
  correlation_id: string | null;
  source: string | null;
  message: string | null;
  data: unknown;
}

export interface Command {
  id: string;
  title: string;
  description: string;
  category: string;
  shortcut: string | null;
}

export interface ComposerSkillSelection {
  id: string;
  name: string;
}

export interface ApprovalRequest {
  call_id: string;
  tool: string;
  risk: string;
  arguments: string;
  reason: string;
  /**
   * Scopes an approval may be widened to, decided by the backend gate. Buttons are
   * drawn from this list so the UI never offers a choice the server would reject.
   */
  scopes?: string[];
  /**
   * The `Bash(prefix:*)` rule a `command_prefix` answer would store, shown on the
   * button so a standing allowance is named before it is granted.
   */
  command_prefix?: string | null;
  run_id?: string;
}

/** One choice inside a question the model asked mid-run. */
export interface QuestionOption {
  label: string;
  description: string;
}

/** A single question with its options (`ask_user_question`). */
export interface AskUserQuestion {
  question: string;
  header: string;
  options: QuestionOption[];
  multi_select: boolean;
}

/** A question set the run is blocked on until the user answers it. */
export interface QuestionRequest {
  question_id: string;
  /** Session that owns this pending question. */
  session_id: string;
  questions: AskUserQuestion[];
}

export type DiffKind = "context" | "added" | "removed";

export interface DiffLine {
  kind: DiffKind;
  old_line: number | null;
  new_line: number | null;
  content: string;
}

export interface DiffResult {
  lines: DiffLine[];
  added: number;
  removed: number;
}

/** Image reference from a structured tool result, with bytes stored separately. */
export interface ToolImageReference {
  id: string;
  kind: "image";
  media_type?: string;
  path?: string;
  sha256?: string;
}

/** A live tool-call card shown inline in an assistant message. */
export interface ToolCall {
  /** Correlation id from the runtime (matches started→completed events). */
  call_id: string;
  /** Tool name, e.g. "web_search". */
  name: string;
  /** JSON-stringified arguments (rendered, streamed as they arrive). */
  args: string;
  /** Lifecycle status of this call. */
  status: "running" | "ok" | "error" | "blocked";
  /** Wall-clock duration in ms once completed. */
  durationMs?: number;
  /** Short result/error summary once completed. */
  detail?: string;
  /** Raw tool output, when available, for richer tool cards. */
  output?: unknown;
  /** Coarse backend-provided category for row-based rendering. */
  images?: ToolImageReference[];
  toolKind?: string;
  /** Primary file path / URL / target, when known. */
  filePath?: string;
  /** Compact backend-provided one-line summary. */
  summary?: string;
  /** Lightweight structured backend hints for the row renderer. */
  meta?: Record<string, unknown>;
}

/** One ordered segment of an assistant turn, in the order it streamed in. */
export type MessagePart =
  | { kind: "reasoning"; text: string }
  | { kind: "text"; text: string; tone?: "normal" | "error" }
  | { kind: "tool"; tool: ToolCall; timelineId?: string }
  /** Local display state only; never an executable tool or persisted draft. */
  | { kind: "tool_draft"; timelineId: string; progress: import("./components/chat-timeline/processDisclosure").TurnProgress }
  | {
      kind: "compact_boundary";
      tokensBefore: number;
      tokensAfter: number;
      strategy: string;
      summary: string;
    }
  | { kind: "memories"; count: number; ids: string[]; latencyMs?: number };

/** A reconstructed conversation part from a replayed session (mirrors
 * deepagent-app-core::ConversationPartDto). */
export type ConversationPart =
  | { kind: "text"; text: string }
  | { kind: "reasoning"; text: string }
  | {
      kind: "compact_boundary";
      tokens_before: number;
      tokens_after: number;
      strategy: string;
      summary: string;
      first_kept_sequence?: number | null;
    }
  | {
      kind: "memories";
      count: number;
      ids?: string[];
      latency_ms?: number;
    }
  | {
      kind: "tool";
      call_id: string;
      name: string;
      args: string;
      status: string;
      duration_ms: number | null;
      detail: string | null;
      output?: unknown | null;
      images?: ToolImageReference[];
      tool_kind?: string | null;
      file_path?: string | null;
      summary?: string | null;
      meta?: Record<string, unknown> | null;
    };

/** A reconstructed conversation message (mirrors ConversationMessageDto).
 * `system` marks a session-level event row (compaction boundary, injected
 * memories) rather than something either side said. */
export interface SubagentSummary {
  id: string;
  parent_run_id: string;
  description: string;
  agent_type: string;
  state: "running" | "succeeded" | "failed" | "cancelled";
  summary?: string | null;
  duration_ms?: number | null;
}

export interface SubagentConversation {
  version: 1;
  agent: SubagentSummary;
  assignment?: string | null;
  parts: ConversationPart[];
}

export interface ConversationMessage {
  id?: string;
  turn?: { version: 1; id: string; terminal_kind?: string | null; final_answer?: string | null; subagents?: SubagentSummary[] };
  role: "user" | "assistant" | "system";
  content: string;
  attachments?: PersistedAttachment[];
  parts: ConversationPart[];
  usage?: ConversationUsage;
}

/** Persisted usage with legacy gauges plus explicit request/turn projections. */
export interface ConversationUsage {
  /** Latest-request prompt gauge kept for old readers. */
  prompt_tokens: number;
  /** Turn-total output fields retained for old readers. */
  completion_tokens: number;
  reasoning_tokens: number;
  /** Latest-request total gauge kept for old readers. */
  total_tokens: number;
  prompt_cache_hit_tokens: number;
  prompt_cache_miss_tokens: number;
  duration_ms: number;
  raw_responses_usage?: unknown;
  cost_usd?: number;
  /** Newest physical request, separate from the aggregate turn total. */
  last_request?: ConversationUsageBuckets;
  /** Exact aggregate across all physical requests in this turn. */
  turn_total?: ConversationUsageBuckets;
}

/** One explicit request or turn-total usage projection. */
export interface ConversationUsageBuckets {
  prompt_tokens: number;
  completion_tokens: number;
  reasoning_tokens: number;
  total_tokens: number;
  prompt_cache_hit_tokens: number;
  prompt_cache_miss_tokens: number;
}

/** Aggregate usage shown by the turn footer, with the newest request retained separately. */
export interface TokenUsage {
  /** Billed prompt tokens summed across all requests in this turn. */
  promptTokens: number;
  /** Completion (output) tokens summed across all requests in this turn. */
  completionTokens: number;
  /** Reasoning tokens summed across all requests in this turn. */
  reasoningTokens: number;
  /** Exact aggregate prompt plus output tokens for this turn. */
  totalTokens: number;
  /** Cache-hit prompt tokens summed across all requests in this turn. */
  cacheHitTokens: number;
  /** Cache-miss prompt tokens summed across all requests in this turn. */
  cacheMissTokens: number;
  /** Newest physical request, used for context pressure diagnostics. */
  lastRequest?: TokenUsageRequest;
  /** Estimated USD; unavailable when any request in the turn has no price. */
  costUsd?: number;
}

/** Provider usage from one physical request inside a turn. */
export interface TokenUsageRequest {
  promptTokens: number;
  completionTokens: number;
  reasoningTokens: number;
  totalTokens: number;
  cacheHitTokens: number;
  cacheMissTokens: number;
}

/** Where a resolved model capability came from (mirrors CapabilitySource). */
export type CapabilitySource =
  | "provider_metadata"
  | "bundled_official_snapshot"
  | "user_override"
  | "conservative_fallback"
  /** Context/output sources differ; fallback_reason identifies each field. */
  | "mixed";

/**
 * Resolved capability for one model (mirrors deepagent-models::ModelCapability).
 * Resolved by the backend through the same resolver the runtime uses, so the UI
 * shows the real context capacity instead of guessing it from the model id.
 */
export interface ModelCapability {
  model_id: string;
  context_window: number;
  max_output_tokens: number;
  supports_tools: boolean;
  supports_thinking: boolean;
  supports_json_output: boolean;
  /** Missing means unknown; never infer image support from the model name. */
  input_modalities?: string[];
  /** Raw model-level declaration; missing means unknown, not unrestricted. */
  effort?: { supported_levels: string[]; default_level?: string };
  capability_source: CapabilitySource;
  fallback_reason?: string;
}

export type ContextBlockKind =
  | "stable_prefix"
  | "dynamic_runtime"
  | "task_summary"
  | "recent_conversation"
  | "retrieved_knowledge"
  | "retrieved_code"
  | "tool_schemas"
  | "tool_result_refs"
  | "attachments"
  | "user_goal"
  | "other";

export type ContextCacheScope = "stable_prefix" | "dynamic";

export interface ContextBlockUsage {
  name: string;
  kind: ContextBlockKind;
  tokens: number;
  cache_scope: ContextCacheScope;
  source: string;
}

export interface ContextUsageSnapshot {
  model_id: string;
  context_window: number;
  prompt_budget: number;
  /** Assembly estimate by the local counter, block by block. */
  estimated_prompt_tokens: number;
  /** Legacy alias for the last provider request; not current occupancy. */
  measured_prompt_tokens?: number;
  projected_request_tokens?: number;
  /** Origin of the projection only. Older snapshots have no source. */
  projection_source?: "local_estimate" | "provider_calibrated" | "remote_input_count";
  last_request_prompt_tokens?: number;
  compaction_threshold?: number;
  surface_tokens?: number;
  tool_schema_tokens?: number;
  attachment_tokens?: number;
  used_ratio: number;
  reserved_output_tokens: number;
  reserved_tool_tokens: number;
  cache_hit_tokens: number;
  cache_miss_tokens: number;
  cache_hit_ratio?: number;
  compacted: boolean;
  blocks: ContextBlockUsage[];
}

/** Budget configuration (mirrors deepagent-app-core::BudgetConfig). */
export interface BudgetConfig {
  daily_limit: number | null;
  monthly_limit: number | null;
}

/** Accumulated cost summary (mirrors deepagent-app-core::CostSummary). */
/**
 * Session-wide cost and token statistics (billing ledger, cumulative).
 *
 * All token fields are CUMULATIVE across all requests in the session:
 * - `input_tokens`: sum of all `prompt_tokens` (billing dimension)
 * - `output_tokens`: sum of all `completion_tokens`
 *
 * This is the source for `SessionUsageBar` (bottom bar statistics).
 * For per-turn usage, see `TokenUsage`. For current window occupancy,
 * see `ContextUsageSnapshot.projected_request_tokens`.
 */
export interface CostSummary {
  session_cost: number;
  today_cost: number;
  month_cost: number;
  total_cost: number;
  currency: string;
  budget: BudgetConfig;
  /** Cumulative input tokens across ALL requests (billing ledger). */
  input_tokens: number;
  /** Cumulative output tokens across ALL requests (billing ledger). */
  output_tokens: number;
  /** Cumulative cache hit tokens across ALL requests. */
  cache_hit_tokens: number;
  /** Cumulative cache miss tokens across ALL requests. */
  cache_miss_tokens: number;
}

/** One per-currency balance row (mirrors deepagent-app-core::BalanceInfoDto). */
export interface BalanceInfo {
  currency: string;
  total_balance: string;
  granted_balance: string;
  topped_up_balance: string;
  /** Registry balances keep unlimited separate from a numeric amount. */
  unlimited?: boolean;
}

/** Account balance summary (mirrors deepagent-app-core::BalanceDto). */
export interface Balance {
  /** null means the selected provider did not report availability. */
  is_available: boolean | null;
  infos: BalanceInfo[];
}

export type DiagStatus = "ok" | "warning" | "error";

export interface DiagnosticResult {
  name: string;
  status: DiagStatus;
  detail: string;
  fix_hint: string | null;
}

/** File that was edited during a run (mirrors deepagent-runtime::EditedFile). */
export interface EditedFile {
  path: string;
  lines_added: number;
  lines_removed: number;
  statsAvailable?: boolean;
}

/** A message rendered in the chat view. */
export interface ChatMessage {
  id?: string;
  /** Transient presentation state; restored from the durable turn projection. */
  turn?: import("./components/chat-timeline/processDisclosure").TurnActivity;
  /** `system` rows are session-level markers (compaction boundary, injected
   * memories) that neither the user nor the model produced. */
  role: "user" | "assistant" | "system";
  content: string;
  /** Inline skill chips selected from slash/typeahead for this user turn. */
  selectedSkills?: ComposerSkillSelection[];
  /** Inline @ mentions selected as context for this user turn. */
  mentions?: ComposerMention[];
  /** Attachments displayed with a user turn. Model-readable attachment text is
   * kept out of this field and injected only into the backend prompt. */
  attachments?: ComposerAttachment[];
  tone?: "normal" | "error";
  /** Tool-call cards attached to an assistant turn (in invocation order). */
  tools?: ToolCall[];
  /** DeepSeek Thinking-Mode reasoning trace (shown as a collapsible block). */
  reasoning?: string;
  /**
   * Ordered parts of a live assistant turn (reasoning / tool / text) in the
   * exact order they streamed. When present, the view renders these in
   * sequence (preserving chronology); otherwise it falls back to the legacy
   * tools/reasoning/content fields (used by replayed timeline messages).
   */
  parts?: MessagePart[];
  /** Local recovery checkpoint across durable event suffixes; never persisted. */
  replayAttemptBaseParts?: MessagePart[];
  /** Accumulated token usage for this turn (shown under the final answer). */
  usage?: TokenUsage;
  /** Wall-clock duration of the run that produced this turn, in ms. */
  runMs?: number;
  /** Files edited during this run (shown at turn completion). */
  editedFiles?: EditedFile[];
}

export type ComposerAttachmentKind = "text" | "image" | "file";
export type ComposerAttachmentSource = "paste" | "drop" | "picker";
export type ComposerAttachmentStatus = "ready" | "processing" | "error";

/**
 * Structured attachment reference sent with a chat run. Mirrors the Rust
 * `InputAttachment` tagged enum (`type` discriminator, snake_case fields).
 * Only the reference travels; image bytes are materialized into provider image
 * parts server-side at request time.
 */
export type RunAttachment =
  | { type: "image"; id: string; path: string; media_type?: string | null; sha256?: string | null }
  | { type: "file"; id: string; path: string }
  | { type: "text"; id: string; content: string };

export interface ComposerAttachment {
  id: string;
  kind: ComposerAttachmentKind;
  name: string;
  mime: string;
  size: number;
  source: ComposerAttachmentSource;
  localPath?: string;
  dataUrl?: string;
  extractedText?: string;
  storageDir?: string;
  originalPath?: string;
  sha256?: string;
  backendMessage?: string;
  status: ComposerAttachmentStatus;
  error?: string;
}

export interface AttachmentIngestInput {
  id?: string | null;
  session_id?: string | null;
  kind: ComposerAttachmentKind;
  name: string;
  mime: string;
  source: ComposerAttachmentSource;
  local_path?: string | null;
  data_url?: string | null;
  text?: string | null;
}

export interface PersistedAttachment {
  id: string;
  session_id?: string | null;
  kind: ComposerAttachmentKind;
  name: string;
  mime: string;
  size_bytes: number;
  source: ComposerAttachmentSource;
  storage_dir: string;
  original_path?: string | null;
  extracted_text?: string | null;
  preview?: PreviewResult | null;
  sha256?: string | null;
  status: "ready" | "error";
  message?: string | null;
}

/** A skill's Level-1 metadata (mirrors deepagent-app-core::SkillDto). */
export interface Skill {
  id: string;
  name: string;
  description: string;
  version: string | null;
  origin: string; // "workspace" | "user" | "installed" | "built_in"
  triggers: string[];
}

/** A disclosed skill body (mirrors deepagent-app-core::SkillActivationDto). */
export interface SkillActivation {
  id: string;
  body: string;
}

/** An MCP server entry (mirrors deepagent-app-core::McpServerDto). */
export interface McpServer {
  /** DeepAgent raw response budget, 1 byte to 64 MiB; omitted uses 16 MiB. */
  response_limit_bytes?: number | null;
  name: string;
  transport: string; // "stdio" | "sse" | "http" | "ws"
  enabled: boolean;
  command: string | null;
  args: string[];
  env: Record<string, string>;
  cwd?: string | null;
  url: string | null;
  headers: Record<string, string>;
  source: "user" | "plugin" | string;
  source_plugin_id?: string | null;
  source_plugin_name?: string | null;
  declared_name?: string | null;
  source_path?: string | null;
  read_only: boolean;
  conflict?: string | null;
}

/** A tool exposed by a connected MCP server (mirrors McpToolInfoDto). */
export interface McpToolInfo {
  name: string;
  description: string;
}

/** Host-published connection status of an MCP server (mirrors McpConnectionStatusDto). */
export interface McpConnectionStatus {
  lifecycle?: {
    phase: string;
    checked_at: number | null;
    last_status: string | null;
    stale: boolean;
    tool_count: number;
  };
  name: string;
  status: "connected" | "failed" | "disabled" | "preparing";
  error: string | null;
  tools: McpToolInfo[];
}

export interface ComputerGrant {
  all_applications?: boolean;
  provider: string;
  provider_version: string;
  host: string;
  executable: string;
  sha256: string;
  control: boolean;
  expires_at: number | null;
  revision: string;
}

export interface ComputerControlStatus {
  supported: boolean;
  plugin_enabled: boolean;
  policy_allowed: boolean;
  driver_verified: boolean;
  driver_version: string;
  grant: ComputerGrant | null;
  browser_grant: BrowserGrant | null;
  stopped: boolean;
  active_runs: string[];
  error: string | null;
}

export interface BrowserGrant extends ComputerGrant {
  expires_at: number;
  profile: "isolated_new";
  origins: string[];
}

/** How much a plugin load-time finding affects usability (Agent Plugins §11.3). */
export type PluginDiagnosticSeverity = "info" | "warning" | "error";

export interface PluginLoadError {
  kind: string;
  plugin?: string | null;
  source: string;
  path?: string | null;
  component?: string | null;
  message: string;
  /**
   * Absent on payloads predating this field; treat a missing value as "error"
   * so a real failure is never presented as a note.
   */
  severity?: PluginDiagnosticSeverity;
}

export interface PluginSourceInfo {
  kind: string;
  name: string;
  marketplace?: string | null;
  path?: string | null;
}

export interface PluginDependent {
  id: string;
  name: string;
  display_name: string;
}

export type PluginExecutionKind =
  | "host_backed"
  | "skill_only"
  | "subprocess"
  | "managed_runtime"
  | "mcp_sidecar";

export type PluginLifecycleState =
  | "preparing"
  | "discovered"
  | "parsed"
  | "installed"
  | "runtime_ready"
  | "executable"
  | "verified"
  | "incomplete"
  | "failed";

export type PluginHealthStatus =
  | "ready"
  | "needs_configuration"
  | "needs_authorization"
  | "connection_unavailable"
  | "runtime_unavailable"
  | "incomplete"
  | "failed"
  | "unknown";

export type PluginLicenseStatus =
  | "first_party"
  | "bundled_third_party"
  | "marketplace_only"
  | "missing"
  | "unknown";

export interface Plugin {
  id: string;
  name: string;
  display_name: string;
  description: string;
  long_description?: string | null;
  version?: string | null;
  local_version?: string | null;
  developer?: string | null;
  source: PluginSourceInfo;
  origin: string;
  dialect: string;
  path?: string | null;
  data_dir: string;
  manifest_path?: string | null;
  installed: boolean;
  enabled: boolean;
  available: boolean;
  update_available: boolean;
  overridden_by?: string | null;
  category?: string | null;
  keywords: string[];
  capabilities: string[];
  contributions?: PluginContributionEntry[];
  permissions: string[];
  skill_count: number;
  mcp_server_count: number;
  hook_count: number;
  command_count: number;
  app_count: number;
  output_style_count: number;
  state: PluginLifecycleState;
  execution_kind: PluginExecutionKind;
  runtime_required: boolean;
  runtime_available: boolean;
  entrypoints: string[];
  has_runtime_payload: boolean;
  dependencies_pending?: boolean;
  license_status: PluginLicenseStatus;
  health_status: PluginHealthStatus;
  last_health_check?: string | null;
  health_error?: string | null;
  icon_path?: string | null;
  logo_path?: string | null;
  brand_color?: string | null;
  required_by: PluginDependent[];
  errors: PluginLoadError[];
}

/** The catalog payload returned by list_plugins; runtime details use read_plugin. */
export interface PluginSummary {
  id: string;
  name: string;
  display_name: string;
  description: string;
  developer?: string | null;
  origin: string;
  category?: string | null;
  keywords: string[];
  capabilities: string[];
  installed: boolean;
  enabled: boolean;
  available: boolean;
  skill_count: number;
  mcp_server_count: number;
  hook_count: number;
  output_style_count: number;
  contributions?: PluginContributionEntry[];
  icon_path?: string | null;
  logo_path?: string | null;
  brand_color?: string | null;
  required_by: PluginDependent[];
}

export type PluginContributionEntry = {
  pluginId: string;
  origin: string;
  contractVersion: number;
} & PluginContribution;

export interface PluginSettingsPage {
  pluginId: string;
  contributionId: string;
  schema: Record<string, unknown>;
  values: Record<string, unknown>;
}

export type PluginContribution =
  | { kind: "host_tool"; id: string; binding: string }
  | {
      kind: "page";
      id: string;
      title: string;
      description?: string;
      placement: "settings" | "right_sidebar" | "more_menu";
      icon?: string;
      category?: string;
      entry:
        | { kind: "host_component"; binding: string }
        | { kind: "settings_schema"; path: string };
    }
  | {
      kind: "download_resource";
      id: string;
      title: string;
      version: string;
      artifacts: Array<{
        platform: string;
        url: string;
        sha256: string;
        archive: "zip" | "raw";
        sizeBytes: number;
        probe: string;
      }>;
    };

export interface PluginApp {
  plugin_id: string;
  plugin_name: string;
  id: string;
  title: string;
  description?: string | null;
  placement: string;
  component: string;
  icon?: string | null;
  category?: string | null;
  source_path?: string | null;
}

export interface PluginOutputStyle {
  plugin_id: string;
  plugin_name: string;
  name: string;
  description: string;
  prompt: string;
  force_for_plugin?: boolean | null;
  source_path?: string | null;
}

export interface CreatePluginDraft {
  name: string;
  description?: string | null;
  directory?: string | null;
  category?: string | null;
}

export interface PluginMarketplace {
  name: string;
  source: string;
  git_ref?: string | null;
  sparse_path?: string | null;
  install_location?: string | null;
  last_updated?: string | null;
}

export interface PluginMarketplaceComponentSummary {
  skills: number;
  commands: number;
  agents: number;
  hooks: number;
  mcp: number;
  apps: number;
  outputStyles: number;
}

export interface PluginMarketplaceRuntimeSummary {
  required: boolean;
  requirements: string[];
  hasRuntimePayload: boolean;
}

export interface PluginMarketplaceEntry {
  marketplace: string;
  name: string;
  display_name: string;
  description: string;
  repository_full_name?: string | null;
  stargazers_count: number;
  topics: string[];
  version?: string | null;
  category?: string | null;
  license?: string | null;
  content_hash?: string | null;
  components: PluginMarketplaceComponentSummary;
  skill_count: number;
  command_count: number;
  agent_count: number;
  hook_count: number;
  mcp_count: number;
  app_count: number;
  output_style_count: number;
  runtime: PluginMarketplaceRuntimeSummary;
  runtime_required: boolean;
  runtime_requirements: string[];
  has_runtime_payload: boolean;
  source_commit?: string | null;
  source_kind: string;
  source: string;
  installable: boolean;
  install_block_reason?: string | null;
  installed: boolean;
  enabled: boolean;
  update_available: boolean;
  policy_installation?: string | null;
  policy_authentication?: string | null;
  authentication_required: boolean;
  authentication_hint?: string | null;
}

export interface PluginMarketplaceEntriesQuery {
  marketplace?: string | null;
  query?: string;
  page?: number;
  per_page?: number;
}

export interface PluginMarketplacePage {
  entries: PluginMarketplaceEntry[];
  total_count: number;
  page: number;
  per_page: number;
  has_next: boolean;
  query: string;
}

export interface PluginRiskItem {
  severity: string;
  category: string;
  title: string;
  detail: string;
  path?: string | null;
}

export interface PluginComponentSummary {
  kind: string;
  name: string;
  description: string;
  path?: string | null;
  details: string[];
}

export interface PluginScanReport {
  source_dir: string;
  manifest_ok: boolean;
  plugin_name?: string | null;
  file_count: number;
  total_bytes: number;
  component_summaries: PluginComponentSummary[];
  risks: PluginRiskItem[];
  errors: string[];
}

export interface PreparedPluginInstall {
  token: string;
  marketplace: string;
  plugin: string;
  plugin_id: string;
  version?: string | null;
  source_kind: string;
  source: string;
  content_hash: string;
  staging_path: string;
  plugin_root: string;
  destination_path: string;
  scan_report: PluginScanReport;
  runtime_inspection?: unknown;
}

/** One row in a structured slash-command panel (mirrors SlashPanelItem). */
export interface SlashPanelItem {
  label: string;
  value?: string | null;
  status?: "ok" | "warn" | "error" | "muted" | "info" | null;
  badges?: string[];
  mono?: boolean;
  children?: SlashPanelItem[];
}

/** A group of rows under an optional heading (mirrors SlashSection). */
export interface SlashSection {
  heading?: string | null;
  items: SlashPanelItem[];
}

/** Structured info panel for slash commands (mirrors SlashPanel). */
export interface SlashPanel {
  title: string;
  subtitle?: string | null;
  sections: SlashSection[];
}

/** Declarative permission rules (mirrors deepagent-hooks::PermissionRules). */
export interface PermissionRules {
  allow: string[];
  ask: string[];
  deny: string[];
}

/** Result of forking a session (mirrors deepagent-app-core::ForkResultDto). */
export interface ForkResult {
  new_session_id: string;
  source_session_id: string;
  forked_at: number;
  restored_paths: string[];
}

/** Result of rewinding a session (mirrors deepagent-app-core::RewindResultDto). */
export interface RewindResult {
  session_id: string;
  kept_through: number;
  events_removed: number;
  restored_paths: string[];
}

/** An exported session transcript (mirrors deepagent-app-core::TranscriptDto). */
export interface Transcript {
  session_id: string;
  format: string;
  extension: string;
  content: string;
}

/** The active project folder (mirrors deepagent-app-core::WorkspaceInfoDto). */
export interface WorkspaceInfo {
  name: string;
  path: string;
}

export interface SandboxieStatus {
  supported: boolean;
  ready: boolean;
  box_name: string;
  install_dir?: string | null;
  start_exe?: string | null;
  sbie_ini_exe?: string | null;
  bundled_installer?: string | null;
  message: string;
}

/** Backend-filtered resources required by the first-run initialization step. */
export interface OnboardingResource {
  id: string;
  kind: "sandbox" | "runtime" | "plugin";
  name: string;
  version: string;
  runtime_id: string | null;
}

export interface OnboardingResources {
  sandbox: SandboxieStatus;
  resources: OnboardingResource[];
}

export type PermissionPreset = "default" | "auto_review" | "full_access";

export interface PermissionPresetVisibility {
  default_enabled: boolean;
  auto_review_enabled: boolean;
  full_access_enabled: boolean;
}

/** Redacted settings view (mirrors deepagent-app-core::SettingsView). */
export interface SettingsView {
  configured: boolean;
  approval_policy: string;
  sandbox_mode: "read_only" | "workspace_write" | "full_access";
  terminal_shell: "powershell" | "command_prompt" | "git_bash" | "wsl";
  reasoning_effort: "default" | "none" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max";
  web_search: WebSearchSettings;
  execution_features: ExecutionFeatures;
  /** Built-in output style (§7.1): default | explanatory | learning. */
  output_style: string;
}

/**
 * Opt-in advanced execution safeguards (§2.2/§2.3/§6.1/§6.2). All default OFF.
 * The matching `DEEPAGENT_*` env var force-enables each one regardless.
 */
export interface ExecutionFeatures {
  /** §2.3 stall/laziness detector: audit final answers for false completion. */
  stall_detector: boolean;
  /** §6.1 LLM command-injection guard on suspicious shell commands. */
  command_guard: boolean;
  /** §6.2 per-project trust gate: untrusted dirs escalate bash to approval. */
  project_trust: boolean;
  /** §2.2 adversarial goal verifier: skeptic panel audits goal coverage. */
  adversarial_verify: boolean;
}

export type WebSearchEngineId = "deepseek" | "anysearch" | "searxng" | "duckduckgo";
export type WebSearchStrategy = "fallback" | "verify";
export type WebSearchRankingProfile = "balanced" | "timely";
export type WebSearchRankingMethod = "system";
export type WebSearchConfigState = "disabled" | "needs_configuration" | "ready";
export interface WebSearchEngineSettings { id: WebSearchEngineId; enabled: boolean; base_url: string | null; }
export interface WebSearchEngineStatus {
  id: WebSearchEngineId;
  state: WebSearchConfigState;
  last_test?: { ok: boolean; tested_at_ms: number } | null;
}
export interface WebSearchSettings {
  schema_version: number;
  strategy: WebSearchStrategy;
  engines: WebSearchEngineSettings[];
  ranking: { method: WebSearchRankingMethod; profile: WebSearchRankingProfile };
}
/** Read receipt only; engine_statuses must never be sent to the write command. */
export interface WebSearchSettingsView extends WebSearchSettings {
  engine_statuses: WebSearchEngineStatus[];
}

export interface AnySearchApiKeyInfo {
  has_user_key: boolean;
}

export interface WebSearchEngineTestResult {
  engine: WebSearchEngineId;
  run_id: string;
  session_id: string;
  ok: boolean;
  error: string | null;
  count: number | null;
}

/** A project folder in the sidebar (mirrors deepagent-app-core::ProjectDto). */
export interface Project {
  name: string;
  path: string;
  pinned: boolean;
  session_count: number;
  updated_at: number;
}

export type EnvironmentScripts = Record<"default" | "macos" | "linux" | "windows", string>;

export interface EnvironmentAction {
  id: string;
  name: string;
  script: string;
  icon: "tool" | "run" | "debug" | "test";
  platform: "all" | Exclude<keyof EnvironmentScripts, "default">;
}

export interface ProjectEnvironment {
  name: string;
  setup: EnvironmentScripts;
  cleanup: EnvironmentScripts;
  actions: EnvironmentAction[];
}

export interface EnvironmentSnapshot {
  revision: number;
  legacy: boolean;
  value: ProjectEnvironment | null;
}

export interface EnvironmentSummary {
  path: string;
  owner: string | null;
  name: string | null;
  legacy: boolean;
  error: string | null;
}

export interface GitProjectStatus {
  project_path: string;
  repo_root: string | null;
  repo_id: string | null;
  is_repo: boolean;
  current_branch: string | null;
  detached_head: boolean;
  upstream: string | null;
  ahead: number;
  behind: number;
  has_changes: boolean;
  files_changed: number;
  additions: number;
  deletions: number;
  rebase_state: string | null;
  merge_state: boolean;
  gh_available: boolean;
}

export interface GitBranch {
  name: string;
  full_name: string;
  kind: "local" | "remote" | string;
  current: boolean;
  upstream: string | null;
  ahead: number;
  behind: number;
  commit: string | null;
  subject: string | null;
  worktree_path: string | null;
}

export interface GitChangedFile {
  path: string;
  old_path: string | null;
  status: string;
  category: "staged" | "unstaged" | "untracked" | "conflicted" | string;
  additions: number;
  deletions: number;
  /** Additive v1 field; false/missing means counts are not authoritative. */
  line_stats_available?: boolean;
}

export interface GitChanges {
  /** v1 provides line_stats_available; older backends omit this field. */
  version?: number;
  project_path: string;
  repo_root: string | null;
  is_repo: boolean;
  files: GitChangedFile[];
  additions: number;
  deletions: number;
}

export interface GitDiff {
  project_path: string;
  repo_root: string | null;
  file_path: string;
  staged: boolean;
  is_repo: boolean;
  text: string;
  truncated: boolean;
}

export interface WorkspaceChangeFile {
  path: string;
  kind: "created" | "modified" | "deleted" | "unchanged";
  additions: number | null;
  deletions: number | null;
  revision: string;
  truncated: boolean;
  unavailable_reason: string | null;
}
export interface WorkspaceChangeTurn {
  version: 1;
  checkpoint_id: string;
  run_id: string;
  workspace_root: string;
  created_at: number;
  available: boolean;
  running: boolean;
  undone?: boolean;
  files: WorkspaceChangeFile[];
}
export interface WorkspaceChangeDiff {
  version: 1;
  text: string;
  truncated: boolean;
  unavailable_reason: string | null;
}

export interface GitCommitFile {
  path: string;
  old_path: string | null;
  status: string;
  additions: number;
  deletions: number;
}

export interface GitLogEntry {
  hash: string;
  full_hash: string;
  parents: string[];
  author_name: string;
  author_email: string;
  date: string;
  refs: string[];
  subject: string;
  files: GitCommitFile[];
}

export interface GitOperationResult {
  ok: boolean;
  command: string;
  stdout: string;
  stderr: string;
}

export interface GitCommitMessageDraft {
  project_path: string;
  repo_root: string | null;
  is_repo: boolean;
  source: "staged" | "working_tree" | "none" | string;
  title: string;
  body: string;
  files: GitChangedFile[];
  blocked_reason: string | null;
}

export interface GitPushCommit {
  hash: string;
  full_hash: string;
  author_name: string;
  date: string;
  subject: string;
}

export interface GitPushPreview {
  project_path: string;
  repo_root: string | null;
  is_repo: boolean;
  current_branch: string | null;
  upstream: string | null;
  remote: string | null;
  remote_branch: string | null;
  ahead: number;
  behind: number;
  commits: GitPushCommit[];
  blocked_reason: string | null;
}

export interface GitPushRiskItem {
  severity: "high" | "medium" | "low" | string;
  category: string;
  title: string;
  detail: string;
  file_path: string | null;
}

export interface GitPushRiskScan {
  project_path: string;
  repo_root: string | null;
  is_repo: boolean;
  current_branch: string | null;
  upstream: string | null;
  ahead: number;
  scanned_files: number;
  risks: GitPushRiskItem[];
  blocked_reason: string | null;
}

export interface GitCompareCommit {
  side: "base" | "target" | string;
  hash: string;
  full_hash: string;
  author_name: string;
  date: string;
  subject: string;
}

export interface GitRefCompare {
  project_path: string;
  repo_root: string | null;
  is_repo: boolean;
  base_ref: string;
  target_ref: string;
  merge_base: string | null;
  ahead: number;
  behind: number;
  commits: GitCompareCommit[];
  files: GitCommitFile[];
  blocked_reason: string | null;
}

export interface GitBatchCommitTarget {
  project_path: string;
  message: string | null;
}

export interface GitBatchCommitPreviewItem {
  project_path: string;
  repo_root: string | null;
  is_repo: boolean;
  current_branch: string | null;
  files_changed: number;
  staged_files: number;
  additions: number;
  deletions: number;
  ahead: number;
  behind: number;
  blocked_reason: string | null;
}

export interface GitBatchProjectResult {
  project_path: string;
  current_branch: string | null;
  ok: boolean;
  committed: boolean;
  pushed: boolean;
  skipped: boolean;
  message: string;
  commit_result: GitOperationResult | null;
  push_result: GitOperationResult | null;
}

export interface GitWorktree {
  path: string;
  head: string | null;
  branch: string | null;
  detached: boolean;
  bare: boolean;
}

/** §6.2 per-project workspace trust status. */
export interface ProjectTrust {
  project: string;
  trusted: boolean;
  /** Whether trust enforcement (untrusted → bash approval) is currently active. */
  enforced: boolean;
}

export interface ArchivedConversation {
  session_id: string;
  title: string | null;
  project: string | null;
  project_path: string | null;
  archived_at: number;
  deleted_at: number | null;
  updated_at: number;
}

export interface ArchiveProjectResult {
  project_path: string;
  project_name: string;
  archived_count: number;
}

export interface ProjectMapStatus {
  status: "missing" | "ready" | "stale" | "updating" | "failed" | string;
  source: string | null;
  graph_path: string | null;
  updated_at: number | null;
  nodes: number;
  edges: number;
  files: number;
  functions: number;
  classes: number;
  last_error: string | null;
}

export interface ProjectMapHit {
  node_id: string;
  node_type: string;
  name: string;
  file_path: string | null;
  summary: string;
  complexity: "simple" | "moderate" | "complex" | string;
  score: number;
}

export interface ProjectMapEdge {
  source: string;
  target: string;
  edge_type: string;
  weight: number;
}

export interface ProjectMapGraph {
  nodes: ProjectMapHit[];
  edges: ProjectMapEdge[];
}

export interface ProjectMapOverview {
  status: ProjectMapStatus;
  project_name: string | null;
  description: string | null;
  languages: string[];
  frameworks: string[];
  complex_nodes: ProjectMapHit[];
}

export interface ProjectMapNode {
  id: string;
  node_type: string;
  name: string;
  file_path: string | null;
  line_range: [number, number] | null;
  summary: string;
  tags: string[];
  complexity: string;
  language_notes: string | null;
}

export interface ProjectMapNeighbor {
  edge_type: string;
  direction: string;
  node: ProjectMapHit;
}

export interface ProjectMapNeighbors {
  node: ProjectMapNode | null;
  imports: ProjectMapNeighbor[];
  imported_by: ProjectMapNeighbor[];
  calls: ProjectMapNeighbor[];
  called_by: ProjectMapNeighbor[];
  related: ProjectMapNeighbor[];
}

export interface ProjectMapImpact {
  target: ProjectMapNode | null;
  direct: ProjectMapHit[];
  indirect: ProjectMapHit[];
}

export interface ProjectMapRefresh {
  ok: boolean;
  graph_path: string;
  files: number;
  nodes: number;
  edges: number;
  duration_ms: number;
  truncated: boolean;
  message: string;
  status: ProjectMapStatus;
}

/** A knowledge entry (mirrors deepagent-app-core::KnowledgeDto). */
export interface KnowledgeEntry {
  id: string;
  title: string;
  kind: string; // "pitfall" | "solution" | "command" | "config" | "note" | "memory"
  tags: string[];
  scope: string; // "project" | "global"
  created_at: number;
  updated_at: number;
  source_session: string | null;
  body: string;
  /** Memory tier when `kind === "memory"` (semantic/episodic/procedural/...). */
  tier?: string | null;
  /** Baseline importance used by `memory_recall` ranking. */
  importance?: number | null;
}

/** A knowledge search hit (mirrors deepagent-app-core::KnowledgeHitDto). */
export type KnowledgeSummary = Pick<KnowledgeEntry, "id" | "title" | "kind" | "tags" | "updated_at">;

export interface KnowledgePage {
  entries: KnowledgeSummary[];
  total: number;
  draft_count: number;
}

export type KnowledgeGraphScope = { type: "all" } | { type: "kind" | "tag"; value: string };
export interface KnowledgeGraphPage {
  entries: KnowledgeSummary[];
  kinds: Record<string, number>;
  has_tags: boolean;
  scoped_total: number;
  page: number;
  page_count: number;
}

export interface KnowledgeHit {
  id: string;
  title: string;
  kind: string;
  scope: string;
  score: number;
  excerpt: string;
  /** Entry last-update time (Unix ms); the kernel adds the staleness caveat. */
  updated_at?: number;
}

/** A draft to create/update a knowledge entry (mirrors KnowledgeDraftDto). */
export interface KnowledgeDraft {
  title: string;
  body: string;
  kind?: string | null;
  tags: string[];
  scope?: string | null;
  source_session?: string | null;
}

// ===========================================================================
// Skill Marketplace (skillsmp.com + GitHub install flow)
// ---------------------------------------------------------------------------
// Mirrors the Rust types reachable via the `skill_market_*` Tauri commands.
// Field-naming is verified against the actual `#[serde(...)]` attributes:
//   - MarketSkill / Pagination use field-level `rename = "camelCase"` for a
//     handful of keys (the rest stay snake_case).
//   - ScanReport / FileInfo / RiskItem stay snake_case (no crate-wide rename),
//     except `FileInfo` renames its Rust field `kind` to `type` on the wire.
//   - RiskCategory / RiskSeverity / SortBy / SkillsMpKeySource serialize as
//     lowercase string variants (`#[serde(rename_all = "lowercase")]`).
//   - MarketSearchInput is the only marketplace command struct with crate-wide
//     `rename_all = "camelCase"` — so its `sortBy` field is camelCase on the
//     wire.
// ===========================================================================

/** One row from `GET /api/v1/skills/search` (mirrors deepagent-skills::MarketSkill). */
export interface MarketSkill {
  id: string;
  name: string;
  author: string;
  description: string;
  /** GitHub source URL (`https://github.com/{owner}/{repo}/tree/{branch}/{path}`). */
  githubUrl: string;
  /** Canonical skillsmp.com page URL for the "view on web" link. */
  skillUrl: string;
  stars: number;
  /** Last update — unix epoch seconds. */
  updatedAt: number;
}

/** Pagination block from `data.pagination` (mirrors deepagent-skills::Pagination). */
export interface Pagination {
  page: number;
  limit: number;
  total: number;
  hasNext: boolean;
  hasPrev: boolean;
}

/** Search-response body envelope (mirrors deepagent-skills::MarketSearchData). */
export interface MarketSearchData {
  skills: MarketSkill[];
  pagination: Pagination;
}

/** Sort order. Lowercased on the wire. */
export type SortBy = "stars" | "recent";

/** Input to `skillMarketSearch`. Mirrors the desktop-side
 *  `MarketSearchInput` struct, which is `#[serde(rename_all = "camelCase")]`,
 *  so `sortBy` is camelCase on the wire. */
export interface MarketSearchInput {
  q?: string;
  page?: number;
  limit?: number;
  sortBy?: SortBy;
  category?: string;
  occupation?: string;
}

/** Coarse category of a static-scan finding. */
export type RiskCategory =
  | "shell"
  | "execution"
  | "network"
  | "credential"
  | "filesystem"
  | "exfiltration";

/** Severity tier of a static-scan finding. */
export type RiskSeverity = "safe" | "warning" | "danger";

/** One file entry (mirrors deepagent-skills::FileInfo).
 *  The Rust field `kind` is `#[serde(rename = "type")]` on the wire. */
export interface FileInfo {
  name: string;
  /** Lower-cased extension including the leading dot (e.g. `.py`), or `""`. */
  type: string;
  size: number;
}

/** One scan finding (mirrors deepagent-skills::RiskItem). */
export interface RiskItem {
  category: RiskCategory;
  severity: RiskSeverity;
  /** Forward-slashed path relative to the skill root. */
  file: string;
  /** 1-based line number; `null` for file-level rules. */
  line: number | null;
  detail: string;
}

/** Static-scan summary (mirrors deepagent-skills::ScanReport).
 *  All field names are snake_case to match the Rust struct (no rename). */
export interface ScanReport {
  name: string;
  skill_md_content: string;
  files: FileInfo[];
  risks: RiskItem[];
}

/** Result of `skill_market_scan` (mirrors the desktop-side `ScanResult`).
 *  Snake_case on the wire — no crate-wide rename. */
export interface ScanResult {
  temp_id: string;
  report: ScanReport;
}

/** AI security review verdict (mirrors deepagent-app-core::AiReviewResult).
 *  Snake_case on the wire. */
export interface AiReviewResult {
  passed: boolean;
  /** Full LLM output (analysis + verdict line). */
  raw_text: string;
  /** Captured one-line reason after `FAIL:`; `null` on PASS / parse error. */
  failure_reason: string | null;
}

/** Streaming-token event payload (Tauri event `skill-ai-review`). */
export interface SkillAiReviewToken {
  temp_id: string;
  token: string;
}

/** Final review event payload (Tauri event `skill-ai-review-done`).
 *  Exactly one of `result` / `error` is non-null. */
export interface SkillAiReviewDone {
  temp_id: string;
  result: AiReviewResult | null;
  error: string | null;
}

/** Provenance of the SkillsMP API key currently in use.
 *  Lowercased on the wire (mirrors deepagent-skills::ApiKeySource). */
export type SkillsMpKeySource = "user" | "builtin" | "none";

/** Result of `skill_market_get_api_key` (mirrors the desktop-side `ApiKeyInfo`).
 *  Never carries the key value itself. Snake_case on the wire. */
export interface ApiKeyInfo {
  has_user_key: boolean;
  source: SkillsMpKeySource;
}

/** Result of `skill_market_test_key` (mirrors the desktop-side `TestKeyResult`).
 *  Snake_case on the wire. */
export interface TestKeyResult {
  ok: boolean;
  /** `X-RateLimit-Daily-Remaining` from the most recent response, or `null`. */
  daily_remaining: number | null;
  /** Error message when `ok === false`; `null` on success. */
  error: string | null;
}

/** Tool-call result shape disclosed by the `skill` tool (channel B).
 *  Mirrors deepagent-skills::SkillToolOutput. `base_dir` is omitted on the
 *  wire when the skill carries no on-disk root. */
export interface SkillToolOutput {
  id: string;
  name: string;
  body: string;
  base_dir?: string;
  resources: string[];
}

// ---- file preview (office-agent) -----------------------------------------

/** Metadata about a file selected for preview (mirrors PreviewMetadataDto). */
export interface PreviewMetadata {
  path: string;
  name: string;
  /** Lowercased extension without the dot, "" if none. */
  ext: string;
  size_bytes: number;
  /** "text" | "image" | "pdf" | "docx" | "xlsx" | "pptx" | "csv" | "unknown". */
  kind: string;
}

/** One xlsx sheet's preview (first N rows) (mirrors SheetPreviewDto). */
export interface SheetPreview {
  name: string;
  rows: string[][];
  truncated: boolean;
}

/** Result of extracting a previewable representation (mirrors PreviewResultDto). */
export interface PreviewResult {
  metadata: PreviewMetadata;
  text: string | null;
  sheets: SheetPreview[] | null;
  truncated: boolean;
  message: string | null;
}

/** Result of a PDF render request (mirrors PdfRenderResultDto). */
export interface PdfRenderResult {
  rendered: boolean;
  pages: string[];
  text: string | null;
  message: string | null;
}

/** One directory entry for the active project's file browser. */
export interface ProjectFileEntry {
  path: string;
  name: string;
  rel_path: string;
  is_dir: boolean;
  size_bytes: number | null;
  ext: string;
}

/** One lazy-loaded directory listing for the active project. */
export interface ProjectFileListResult {
  root_path: string;
  entries: ProjectFileEntry[];
}

/** Recursive fuzzy-search result for @ file/folder mentions. */
export interface ProjectFileSearchResult {
  root_path: string;
  entries: ProjectFileEntry[];
}

export type ComposerMention =
  | {
      kind: "plugin";
      id: string;
      name: string;
    }
  | {
      kind: "file" | "folder";
      path: string;
      relPath: string;
      name: string;
      isDir: boolean;
    }
  | {
      kind: "goal";
      text: string;
    }
  | {
      kind: "plan_mode";
    };

// ---- recording + transcription (office-agent) -----------------------------

/** A recording session's lifecycle (mirrors RecordingSessionDto). */
export interface RecordingSession {
  id: string;
  /** "idle" | "recording" | "paused" | "transcribing" | "done" | "error". */
  status: string;
  started_at: number;
  duration_ms: number;
  audio_path: string | null;
  transcript_path: string | null;
  error: string | null;
}

/** One transcript segment (mirrors TranscriptSegmentDto). */
export interface TranscriptSegment {
  start_ms: number;
  end_ms: number;
  text: string;
  speaker: string | null;
  confidence: number | null;
}

// ---- managed runtimes (office-agent) --------------------------------------

/** Status of one managed runtime (mirrors RuntimeStatusDto). */
export interface RuntimeStatus {
  id: string;
  name: string;
  version: string;
  capability: string;
  family?: string;
  size_bytes: number;
  installed: boolean;
  is_default?: boolean;
  managed_installed?: boolean;
  system_available?: boolean;
  system_version?: string | null;
  available_for_platform: boolean;
  checksum_pinned: boolean;
  install_path: string | null;
  install_source?: "active" | "fallback" | "system" | null;
  maintenance?: "missing" | "current" | "update" | "different" | "repair" | "unknown" | "external" | null;
  installed_version?: string | null;
  actual_size_bytes?: number;
}

export interface RuntimeRoots {
  active_root: string;
  fallback_roots: string[];
}

/** Progress payload for `runtime:progress` events (mirrors RuntimeProgressDto). */
export interface RuntimeProgress {
  id: string;
  downloaded: number;
  total: number | null;
  /** "downloading" | "verifying" | "extracting" | "done" | "error". */
  phase: string;
}

// --- SSH long-lived connection types (Phase SSH) ---

export type SshAuthType = "agent" | "key_file" | "password";
export type SshStatus = "disconnected" | "connecting" | "connected" | "error";

export interface SshConnection {
  id: string;
  name: string;
  host: string;
  port: number;
  username: string;
  auth_type: SshAuthType;
  key_path?: string;
  known_hosts_path?: string;
  status: SshStatus;
  last_error?: string;
  latency_ms?: number;
}

export interface SshExecResult {
  exit_code: number;
  stdout: string;
  stderr: string;
  duration_ms: number;
}

export interface SshDirEntry {
  name: string;
  path: string;
  is_dir: boolean;
  is_symlink: boolean;
  size?: number;
  modified_ms?: number;
}

export interface SshDirListing {
  connection_id: string;
  path: string;
  canonical_path: string;
  entries: SshDirEntry[];
}

export interface SshTestResult {
  ok: boolean;
  latency_ms?: number;
  banner?: string;
  error?: string;
}

export interface SshServiceHandle {
  connection_id: string;
  token: string;
  cols: number;
  rows: number;
}

export interface RemoteProbeResult {
  os?: string;
  distro?: string;
  distro_version?: string;
  arch?: string;
  shell?: string;
  user?: string;
  cwd?: string;
  path?: string;
  package_managers: string[];
  commands: Record<string, boolean>;
  runtimes: Record<string, string>;
  probed_at_ms: number;
}

export interface RemotePushFileRequest {
  local_path: string;
  remote_path: string;
  create_parent?: boolean;
  overwrite?: boolean;
  verify_mode?: "none" | "size" | "sha256";
}

export interface RemotePushFileResult {
  ok: boolean;
  remote_path: string;
  bytes: number;
  local_sha256?: string;
  remote_sha256?: string;
  integrity_verified: boolean;
  duration_ms: number;
}

export interface RemoteBundleRequest {
  local_path: string;
  remote_path: string;
  create_parent?: boolean;
  overwrite?: boolean;
  verify_mode?: "none" | "size" | "sha256";
  remove_archive_after_extract?: boolean;
}

export interface RemoteBundleResult {
  ok: boolean;
  remote_path: string;
  remote_archive_path: string;
  remote_manifest_path: string;
  files: number;
  bytes: number;
  local_archive_sha256?: string;
  remote_archive_sha256?: string;
  integrity_verified: boolean;
  extract_verified: boolean;
  duration_ms: number;
}

export interface RemoteRuntimeRequirement {
  name: string;
  version?: string;
}

export interface RemoteRequireRequest {
  commands?: string[];
  runtimes?: RemoteRuntimeRequirement[];
  archives?: string[];
}

export interface RemoteRequireResult {
  package_manager?: string;
  package_managers: string[];
  missing_commands: string[];
  missing_runtimes: string[];
  missing_archive_tools: string[];
  install_commands: string[];
  can_install: boolean;
  probe: RemoteProbeResult;
}

export interface RemoteInstallRequest {
  package_manager?: string;
  commands?: string[];
  runtimes?: RemoteRuntimeRequirement[];
  packages?: string[];
  update_index?: boolean;
}

export interface RemoteInstallResult {
  ok: boolean;
  package_manager?: string;
  commands_run: string[];
  stdout: string;
  stderr: string;
  installed_packages: string[];
  probe?: RemoteProbeResult;
}

// ─── Mobile DevTools DTOs ────────────────────────────────────────────────────

export interface BackendStatusDto {
  platform: string;
  available: boolean;
  toolchain_version: string | null;
  tool_paths: string[];
  diagnostics: string[];
}

export interface DeviceDto {
  id: string;
  name: string;
  platform: string;
  kind: string;
  connection: string;
  state: string;
  os_version: string | null;
  can_screenshot: boolean;
  can_ui_tree: boolean;
  can_input: boolean;
  can_logs: boolean;
  can_install: boolean;
}

export interface UiSnapshotSummaryDto {
  snapshot_id: string;
  device_id: string;
  node_count: number;
  max_depth: number;
  root_node_id: string;
  captured_at_ms: number;
}

export interface Bounds {
  x: number;
  y: number;
  width: number;
  height: number;
}

export type UiRole =
  | "page"
  | "button"
  | "text"
  | "text_box"
  | "password"
  | "image"
  | "list"
  | "list_item"
  | "checkbox"
  | "switch"
  | "dialog"
  | "web_view"
  | "unknown";

export type UiNodeSource = "android_ui_automator" | "ios_xctest" | "app_sdk";

export interface UiNode {
  node_id: string;
  parent_id: string | null;
  role: UiRole;
  text: string | null;
  label: string | null;
  accessibility_id: string | null;
  bounds: Bounds;
  visible: boolean;
  enabled: boolean;
  clickable: boolean;
  editable: boolean;
  children: string[];
  source: UiNodeSource;
}

export interface UiSnapshot {
  snapshot_id: string;
  device_id: string;
  root_node_id: string;
  nodes: UiNode[];
  captured_at_ms: number;
}

export interface ArtifactRefDto {
  artifact_id: string;
  mime: string;
  size_bytes: number;
  sha256?: string;
  storage_path: string;
}

export interface AvdInfo {
  name: string;
  path?: string;
  target?: string;
  running: boolean;
  serial?: string;
}

export interface NetworkRequest {
  method: string;
  url: string;
  headers: Record<string, string>;
  body: string | null;
  content_type: string | null;
}

export interface NetworkResponse {
  status_code: number;
  status_text: string;
  headers: Record<string, string>;
  body: string | null;
  content_type: string | null;
}

export interface NetworkRecord {
  record_id: string;
  device_id: string;
  package: string | null;
  request: NetworkRequest;
  response: NetworkResponse | null;
  timestamp_ms: number;
  duration_ms: number | null;
}

export type InputAction =
  | { tap: { x: number; y: number } }
  | { long_press: { x: number; y: number; duration_ms: number } }
  | { swipe: { x1: number; y1: number; x2: number; y2: number; duration_ms: number } }
  | { input_text: { text: string } }
  | { press_back: Record<string, never> };

export interface InputResult {
  accepted: boolean;
}

export interface LogRecord {
  timestamp_ms: number;
  level: string;
  tag?: string;
  message: string;
}

export interface LogPage {
  device_id: string;
  records: LogRecord[];
  truncated: boolean;
}

// DAG Execution types for plan_execute tool visualization
export type { DagNodeStatus, DagNode, DagExecution, DagStatusUpdate } from './types/dag';
