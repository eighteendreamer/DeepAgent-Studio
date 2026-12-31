use super::*;
use crate::{register_builtins, BuiltinConfig};
use deepagent_tools::ToolRegistry;
use std::fs;

fn registry(path: &Path, access: FsAccess) -> ToolRegistry {
    let mut registry = ToolRegistry::new();
    register_builtins(
        &mut registry,
        BuiltinConfig::new(WorkspaceRoot::new(path).with_access(access), []),
    )
    .unwrap();
    registry
}

async fn run(registry: &ToolRegistry, args: Value) -> ToolOutput {
    registry
        .invoke("artifact_task", args, &PermissionSet::developer(), true)
        .await
        .unwrap()
}

#[tokio::test]
async fn mirrored_copy_and_no_overwrite_through_registry() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("子 目录")).unwrap();
    fs::write(root.join("子 目录/test.bin"), [0, 255, 1]).unwrap();
    fs::write(root.join("a.bin"), [1, 2]).unwrap();
    fs::write(root.join("skip.txt"), "skip").unwrap();
    let r = registry(root, FsAccess::Workspace);
    let args = json!({"input_root":".","operation":"copy","file_pattern":"**/*.bin","output_root":"output"});
    let out = run(&r, args.clone()).await;
    assert!(out.ok, "{out:?}");
    assert_eq!(out.value["verified_files"], 2);
    assert_eq!(
        fs::read(root.join("output/子 目录/test.bin")).unwrap(),
        [0, 255, 1]
    );
    assert!(!root.join("output/skip.txt").exists());
    fs::write(root.join("a.bin"), [3]).unwrap();
    let conflict = run(&r, args).await;
    assert!(
        conflict.value["harness_execution"]
            .get("next_action")
            .is_none(),
        "{conflict:?}"
    );
    assert_eq!(fs::read(root.join("output/a.bin")).unwrap(), [1, 2]);
}

#[tokio::test]
async fn code_report_preview_is_bounded_full_report_skips_protected_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for i in 0..45 {
        fs::write(root.join(format!("{i}.rs")), "a\nb\n").unwrap();
    }
    fs::write(root.join(".env"), "not visible").unwrap();
    fs::write(root.join("data.bin"), [255, 0]).unwrap();
    let r = registry(root, FsAccess::Workspace);
    let out = run(
        &r,
        json!({"input_root":".","operation":"code_stats","output_root":"stats"}),
    )
    .await;
    assert!(out.ok, "{out:?}");
    assert_eq!(out.value["extensions"]["rs"]["lines"], 90);
    assert_eq!(out.value["binary_or_non_utf8"], 1);
    assert_eq!(out.value["skipped_entries"], 1);
    assert_eq!(out.value["truncated"], true);
    let report: Value =
        serde_json::from_slice(&fs::read(root.join("stats/report.json")).unwrap()).unwrap();
    assert_eq!(report["files"].as_array().unwrap().len(), 46);
    assert!(!report.to_string().contains(".env"));
    let out = run(
        &r,
        json!({"input_root":".","operation":"inventory","recursive":false}),
    )
    .await;
    assert_eq!(out.value["matched"], 46, "{out:?}");
}

#[tokio::test]
async fn invalid_json_rolls_back_entire_directory_then_round_trips_losslessly() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source = "[{\n\"id\":1234567890123456789012345},\"x\\ny\"]";
    fs::write(root.join("a.json"), source).unwrap();
    fs::write(root.join("b.json"), "not-json").unwrap();
    let r = registry(root, FsAccess::Workspace);
    let mut args = json!({"input_root":".","operation":"json_to_jsonl","output_root":"out"});
    let failed = run(&r, args.clone()).await;
    assert_eq!(failed.value["code"], "input_validation_error", "{failed:?}");
    assert_eq!(fs::read_dir(root).unwrap().count(), 2);
    args["file_pattern"] = "a.json".into();
    let out = run(&r, args).await;
    assert!(out.ok, "{out:?}");
    assert_eq!(fs::read_to_string(root.join("a.json")).unwrap(), source);
    let out = run(
        &r,
        json!({"input_root":"out/a.jsonl","operation":"jsonl_to_json","output_root":"back"}),
    )
    .await;
    assert!(out.ok, "{out:?}");
    assert_eq!(
        fs::read_to_string(root.join("back/a.json")).unwrap(),
        source.replace('\n', " ") + "\n"
    );
}

#[tokio::test]
async fn outside_directory_needs_exact_one_call_binding_and_never_writes_back() {
    let project = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    fs::create_dir(source.path().join("nested")).unwrap();
    fs::write(source.path().join("nested/ok.txt"), "fixture").unwrap();
    let r = registry(project.path(), FsAccess::Workspace);
    let args = json!({"input_root":source.path(),"operation":"copy","output_root":"out"});
    let tool = &r.get("artifact_task").unwrap().tool;
    let grant = tool.approval_constraint(&args).unwrap().unwrap();
    assert!(grant.prompt.unwrap().contains("含子目录"));
    assert!(!run(&r, args.clone()).await.ok);
    let ctx = ToolExecutionContext::default().with_approval_binding(Some(grant.binding));
    let mut changed = args.clone();
    changed["output_root"] = "other".into();
    assert!(
        !tool
            .invoke_with_context(changed, ctx.clone())
            .await
            .unwrap()
            .ok
    );
    let out = tool.invoke_with_context(args, ctx).await.unwrap();
    assert!(out.ok, "{out:?}");
    assert_eq!(
        fs::read(project.path().join("out/nested/ok.txt")).unwrap(),
        b"fixture"
    );
    assert_eq!(fs::read_dir(source.path()).unwrap().count(), 1);
}

#[tokio::test]
async fn read_only_and_cancellation_cannot_publish() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    fs::write(p.join("one"), "fixture").unwrap();
    let r = registry(p, FsAccess::ReadOnly);
    let args = json!({"input_root":".","operation":"copy","output_root":"out"});
    assert!(r
        .validate_invocation("artifact_task", args.clone())
        .is_err());
    let inventory = json!({"input_root":".","operation":"inventory"});
    assert!(
        r.invoke(
            "artifact_task",
            inventory,
            &PermissionSet::read_only(),
            false
        )
        .await
        .unwrap()
        .ok
    );
    let r = registry(p, FsAccess::Full);
    for change in [
        json!({"output_root":"../bad"}),
        json!({"input_root":".env"}),
        json!({"preserve_source":false}),
        json!({"file_pattern":"!*.rs"}),
        json!({"command":"noop"}),
    ] {
        let mut invalid = args.clone();
        invalid
            .as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        assert!(
            r.validate_invocation("artifact_task", invalid.clone())
                .is_err(),
            "{invalid}"
        );
    }
    let ctx = ToolExecutionContext::default();
    let root = WorkspaceRoot::new(p);
    let task = Task::parse(&args, &root).unwrap();
    let start = Instant::now();
    let matcher = task.matcher().unwrap();
    let prepared = batch::prepare(root, task, matcher, &ctx, start).unwrap();
    ctx.cancellation_token().cancel();
    assert!(prepared.publish(&ctx, start).is_err());
    assert_eq!(fs::read_dir(p).unwrap().count(), 1);
}

#[cfg(any(unix, windows))]
#[tokio::test]
async fn links_are_skipped_and_cannot_redirect_input_or_output() {
    let project = tempfile::tempdir().unwrap();
    let external = tempfile::tempdir().unwrap();
    let p = project.path();
    fs::write(p.join("file.txt"), "ok").unwrap();
    fs::write(external.path().join("other.txt"), "other").unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(external.path(), p.join("alias")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(external.path(), p.join("alias")).unwrap();
    let r = registry(p, FsAccess::Full);
    let out = run(&r, json!({"operation":"inventory","input_root":"."})).await;
    assert_eq!(out.value["matched"], 1, "{out:?}");
    assert_eq!(out.value["skipped_entries"], 1);
    assert!(
        !run(&r, json!({"operation":"inventory","input_root":"alias"}))
            .await
            .ok
    );
    let redirected = json!({"operation":"copy","input_root":"file.txt","output_root":"alias/out"});
    assert!(r
        .get("artifact_task")
        .unwrap()
        .tool
        .approval_constraint(&redirected)
        .is_err());
    assert!(!external.path().join("out").exists());
}

#[tokio::test]
async fn empty_match_timeout_and_oversized_files_leave_no_output() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    let r = registry(p, FsAccess::Workspace);
    let args = json!({"input_root":".","operation":"copy","output_root":"out"});
    let empty = run(&r, args.clone()).await;
    assert_eq!(empty.value["code"], "input_missing", "{empty:?}");
    fs::File::create(p.join("large"))
        .unwrap()
        .set_len(16 * 1024 * 1024 + 1)
        .unwrap();
    let limited = run(&r, args.clone()).await;
    assert_eq!(limited.value["code"], "input_validation_error");
    let timed = r
        .invoke_with_context(
            "artifact_task",
            args,
            &PermissionSet::developer(),
            true,
            ToolExecutionContext::default().with_timeout(std::time::Duration::ZERO),
        )
        .await
        .unwrap();
    assert!(timed.value["harness_execution"]
        .get("next_action")
        .is_none());
    assert_eq!(fs::read_dir(p).unwrap().count(), 1);
}
