//! Standard unified diff, parsed by diffy, committed by the existing observed
//! file mutation boundary. One target per invocation avoids partial multi-file
//! commits and makes checkpoint/approval ownership explicit in `path`.
use crate::{
    file_cache::SharedFileStateCache,
    file_mutation::{self, Mutation},
    WorkspaceRoot,
};
use async_trait::async_trait;
use deepagent_core::Result;
use deepagent_tools::{
    Permission, PermissionSet, RiskLevel, Tool, ToolDescriptor, ToolExecutionContext, ToolOutput,
};
use serde_json::{json, Value};
use std::borrow::Cow;

/// A single-file unified patch sharing read evidence and native publication.
pub struct ApplyPatchTool {
    root: WorkspaceRoot,
    cache: SharedFileStateCache,
}
impl ApplyPatchTool {
    pub(crate) fn with_cache(root: WorkspaceRoot, cache: SharedFileStateCache) -> Self {
        Self { root, cache }
    }
}
#[async_trait]
impl Tool for ApplyPatchTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor{name:"apply_patch".into(),description:"Apply one standard unified diff to path (--- a/path, +++ b/path, @@ line ranges). Use /dev/null for add or delete. Existing files require a full read_file in the current context. Exact hunk positions only; no fuzzy relocation, renames, binary or multi-file patches. Shares atomic publication, stale-read checks and file-change preview with edit_file.".into(),parameters:json!({"type":"object","properties":{"path":{"type":"string","minLength":1},"patch":{"type":"string","minLength":1,"maxLength":1048576}},"required":["path","patch"],"additionalProperties":false}),risk:RiskLevel::High,required_permissions:PermissionSet::from_iter_perms([Permission::WorkspaceWrite])}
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
        let Some(path) = args["path"].as_str() else {
            return Ok(ToolOutput::failure("path is required"));
        };
        let Some(patch) = args["patch"].as_str() else {
            return Ok(ToolOutput::failure("patch is required"));
        };
        if patch.len() > 1024 * 1024 {
            return Ok(ToolOutput::failure("patch exceeds 1 MiB"));
        }
        let path = match self.root.resolve_write(path) {
            Ok(path) => path,
            Err(e) => return Ok(ToolOutput::failure(e.to_string())),
        };
        file_mutation::apply(
            self.root.clone(),
            self.cache.clone(),
            path,
            Mutation::Patch(patch.into()),
            context,
        )
        .await
    }
}

pub(crate) fn prepare(
    text: &str,
    path: &str,
    before: Option<&str>,
    observed: Option<crate::file_cache::ObservedFile>,
) -> std::result::Result<(Option<String>, Value), String> {
    let original_source = before.unwrap_or_default();
    let crlf = original_source.contains("\r\n");
    if crlf
        && original_source
            .split_inclusive('\n')
            .any(|line| line.ends_with('\n') && !line.ends_with("\r\n"))
    {
        return Err(
            "apply_patch does not normalize mixed line endings; use edit_file instead".into(),
        );
    }
    // read_file presents logical lines. Apply model LF hunks on a canonical
    // view, then restore the existing uniform style (including an absent EOF
    // newline). Observation/publication still compare the original bytes.
    let source = if crlf {
        Cow::Owned(original_source.replace("\r\n", "\n"))
    } else {
        Cow::Borrowed(original_source)
    };
    let text = if before.is_some() {
        Cow::Owned(text.replace("\r\n", "\n"))
    } else {
        Cow::Borrowed(text)
    };
    let patch = diffy::Patch::from_str(&text)
        .map_err(|_| "invalid single-file unified patch".to_owned())?;
    let original = patch.original().ok_or("patch requires --- filename")?;
    let modified = patch.modified().ok_or("patch requires +++ filename")?;
    let matches = |header: &str| {
        header == path
            || header.strip_prefix("a/") == Some(path)
            || header.strip_prefix("b/") == Some(path)
    };
    if (original != "/dev/null" && !matches(original))
        || (modified != "/dev/null" && !matches(modified))
        || (original == "/dev/null" && modified == "/dev/null")
    {
        return Err("patch headers must identify the explicit path; rename/multi-file patches are unsupported".into());
    }
    let add = original == "/dev/null";
    let delete = modified == "/dev/null";
    if add != before.is_none() {
        return Err(
            "patch add requires an absent file; update/delete require an existing file".into(),
        );
    }
    if !add
        && !observed
            .as_ref()
            .is_some_and(|seen| seen.covers(&(0..original_source.len())))
    {
        return Err("read_file must cover the entire existing file before apply_patch".into());
    }
    // diffy's default apply can relocate hunks. Validate declared source ranges
    // first so repeated text or stale line numbers never choose another match.
    let lines: Vec<_> = source.split_inclusive('\n').collect();
    let mut previous_end = 0;
    for hunk in patch.hunks() {
        let range = hunk.old_range();
        let start = if range.is_empty() {
            range.start()
        } else {
            range.start().checked_sub(1).ok_or("invalid hunk line")?
        };
        if start < previous_end || start > lines.len() {
            return Err("hunk range is out of order or outside the file".into());
        }
        let expected: Vec<_> = hunk
            .lines()
            .iter()
            .filter_map(|line| match line {
                diffy::Line::Context(text) | diffy::Line::Delete(text) => Some(*text),
                _ => None,
            })
            .collect();
        if lines.get(start..start + expected.len()) != Some(expected.as_slice()) {
            return Err("hunk does not match at the declared position; no content written".into());
        }
        previous_end = start + expected.len();
    }
    if patch.hunks().is_empty() {
        return Err("patch has no hunks".into());
    }
    let after = diffy::apply(&source, &patch)
        .map_err(|_| "patch application failed; no content written".to_owned())?;
    let after = if crlf {
        after.replace('\n', "\r\n")
    } else {
        after
    };
    if after.len() > 8 * 1024 * 1024 {
        return Err("patched file exceeds 8 MiB".into());
    }
    if delete && !after.is_empty() {
        return Err("delete patch must remove the full file".into());
    }
    Ok((
        (!delete).then_some(after),
        json!({"operation":if add{"created"}else if delete{"deleted"}else{"modified"},"hunks_applied":patch.hunks().len()}),
    ))
}
