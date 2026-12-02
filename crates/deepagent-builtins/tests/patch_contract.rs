use deepagent_builtins::{file_tools, WorkspaceRoot};
use deepagent_tools::{Tool, ToolExecutionContext};
use serde_json::{json, Value};
use std::sync::Arc;

fn tool(tools: &[Arc<dyn Tool>], name: &str) -> Arc<dyn Tool> {
    tools
        .iter()
        .find(|t| t.descriptor().name == name)
        .expect("patch must share the file tool cache")
        .clone()
}
fn patch(old: &str, new: &str, hunk: &str) -> String {
    format!("--- {old}\n+++ {new}\n{hunk}")
}
async fn invoke(tools: &[Arc<dyn Tool>], path: &str, patch: String) -> deepagent_tools::ToolOutput {
    tool(tools, "apply_patch")
        .invoke(json!({"path":path,"patch":patch}))
        .await
        .unwrap()
}

#[tokio::test]
async fn unified_patch_add_update_delete_share_observation_and_file_change_receipts() {
    let dir = tempfile::tempdir().unwrap();
    let tools = file_tools(WorkspaceRoot::new(dir.path()));
    let add = invoke(
        &tools,
        "a.txt",
        patch("/dev/null", "b/a.txt", "@@ -0,0 +1,2 @@\n+one\n+two\n"),
    )
    .await;
    assert!(add.ok, "{add:?}");
    assert_eq!(
        std::fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "one\ntwo\n"
    );
    let update = patch(
        "a/a.txt",
        "b/a.txt",
        "@@ -1,2 +1,2 @@\n one\n-two\n+changed\n",
    );
    let unseen = invoke(&tools, "a.txt", update.clone()).await;
    assert!(!unseen.ok);
    tool(&tools, "read_file")
        .invoke(json!({"path":"a.txt"}))
        .await
        .unwrap();
    let updated = invoke(&tools, "a.txt", update).await;
    assert!(updated.ok, "{updated:?}");
    assert!(
        updated.client_metadata.as_ref().unwrap()["file_change"]["after"]
            .as_str()
            .unwrap()
            .contains("changed")
    );
    tool(&tools, "read_file")
        .invoke(json!({"path":"a.txt"}))
        .await
        .unwrap();
    let deleted = invoke(
        &tools,
        "a.txt",
        patch("a/a.txt", "/dev/null", "@@ -1,2 +0,0 @@\n-one\n-changed\n"),
    )
    .await;
    assert!(deleted.ok, "{deleted:?}");
    assert!(!dir.path().join("a.txt").exists());
}

#[tokio::test]
async fn malformed_mismatched_stale_or_cancelled_patch_never_publishes() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "same\nsame\n").unwrap();
    let tools = file_tools(WorkspaceRoot::new(dir.path()));
    tool(&tools, "read_file")
        .invoke(json!({"path":"a.txt"}))
        .await
        .unwrap();
    for input in [
        "not a patch".into(),
        patch("a/other.txt", "b/other.txt", "@@ -1 +1 @@\n-same\n+bad\n"),
        patch("a/a.txt", "b/a.txt", "@@ -9 +9 @@\n-same\n+bad\n"),
        patch("a/a.txt", "b/a.txt", "@@ -1 +1 @@\n-missing\n+bad\n"),
    ] {
        assert!(!invoke(&tools, "a.txt", input).await.ok);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("a.txt")).unwrap(),
            "same\nsame\n"
        );
    }
    std::fs::write(dir.path().join("a.txt"), "external\n").unwrap();
    assert!(
        !invoke(
            &tools,
            "a.txt",
            patch("a/a.txt", "b/a.txt", "@@ -1 +1 @@\n-external\n+bad\n")
        )
        .await
        .ok
    );
    let token = tokio_util::sync::CancellationToken::new();
    token.cancel();
    let args: Value =
        json!({"path":"new.txt","patch":patch("/dev/null","b/new.txt","@@ -0,0 +1 @@\n+bad\n")});
    let result = tool(&tools, "apply_patch")
        .invoke_with_context(args, ToolExecutionContext::from_token(token))
        .await
        .unwrap();
    assert!(!result.ok);
    assert!(!dir.path().join("new.txt").exists());
    assert!(
        !invoke(
            &tools,
            "../outside.txt",
            patch("/dev/null", "b/outside.txt", "@@ -0,0 +1 @@\n+bad\n")
        )
        .await
        .ok
    );
}

#[tokio::test]
async fn a_second_file_or_a_failed_later_hunk_cannot_publish_a_partial_patch() {
    let dir = tempfile::tempdir().unwrap();
    let tools = file_tools(WorkspaceRoot::new(dir.path()));
    let multiple = patch("/dev/null", "b/a.txt", "@@ -0,0 +1 @@\n+first\n")
        + &patch("/dev/null", "b/b.txt", "@@ -0,0 +1 @@\n+second\n");
    assert!(
        !invoke(&tools, "a.txt", multiple).await.ok,
        "single-file contract must reject trailing second-file content"
    );
    assert!(!dir.path().join("a.txt").exists());
    assert!(!dir.path().join("b.txt").exists());
    std::fs::write(dir.path().join("a.txt"), "a\nb\nc\nd\n").unwrap();
    tool(&tools, "read_file")
        .invoke(json!({"path":"a.txt"}))
        .await
        .unwrap();
    let bad = patch(
        "a/a.txt",
        "b/a.txt",
        "@@ -1 +1 @@\n-a\n+changed\n@@ -4 +4 @@\n-wrong\n+bad\n",
    );
    assert!(!invoke(&tools, "a.txt", bad).await.ok);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "a\nb\nc\nd\n"
    );
}

#[tokio::test]
async fn git_file_boundary_cannot_hide_a_second_patch() {
    let dir = tempfile::tempdir().unwrap();
    let tools = file_tools(WorkspaceRoot::new(dir.path()));
    let multiple = patch("/dev/null", "b/a.txt", "@@ -0,0 +1 @@\n+first\n")
        + "diff --git a/b.txt b/b.txt\n"
        + &patch("/dev/null", "b/b.txt", "@@ -0,0 +1 @@\n+second\n");
    assert!(
        !invoke(&tools, "a.txt", multiple).await.ok,
        "all file boundaries must be rejected before publication"
    );
    assert!(!dir.path().join("a.txt").exists());
}

#[tokio::test]
async fn lf_model_patch_preserves_existing_crlf_and_missing_final_newline() {
    let dir = tempfile::tempdir().unwrap();
    let tools = file_tools(WorkspaceRoot::new(dir.path()));
    for (source,hunk,expected) in [
        ("one\r\ntwo\r\n","@@ -1,2 +1,2 @@\n one\n-two\n+changed\n","one\r\nchanged\r\n"),
        ("one\r\ntwo","@@ -1,2 +1,2 @@\n one\n-two\n\\ No newline at end of file\n+changed\n\\ No newline at end of file\n","one\r\nchanged"),
    ] {
        std::fs::write(dir.path().join("a.txt"),source).unwrap();
        tool(&tools,"read_file").invoke(json!({"path":"a.txt"})).await.unwrap();
        let output=invoke(&tools,"a.txt",patch("a/a.txt","b/a.txt",hunk)).await;
        assert!(output.ok,"{output:?}");
        assert_eq!(std::fs::read_to_string(dir.path().join("a.txt")).unwrap(),expected);
    }
    let mixed = "one\r\ntwo\n";
    std::fs::write(dir.path().join("a.txt"), mixed).unwrap();
    tool(&tools, "read_file")
        .invoke(json!({"path":"a.txt"}))
        .await
        .unwrap();
    assert!(
        !invoke(
            &tools,
            "a.txt",
            patch(
                "a/a.txt",
                "b/a.txt",
                "@@ -1,2 +1,2 @@\n one\n-two\n+changed\n"
            )
        )
        .await
        .ok
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        mixed
    );
}
