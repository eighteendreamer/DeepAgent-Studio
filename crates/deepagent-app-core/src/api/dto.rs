//! Serializable DTOs — the stable contract between the kernel and the UI.
//!
//! These are plain, `serde`-friendly shapes the frontend (Tauri/web) consumes.
//! Keeping them separate from internal kernel types means the UI never depends
//! on kernel internals and the wire format stays stable as internals evolve.

use serde::{Deserialize, Serialize};

/// Summary of a session for the sidebar list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionSummaryDto {
    /// Session id (string form).
    pub id: String,
    /// The project this session belongs to (folder name for display), or null.
    pub project: Option<String>,
    /// Optional title.
    pub title: Option<String>,
    /// Run mode label (normal / resumed / remote / …).
    pub mode: String,
    /// Created-at, Unix ms.
    pub created_at: i64,
    /// Updated-at, Unix ms.
    pub updated_at: i64,
    /// Whether the session has ended.
    pub ended: bool,
    /// Whether this session is pinned to the top of the sidebar.
    pub pinned: bool,
}

/// One full-text conversation match shown by the existing session picker.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionSearchHitDto {
    /// Existing sidebar/session summary projection.
    pub session: SessionSummaryDto,
    /// Exact event position used when reconstructing the result.
    pub sequence: u64,
    /// Message role when applicable.
    pub role: Option<String>,
    /// Match timestamp, Unix ms.
    pub timestamp: i64,
    /// Short excerpt read from the authoritative session file.
    pub snippet: String,
}

/// Versioned UI search envelope. An empty list is not evidence of a complete
/// search when an authority file was unavailable. No source paths/errors leak.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionSearchReportDto {
    pub version: u32,
    pub complete: bool,
    /// Indexed matches versus an explicit attempt to validate the visible scope.
    #[serde(default)]
    pub validation: String,
    pub results: Vec<SessionSearchHitDto>,
    pub unavailable: Vec<SessionSearchIssueDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionSearchIssueDto {
    pub session_id: String,
    pub kind: String,
}

/// Durable UI preferences bound to a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionUiPrefsDto {
    /// Whether the environment info panel may auto-open when new outputs appear.
    pub env_panel_auto_open: bool,
}

/// A project (a folder) the user has opened, with its session count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectDto {
    /// The project folder name (display), e.g. "小红草".
    pub name: String,
    /// The absolute project root path (stable key).
    pub path: String,
    /// Whether this project is pinned to the top of the sidebar.
    pub pinned: bool,
    /// Number of sessions under this project.
    pub session_count: u32,
    /// Most-recent session update under this project, Unix ms (0 if none).
    pub updated_at: i64,
}

/// Current Git state for one opened project/worktree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitProjectStatusDto {
    /// Project path that was queried.
    pub project_path: String,
    /// Repository root if the project is inside a Git work tree.
    pub repo_root: Option<String>,
    /// Stable repository/worktree group id for multi-project grouping.
    pub repo_id: Option<String>,
    /// Whether `project_path` is inside a Git work tree.
    pub is_repo: bool,
    /// Current branch, or short commit id in detached HEAD state.
    pub current_branch: Option<String>,
    /// True when HEAD is detached.
    pub detached_head: bool,
    /// Upstream tracking branch, when configured.
    pub upstream: Option<String>,
    /// Commits ahead of upstream.
    pub ahead: u32,
    /// Commits behind upstream.
    pub behind: u32,
    /// True when staged/unstaged/untracked/conflicted files exist.
    pub has_changes: bool,
    /// Number of files with changes.
    pub files_changed: u32,
    /// Added lines across the working tree diff.
    pub additions: u32,
    /// Deleted lines across the working tree diff.
    pub deletions: u32,
    /// `merge` or `apply` while an interactive/non-interactive rebase is active.
    pub rebase_state: Option<String>,
    /// True while a merge is in progress.
    pub merge_state: bool,
    /// Whether GitHub CLI is available on PATH.
    pub gh_available: bool,
}

/// One Git branch row for a branch popup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitBranchDto {
    /// Display branch name, e.g. `main` or `origin/main`.
    pub name: String,
    /// Full ref name, e.g. `refs/heads/main`.
    pub full_name: String,
    /// `local` or `remote`.
    pub kind: String,
    /// Whether this is the active branch for the queried worktree.
    pub current: bool,
    /// Upstream tracking branch for local refs.
    pub upstream: Option<String>,
    /// Commits ahead of upstream for local refs.
    pub ahead: u32,
    /// Commits behind upstream for local refs.
    pub behind: u32,
    /// Short head commit id.
    pub commit: Option<String>,
    /// Commit subject.
    pub subject: Option<String>,
    /// Path of a worktree using this local branch, when Git reports one.
    pub worktree_path: Option<String>,
}

/// One changed file row in the Git changes panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitChangedFileDto {
    /// Relative path in the repository.
    pub path: String,
    /// Optional previous path for renames/copies.
    pub old_path: Option<String>,
    /// Two-column porcelain status, e.g. `M `, ` M`, `??`, `UU`.
    pub status: String,
    /// Coarse group: staged / unstaged / untracked / conflicted.
    pub category: String,
    /// Added lines for this path, when available.
    pub additions: u32,
    /// Deleted lines for this path, when available.
    pub deletions: u32,
    /// Additive UI field: false means binary, unreadable or otherwise uncounted.
    #[serde(default)]
    pub line_stats_available: bool,
}

/// Working tree changes for a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitChangesDto {
    /// UI contract v1 adds explicit line-stat availability; legacy payloads are v0.
    #[serde(default)]
    pub version: u8,
    pub project_path: String,
    pub repo_root: Option<String>,
    pub is_repo: bool,
    pub files: Vec<GitChangedFileDto>,
    pub additions: u32,
    pub deletions: u32,
}

/// Unified diff text for one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitDiffDto {
    pub project_path: String,
    pub repo_root: Option<String>,
    pub file_path: String,
    pub staged: bool,
    pub is_repo: bool,
    pub text: String,
    pub truncated: bool,
}

/// One changed file in a commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitCommitFileDto {
    pub path: String,
    pub old_path: Option<String>,
    pub status: String,
    pub additions: u32,
    pub deletions: u32,
}

/// One row in the Git Log view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitLogEntryDto {
    pub hash: String,
    pub full_hash: String,
    pub parents: Vec<String>,
    pub author_name: String,
    pub author_email: String,
    pub date: String,
    pub refs: Vec<String>,
    pub subject: String,
    pub files: Vec<GitCommitFileDto>,
}

/// One commit that would be pushed to the configured upstream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitPushCommitDto {
    pub hash: String,
    pub full_hash: String,
    pub author_name: String,
    pub date: String,
    pub subject: String,
}

/// Safe preview payload for a push operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitPushPreviewDto {
    pub project_path: String,
    pub repo_root: Option<String>,
    pub is_repo: bool,
    pub current_branch: Option<String>,
    pub upstream: Option<String>,
    pub remote: Option<String>,
    pub remote_branch: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub commits: Vec<GitPushCommitDto>,
    /// Present when pushing should be blocked until the user fixes the state.
    pub blocked_reason: Option<String>,
}

/// One pre-push risk finding. This is intentionally advisory and read-only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitPushRiskItemDto {
    /// `high`, `medium`, or `low`.
    pub severity: String,
    /// Stable category such as `secret`, `large_file`, `debug_log`, or `binary_file`.
    pub category: String,
    pub title: String,
    pub detail: String,
    pub file_path: Option<String>,
}

/// Local pre-push risk scan over outgoing commits/diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitPushRiskScanDto {
    pub project_path: String,
    pub repo_root: Option<String>,
    pub is_repo: bool,
    pub current_branch: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub scanned_files: u32,
    pub risks: Vec<GitPushRiskItemDto>,
    /// Present when scanning cannot run because pushing itself is not currently valid.
    pub blocked_reason: Option<String>,
}

/// One commit that exists on exactly one side of a ref comparison.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitCompareCommitDto {
    /// `base` when the commit is only in `base_ref`, `target` when only in `target_ref`.
    pub side: String,
    pub hash: String,
    pub full_hash: String,
    pub author_name: String,
    pub date: String,
    pub subject: String,
}

/// Safe read-only comparison between two refs in one repository/worktree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitRefCompareDto {
    pub project_path: String,
    pub repo_root: Option<String>,
    pub is_repo: bool,
    pub base_ref: String,
    pub target_ref: String,
    pub merge_base: Option<String>,
    /// Commits on `target_ref` that are not on `base_ref`.
    pub ahead: u32,
    /// Commits on `base_ref` that are not on `target_ref`.
    pub behind: u32,
    pub commits: Vec<GitCompareCommitDto>,
    pub files: Vec<GitCommitFileDto>,
    /// Present when comparison should be blocked until the user fixes the input/state.
    pub blocked_reason: Option<String>,
}

/// One project/worktree target selected for a batch Git action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitBatchCommitTargetDto {
    pub project_path: String,
    /// Optional per-project commit message override.
    pub message: Option<String>,
}

/// Read-only preview row for a project selected in the batch commit/upload UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitBatchCommitPreviewItemDto {
    pub project_path: String,
    pub repo_root: Option<String>,
    pub is_repo: bool,
    pub current_branch: Option<String>,
    pub files_changed: u32,
    pub staged_files: u32,
    pub additions: u32,
    pub deletions: u32,
    pub ahead: u32,
    pub behind: u32,
    pub blocked_reason: Option<String>,
}

/// Result row for one project in a batch commit/upload operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitBatchProjectResultDto {
    pub project_path: String,
    pub current_branch: Option<String>,
    pub ok: bool,
    pub committed: bool,
    pub pushed: bool,
    pub skipped: bool,
    pub message: String,
    pub commit_result: Option<GitOperationResultDto>,
    pub push_result: Option<GitOperationResultDto>,
}

/// Result of a local Git operation initiated by the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitOperationResultDto {
    pub ok: bool,
    pub command: String,
    pub stdout: String,
    pub stderr: String,
}

/// Suggested commit message generated from staged changes, or all changes when
/// nothing is staged yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitCommitMessageDraftDto {
    pub project_path: String,
    pub repo_root: Option<String>,
    pub is_repo: bool,
    /// `staged` when based on staged files, `working_tree` when based on all changes.
    pub source: String,
    pub title: String,
    pub body: String,
    pub files: Vec<GitChangedFileDto>,
    /// Present when a draft cannot be produced.
    pub blocked_reason: Option<String>,
}

/// One `git worktree list --porcelain` entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitWorktreeDto {
    pub path: String,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub detached: bool,
    pub bare: bool,
}

/// A conversation hidden from the live sidebar by app-level archive state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchivedConversationDto {
    /// Session id.
    pub session_id: String,
    /// Optional session title.
    pub title: Option<String>,
    /// Project folder display name when known.
    pub project: Option<String>,
    /// Stable project path when known.
    pub project_path: Option<String>,
    /// When this conversation was archived, Unix ms.
    pub archived_at: i64,
    /// When its files were moved to the recycle area, Unix ms.
    pub deleted_at: Option<i64>,
    /// The session's last update time, Unix ms.
    pub updated_at: i64,
}

/// Result of archiving a project's visible conversations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveProjectResultDto {
    /// The project path that was archived.
    pub project_path: String,
    /// Display name for the project.
    pub project_name: String,
    /// Number of newly archived conversations.
    pub archived_count: u32,
}

/// A timeline entry for the Codex-style timeline panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineEntryDto {
    /// Stable ordering key.
    pub sequence: u64,
    /// Unix ms.
    pub timestamp: i64,
    /// Kind tag (session/task/tool/message/...).
    pub kind: String,
    /// Icon hint.
    pub icon: String,
    /// One-line label.
    pub label: String,
    /// Optional detail.
    pub detail: Option<String>,
    /// Duration ms when known.
    pub duration_ms: Option<u64>,
}

/// Aggregated session statistics for the metrics header.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionStatsDto {
    /// Total events.
    pub event_count: u64,
    /// Messages.
    pub messages: u64,
    /// Tool calls.
    pub tool_calls: u64,
    /// Tool successes.
    pub tool_successes: u64,
    /// Tool failures.
    pub tool_failures: u64,
    /// Total tool ms.
    pub total_tool_ms: u64,
    /// Tool success rate in [0,1], or null.
    pub tool_success_rate: Option<f64>,
    /// Session duration ms.
    pub duration_ms: i64,
}

/// A full session detail payload for the main view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionDetailDto {
    /// UI projection version; legacy payloads deserialize as v0.
    #[serde(default)]
    pub version: u8,
    /// Persisted project path, independent of the currently selected project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_path: Option<String>,
    /// v2 windows carry an authenticated older-page cursor; stats cover this window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_page: Option<SessionHistoryPageDto>,
    /// The session summary.
    pub summary: SessionSummaryDto,
    /// The agent timeline.
    pub timeline: Vec<TimelineEntryDto>,
    /// Aggregated stats.
    pub stats: SessionStatsDto,
    /// Reconstructed conversation projection for the main chat view. Keeping
    /// this beside the timeline lets one session-open operation replay the
    /// event log once instead of issuing a second full history read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conversation: Vec<ConversationMessageDto>,
    /// Last durable model-Surface projection, restored through the existing
    /// detail query. Older sessions and payloads may have no snapshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_usage: Option<deepagent_context::ContextUsageSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionHistoryPageDto {
    pub older_cursor: Option<String>,
    pub generation: u64,
    pub through_bytes: u64,
    pub first_sequence: u64,
    pub last_sequence: u64,
    pub stats_scope: String,
}

/// One ordered segment of a reconstructed assistant/user turn, mirroring the
/// live chat's `MessagePart` so a returned-to session renders with the same
/// styled tool cards / reasoning / text (not flattened timeline lines).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum ConversationPartDto {
    /// Visible assistant/user text.
    Text {
        /// The text content.
        text: String,
    },
    /// Thinking-Mode reasoning trace.
    Reasoning {
        /// The reasoning text.
        text: String,
    },
    /// A tool call card (request + completion folded together).
    Tool {
        /// Correlation id.
        call_id: String,
        /// Tool name.
        name: String,
        /// JSON-stringified arguments (pretty).
        args: String,
        /// Status: "ok" | "error" (completed) or "running" (no completion seen).
        status: String,
        /// Wall-clock duration ms when known.
        duration_ms: Option<u64>,
        /// One-line result/error summary.
        detail: Option<String>,
        /// Raw tool output, when available. The UI uses this for richer tool
        /// cards (for example, web_search provider diagnostics) while keeping
        /// `detail` as a compact fallback.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<serde_json::Value>,
        /// Image references from the durable tool result. Binary data stays in the attachment store.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<deepagent_core::message::MessageAttachment>,
        /// Coarse UI category for row-based rendering.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_kind: Option<String>,
        /// Primary file path / URL / target, when known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file_path: Option<String>,
        /// Compact one-line row summary.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
        /// Lightweight structured UI hints.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        meta: Option<serde_json::Value>,
    },
    /// A durable compaction boundary: everything before it is represented to the
    /// model by the summary. Projected only from `ContextCompacted` records that
    /// carry a `summary`; metrics-only records (micro-compaction) are internal
    /// accounting and render nothing.
    CompactBoundary {
        /// Tokens in the model-facing view before compaction.
        tokens_before: u64,
        /// Tokens after it, summary included.
        tokens_after: u64,
        /// `session_memory` | `model` | ...: what supplied the summary.
        strategy: String,
        /// What the earlier turns were folded into. The row is only emitted for
        /// a real boundary, so the text is always there for the user to check
        /// that compaction did not eat their thread.
        summary: String,
        /// First event sequence still shown verbatim, when recorded.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        first_kept_sequence: Option<u64>,
    },
    /// Relevant long-term memories surfaced into this turn.
    Memories {
        /// How many entries were injected.
        count: usize,
        /// Their ids, for dedup display and click-through.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        ids: Vec<String>,
        /// How long the recall took.
        #[serde(default, skip_serializing_if = "is_zero_u64")]
        latency_ms: u64,
    },
}

fn is_zero_u64(value: &u64) -> bool {
    *value == 0
}

/// A reconstructed conversation message (user or assistant) for replaying a
/// session with full styling.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConversationMessageDto {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<ConversationTurnDto>,
    /// "user" or "assistant".
    pub role: String,
    /// Flat text mirror (for user turns / copy / fallback).
    pub content: String,
    /// Attachments parsed from a user turn's persisted attachment context.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<AttachmentDto>,
    /// Ordered parts (assistant turns carry reasoning / tool / text in order).
    pub parts: Vec<ConversationPartDto>,
    /// Persisted token usage for this turn, when recorded (assistant turns).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<ConversationUsageDto>,
}

/// Versioned UI projection of an existing task/run; never a second run state store.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConversationTurnDto {
    pub version: u8,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_answer: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subagents: Vec<SubagentSummaryDto>,
}

/// Child lifecycle projected from the owning parent run's durable events.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubagentSummaryDto {
    pub id: String,
    pub parent_run_id: String,
    pub description: String,
    pub agent_type: String,
    pub state: String,
    pub summary: Option<String>,
    pub duration_ms: Option<u64>,
}

/// A read-only desktop projection. Model context and transcript paths are not returned.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubagentConversationDto {
    pub version: u8,
    pub agent: SubagentSummaryDto,
    pub assignment: Option<String>,
    pub parts: Vec<ConversationPartDto>,
}

/// One explicit provider-usage view. A turn total sums all billed requests,
/// while `last_request` is the newest request gauge, matching the split used
/// by DeepSeek Harness's attempt aggregate and last sample projection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConversationUsageBucketsDto {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    #[serde(default)]
    pub reasoning_tokens: u32,
    pub total_tokens: u32,
    pub prompt_cache_hit_tokens: u32,
    pub prompt_cache_miss_tokens: u32,
}

/// Persisted per-turn token usage + duration (mirrors `UsageRecorded`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConversationUsageDto {
    /// Latest-request prompt (input) gauge kept for legacy consumers.
    pub prompt_tokens: u32,
    /// Turn-total completion (output) tokens across all billed requests.
    pub completion_tokens: u32,
    /// Turn-total reasoning tokens already included in completion tokens.
    #[serde(default)]
    pub reasoning_tokens: u32,
    /// Latest-request total gauge kept for legacy consumers.
    pub total_tokens: u32,
    /// Prompt tokens served from the context cache.
    pub prompt_cache_hit_tokens: u32,
    /// Prompt tokens NOT served from cache.
    pub prompt_cache_miss_tokens: u32,
    /// Wall-clock run duration in milliseconds.
    pub duration_ms: u64,
    /// Raw Responses usage object(s) returned by the provider, if present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_responses_usage: Option<serde_json::Value>,
    /// Backend-computed USD cost for this assistant turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    /// Usage from the newest physical provider request, when the runtime can
    /// prove request-level fields separately from the aggregate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_request: Option<ConversationUsageBucketsDto>,
    /// Exact aggregate across all provider requests in this turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_total: Option<ConversationUsageBucketsDto>,
}

/// A command-palette action the UI can present and dispatch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandDto {
    /// Stable command id (e.g. "session.new").
    pub id: String,
    /// Display title.
    pub title: String,
    /// Short explanation shown in command pickers.
    pub description: String,
    /// Grouping category (e.g. "Session", "View").
    pub category: String,
    /// Optional keyboard shortcut hint.
    pub shortcut: Option<String>,
}

/// A pending tool approval awaiting a human decision (high-risk tool gate).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalRequestDto {
    /// Correlates the decision back to the blocked tool call.
    pub call_id: String,
    /// The tool name.
    pub tool: String,
    /// Risk label (e.g. "high").
    pub risk: String,
    /// Pretty-printed arguments for review.
    pub arguments: String,
    /// Why approval is required.
    pub reason: String,
    /// Scopes the answer may widen to (`single_call` / `tool_session` /
    /// `command_prefix`), so a client draws exactly what the gate will honor.
    #[serde(default)]
    pub scopes: Vec<String>,
    /// The rule a `command_prefix` answer would store (`git status`), so the
    /// human can see the reach of a standing allowance before granting it.
    #[serde(default)]
    pub command_prefix: Option<String>,
}

/// A question set `ask_user_question` put in front of the user. The run stays
/// blocked on it until [`PendingQuestions::resolve`](crate::question_bridge::PendingQuestions::resolve)
/// answers `question_id`; there is no deadline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionRequestDto {
    /// Correlates the answer back to the blocked tool call.
    pub question_id: String,
    /// Session that owns the blocked tool call. Desktop uses this to keep the
    /// question card scoped to the active conversation.
    pub session_id: String,
    /// The questions and options exactly as the model supplied them.
    pub questions: Vec<deepagent_builtins::Question>,
}

/// Result of forking a session: identifies the new branch and how much of the
/// source timeline it copied.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForkResultDto {
    /// The new (forked) session id.
    pub new_session_id: String,
    /// The source session id the fork branched from.
    pub source_session_id: String,
    /// The sequence number the fork was taken at (inclusive).
    pub forked_at: u64,
    /// Workspace paths restored from run checkpoints while forking.
    #[serde(default)]
    pub restored_paths: Vec<String>,
}

/// Result of rewinding a session in place.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RewindResultDto {
    /// The session that was rewound.
    pub session_id: String,
    /// Sequence number kept through (inclusive).
    pub kept_through: u64,
    /// Number of events discarded by the rewind.
    pub events_removed: u64,
    /// Workspace paths restored from run checkpoints while rewinding.
    #[serde(default)]
    pub restored_paths: Vec<String>,
}

/// A run that has no durable terminal record in the backend.
///
/// This is deliberately smaller than the recovery result: a WebView reload
/// must reattach to the live run, not mark it failed or invent a new run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActiveRunDto {
    pub run_id: String,
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    pub state: String,
    pub created_at: i64,
    pub updated_at: i64,
}

/// One unfinished kernel run recovered during startup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunRecoveryDto {
    pub run_id: String,
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    pub previous_state: String,
    pub terminal_kind: String,
    pub terminal_reason: String,
    /// Read-only interruption classification from the session log (Claude Code
    /// `detectTurnInterruption` parity): `interrupted_prompt` when the user's
    /// prompt never got a reply, `interrupted_turn` when the run died mid-turn
    /// (a tool call has no completing assistant reply). `None` when the run
    /// ended cleanly between turns, has no decisive event, or cannot be
    /// attributed to exactly one run/task. Never borrows another turn's cause.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interruption: Option<String>,
}

/// An exported session transcript ready for the UI to save.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranscriptDto {
    /// The session id.
    pub session_id: String,
    /// Format label ("markdown" / "json").
    pub format: String,
    /// Suggested file extension ("md" / "json").
    pub extension: String,
    /// The rendered transcript content.
    pub content: String,
}

/// Identifies the active project: the working-directory the agent operates in.
/// The UI shows the folder **name**; all agent file operations are rooted here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceInfoDto {
    /// The project folder name (last path component), e.g. "小红草".
    pub name: String,
    /// The absolute project root path.
    pub path: String,
}

/// The result of running a one-shot terminal command in the active project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalResultDto {
    /// The command that was run.
    pub command: String,
    /// The working directory it ran in (the active project root).
    pub cwd: String,
    /// Exit code (null if killed by signal).
    pub exit_code: Option<i32>,
    /// Captured stdout.
    pub stdout: String,
    /// Captured stderr.
    pub stderr: String,
    /// True when the command was refused as dangerous (needs approval) and not
    /// executed at all.
    pub blocked: bool,
}

/// Metadata about a file selected for preview (office-agent file preview).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewMetadataDto {
    /// Absolute path of the file.
    pub path: String,
    /// File name (last path component).
    pub name: String,
    /// Lowercased extension without the dot (e.g. "docx"), empty if none.
    pub ext: String,
    /// Size in bytes.
    pub size_bytes: u64,
    /// Classified kind: "text" | "image" | "pdf" | "docx" | "xlsx" | "pptx"
    /// | "csv" | "unknown".
    pub kind: String,
}

/// One sheet's preview (first N rows) for an xlsx workbook.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetPreviewDto {
    /// Sheet name.
    pub name: String,
    /// First N rows, each a list of cell strings.
    pub rows: Vec<Vec<String>>,
    /// True when more rows exist beyond the previewed window.
    pub truncated: bool,
}

/// The result of extracting a previewable representation of a file.
///
/// Tier C (pure-Rust) preview: text for text/markdown/json/csv/docx/pptx/pdf,
/// sheet tables for xlsx. Images carry no text — the frontend renders them
/// directly from `metadata.path`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewResultDto {
    /// File metadata (includes the classified `kind`).
    pub metadata: PreviewMetadataDto,
    /// Extracted text content when applicable (None for images / xlsx).
    pub text: Option<String>,
    /// Sheet previews for xlsx workbooks (None otherwise).
    pub sheets: Option<Vec<SheetPreviewDto>>,
    /// True when `text` was truncated to the preview byte cap.
    pub truncated: bool,
    /// Optional human-readable note (e.g. "rendered as text fallback").
    pub message: Option<String>,
}

// ---- composer attachments -------------------------------------------------

/// Attachment payload sent from the desktop composer into the app backend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentIngestDto {
    /// Optional frontend-generated id. A backend id is generated when omitted.
    /// Supplied identities must be nonempty ordinary ASCII storage components;
    /// they are validated, never rewritten into another attachment identity.
    pub id: Option<String>,
    /// Optional session id. Missing values are stored under the pending bucket.
    /// Supplied values follow the same identity rules as `id` (empty is invalid).
    pub session_id: Option<String>,
    /// "text" | "image" | "file".
    pub kind: String,
    /// Original display name.
    pub name: String,
    /// MIME type reported by the browser/OS.
    pub mime: String,
    /// "paste" | "drop" | "picker".
    pub source: String,
    /// Optional source path when the frontend has an OS path.
    pub local_path: Option<String>,
    /// Optional data URL for pasted/dragged/selected content.
    pub data_url: Option<String>,
    /// Optional plain text body for long pasted text.
    pub text: Option<String>,
}

/// Persisted attachment metadata plus extracted model-readable text when
/// available.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentDto {
    pub id: String,
    pub session_id: Option<String>,
    pub kind: String,
    pub name: String,
    pub mime: String,
    pub size_bytes: u64,
    pub source: String,
    pub storage_dir: String,
    pub original_path: Option<String>,
    pub extracted_text: Option<String>,
    pub preview: Option<PreviewResultDto>,
    pub sha256: Option<String>,
    pub status: String,
    pub message: Option<String>,
}

/// A tool call completed before the main chat model starts. The UI uses this
/// for first-class persisted preparation steps and their historical replay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreflightToolCallDto {
    pub call_id: String,
    pub name: String,
    pub arguments: serde_json::Value,
    pub ok: bool,
    pub output: serde_json::Value,
    pub duration_ms: u64,
}

// ---- managed runtimes (office-agent RuntimeService) -----------------------

/// Status of one managed runtime (downloadable, installed into the app data
/// runtimes dir). Surfaced by `runtime_list` / `runtime_status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeStatusDto {
    /// Stable id, e.g. "whisper-base" / "pdfium" / "pandoc".
    pub id: String,
    /// Human-readable name.
    pub name: String,
    /// Version label.
    pub version: String,
    /// Capability this runtime provides, e.g. "speech-model" / "pdf-render".
    pub capability: String,
    /// Logical resource family used to group downloadable variants in the UI.
    #[serde(default)]
    pub family: String,
    /// Approximate download size in bytes (for the consent prompt).
    pub size_bytes: u64,
    /// True when installed and present on disk.
    pub installed: bool,
    /// True when this executable runtime is the user's selected managed default.
    #[serde(default)]
    pub is_default: bool,
    /// True when the resource is installed in DeepAgent's managed directory.
    #[serde(default)]
    pub managed_installed: bool,
    /// True when a usable installation is available from the host system/PATH.
    #[serde(default)]
    pub system_available: bool,
    /// Version reported by a host-system installation, when available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_version: Option<String>,
    /// Whether this runtime has an artifact for the current platform.
    pub available_for_platform: bool,
    /// Existing registry integrity metadata (checksum pin, immutable snapshot,
    /// or installer policy). Informational; false does not block single-file
    /// downloads, and a local first-use observation does not change this flag.
    pub checksum_pinned: bool,
    /// Absolute install path when installed, else null.
    pub install_path: Option<String>,
    /// "active" when installed under the writable runtime root, "fallback"
    /// when found through a legacy read-only lookup root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maintenance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_size_bytes: Option<u64>,
}

/// Runtime root paths used by the managed-runtime service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeRootsDto {
    /// Writable root used for new downloads/installs.
    pub active_root: String,
    /// Read-only compatibility roots searched after the active root.
    pub fallback_roots: Vec<String>,
}

/// Progress event payload for a runtime download (emitted as `runtime:progress`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeProgressDto {
    /// The runtime id being installed.
    pub id: String,
    /// Bytes downloaded so far.
    pub downloaded: u64,
    /// Total bytes when known (from Content-Length), else null.
    pub total: Option<u64>,
    /// Phase label: "downloading" | "verifying" | "extracting" | "done" | "error".
    pub phase: String,
}

// ---- recording + transcription (office-agent) -----------------------------

/// A recording session's lifecycle state for the recording panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordingSessionDto {
    /// Opaque session id.
    pub id: String,
    /// Status: "idle" | "recording" | "paused" | "transcribing" | "done" | "error".
    pub status: String,
    /// When recording started, Unix ms.
    pub started_at: i64,
    /// Elapsed duration in ms (set on stop).
    pub duration_ms: u64,
    /// Absolute path of the captured WAV, when available.
    pub audio_path: Option<String>,
    /// Absolute path of the transcript JSON, when available.
    pub transcript_path: Option<String>,
    /// Human-readable error message when `status == "error"`.
    pub error: Option<String>,
}

/// One transcript segment (mirrors the planned TranscriptSegment).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranscriptSegmentDto {
    /// Segment start, ms from the recording start.
    pub start_ms: u64,
    /// Segment end, ms from the recording start.
    pub end_ms: u64,
    /// Recognized text.
    pub text: String,
    /// Optional speaker label.
    pub speaker: Option<String>,
    /// Optional confidence in [0,1].
    pub confidence: Option<f32>,
}

/// Canonical persisted transcript envelope. Legacy transcript files containing
/// only a segment array remain readable by the speech service.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranscriptDocumentDto {
    pub version: String,
    pub language: String,
    pub duration_ms: u64,
    pub segments: Vec<TranscriptSegmentDto>,
}

/// Incremental transcript update emitted while a recording is still active.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveTranscriptUpdateDto {
    pub session_id: String,
    pub segments: Vec<TranscriptSegmentDto>,
}

/// Result of a PDF render request (office-agent). Tier R returns page image
/// paths; Tier C returns extracted text with a note that pdfium is needed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PdfRenderResultDto {
    /// True when pages were rasterized (pdfium installed + feature enabled).
    pub rendered: bool,
    /// Absolute paths of rendered page PNGs (empty when not rendered).
    pub pages: Vec<String>,
    /// Extracted text (Tier C degrade) when pages were not rendered.
    pub text: Option<String>,
    /// Human-readable note (e.g. "install pdfium to render pages").
    pub message: Option<String>,
}
