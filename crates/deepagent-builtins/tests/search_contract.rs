use deepagent_builtins::{GrepTool, WorkspaceRoot};
use deepagent_tools::{Tool, ToolExecutionContext};
use serde_json::json;

#[tokio::test]
async fn portable_grep_contract_preserves_exclusivity_before_approval_and_on_direct_calls() {
    let dir = fixture();
    let grep = std::sync::Arc::new(GrepTool::new(WorkspaceRoot::new(dir.path())));
    let schema = grep.descriptor().parameters;
    for key in ["oneOf", "anyOf", "allOf"] {
        assert!(schema.get(key).is_none(), "unsupported root {key}");
    }
    let mut registry = deepagent_tools::ToolRegistry::new();
    registry.register(grep.clone()).unwrap();
    for args in [json!({}), json!({"query":"x","pattern":"y"})] {
        assert!(registry.validate_invocation("grep", args.clone()).is_err());
        assert!(grep.invoke(args).await.is_err());
    }
    for args in [json!({"query":"x"}), json!({"pattern":"y"})] {
        registry.validate_invocation("grep", args).unwrap();
    }
}

fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "before\nAlpha 42\nafter\nTail\n").unwrap();
    std::fs::write(dir.path().join("b.txt"), "Alpha 77\n").unwrap();
    std::fs::write(dir.path().join(".gitignore"), "ignored.txt\n").unwrap();
    std::fs::write(dir.path().join("ignored.txt"), "Alpha 99\n").unwrap();
    std::fs::write(dir.path().join(".env"), "Alpha PRIVATE_CANARY\n").unwrap();
    dir
}

#[tokio::test]
async fn regex_context_ignore_and_modes_are_real_search_behavior() {
    let dir = fixture();
    let grep = GrepTool::new(WorkspaceRoot::new(dir.path()));
    let found = grep
        .invoke(json!({"pattern":"alpha \\d+","case_sensitive":false,"context":1,"glob":"a.txt"}))
        .await
        .unwrap();
    assert!(found.ok, "{:?}", found.value);
    assert_eq!(found.value["hits"][0]["line"], 2);
    assert_eq!(found.value["hits"][0]["before"], json!(["before"]));
    assert_eq!(found.value["hits"][0]["after"], json!(["after"]));
    let files = grep
        .invoke(json!({"pattern":"Alpha \\d+","output_mode":"files_with_matches"}))
        .await
        .unwrap();
    assert_eq!(files.value["files"], json!(["a.txt", "b.txt"]));
    let count = grep
        .invoke(json!({"pattern":"Alpha \\d+","output_mode":"count"}))
        .await
        .unwrap();
    assert_eq!(
        count.value["counts"],
        json!([{"file":"a.txt","count":1},{"file":"b.txt","count":1}])
    );
    assert!(!files.value.to_string().contains("PRIVATE_CANARY"));
}

#[tokio::test]
async fn multiline_and_truncation_are_explicit_without_breaking_literal_query() {
    let dir = fixture();
    let grep = GrepTool::new(WorkspaceRoot::new(dir.path()));
    let multi = grep
        .invoke(json!({"pattern":"Alpha 42\\nafter","multiline":true}))
        .await
        .unwrap();
    assert_eq!(multi.value["hits"][0]["line"], 2);
    let exact = grep
        .invoke(json!({"query":"Alpha","head_limit":2}))
        .await
        .unwrap();
    assert_eq!(exact.value["hits"].as_array().unwrap().len(), 2);
    assert_eq!(
        exact.value["truncated"], false,
        "exactly hitting the limit is not proof of truncation"
    );
    let clipped = grep
        .invoke(json!({"query":"Alpha","head_limit":1}))
        .await
        .unwrap();
    assert_eq!(clipped.value["truncated"], true);
    assert_eq!(clipped.value["truncation_reason"], "result_limit");
    let literal = grep.invoke(json!({"query":"Alpha.*"})).await.unwrap();
    assert!(
        literal.value["hits"].as_array().unwrap().is_empty(),
        "legacy query stays literal"
    );
    let invalid = grep.invoke(json!({"pattern":"["})).await;
    assert!(invalid.is_err() || !invalid.unwrap().ok);
    let token = tokio_util::sync::CancellationToken::new();
    token.cancel();
    let cancelled = grep
        .invoke_with_context(
            json!({"query":"Alpha"}),
            ToolExecutionContext::from_token(token),
        )
        .await;
    assert!(cancelled.is_err() || !cancelled.unwrap().ok);
}

#[tokio::test]
async fn nested_ignore_precedence_and_skipped_directory_configuration_are_respected() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("child")).unwrap();
    std::fs::create_dir(dir.path().join("target")).unwrap();
    std::fs::write(dir.path().join(".gitignore"), "*.tmp\n").unwrap();
    std::fs::write(dir.path().join(".ignore"), "*.log\n").unwrap();
    std::fs::write(
        dir.path().join("child/.gitignore"),
        "!keep.tmp\n!keep.log\n",
    )
    .unwrap();
    for path in ["child/keep.tmp", "child/keep.log", "child/gone.tmp"] {
        std::fs::write(dir.path().join(path), "MATCH").unwrap();
    }
    let grep = GrepTool::new(WorkspaceRoot::new(dir.path()));
    let found = grep
        .invoke(json!({"query":"MATCH","output_mode":"files_with_matches"}))
        .await
        .unwrap();
    assert_eq!(
        found.value["files"],
        json!(["child/keep.tmp"]),
        ".ignore has precedence over nested .gitignore"
    );
    std::fs::write(dir.path().join("target/.gitignore"), "x".repeat(65537)).unwrap();
    let found = grep.invoke(json!({"query":"MATCH"})).await.unwrap();
    assert!(
        found.ok,
        "never parse configuration in excluded target directory: {:?}",
        found.value
    );
}

#[tokio::test]
async fn zero_width_regex_and_oversized_files_have_bounded_explicit_results() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "a".repeat(1024 * 1024)).unwrap();
    std::fs::write(dir.path().join("big.txt"), "a".repeat(2 * 1024 * 1024 + 1)).unwrap();
    let grep = GrepTool::new(WorkspaceRoot::new(dir.path()));
    let found = grep
        .invoke(json!({"pattern":"","multiline":true,"head_limit":1}))
        .await
        .unwrap();
    assert_eq!(found.value["hits"].as_array().unwrap().len(), 1);
    assert_eq!(found.value["truncation_reason"], "result_limit");
    let found = grep.invoke(json!({"query":"unmatched"})).await.unwrap();
    assert_eq!(found.value["skipped_large_files"], 1);
}
