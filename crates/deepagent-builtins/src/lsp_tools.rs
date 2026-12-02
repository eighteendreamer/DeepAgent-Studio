//! Language intelligence reads through a configured host backend. The model
//! cannot supply server commands, shell arguments, or protocol method names.
use crate::WorkspaceRoot;
use async_trait::async_trait;
use deepagent_core::{CoreError, Result};
use deepagent_tools::{
    Permission, PermissionSet, RiskLevel, Tool, ToolDescriptor, ToolExecutionContext, ToolOutput,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{io::Read, path::PathBuf, sync::Arc};

/// Supported observational LSP operations; mutation requests are excluded.
#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LspOperation {
    /// Hover documentation and inferred types.
    Hover,
    /// Definition locations.
    Definition,
    /// Reference locations.
    References,
    /// Implementation locations.
    Implementation,
    /// Symbols in one document.
    DocumentSymbols,
    /// Symbols matching a workspace query.
    WorkspaceSymbols,
}
/// Authorized text snapshot and protocol position (zero-based UTF-16).
#[derive(Debug, Clone)]
pub struct LspQuery {
    /// Operation selected from the fixed enum.
    pub operation: LspOperation,
    /// Authorized source path.
    pub path: PathBuf,
    /// Current source text delivered to the language server.
    pub text: String,
    /// Zero-based line.
    pub line: u32,
    /// Zero-based UTF-16 column.
    pub character: u32,
    /// Workspace symbol filter.
    pub query: Option<String>,
}
/// Host owns launch configuration, runtime resolution and process cleanup.
#[async_trait]
pub trait LspBackend: Send + Sync {
    /// Query the language server selected by the source extension.
    async fn query(&self, query: LspQuery, context: ToolExecutionContext) -> Result<Value>;
}
/// Tool adapter with the same authorized file reads as the other builtins.
pub struct LspTool {
    root: WorkspaceRoot,
    backend: Arc<dyn LspBackend>,
}
impl LspTool {
    /// Construct from a host-configured backend; this does not launch a process.
    pub fn new(root: WorkspaceRoot, backend: Arc<dyn LspBackend>) -> Self {
        Self { root, backend }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    operation: LspOperation,
    path: String,
    line: Option<u32>,
    character: Option<u32>,
    query: Option<String>,
}

#[async_trait]
impl Tool for LspTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor{name:"lsp".into(),description:"Query a host-configured language server: hover, definition, references, implementation, document_symbols or workspace_symbols. path selects the configured language. Position is 1-based line and UTF-16 character (not byte offset); required for positional operations. workspace_symbols requires query. Launches only the preconfigured server under the selected execution policy; no rename or workspace edits.".into(),parameters:json!({"type":"object","properties":{"operation":{"type":"string","enum":["hover","definition","references","implementation","document_symbols","workspace_symbols"]},"path":{"type":"string"},"line":{"type":"integer","minimum":1},"character":{"type":"integer","minimum":1},"query":{"type":"string","maxLength":1024}},"required":["operation","path"],"additionalProperties":false}),risk:RiskLevel::High,required_permissions:PermissionSet::from_iter_perms([Permission::ReadOnly,Permission::ShellSafe])}
    }
    fn should_defer(&self) -> bool {
        true
    }
    fn discovery_source(&self) -> Option<&str> {
        Some("Configured language servers")
    }
    fn is_concurrency_safe(&self, _: &Value) -> bool {
        false
    }
    async fn invoke(&self, args: Value) -> Result<ToolOutput> {
        self.invoke_with_context(args, ToolExecutionContext::default())
            .await
    }
    async fn invoke_with_context(
        &self,
        args: Value,
        context: ToolExecutionContext,
    ) -> Result<ToolOutput> {
        if context.is_cancelled() {
            return Err(CoreError::other("LSP cancelled before dispatch"));
        }
        let request: Request = serde_json::from_value(args)?;
        let root = self.root.clone();
        let token = context.cancellation_token().child_token();
        let _drop = token.clone().drop_guard();
        let worker_context =
            ToolExecutionContext::from_token_and_flag(token, context.cancel_flag());
        let query =
            tokio::task::spawn_blocking(move || prepare_query(&root, request, &worker_context))
                .await
                .map_err(|_| CoreError::other("LSP file worker failed"))??;
        let result = self.backend.query(query, context.clone()).await?;
        if context.is_cancelled() {
            return Err(CoreError::other("LSP result discarded after cancellation"));
        }
        if serde_json::to_vec(&result)?.len() > 256 * 1024 {
            return Err(CoreError::invalid(
                "LSP result exceeds 256 KiB; narrow the query",
            ));
        }
        let mut result = result;
        confine_locations(&self.root, &mut result)?;
        Ok(ToolOutput::success(
            json!({"result":result,"untrusted":true}),
        ))
    }
}

fn prepare_query(
    root: &WorkspaceRoot,
    request: Request,
    context: &ToolExecutionContext,
) -> Result<LspQuery> {
    if context.is_cancelled() {
        return Err(CoreError::other("LSP cancelled before reading"));
    }
    let path = root.resolve_read(&request.path)?;
    let file = root
        .open_read(&path)
        .map_err(|e| CoreError::other(format!("LSP source read failed: {e}")))?;
    let mut text = String::new();
    file.take(2 * 1024 * 1024 + 1)
        .read_to_string(&mut text)
        .map_err(|e| CoreError::other(format!("LSP source must be UTF-8: {e}")))?;
    if text.len() > 2 * 1024 * 1024 {
        return Err(CoreError::invalid("LSP source exceeds 2 MiB"));
    }
    let positional = !matches!(
        request.operation,
        LspOperation::DocumentSymbols | LspOperation::WorkspaceSymbols
    );
    let (line, character) = if positional {
        let line = request
            .line
            .and_then(|n| n.checked_sub(1))
            .ok_or_else(|| CoreError::invalid("LSP line is required and starts at 1"))?;
        let character = request
            .character
            .and_then(|n| n.checked_sub(1))
            .ok_or_else(|| CoreError::invalid("LSP character is required and starts at 1"))?;
        let source = text
            .split('\n')
            .nth(line as usize)
            .ok_or_else(|| CoreError::invalid("LSP line is outside the document"))?
            .trim_end_matches('\r');
        let mut utf16 = 0;
        let mut boundary = character == 0;
        for c in source.chars() {
            utf16 += c.len_utf16() as u32;
            if utf16 == character {
                boundary = true;
            }
        }
        if !boundary {
            return Err(CoreError::invalid(
                "LSP character is outside a UTF-16 character boundary",
            ));
        }
        (line, character)
    } else {
        (0, 0)
    };
    if matches!(request.operation, LspOperation::WorkspaceSymbols)
        && request
            .query
            .as_ref()
            .is_none_or(|q| q.is_empty() || q.len() > 1024)
    {
        return Err(CoreError::invalid(
            "workspace_symbols requires query (1–1024 bytes)",
        ));
    }
    Ok(LspQuery {
        operation: request.operation,
        path,
        text,
        line,
        character,
        query: request.query,
    })
}

// Filter protocol location fields only, never interpret links inside hover text.
fn confine_locations(root: &WorkspaceRoot, value: &mut Value) -> Result<()> {
    match value {
        Value::Array(items) => {
            let mut allowed = Vec::new();
            for mut item in std::mem::take(items) {
                if confine_locations(root, &mut item).is_ok() {
                    allowed.push(item);
                }
            }
            *items = allowed;
        }
        Value::Object(fields) => {
            for key in ["uri", "targetUri"] {
                if let Some(uri) = fields.get(key).and_then(Value::as_str) {
                    let path = url::Url::parse(uri)
                        .ok()
                        .and_then(|uri| uri.to_file_path().ok())
                        .ok_or_else(|| {
                            CoreError::invalid("LSP location is not a local file URI")
                        })?;
                    root.resolve_read(&path.to_string_lossy())?;
                }
            }
            for nested in fields.values_mut() {
                confine_locations(root, nested)?;
            }
        }
        _ => {}
    }
    Ok(())
}
