use deepagent_builtins::{file_tools, WorkspaceRoot};
use deepagent_core::id::SessionId;
use deepagent_persistence::Database;
use deepagent_runtime::{checkpoint::CheckpointManager, tool_pipeline::ToolExecutionPipeline};
use deepagent_tools::{PermissionSet, ToolInvocation, ToolRegistry};
use serde_json::json;
use std::sync::Arc;

#[tokio::test]
async fn real_patch_pipeline_records_checkpoint_and_refuses_missing_approval() {
    let dir = tempfile::tempdir().unwrap();
    let storage = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let checkpoint = Arc::new(
        CheckpointManager::new(db, "patch-pipeline", 0, dir.path(), storage.path()).unwrap(),
    );
    let mut registry = ToolRegistry::new();
    for tool in file_tools(WorkspaceRoot::new(dir.path())) {
        registry.register(tool).unwrap();
    }
    let args = json!({"path":"a.txt","patch":"--- /dev/null\n+++ b/a.txt\n@@ -0,0 +1 @@\n+checkpoint fixture\n"});
    let denied =
        ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::developer())
            .execute(ToolInvocation::new("apply_patch", args.clone()))
            .await
            .unwrap();
    assert!(!denied.output.ok);
    assert!(!dir.path().join("a.txt").exists());
    let result =
        ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::developer())
            .with_auto_approve(true)
            .with_checkpoint(Some(checkpoint.clone()))
            .execute(ToolInvocation::new("apply_patch", args))
            .await
            .unwrap();
    assert!(result.output.ok, "{:?}", result.output);
    let changes = checkpoint.mutation_evidence().unwrap();
    assert_eq!(
        changes.len(),
        1,
        "patch must use the same checkpoint path as write_file"
    );
    assert!(
        result.output.client_metadata.as_ref().unwrap()["file_change"]["after"]
            .as_str()
            .unwrap()
            .contains("checkpoint fixture")
    );
}

#[derive(Debug)]
struct RejectingVerifier;
#[async_trait::async_trait]
impl deepagent_app_core::verification_dispatcher::Verifier for RejectingVerifier {
    fn name(&self) -> &str {
        "patch-fixture"
    }
    fn handles(&self, _: &std::path::Path) -> bool {
        true
    }
    async fn verify(
        &self,
        _: &std::path::Path,
    ) -> deepagent_app_core::verification_dispatcher::VerificationOutcome {
        deepagent_app_core::verification_dispatcher::VerificationOutcome::Failed {
            detail: "fixture verification failure".into(),
            truncated: false,
        }
    }
}

#[tokio::test]
async fn patch_uses_the_existing_strict_post_edit_verifier() {
    use deepagent_runtime::ToolResultDecorator;
    let dir = tempfile::tempdir().unwrap();
    let tools = file_tools(WorkspaceRoot::new(dir.path()));
    let mut output = tools
        .iter()
        .find(|t| t.descriptor().name == "apply_patch")
        .unwrap()
        .invoke(
            json!({"path":"a.json","patch":"--- /dev/null\n+++ b/a.json\n@@ -0,0 +1 @@\n+{}\n"}),
        )
        .await
        .unwrap();
    assert!(output.ok);
    let dispatcher = Arc::new(
        deepagent_app_core::verification_dispatcher::VerificationDispatcher::new(vec![Arc::new(
            RejectingVerifier,
        )]),
    );
    let verifier = deepagent_app_core::verification_decorator::VerificationDecorator::with_policy(
        dispatcher,
        Some(dir.path().to_owned()),
        deepagent_app_core::settings::VerificationPolicy::Strict,
    );
    verifier.decorate("apply_patch", &mut output).await;
    assert!(
        !output.ok,
        "patch may not bypass strict post-edit verification"
    );
    assert!(output
        .value
        .to_string()
        .contains("fixture verification failure"));
}
