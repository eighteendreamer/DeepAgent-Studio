//! Read one named, bounded UTF-8 bundle resource. Never execute scripts.
use super::*;
use crate::{FsAccess, WorkspaceRoot};
use deepagent_tools::ToolExecutionContext;
use serde_json::{json, Value};
use std::io::Read;

const LIMIT: usize = 64 * 1024;
pub(super) struct SkillResourceTool(pub(super) Arc<SkillTool>);

impl SkillResourceTool {
    fn read(&self, arguments: &Value, context: &ToolExecutionContext) -> Option<Value> {
        let id = arguments["id"].as_str()?;
        let path = arguments["path"].as_str()?;
        let skill = self.0.registry.get(id)?;
        if context.is_cancelled()
            || skill.meta.disable_model_invocation
            || self
                .0
                .access_check
                .as_ref()
                .is_some_and(|check| !check(skill))
            || arguments
                .get("version")
                .is_some_and(|v| v.as_str() != skill.meta.version.as_deref())
            || arguments
                .get("origin")
                .is_some_and(|v| v.as_str() != Some(skill.meta.origin.label()))
        {
            return None;
        }
        if !matches!(
            path.split('/').next(),
            Some("references" | "examples" | "scripts" | "assets")
        ) || path.contains(['\\', ':'])
            || path.split('/').any(|p| matches!(p, "" | "." | ".."))
        {
            return None;
        }
        let base = skill.base_dir.as_ref()?;
        // Only the canonical directory recorded by the host loader may anchor a read.
        if !base.is_absolute() || base.canonicalize().ok()?.as_path() != base {
            return None;
        }
        let root = WorkspaceRoot::new(base).with_access(FsAccess::ReadOnly);
        let resolved = root.resolve_read(path).ok()?;
        if resolved.canonicalize().ok()? != resolved {
            return None;
        }
        let manifest = self.0.registry.body_for_invoke(id, None).ok()?;
        if !manifest.resources.iter().any(|r| r == path) {
            return None;
        }
        let file = root.open_read(&resolved).ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file() || meta.len() > LIMIT as u64 {
            return None;
        }
        let mut text = String::new();
        file.take((LIMIT + 1) as u64)
            .read_to_string(&mut text)
            .ok()?;
        if text.len() > LIMIT || text.contains('\0') || context.is_cancelled() {
            return None;
        }
        Some(
            json!({"id":id,"path":path,"origin":skill.meta.origin,"version":skill.meta.version,"text":text}),
        )
    }
}

#[async_trait]
impl Tool for SkillResourceTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "skill_resource".into(),
            description: "Read a listed UTF-8 skill resource up to 64 KiB by exact relative path. Optional version and origin checks. No execution.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "id": {"type": "string"},
                    "path": {"type": "string", "maxLength": 1024},
                    "version": {"type": "string"},
                    "origin": {"type": "string"}
                },
                "required": ["id", "path"],
                "additionalProperties": false
            }),
            risk: RiskLevel::Medium,
            required_permissions: PermissionSet::read_only(),
        }
    }

    fn should_defer(&self) -> bool {
        true
    }
    fn discovery_source(&self) -> Option<&str> {
        Some("skill resources")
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
        let owner = Self(self.0.clone());
        let result = tokio::task::spawn_blocking(move || owner.read(&args, &ctx))
            .await
            .map_err(|_| deepagent_core::CoreError::other("skill resource reader unavailable"))?;
        Ok(match result {
            Some(value) => ToolOutput::success(value),
            None => ToolOutput::failure(
                "Skill resource unavailable. Check access, path, version, origin and size.",
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deepagent_skills::{frontmatter, SkillOrigin};

    #[tokio::test]
    async fn p3_only_named_in_scope_text_is_read_and_guards_are_live() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        std::fs::create_dir(base.join("references")).unwrap();
        std::fs::write(base.join("references/ok.txt"), "fixture").unwrap();
        std::fs::write(base.join("references/large.txt"), vec![b'x'; LIMIT + 1]).unwrap();
        std::fs::write(base.join("references/binary"), [0xff]).unwrap();
        std::fs::write(base.join("private.txt"), "private").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(base.join("private.txt"), base.join("references/link")).unwrap();
        let skill = Skill::from_frontmatter(
            "demo",
            &frontmatter::parse("---\nname: Demo\nversion: 1\n---\nTest"),
            SkillOrigin::Plugin,
        )
        .unwrap()
        .with_base_dir(base);
        let mut registry = SkillRegistry::new();
        registry.register(skill);
        let enabled = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let live = enabled.clone();
        let tool = Arc::new(
            SkillTool::new(Arc::new(registry))
                .with_access_check(move |_| live.load(std::sync::atomic::Ordering::Acquire)),
        )
        .resource_tool()
        .unwrap();
        let args = json!({"id":"demo","path":"references/ok.txt","version":"1","origin":"plugin"});
        let out = tool.invoke(args.clone()).await.unwrap();
        assert_eq!(out.value["text"], "fixture", "{:?}", out.value);
        for path in [
            "private.txt",
            "references/../private.txt",
            "references/link",
            "references/large.txt",
            "references/binary",
            "references/ok.txt:stream",
        ] {
            assert!(
                !tool
                    .invoke(json!({"id":"demo","path":path}))
                    .await
                    .unwrap()
                    .ok
            );
        }
        for key in ["version", "origin"] {
            let mut mismatch = args.clone();
            mismatch[key] = json!("other");
            assert!(!tool.invoke(mismatch).await.unwrap().ok);
        }
        enabled.store(false, std::sync::atomic::Ordering::Release);
        assert!(!tool.invoke(args).await.unwrap().ok);
    }
}
