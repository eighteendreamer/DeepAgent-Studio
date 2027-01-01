//! Tool result budgeting and persistence.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use deepagent_tools::ToolOutput;
use sha2::{Digest, Sha256};

const DEFAULT_MAX_TOOL_RESULT_TOKENS: usize = 12_000;
const DEFAULT_PREVIEW_TOKENS: usize = 6_000;
const CHARS_PER_TOKEN: usize = 4;
/// Window-scaled budgets: the default cap grows with the model context window
/// so large-window models are not starved by a fixed 12K limit. One 32nd of
/// the window keeps a single tool result far below the attention-precision
/// range even on 1M-token models, while small windows keep the legacy floor.
const WINDOW_SCALE_DIVISOR: usize = 32;
const WINDOW_SCALED_MAX_TOOL_RESULT_TOKENS: usize = 48_000;

/// Runtime configuration for model-visible tool result budgets.
#[derive(Debug, Clone)]
pub struct ToolResultBudgetConfig {
    /// Default maximum estimated tokens before a result is truncated. Used
    /// verbatim when [`Self::context_window`] is `None`; otherwise it is the
    /// floor of the window-scaled limit.
    pub max_tokens: usize,
    /// Preview size, in estimated tokens, shown after truncation.
    pub preview_tokens: usize,
    /// Optional per-tool maximum estimated tokens.
    pub per_tool_max_tokens: BTreeMap<String, usize>,
    /// Model context window, when known. Enables window-scaled budgets:
    /// `limit = clamp(window / 32, max_tokens, 48_000)`.
    pub context_window: Option<usize>,
    /// Base directory where full tool results are saved.
    pub output_dir: PathBuf,
}

impl Default for ToolResultBudgetConfig {
    fn default() -> Self {
        Self {
            max_tokens: DEFAULT_MAX_TOOL_RESULT_TOKENS,
            preview_tokens: DEFAULT_PREVIEW_TOKENS,
            per_tool_max_tokens: BTreeMap::new(),
            context_window: None,
            output_dir: std::env::temp_dir()
                .join("deepagent-studio")
                .join("tool_results"),
        }
    }
}

impl ToolResultBudgetConfig {
    /// Window-scaled default limits: `(max_tokens, preview_tokens)`.
    ///
    /// Without a known context window this is the configured legacy pair.
    /// With one, the limit scales linearly with the window between the
    /// configured floor and [`WINDOW_SCALED_MAX_TOOL_RESULT_TOKENS`], and the
    /// preview always stays at half the effective limit.
    fn scaled_limits(&self) -> (usize, usize) {
        let Some(window) = self.context_window else {
            return (self.max_tokens.max(1), self.preview_tokens.max(1));
        };
        let max = (window / WINDOW_SCALE_DIVISOR)
            .clamp(self.max_tokens.max(1), WINDOW_SCALED_MAX_TOOL_RESULT_TOKENS);
        let preview = (max / 2).max(self.preview_tokens.max(1));
        (max, preview)
    }

    /// Return the token limit for `tool_name`. A per-tool override always
    /// wins; otherwise the window-scaled default applies.
    pub fn limit_for(&self, tool_name: &str) -> usize {
        self.per_tool_max_tokens
            .get(tool_name)
            .copied()
            .unwrap_or_else(|| self.scaled_limits().0)
            .max(1)
    }

    /// Return the preview token budget shown after truncation. The preview
    /// tracks the window-scaled default limit, not per-tool overrides.
    fn preview_for(&self) -> usize {
        self.scaled_limits().1
    }

    /// Allocate a fresh result identity, even when a provider reuses a call id
    /// within one session. Opaque ids cannot become path components or collide
    /// after lossy sanitization. The final path is published without overwrite.
    pub fn result_path(&self, call_id: &str) -> PathBuf {
        self.session_result_path("", call_id)
    }

    fn session_result_path(&self, session_id: &str, call_id: &str) -> PathBuf {
        self.output_dir.join(format!(
            "tool_result_{}_{}_{}.json",
            identity_hash(session_id),
            identity_hash(call_id),
            uuid::Uuid::new_v4().simple()
        ))
    }
}

pub(crate) struct SavedToolResult {
    pub(crate) id: String,
    pub(crate) path: PathBuf,
    pub(crate) byte_size: i64,
    pub(crate) digest: String,
}

/// The model-visible representation of a tool result.
///
/// Full output is kept in the artifact store when it is too large. The live
/// conversation only carries one of these bounded surfaces, so compaction and
/// execution use the same vocabulary instead of inventing independent marker
/// strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolResultSurface {
    FullPreview {
        text: String,
    },
    BoundedPreview {
        head: String,
        tail: String,
        omitted_chars: usize,
    },
    ExecutionReceipt(ToolExecutionReceipt),
    ArtifactReference {
        artifact_id: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ToolExecutionReceipt {
    pub tool_name: String,
    pub call_id: String,
    pub ok: bool,
    pub exit_code: Option<i32>,
    pub duration_ms: Option<u64>,
    #[serde(default)]
    pub timed_out: Option<bool>,
    pub output_bytes: usize,
    pub truncated: bool,
    pub artifact_id: Option<String>,
    pub head_preview: Option<String>,
    pub tail_preview: Option<String>,
}

impl ToolResultSurface {
    pub fn bounded(text: &str, max_chars: usize) -> Self {
        let chars = text.chars().count();
        if chars <= max_chars {
            return Self::FullPreview {
                text: text.to_owned(),
            };
        }
        let marker_chars = "\n... [middle omitted] ...\n".chars().count();
        let available = max_chars.saturating_sub(marker_chars);
        let head_chars = available.div_ceil(2);
        let tail_chars = available.saturating_sub(head_chars);
        let head = text.chars().take(head_chars).collect();
        let tail = if tail_chars == 0 {
            String::new()
        } else {
            text.chars()
                .skip(chars.saturating_sub(tail_chars))
                .collect()
        };
        Self::BoundedPreview {
            head,
            tail,
            omitted_chars: chars.saturating_sub(head_chars + tail_chars),
        }
    }

    pub fn receipt(
        tool_name: impl Into<String>,
        call_id: impl Into<String>,
        ok: bool,
        output_bytes: usize,
        truncated: bool,
        artifact_id: Option<String>,
        preview: Option<&Self>,
    ) -> Self {
        let (head_preview, tail_preview) = match preview {
            Some(Self::FullPreview { text }) => (Some(text.clone()), None),
            Some(Self::BoundedPreview { head, tail, .. }) => {
                (Some(head.clone()), (!tail.is_empty()).then(|| tail.clone()))
            }
            _ => (None, None),
        };
        Self::ExecutionReceipt(ToolExecutionReceipt {
            tool_name: tool_name.into(),
            call_id: call_id.into(),
            ok,
            exit_code: None,
            duration_ms: None,
            timed_out: None,
            output_bytes,
            truncated,
            artifact_id,
            head_preview,
            tail_preview,
        })
    }

    pub fn render(&self) -> String {
        match self {
            Self::FullPreview { text } => text.clone(),
            Self::BoundedPreview {
                head,
                tail,
                omitted_chars,
            } => {
                format!("{head}\n... [{omitted_chars} characters omitted] ...\n{tail}")
            }
            Self::ExecutionReceipt(receipt) => serde_json::to_string(&serde_json::json!({
                "surface": "execution_receipt",
                "tool": receipt.tool_name,
                "call_id": receipt.call_id,
                "ok": receipt.ok,
                "exit_code": receipt.exit_code,
                "duration_ms": receipt.duration_ms,
                "timed_out": receipt.timed_out,
                "output_bytes": receipt.output_bytes,
                "truncated": receipt.truncated,
                "artifact_id": receipt.artifact_id,
                "head_preview": receipt.head_preview,
                "tail_preview": receipt.tail_preview,
                "recoverability": if receipt.artifact_id.is_some() {"artifact"} else {"transcript_only"},
                "note": if receipt.artifact_id.is_some() {"full output is retained as an artifact"} else {"bounded preview of session history"}
            }))
            .unwrap_or_else(|_| "{\"surface\":\"execution_receipt\"}".to_string()),
            Self::ArtifactReference { artifact_id } => {
                serde_json::json!({"surface":"artifact_reference","artifact_id":artifact_id})
                    .to_string()
            }
        }
    }
}

// Pin only the receipt, never the raw blob or a child-session access grant.
fn artifact_retention(id: &str) -> serde_json::Value {
    serde_json::json!({"retain_across_windows":true,"retain_in_children":false,
        "retained_source":id,"history_truncation_token_limit":1024})
}

/// Convert an old model-visible tool result into the shared receipt surface.
/// This is intentionally conservative: historical records may not contain
/// duration or a provider exit code, so those fields remain absent.
pub fn execution_receipt_text(tool_name: &str, call_id: &str, ok: bool, output: &str) -> String {
    let metadata = serde_json::from_str::<serde_json::Value>(output).ok();
    if metadata
        .as_ref()
        .is_some_and(|value| value["surface"] == "execution_receipt" && value["call_id"] == call_id)
    {
        return output.to_owned();
    }
    // Native observations wrap tool JSON in status/result or status/error.
    // Decode that application envelope once here for every context consumer.
    let facts = metadata.as_ref().map(|value| {
        value
            .get("result")
            .or_else(|| value.get("error").filter(|v| v.is_object()))
            .unwrap_or(value)
    });
    let output_bytes = facts
        .and_then(|value| {
            value
                .get("output_bytes")
                .and_then(serde_json::Value::as_u64)
        })
        .map_or_else(|| output.len(), |bytes| bytes as usize);
    let artifact_id = facts.and_then(|value| {
        value
            .get("artifact_id")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    });
    let duration_ms =
        facts.and_then(|value| value.get("duration_ms").and_then(serde_json::Value::as_u64));
    let exit_code = facts.and_then(|value| {
        value
            .get("exit_code")
            .and_then(serde_json::Value::as_i64)
            .and_then(|code| i32::try_from(code).ok())
    });
    let timed_out =
        facts.and_then(|value| value.get("timed_out").and_then(serde_json::Value::as_bool));
    let ok = ok
        && !metadata
            .as_ref()
            .is_some_and(|value| value["status"] == "error")
        && !facts.is_some_and(|value| {
            value.get("ok").and_then(serde_json::Value::as_bool) == Some(false)
        })
        && !exit_code.is_some_and(|code| code != 0)
        && timed_out != Some(true);
    let preview = ToolResultSurface::bounded(output, 320);
    let mut surface = ToolResultSurface::receipt(
        tool_name,
        call_id,
        ok,
        output_bytes,
        true,
        artifact_id,
        Some(&preview),
    );
    if let ToolResultSurface::ExecutionReceipt(receipt) = &mut surface {
        receipt.duration_ms = duration_ms;
        receipt.exit_code = exit_code;
        receipt.timed_out = timed_out;
    }
    let mut receipt: serde_json::Value =
        serde_json::from_str(&surface.render()).unwrap_or_default();
    receipt["original_bytes"] = output_bytes.into();
    if let Some(policy) = facts.and_then(|v| v.get("retention")) {
        if policy["retain_across_windows"] == true
            && policy["retained_source"] == receipt["artifact_id"]
            && receipt["artifact_id"].is_string()
        {
            receipt["retention"] =
                artifact_retention(receipt["artifact_id"].as_str().unwrap_or_default());
        }
    }
    if let Some(facts) = facts {
        for key in ["sha256", "cwd"] {
            if let Some(value) = facts
                .get(key)
                .or_else(|| facts.get("execution").and_then(|e| e.get(key)))
                .and_then(|v| v.as_str())
                .filter(|s| s.len() <= 1024)
            {
                receipt[key] = value.into();
            }
        }
        if facts.get("persistence_error").is_some()
            || (facts["truncated"] == true && receipt["artifact_id"].is_null())
        {
            receipt["recoverability"] = "unrecoverable".into();
            receipt["note"] = "original output unavailable".into();
        }
    }
    receipt.to_string()
}

/// One retirement rule used by age, pressure, compaction and legacy replay.
/// It never expands a small result or recursively wraps an existing receipt.
pub fn retire_tool_result_text(
    tool_name: &str,
    call_id: &str,
    ok: bool,
    output: &str,
) -> Option<String> {
    let rendered = execution_receipt_text(tool_name, call_id, ok, output);
    (rendered.chars().count() < output.chars().count()).then_some(rendered)
}

/// Provenance travels out-of-band: arbitrary tool JSON containing `saved_path`
/// is not proof that the host created an artifact and must never be indexed or
/// admitted to an automatic deletion list.
pub(crate) struct BudgetedToolResult {
    pub(crate) output: ToolOutput,
    pub(crate) saved: Option<SavedToolResult>,
}

impl BudgetedToolResult {
    pub(crate) fn persistence_failed(&mut self, error: &str) {
        self.saved = None;
        self.output.value["saved_path"] = serde_json::Value::Null;
        self.output.value["artifact_id"] = serde_json::Value::Null;
        self.output.value["retention"] = serde_json::Value::Null;
        self.output.value["recoverability"] = "unrecoverable".into();
        self.output.value["persistence_error"] = error.into();
        self.output.value["message"] = "output truncated; full output could not be saved".into();
    }
}

/// Apply the configured budget to a tool output, persisting the original value
/// when the model-visible result would exceed the limit.
pub async fn apply_tool_result_budget(
    config: &ToolResultBudgetConfig,
    session_id: &str,
    tool_name: &str,
    call_id: &str,
    output: ToolOutput,
) -> ToolOutput {
    budget_tool_result(config, session_id, tool_name, call_id, output)
        .await
        .output
}

// A preview can cut JSON in the middle. Preserve only the small, host-owned
// execution receipt so the next model turn can follow the same recovery policy.
fn preserve_execution(source: &serde_json::Value, preview: &mut serde_json::Value) {
    if source.pointer("/execution/phases").is_some()
        || source.pointer("/execution/failed_phase").is_some()
        || source.pointer("/execution/cause").is_some()
        || source.pointer("/execution/backend").is_some()
        || source.pointer("/execution/cwd").is_some()
    {
        if let Some(receipt) = source
            .get("execution")
            .filter(|v| v.is_object() && v.to_string().len() <= 512)
        {
            preview["execution"] = receipt.clone();
        }
    }
}

pub(crate) async fn budget_tool_result(
    config: &ToolResultBudgetConfig,
    session_id: &str,
    tool_name: &str,
    call_id: &str,
    mut output: ToolOutput,
) -> BudgetedToolResult {
    if let Some(staged) = output.staged_output.take() {
        let file_path = config.session_result_path(session_id, call_id);
        let directory = config.output_dir.clone();
        let persisted = tokio::task::spawn_blocking(move || -> std::io::Result<SavedToolResult> {
            std::fs::create_dir_all(&directory)?;
            let directory = std::fs::canonicalize(directory)?;
            let path = model_readable_path(directory.join(file_path.file_name().unwrap()));
            let mut destination = tempfile::NamedTempFile::new_in(&directory)?;
            let size = staged.copy_to(destination.as_file_mut())?;
            destination.as_file().sync_all()?;
            use std::io::{Read, Seek, SeekFrom};
            destination.as_file_mut().seek(SeekFrom::Start(0))?;
            let mut digest = Sha256::new();
            let mut bytes = [0; 8192];
            loop {
                let read = destination.read(&mut bytes)?;
                if read == 0 {
                    break;
                }
                digest.update(&bytes[..read]);
            }
            let id = path
                .file_stem()
                .and_then(|name| name.to_str())
                .unwrap()
                .to_owned();
            destination
                .persist_noclobber(&path)
                .map_err(|error| error.error)?;
            Ok(SavedToolResult {
                id,
                path,
                byte_size: size as i64,
                digest: format!("sha256:{:x}", digest.finalize()),
            })
        })
        .await
        .map_err(std::io::Error::other)
        .and_then(|result| result);
        output.truncated = true;
        let preview = serde_json::to_string_pretty(&output.value).unwrap_or_default();
        let facts = output.value.clone();
        output.value = bounded_preview_value(config, tool_name, call_id, &preview);
        preserve_execution(&facts, &mut output.value);
        for field in ["exit_code", "timed_out", "cancelled", "duration_ms"] {
            if let Some(value) = facts.get(field) {
                output.value[field] = value.clone();
            }
        }
        let mut budgeted = BudgetedToolResult {
            output,
            saved: None,
        };
        match persisted {
            Ok(saved) => {
                budgeted.output.value["output_bytes"] = saved.byte_size.into();
                budgeted.output.value["original_estimated_tokens"] =
                    (saved.byte_size as usize).div_ceil(CHARS_PER_TOKEN).into();
                budgeted
                    .output
                    .value
                    .as_object_mut()
                    .unwrap()
                    .remove("omitted_chars");
                budgeted.output.value["saved_path"] = saved.path.to_string_lossy().as_ref().into();
                budgeted.output.value["artifact_id"] = saved.id.clone().into();
                budgeted.output.value["retention"] = artifact_retention(&saved.id);
                budgeted.output.value["message"] = "Complete command output saved.".into();
                budgeted.output.value["sha256"] = saved.digest.clone().into();
                budgeted.output.value["original_bytes"] = saved.byte_size.into();
                budgeted.output.value["recoverability"] = "artifact".into();
                budgeted.saved = Some(saved);
            }
            Err(error) => budgeted.persistence_failed(&error.to_string()),
        }
        return budgeted;
    }
    if output.truncated {
        return BudgetedToolResult {
            output,
            saved: None,
        };
    }

    let full_value = if output.content.is_empty() {
        output.value.clone()
    } else {
        serde_json::json!({"value":output.value,"content":output.content})
    };
    let serialized = match serde_json::to_string_pretty(&full_value) {
        Ok(s) => s,
        Err(_) => output.value.to_string(),
    };
    let estimated_tokens = estimate_tokens(&serialized);
    let max_tokens = config.limit_for(tool_name);
    if estimated_tokens <= max_tokens {
        return BudgetedToolResult {
            output,
            saved: None,
        };
    }

    let file_path = config.session_result_path(session_id, call_id);
    let persisted = persist_full_output(&config.output_dir, &file_path, &serialized).await;
    output.truncated = true;
    // Text may be offloaded, but a byte-budgeted image reference must not be
    // truncated into JSON or silently discarded by the textual token budget.
    output.content.retain(|part| {
        matches!(
            part,
            deepagent_core::tool_content::ToolResultPart::Image { .. }
        )
    });
    let mut preview = bounded_preview_value(config, tool_name, call_id, &serialized);
    preserve_execution(&output.value, &mut preview);
    output.value = preview;
    let mut budgeted = BudgetedToolResult {
        output,
        saved: None,
    };
    match persisted {
        Ok(path) => {
            let id = path
                .file_stem()
                .and_then(|name| name.to_str())
                .unwrap()
                .to_owned();
            budgeted.output.value["saved_path"] = path.to_string_lossy().as_ref().into();
            budgeted.output.value["artifact_id"] = id.clone().into();
            budgeted.output.value["retention"] = artifact_retention(&id);
            budgeted.output.value["message"] = "output truncated. Complete result saved.".into();
            let digest = format!("sha256:{:x}", Sha256::digest(serialized.as_bytes()));
            budgeted.output.value["sha256"] = digest.clone().into();
            budgeted.output.value["original_bytes"] = serialized.len().into();
            budgeted.output.value["recoverability"] = "artifact".into();
            budgeted.saved = Some(SavedToolResult {
                id,
                path,
                byte_size: serialized.len() as i64,
                digest,
            });
        }
        Err(error) => {
            tracing::warn!(tool = tool_name, call_id, %error, "full tool result persistence failed");
            budgeted.persistence_failed(&error.to_string());
        }
    }
    budgeted
}

fn bounded_preview_value(
    config: &ToolResultBudgetConfig,
    tool_name: &str,
    call_id: &str,
    serialized: &str,
) -> serde_json::Value {
    let preview_surface = ToolResultSurface::bounded(
        serialized,
        config.preview_for().saturating_mul(CHARS_PER_TOKEN),
    );
    serde_json::json!({
        "truncated": true,
        "surface": "bounded_preview",
        "tool": tool_name,
        "call_id": call_id,
        "output_bytes": serialized.len(),
        "saved_path": null,
        "original_estimated_tokens": estimate_tokens(serialized),
        "max_tokens": config.limit_for(tool_name),
        "preview": preview_surface.render(),
        "preview_head": match &preview_surface {
            ToolResultSurface::BoundedPreview { head, .. } => head,
            ToolResultSurface::FullPreview { text } => text,
            _ => "",
        },
        "preview_tail": match &preview_surface {
            ToolResultSurface::BoundedPreview { tail, .. } => tail,
            _ => "",
        },
        "omitted_chars": match &preview_surface {
            ToolResultSurface::BoundedPreview { omitted_chars, .. } => *omitted_chars,
            _ => 0,
        },
    })
}

/// Extract the saved path from a budgeted output, if one was recorded.
pub fn saved_path(output: &ToolOutput) -> Option<PathBuf> {
    output
        .value
        .get("saved_path")
        .and_then(|v| v.as_str())
        .filter(|s| !s.starts_with('<'))
        .map(PathBuf::from)
}

/// Explicitly discard unpublished temporary files. Published history assets
/// must instead be reclaimed with their owner and reference retention policy.
pub async fn cleanup_tool_result_paths(paths: Vec<PathBuf>) {
    for path in paths {
        if let Err(error) = tokio::fs::remove_file(&path).await {
            if error.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(path = %path.display(), %error, "temporary tool result cleanup failed");
            }
        }
    }
}

fn estimate_tokens(s: &str) -> usize {
    s.chars().count().div_ceil(CHARS_PER_TOKEN)
}

async fn persist_full_output(
    dir: &Path,
    file_path: &Path,
    content: &str,
) -> std::io::Result<PathBuf> {
    let dir = dir.to_owned();
    let file_name = file_path
        .file_name()
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "tool result path has no file name",
            )
        })?
        .to_owned();
    let content = content.to_owned();
    tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(&dir)?;
        // Publish and return a physical absolute root, not an unresolved alias
        // that can later be retargeted. Do not advertise an incomplete file.
        let dir = std::fs::canonicalize(dir)?;
        let path = model_readable_path(dir.join(file_name));
        if path.to_str().is_none() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "tool result path is not UTF-8",
            ));
        }
        let mut staging = tempfile::NamedTempFile::new_in(&dir)?;
        staging.write_all(content.as_bytes())?;
        staging.as_file().sync_all()?;
        let file = staging
            .persist_noclobber(&path)
            .map_err(|error| error.error)?;
        // The staged bytes were synced before publication. Do not introduce
        // a fallible post-publication step that loses the published identity.
        drop(file);
        Ok(path)
    })
    .await
    .map_err(std::io::Error::other)?
}

fn model_readable_path(path: PathBuf) -> PathBuf {
    // canonicalize returns a verbatim prefix on Windows. The confined file
    // tools compare ordinary workspace paths lexically before physical I/O.
    // Convert only when a round-trip proves the physical identity unchanged.
    #[cfg(windows)]
    if let Some(text) = path.to_str() {
        let normal = text
            .strip_prefix(r"\\?\UNC\")
            .map(|rest| PathBuf::from(format!(r"\\{rest}")))
            .or_else(|| text.strip_prefix(r"\\?\").map(PathBuf::from));
        if let Some(normal) = normal {
            // The file does not exist yet, so compare its existing parent.
            if normal
                .parent()
                .and_then(|p| std::fs::canonicalize(p).ok())
                .as_deref()
                == path.parent()
            {
                return normal;
            }
        }
    }
    path
}

fn identity_hash(input: &str) -> String {
    format!("{:x}", Sha256::digest(input.as_bytes()))[..16].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn h138_budget_preview_and_saved_artifact_exclude_client_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let config = ToolResultBudgetConfig {
            max_tokens: 8,
            preview_tokens: 4,
            output_dir: dir.path().to_owned(),
            ..Default::default()
        };
        let mut output = ToolOutput::success(serde_json::json!({"public":"a".repeat(400)}));
        output.client_metadata =
            Some(serde_json::json!({"mcp":{"_meta":{"detail":"h138-private-canary"}}}));
        let metadata = output.client_metadata.clone();
        let budgeted =
            budget_tool_result(&config, "session", "mcp__svc__tool", "call", output).await;
        assert!(budgeted.output.truncated);
        assert_eq!(budgeted.output.client_metadata, metadata);
        assert!(!budgeted
            .output
            .value
            .to_string()
            .contains("h138-private-canary"));
        let saved = std::fs::read_to_string(&budgeted.saved.unwrap().path).unwrap();
        assert!(saved.contains(&"a".repeat(400)));
        assert!(!saved.contains("h138-private-canary"));

        let mut small = ToolOutput::success(serde_json::json!(1));
        small.client_metadata = Some(serde_json::json!({"ui":"x".repeat(4000)}));
        let budgeted =
            budget_tool_result(&config, "session", "mcp__svc__tool", "small", small).await;
        assert!(
            !budgeted.output.truncated,
            "host metadata must not consume the model budget"
        );
        assert!(budgeted.saved.is_none());
    }

    #[tokio::test]
    async fn large_output_is_truncated_and_persisted() {
        let dir = tempfile::tempdir().unwrap();
        let config = ToolResultBudgetConfig {
            max_tokens: 4,
            preview_tokens: 2,
            output_dir: dir.path().to_path_buf(),
            ..Default::default()
        };
        let out = ToolOutput::success(serde_json::json!({
            "content": "abcdefghijklmnopqrstuvwxyz"
        }));

        let out = apply_tool_result_budget(&config, "ses_1", "bash", "call/1", out).await;

        assert!(out.truncated);
        assert_eq!(out.value["truncated"], true);
        assert!(out.value["message"]
            .as_str()
            .unwrap()
            .contains("output truncated"));
        let saved = PathBuf::from(out.value["saved_path"].as_str().unwrap());
        assert!(saved.exists());
        assert_eq!(saved.extension().unwrap(), "json");
        assert!(saved
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("tool_result_"));
        let full = tokio::fs::read_to_string(saved).await.unwrap();
        assert!(full.contains("abcdefghijklmnopqrstuvwxyz"));
    }

    #[test]
    fn bounded_surface_keeps_head_and_tail() {
        let surface = ToolResultSurface::bounded(&format!("HEAD{}TAIL", "x".repeat(100)), 40);
        let rendered = surface.render();
        assert!(rendered.contains("HEAD"));
        assert!(rendered.contains("TAIL"));
        assert!(rendered.contains("omitted"));
    }

    #[test]
    fn execution_receipt_is_small_and_contains_recovery_metadata() {
        let preview = ToolResultSurface::bounded(&"x".repeat(2_000), 64);
        let receipt = ToolResultSurface::receipt(
            "bash",
            "call-1",
            true,
            2_000,
            true,
            Some("artifact-1".to_string()),
            Some(&preview),
        );
        let text = receipt.render();
        assert!(text.contains("\"tool\":\"bash\""));
        assert!(text.contains("\"call_id\":\"call-1\""));
        assert!(text.contains("\"output_bytes\":2000"));
        assert!(text.contains("\"exit_code\":null"));
        assert!(text.contains("\"artifact_id\":\"artifact-1\""));
        assert!(!text.contains(&"x".repeat(500)));
    }

    #[tokio::test]
    async fn per_tool_limit_overrides_default() {
        let dir = tempfile::tempdir().unwrap();
        let mut per_tool = BTreeMap::new();
        per_tool.insert("grep".to_string(), 2);
        let config = ToolResultBudgetConfig {
            max_tokens: 10_000,
            preview_tokens: 2,
            per_tool_max_tokens: per_tool,
            context_window: None,
            output_dir: dir.path().to_path_buf(),
        };
        let out = ToolOutput::success(serde_json::json!({"hits": ["abcdefghi"]}));

        let out = apply_tool_result_budget(&config, "ses_1", "grep", "call_1", out).await;

        assert!(out.truncated);
        assert_eq!(out.value["max_tokens"], 2);
    }

    #[test]
    fn window_scaling_keeps_legacy_floor_and_grows_with_the_model_window() {
        // Unknown window -> legacy fixed budgets, unchanged behaviour.
        let legacy = ToolResultBudgetConfig::default();
        assert_eq!(legacy.limit_for("bash"), 12_000);

        // 128K window: window/32 = 4K is below the floor -> stays at 12K.
        let small = ToolResultBudgetConfig {
            context_window: Some(131_072),
            ..Default::default()
        };
        assert_eq!(small.limit_for("bash"), 12_000);

        // 1M window: 1_048_576 / 32 = 32_768, inside the clamp range.
        let large = ToolResultBudgetConfig {
            context_window: Some(1_048_576),
            ..Default::default()
        };
        assert_eq!(large.limit_for("bash"), 32_768);

        // Huge window clamps at the scaled cap.
        let huge = ToolResultBudgetConfig {
            context_window: Some(10_000_000),
            ..Default::default()
        };
        assert_eq!(huge.limit_for("bash"), 48_000);

        // Preview always stays at half the effective default limit.
        assert_eq!(huge.scaled_limits().1, 24_000);
        assert_eq!(small.scaled_limits().1, 6_000);

        // Per-tool overrides win over the window-scaled default.
        let mut per_tool = BTreeMap::new();
        per_tool.insert("grep".to_string(), 2_000);
        let overridden = ToolResultBudgetConfig {
            context_window: Some(1_048_576),
            per_tool_max_tokens: per_tool,
            ..Default::default()
        };
        assert_eq!(overridden.limit_for("grep"), 2_000);
        assert_eq!(overridden.limit_for("bash"), 32_768);
    }

    #[tokio::test]
    async fn window_scaled_budget_truncates_at_the_scaled_limit() {
        let dir = tempfile::tempdir().unwrap();
        // 1M window -> 32_768 token limit; build an output clearly above it.
        let config = ToolResultBudgetConfig {
            context_window: Some(1_048_576),
            output_dir: dir.path().to_path_buf(),
            ..Default::default()
        };
        // ~160KB of text = ~40K estimated tokens > 32_768, but below the
        // legacy-preview-based expectations of the small-window path.
        let payload = "x".repeat(160_000);
        let out = ToolOutput::success(serde_json::json!({ "content": payload }));
        let out = apply_tool_result_budget(&config, "ses_w", "read_file", "call_w", out).await;
        assert!(out.truncated);
        assert_eq!(out.value["max_tokens"], 32_768);
        assert_eq!(out.value["recoverability"], "artifact");
        assert!(out.value["sha256"].as_str().unwrap().starts_with("sha256:"));
        assert_eq!(out.value["original_bytes"], out.value["output_bytes"]);
    }

    #[tokio::test]
    async fn cleanup_removes_created_files() {
        let dir = tempfile::tempdir().unwrap();
        let config = ToolResultBudgetConfig {
            output_dir: dir.path().to_path_buf(),
            ..Default::default()
        };
        let file = config.result_path("call");
        tokio::fs::create_dir_all(file.parent().unwrap())
            .await
            .unwrap();
        tokio::fs::write(&file, "x").await.unwrap();

        cleanup_tool_result_paths(vec![file.clone()]).await;

        assert!(!file.exists());
    }

    #[tokio::test]
    async fn audit_same_call_id_from_two_runs_does_not_overwrite_saved_result() {
        let dir = tempfile::tempdir().unwrap();
        let config = ToolResultBudgetConfig {
            max_tokens: 2,
            preview_tokens: 1,
            output_dir: dir.path().to_path_buf(),
            ..Default::default()
        };
        let first = apply_tool_result_budget(
            &config,
            "session_a",
            "remote_tool",
            "provider_call_1",
            ToolOutput::success(serde_json::json!({"source":"run-a","tail":"AUDIT_A"})),
        )
        .await;
        let first_path = PathBuf::from(first.value["saved_path"].as_str().unwrap());
        let first_bytes = tokio::fs::read_to_string(&first_path).await.unwrap();

        let second = apply_tool_result_budget(
            &config,
            "session_b",
            "remote_tool",
            "provider_call_1",
            ToolOutput::success(serde_json::json!({"source":"run-b","tail":"AUDIT_B"})),
        )
        .await;
        let second_path = PathBuf::from(second.value["saved_path"].as_str().unwrap());
        let second_bytes = tokio::fs::read_to_string(&second_path).await.unwrap();
        eprintln!(
            "H-36 path collision: first_path={} second_path={} first_has_a={} after_second_has_b={}",
            first_path.display(),
            second_path.display(),
            first_bytes.contains("AUDIT_A"),
            second_bytes.contains("AUDIT_B")
        );

        assert_ne!(
            first_path, second_path,
            "saved result paths must be run-scoped"
        );
        assert!(first_bytes.contains("AUDIT_A"));
        assert!(second_bytes.contains("AUDIT_B"));
        assert_eq!(
            tokio::fs::read_to_string(&first_path).await.unwrap(),
            first_bytes
        );
    }

    #[tokio::test]
    async fn result_identities_are_unique_bounded_and_never_use_raw_path_components() {
        let dir = tempfile::tempdir().unwrap();
        let config = ToolResultBudgetConfig {
            max_tokens: 1,
            preview_tokens: 1,
            output_dir: dir.path().to_owned(),
            ..Default::default()
        };
        let long = "长".repeat(1000);
        let mut paths = std::collections::HashSet::new();
        for (index, id) in ["same", "same", "a/b", "a\\b", "", "CON", "../..", &long]
            .into_iter()
            .enumerate()
        {
            let value =
                serde_json::json!({"marker":format!("result-{index}"), "padding":"x".repeat(100)});
            let expected = serde_json::to_string_pretty(&value).unwrap();
            let budgeted = budget_tool_result(
                &config,
                "../../session",
                "test",
                id,
                ToolOutput::success(value),
            )
            .await;
            let saved = budgeted.saved.unwrap();
            assert!(paths.insert(saved.path.clone()));
            assert_eq!(
                std::fs::canonicalize(saved.path.parent().unwrap()).unwrap(),
                std::fs::canonicalize(dir.path()).unwrap()
            );
            assert!(saved.path.file_name().unwrap().len() < 120);
            assert_eq!(std::fs::read_to_string(&saved.path).unwrap(), expected);
            assert_eq!(saved.byte_size, expected.len() as i64);
            assert_eq!(
                saved.digest,
                format!("sha256:{:x}", Sha256::digest(expected.as_bytes()))
            );
        }
        assert_eq!(paths.len(), 8);
    }

    #[tokio::test]
    async fn failed_save_never_claims_full_output_was_persisted() {
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("not-a-directory");
        std::fs::write(&blocker, "leave me unchanged").unwrap();
        let config = ToolResultBudgetConfig {
            output_dir: blocker.clone(),
            max_tokens: 1,
            preview_tokens: 1,
            ..Default::default()
        };
        let output = apply_tool_result_budget(
            &config,
            "session",
            "test",
            "call",
            ToolOutput::success(serde_json::json!({"content":"a".repeat(100)})),
        )
        .await;
        assert!(
            output.ok,
            "storage failure must not change the underlying tool execution status"
        );
        assert!(output.truncated);
        assert!(saved_path(&output).is_none());
        assert!(output.value["persistence_error"]
            .as_str()
            .is_some_and(|error| !error.is_empty()));
        assert!(!output.value.to_string().contains("full output saved"));
        assert_eq!(
            std::fs::read_to_string(blocker).unwrap(),
            "leave me unchanged"
        );
    }

    #[tokio::test]
    async fn publication_refuses_existing_target_and_discards_staging() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("existing.json");
        std::fs::write(&target, "original bytes").unwrap();
        assert_eq!(
            persist_full_output(dir.path(), &target, "replacement bytes")
                .await
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::AlreadyExists
        );
        assert_eq!(std::fs::read_to_string(target).unwrap(), "original bytes");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[tokio::test]
    async fn tool_provided_truncation_is_not_proof_of_host_artifact_ownership() {
        let dir = tempfile::tempdir().unwrap();
        let foreign = dir.path().join("foreign.txt");
        std::fs::write(&foreign, "not owned by the budget publisher").unwrap();
        let mut output = ToolOutput::success(serde_json::json!({"saved_path":foreign}));
        output.truncated = true;
        let expected = output.value.clone();
        let config = ToolResultBudgetConfig {
            output_dir: dir.path().join("unused"),
            ..Default::default()
        };
        let result = budget_tool_result(&config, "session", "test", "call", output).await;
        assert!(result.saved.is_none());
        assert_eq!(result.output.value, expected);
        assert!(!config.output_dir.exists());
        assert!(foreign.is_file());
    }

    #[cfg(any(unix, windows))]
    #[tokio::test]
    async fn saved_reference_is_not_retargeted_with_the_configured_directory_alias() {
        fn link(alias: &Path, target: &Path) {
            #[cfg(unix)]
            std::os::unix::fs::symlink(target, alias).unwrap();
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                let output = std::process::Command::new("cmd")
                    .args(["/C", "mklink", "/J"])
                    .arg(alias)
                    .arg(target)
                    .creation_flags(0x0800_0000)
                    .output()
                    .unwrap();
                assert!(output.status.success(), "junction fixture: {output:?}");
            }
        }
        let root = tempfile::tempdir().unwrap();
        let first = root.path().join("first");
        let second = root.path().join("second");
        std::fs::create_dir(&first).unwrap();
        std::fs::create_dir(&second).unwrap();
        let alias = root.path().join("alias");
        link(&alias, &first);
        let config = ToolResultBudgetConfig {
            output_dir: alias.clone(),
            max_tokens: 1,
            preview_tokens: 1,
            ..Default::default()
        };
        let out = apply_tool_result_budget(
            &config,
            "session",
            "test",
            "call",
            ToolOutput::success(serde_json::json!({"content":"original"})),
        )
        .await;
        let saved = saved_path(&out).unwrap();
        let bytes = std::fs::read(&saved).unwrap();
        assert_eq!(
            std::fs::canonicalize(saved.parent().unwrap()).unwrap(),
            std::fs::canonicalize(&first).unwrap()
        );
        std::fs::rename(&alias, root.path().join("previous-alias")).unwrap();
        link(&alias, &second);
        let next = apply_tool_result_budget(
            &config,
            "session",
            "test",
            "call",
            ToolOutput::success(serde_json::json!({"content":"replacement"})),
        )
        .await;
        assert_eq!(std::fs::read(&saved).unwrap(), bytes);
        assert_eq!(
            std::fs::canonicalize(saved_path(&next).unwrap().parent().unwrap()).unwrap(),
            std::fs::canonicalize(&second).unwrap()
        );
    }

    #[tokio::test]
    async fn small_results_are_unchanged_and_do_not_create_files() {
        let dir = tempfile::tempdir().unwrap();
        let config = ToolResultBudgetConfig {
            output_dir: dir.path().join("unused"),
            ..Default::default()
        };
        let value = serde_json::json!({"content":"small"});
        let output = apply_tool_result_budget(
            &config,
            "session",
            "test",
            "call",
            ToolOutput::success(value.clone()),
        )
        .await;
        assert_eq!(output.value, value);
        assert!(!output.truncated);
        assert!(!config.output_dir.exists());
    }

    #[tokio::test]
    async fn h127_text_parts_are_budgeted_without_truncating_image_references() {
        use deepagent_core::message::MessageAttachment;
        use deepagent_core::tool_content::ToolResultPart;
        let fixture = tempfile::tempdir().unwrap();
        let config = ToolResultBudgetConfig {
            max_tokens: 100,
            preview_tokens: 20,
            output_dir: fixture.path().join("results"),
            ..Default::default()
        };
        let reference = MessageAttachment {
            id: "budgeted-image".into(),
            kind: "image".into(),
            media_type: Some("image/png".into()),
            path: Some("admitted.png".into()),
            sha256: Some("a".repeat(64)),
        };
        let mut original = ToolOutput::success(serde_json::json!({"isError":false}));
        original.content = vec![
            ToolResultPart::Text {
                text: "large tool text ".repeat(4000),
            },
            ToolResultPart::Image {
                attachment: reference.clone(),
            },
        ];
        let output = apply_tool_result_budget(
            &config,
            "session",
            "mcp__test__image",
            "call",
            original.clone(),
        )
        .await;
        assert!(output.truncated);
        assert!(output.ok);
        assert_eq!(
            output.content,
            vec![ToolResultPart::Image {
                attachment: reference
            }]
        );
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(saved_path(&output).unwrap()).unwrap()).unwrap();
        assert_eq!(
            saved["content"],
            serde_json::to_value(&original.content).unwrap()
        );
        assert!(output.value["preview"].as_str().unwrap().len() < 500);
        assert!(!serde_json::to_string(&output).unwrap().contains("base64"));
    }
}
#[cfg(test)]
mod p5_tests {
    use super::*;

    #[tokio::test]
    async fn recovery_survives_bounded_and_staged_process_output() {
        let root = tempfile::tempdir().unwrap();
        let config = ToolResultBudgetConfig {
            output_dir: root.path().into(),
            max_tokens: 20,
            preview_tokens: 5,
            ..Default::default()
        };
        for staged in [false, true] {
            let mut output = ToolOutput::failure("x".repeat(2048));
            output.value["execution"] = serde_json::json!({"phases":["plan","execute","verify"]});
            if staged {
                let file = tempfile::NamedTempFile::new().unwrap();
                serde_json::to_writer(file.as_file(), &output.value).unwrap();
                output.staged_output = Some(std::sync::Arc::new(
                    deepagent_tools::StagedToolOutput::new(file).unwrap(),
                ));
            }
            let result =
                budget_tool_result(&config, "session", "run_process", "call", output).await;
            assert!(result.output.truncated);
            assert_eq!(
                result.output.value["execution"]["phases"],
                serde_json::json!(["plan", "execute", "verify"])
            );
        }
    }

    #[tokio::test]
    async fn staged_host_output_is_published_without_using_json_paths() {
        let root = tempfile::tempdir().unwrap();
        let original = serde_json::json!({"stdout":format!("HEAD{}TAIL", "x".repeat(1_000_000)),"stderr":"","exit_code":0});
        let mut staging = tempfile::NamedTempFile::new().unwrap();
        serde_json::to_writer(staging.as_file_mut(), &original).unwrap();
        let mut output =
            ToolOutput::success(serde_json::json!({"stdout":"HEAD ... TAIL","exit_code":0}));
        output.staged_output = Some(std::sync::Arc::new(
            deepagent_tools::StagedToolOutput::new(staging).unwrap(),
        ));
        assert!(!serde_json::to_value(&output)
            .unwrap()
            .as_object()
            .unwrap()
            .contains_key("staged_output"));
        let result = budget_tool_result(
            &ToolResultBudgetConfig {
                output_dir: root.path().into(),
                ..Default::default()
            },
            "session",
            "bash",
            "call",
            output,
        )
        .await;
        let saved = result.saved.unwrap();
        assert!(saved.byte_size > 1_000_000);
        let bytes = std::fs::read(saved.path).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
            original
        );
        assert_eq!(saved.digest, format!("sha256:{:x}", Sha256::digest(bytes)));
        assert!(result.output.staged_output.is_none());
        assert!(result.output.value.to_string().len() < 2000);
    }
    #[test]
    fn p5_receipt_preserves_nested_execution_facts_and_is_idempotent() {
        let source = serde_json::json!({"status":"error","error":{
            "exit_code":7,"timed_out":true,"duration_ms":42,"artifact_id":"stored-result",
            "stdout":format!("HEAD{}TAIL", "x".repeat(8_000))
        }})
        .to_string();
        let first = execution_receipt_text("bash", "call", false, &source);
        let receipt: serde_json::Value = serde_json::from_str(&first).unwrap();
        assert_eq!(receipt["ok"], false);
        assert_eq!(receipt["exit_code"], 7);
        assert_eq!(receipt["timed_out"], true);
        assert_eq!(receipt["duration_ms"], 42);
        assert_eq!(receipt["artifact_id"], "stored-result");
        assert_eq!(first, execution_receipt_text("bash", "call", false, &first));
        assert!(first.len() < source.len());
    }

    #[test]
    fn p5_receipt_does_not_claim_an_artifact_that_does_not_exist() {
        let rendered = execution_receipt_text("read_file", "call", true, &"x".repeat(2_000));
        let receipt: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert!(receipt["artifact_id"].is_null());
        assert!(!receipt["note"]
            .as_str()
            .unwrap()
            .contains("retained as an artifact"));
    }
}
