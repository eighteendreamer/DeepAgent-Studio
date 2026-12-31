//! Local batch file tasks. The registry owns policy, approval and execution receipts.
use std::path::{Component, Path};
use std::sync::Arc;
use std::time::Instant;

use async_trait::async_trait;
use deepagent_core::error::{CoreError, Result};
use deepagent_tools::{
    Tool, ToolApprovalConstraint, ToolDescriptor, ToolExecutionContext, ToolOutput,
};
use ignore::overrides::{Override, OverrideBuilder};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{is_sensitive_path, FsAccess, Permission, PermissionSet, RiskLevel, WorkspaceRoot};

mod batch;
#[cfg(test)]
mod tests;

pub(crate) struct ArtifactTask(WorkspaceRoot);

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Operation {
    Inventory,
    CodeStats,
    Copy,
    JsonToJsonl,
    JsonlToJson,
}

impl Operation {
    fn report(self) -> bool {
        matches!(self, Self::Inventory | Self::CodeStats)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Task {
    input_root: String,
    operation: Operation,
    file_pattern: Option<String>,
    output_root: Option<String>,
    #[serde(default = "yes")]
    preserve_source: bool,
    #[serde(default = "yes")]
    recursive: bool,
}

fn yes() -> bool {
    true
}

fn protected(path: &str) -> bool {
    is_sensitive_path(path)
        || Path::new(path).iter().any(|part| {
            [".git", ".deepagent", ".ssh", ".aws", ".gnupg"]
                .iter()
                .any(|name| part.eq_ignore_ascii_case(name))
        })
}

fn validate_path(value: &str) -> Result<()> {
    let path = Path::new(value);
    if value.trim().is_empty()
        || value.chars().any(char::is_control)
        || protected(value)
        || path.components().any(|c| c == Component::ParentDir)
        || (path.is_absolute() && path.parent().is_none())
    {
        return Err(CoreError::invalid(
            "invalid, sensitive or traversal path in artifact_task",
        ));
    }
    #[cfg(windows)]
    {
        let local = matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)));
        if path.components().any(|c| matches!(c, Component::Normal(part) if crate::fs_guard::validate_storage_name(&part.to_string_lossy()).is_err()))
            || (local && (!path.is_absolute() || value[2..].contains(':')))
            || (!local && (path.has_root() || value.contains(':')))
        {
            return Err(CoreError::invalid(
                "use a relative path or a local absolute drive path",
            ));
        }
    }
    Ok(())
}

impl Task {
    fn matcher(&self) -> Result<Override> {
        let pattern = self.file_pattern.as_deref().unwrap_or("**/*");
        if pattern.trim().is_empty()
            || pattern.len() > 512
            || pattern.starts_with(['!', '#', '/'])
            || pattern.contains(['\\', ':', '\n', '\r', '\0'])
            || pattern.split('/').any(|p| p == "..")
        {
            return Err(CoreError::invalid(
                "file_pattern must be a relative include glob using /",
            ));
        }
        OverrideBuilder::new(".")
            .add(pattern)
            .and_then(|builder| builder.build())
            .map_err(|e| CoreError::invalid(format!("invalid file_pattern: {e}")))
    }

    fn parse(args: &Value, root: &WorkspaceRoot) -> Result<Self> {
        let task: Self =
            serde_json::from_value(args.clone()).map_err(|e| CoreError::invalid(e.to_string()))?;
        validate_path(&task.input_root)?;
        if !task.preserve_source {
            return Err(CoreError::invalid(
                "artifact_task preserves sources; destructive batches are unsupported",
            ));
        }
        if let Some(output) = &task.output_root {
            validate_path(output)?;
            if root.access() == FsAccess::ReadOnly || Path::new(output).file_name().is_none() {
                return Err(CoreError::invalid(
                    "output_root requires a new writable project directory",
                ));
            }
            if Path::new(output).is_absolute() && !Path::new(output).starts_with(root.path()) {
                return Err(CoreError::invalid("output_root escapes the workspace"));
            }
        } else if !task.operation.report() {
            return Err(CoreError::invalid("this operation requires output_root"));
        }
        Ok(task)
    }

    fn external(&self, root: &WorkspaceRoot) -> bool {
        let path = Path::new(&self.input_root);
        path.is_absolute() && !path.starts_with(root.path())
    }
}

impl ArtifactTask {
    pub(crate) fn new(root: WorkspaceRoot) -> Self {
        Self(root)
    }
}

#[async_trait]
impl Tool for ArtifactTask {
    fn descriptor(&self) -> ToolDescriptor {
        let readonly = self.0.access() == FsAccess::ReadOnly;
        let mut schema = json!({
            "type":"object", "additionalProperties":false, "required":["input_root","operation"],
            "properties":{
                "input_root":{"type":"string","description":"File or directory. Outside the project use a local absolute path with read authorization."},
                "operation":{"type":"string","enum":["inventory","code_stats"]},
                "file_pattern":{"type":"string","description":"Relative include glob, e.g. **/*.rs. Defaults to all files."},
                "recursive":{"type":"boolean","default":true},
                "preserve_source":{"type":"boolean","enum":[true],"default":true}
            }
        });
        if !readonly {
            schema["properties"]["operation"]["enum"] = json!([
                "inventory",
                "code_stats",
                "copy",
                "json_to_jsonl",
                "jsonl_to_json"
            ]);
            schema["properties"]["output_root"] = json!({"type":"string","description":"New project directory under an existing parent. Required for copy/conversion. Optional for reports (report.json). Never overwrite."});
        }
        ToolDescriptor {
            name: "artifact_task".into(),
            description: "Batch files directly without shell. Inventory sizes and paths, or code_stats for UTF-8 line counts by extension. Use available copy/conversion operations for mirrored trees and JSON array ↔ JSON Lines. Originals preserved. Protected entries and links skipped. Up to 5000 files, 16 MiB/file and 128 MiB/batch for content operations. 批量文件、目录分析、代码统计和格式转换。".into(),
            parameters: schema,
            risk: if readonly { RiskLevel::Safe } else { RiskLevel::Low },
            required_permissions: if readonly { PermissionSet::read_only() } else {
                PermissionSet::from_iter_perms([Permission::ReadOnly, Permission::WorkspaceWrite])
            },
        }
    }

    fn read_only_projection(self: Arc<Self>) -> Option<Arc<dyn Tool>> {
        Some(Arc::new(Self(
            self.0.clone().with_access(FsAccess::ReadOnly),
        )))
    }

    fn validate_input(&self, args: Value) -> Result<Value> {
        Task::parse(&args, &self.0)?.matcher()?;
        Ok(args)
    }

    fn approval_constraint(&self, args: &Value) -> Result<Option<ToolApprovalConstraint>> {
        let task = Task::parse(args, &self.0)?;
        // Resolve the prospective write before any checkpoint can observe it.
        if let Some(output) = &task.output_root {
            self.0.resolve(output)?;
        }
        if !task.external(&self.0) {
            return Ok(None);
        }
        match self.0.access() {
            FsAccess::ReadOnly => Err(CoreError::invalid("input_root escapes the workspace")),
            FsAccess::Workspace => Ok(Some(ToolApprovalConstraint {
                binding: format!("artifact_task:{}:{args}", self.0.path().display()),
                prompt: Some(format!("仅本次允许只读访问工作区外的「{}」{}，匹配「{}」，执行 {}，输出到「{}」？保留原文件。",
                    task.input_root, if task.recursive {"（含子目录）"} else {""},
                    task.file_pattern.as_deref().unwrap_or("**/*"),args["operation"].as_str().unwrap_or_default(),
                    task.output_root.as_deref().unwrap_or("仅返回统计"))),
                revoked: Default::default(),
            })),
            FsAccess::ReadAnywhere | FsAccess::Full => Ok(None),
        }
    }

    async fn invoke(&self, args: Value) -> Result<ToolOutput> {
        self.invoke_with_context(args, ToolExecutionContext::default())
            .await
    }

    async fn invoke_with_context(
        &self,
        args: Value,
        ctx: ToolExecutionContext,
    ) -> Result<ToolOutput> {
        let start = Instant::now();
        let task = Task::parse(&args, &self.0)?;
        if let Some(grant) = self.approval_constraint(&args)? {
            if ctx.approval_binding() != Some(&grant.binding) {
                return Ok(ToolOutput::failure(
                    "external input requires explicit approval for this batch",
                ));
            }
        }
        let matcher = task.matcher()?;
        let root = self.0.clone();
        let worker = ctx.clone();
        // A dropped/expired invocation can never publish from the blocking pool.
        let prepared = tokio::task::spawn_blocking(move || {
            batch::prepare(root, task, matcher, &worker, start)
        })
        .await
        .map_err(|e| CoreError::other(format!("artifact worker failed: {e}")))?;
        Ok(
            match prepared.and_then(|batch| batch.publish(&ctx, start)) {
                Ok(value) => ToolOutput::success(value),
                Err(error) => error.output(),
            },
        )
    }

    fn verify_output(&self, output: &ToolOutput) -> Result<()> {
        let v = &output.value;
        let matched = v["matched"]
            .as_u64()
            .ok_or_else(|| CoreError::invalid("missing artifact count"))?;
        let operation: Operation = serde_json::from_value(v["operation"].clone())
            .map_err(|_| CoreError::invalid("invalid operation"))?;
        let expected = if v["output_root"].is_string() {
            if operation.report() {
                1
            } else {
                matched
            }
        } else {
            0
        };
        if v["verified_files"] != expected
            || v["preserved_source"] != true
            || (!operation.report() && expected == 0)
        {
            return Err(CoreError::invalid(
                "artifact result count or preservation mismatch",
            ));
        }
        Ok(())
    }
}
