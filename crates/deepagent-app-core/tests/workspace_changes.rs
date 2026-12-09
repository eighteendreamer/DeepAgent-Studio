use std::sync::Arc;

use deepagent_app_core::AppService;
use deepagent_core::clock::FixedClock;
use deepagent_persistence::{checkpoint_store::CheckpointStore, run_store::RunStore, Database};
use deepagent_runtime::CheckpointManager;
use deepagent_session::Session;

fn undo_fixture() -> (
    Arc<Database>,
    String,
    tempfile::TempDir,
    tempfile::TempDir,
    CheckpointManager,
) {
    let storage = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(storage.path().join("undo.sqlite")).unwrap());
    let clock = FixedClock::new(1);
    let session = Session::create(&db, &clock, Some("undo review")).unwrap();
    let id = session.id().to_string();
    RunStore::new(&db).create("undo-run", &id, None, 1).unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let checkpoint =
        CheckpointManager::new(db.clone(), "undo-run", 0, workspace.path(), storage.path())
            .unwrap();
    (db, id, workspace, storage, checkpoint)
}

#[test]
fn undo_turn_restores_only_its_changes_keeps_history_and_survives_reopen() {
    let (db, id, workspace, storage, checkpoint) = undo_fixture();
    let modified = workspace.path().join("用户 file.txt");
    let created = workspace.path().join("created.txt");
    let deleted = workspace.path().join("deleted.txt");
    std::fs::write(&modified, "user uncommitted\r\nbefore\r\n").unwrap();
    std::fs::write(&deleted, "keep me").unwrap();
    for file in [&modified, &created, &deleted] {
        checkpoint.capture_before(file).unwrap();
    }
    std::fs::write(&modified, "user uncommitted\r\nafter\r\n").unwrap();
    std::fs::write(&created, "new\n").unwrap();
    std::fs::remove_file(&deleted).unwrap();
    checkpoint
        .capture_after(&[modified.clone(), created.clone(), deleted.clone()])
        .unwrap();
    RunStore::new(&db)
        .finish("undo-run", "succeeded", None, 2)
        .unwrap();
    let app = AppService::from_shared(db.clone());
    let before = app.session_conversation(&id).unwrap();
    app.workspace_change_undo(&id, "undo-run").unwrap();
    assert_eq!(
        std::fs::read_to_string(&modified).unwrap(),
        "user uncommitted\r\nbefore\r\n"
    );
    assert!(!created.exists());
    assert_eq!(std::fs::read_to_string(&deleted).unwrap(), "keep me");
    assert_eq!(
        app.session_conversation(&id).unwrap(),
        before,
        "undo must not rewind the conversation"
    );
    let reopened = AppService::new(Database::open(storage.path().join("undo.sqlite")).unwrap());
    assert!(reopened.workspace_change_turns(&id).unwrap()[0].undone);
    // Repeated clicks must not restore over edits made after a successful undo.
    std::fs::write(&modified, "later user work").unwrap();
    reopened.workspace_change_undo(&id, "undo-run").unwrap();
    assert_eq!(
        std::fs::read_to_string(&modified).unwrap(),
        "later user work"
    );
    assert!(
        !workspace.path().join(".git").exists(),
        "no Git installation or user repository is required"
    );
}

#[test]
fn undo_turn_rejects_later_edits_before_restoring_any_file() {
    let (db, id, workspace, _storage, checkpoint) = undo_fixture();
    let first = workspace.path().join("first.txt");
    let second = workspace.path().join("second.txt");
    for path in [&first, &second] {
        std::fs::write(path, "before\n").unwrap();
        checkpoint.capture_before(path).unwrap();
        std::fs::write(path, "agent\n").unwrap();
    }
    checkpoint
        .capture_after(&[first.clone(), second.clone()])
        .unwrap();
    RunStore::new(&db)
        .finish("undo-run", "succeeded", None, 2)
        .unwrap();
    std::fs::write(&second, "later user edit\n").unwrap();
    let app = AppService::from_shared(db);
    assert!(app
        .workspace_change_undo(&id, "undo-run")
        .unwrap_err()
        .to_string()
        .contains("后续修改"));
    assert_eq!(std::fs::read_to_string(&first).unwrap(), "agent\n");
    assert_eq!(
        std::fs::read_to_string(&second).unwrap(),
        "later user edit\n"
    );
    assert!(!app.workspace_change_turns(&id).unwrap()[0].undone);
}

#[test]
fn undo_turn_requires_owning_idle_session_and_complete_snapshot() {
    let (db, id, workspace, _storage, checkpoint) = undo_fixture();
    let path = workspace.path().join("a.txt");
    checkpoint.capture_before(&path).unwrap();
    std::fs::write(&path, "new\n").unwrap();
    checkpoint
        .capture_after(std::slice::from_ref(&path))
        .unwrap();
    let app = AppService::from_shared(db.clone());
    assert!(
        app.workspace_change_undo(&id, "undo-run").is_err(),
        "a running turn cannot be undone"
    );
    RunStore::new(&db)
        .finish("undo-run", "succeeded", None, 2)
        .unwrap();
    let clock = FixedClock::new(3);
    let other = Session::create(&db, &clock, None).unwrap();
    assert!(app
        .workspace_change_undo(&other.id().to_string(), "undo-run")
        .is_err());
    let session = Session::recover(&db, &clock, id.parse().unwrap()).unwrap();
    let activity = session.acquire_activity().unwrap();
    assert!(app.workspace_change_undo(&id, "undo-run").is_err());
    drop(activity);
    let mut record = CheckpointStore::new(&db)
        .get(checkpoint.id())
        .unwrap()
        .unwrap();
    let mut manifest: serde_json::Value = serde_json::from_str(&record.manifest).unwrap();
    manifest["review_files"][0]["truncated"] = true.into();
    record.manifest = manifest.to_string();
    CheckpointStore::new(&db).put(&record).unwrap();
    assert!(app.workspace_change_undo(&id, "undo-run").is_err());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "new\n");
}

#[test]
fn turn_changes_are_net_durable_and_do_not_include_preexisting_user_edits() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let clock = FixedClock::new(1);
    let session = Session::create(&db, &clock, Some("review")).unwrap();
    let session_id = session.id().to_string();
    RunStore::new(&db)
        .create("review-run", &session_id, None, 1)
        .unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let storage = tempfile::tempdir().unwrap();
    let path = workspace.path().join("user.txt");
    std::fs::write(&path, "user edit\noriginal\n").unwrap();
    let checkpoint = CheckpointManager::new(
        db.clone(),
        "review-run",
        0,
        workspace.path(),
        storage.path(),
    )
    .unwrap();
    checkpoint.capture_before(&path).unwrap();
    std::fs::write(&path, "user edit\nintermediate\n").unwrap();
    checkpoint
        .capture_after(std::slice::from_ref(&path))
        .unwrap();
    std::fs::write(&path, "user edit\nfinal\n").unwrap();
    checkpoint
        .capture_after(std::slice::from_ref(&path))
        .unwrap();
    RunStore::new(&db)
        .finish("review-run", "succeeded", None, 2)
        .unwrap();
    let app = AppService::from_shared(db.clone());
    let turns = app.workspace_change_turns(&session_id).unwrap();
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].version, 1);
    assert_eq!(turns[0].files[0].additions, Some(1));
    assert_eq!(turns[0].files[0].deletions, Some(1));
    assert_eq!(turns[0].files[0].path, "user.txt");
    std::fs::write(&path, "later unrelated contents\n").unwrap();
    let reloaded = AppService::from_shared(db);
    let diff = reloaded
        .workspace_change_diff(&session_id, &turns[0].checkpoint_id, "user.txt")
        .unwrap();
    assert!(diff.text.contains("-original"));
    assert!(diff.text.contains("+final"));
    assert!(!diff.text.contains("+user edit"));
    assert!(!diff.text.contains("intermediate"));
    assert!(!diff.text.contains("unrelated"));
}

#[test]
fn turn_changes_are_hidden_until_the_run_finishes() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let clock = FixedClock::new(1);
    let session = Session::create(&db, &clock, Some("review")).unwrap();
    let session_id = session.id().to_string();
    RunStore::new(&db)
        .create("review-running", &session_id, None, 1)
        .unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let storage = tempfile::tempdir().unwrap();
    let path = workspace.path().join("during-run.txt");
    let checkpoint = CheckpointManager::new(
        db.clone(),
        "review-running",
        0,
        workspace.path(),
        storage.path(),
    )
    .unwrap();
    checkpoint.capture_before(&path).unwrap();
    std::fs::write(&path, "in progress\n").unwrap();
    checkpoint
        .capture_after(std::slice::from_ref(&path))
        .unwrap();

    let app = AppService::from_shared(db.clone());
    assert!(
        app.workspace_change_turns(&session_id).unwrap().is_empty(),
        "an intermediate checkpoint must not be presented as a completed turn"
    );

    RunStore::new(&db)
        .finish("review-running", "succeeded", None, 2)
        .unwrap();
    let turns = app.workspace_change_turns(&session_id).unwrap();
    assert_eq!(turns.len(), 1);
    assert!(!turns[0].running);
    assert_eq!(turns[0].files[0].path, "during-run.txt");
}

#[test]
fn turn_changes_cover_creation_deletion_noop_and_binary_without_fake_counts() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let clock = FixedClock::new(1);
    let session = Session::create(&db, &clock, None).unwrap();
    let session_id = session.id().to_string();
    RunStore::new(&db)
        .create("review-kinds", &session_id, None, 1)
        .unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let storage = tempfile::tempdir().unwrap();
    let checkpoint = CheckpointManager::new(
        db.clone(),
        "review-kinds",
        0,
        workspace.path(),
        storage.path(),
    )
    .unwrap();
    let created = workspace.path().join("created.txt");
    let deleted = workspace.path().join("deleted.txt");
    let noop = workspace.path().join("noop.txt");
    let binary = workspace.path().join("image.bin");
    std::fs::write(&deleted, "old\n").unwrap();
    std::fs::write(&noop, "unchanged\n").unwrap();
    for path in [&created, &deleted, &noop, &binary] {
        checkpoint.capture_before(path).unwrap();
    }
    std::fs::write(&created, "new\n").unwrap();
    std::fs::remove_file(&deleted).unwrap();
    std::fs::write(&binary, [0, 1, 2, 0]).unwrap();
    checkpoint
        .capture_after(&[created, deleted, noop, binary])
        .unwrap();
    RunStore::new(&db)
        .finish("review-kinds", "succeeded", None, 2)
        .unwrap();
    let app = AppService::from_shared(db);
    let turns = app.workspace_change_turns(&session_id).unwrap();
    let files = &turns[0].files;
    assert_eq!(files.len(), 3);
    assert_eq!(
        files
            .iter()
            .find(|f| f.path == "created.txt")
            .unwrap()
            .additions,
        Some(1)
    );
    assert_eq!(
        files
            .iter()
            .find(|f| f.path == "deleted.txt")
            .unwrap()
            .deletions,
        Some(1)
    );
    let binary = files.iter().find(|f| f.path == "image.bin").unwrap();
    assert_eq!(binary.additions, None);
    assert!(binary.unavailable_reason.is_some());
}

#[test]
fn review_requests_cannot_cross_sessions_or_escape_snapshot_storage() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let clock = FixedClock::new(1);
    let a = Session::create(&db, &clock, None).unwrap();
    let b = Session::create(&db, &clock, None).unwrap();
    RunStore::new(&db)
        .create("scoped-review", &a.id().to_string(), None, 1)
        .unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let storage = tempfile::tempdir().unwrap();
    let path = workspace.path().join("file.txt");
    let checkpoint = CheckpointManager::new(
        db.clone(),
        "scoped-review",
        0,
        workspace.path(),
        storage.path(),
    )
    .unwrap();
    checkpoint.capture_before(&path).unwrap();
    std::fs::write(&path, "new\n").unwrap();
    checkpoint.capture_after(&[path]).unwrap();
    let app = AppService::from_shared(db.clone());
    assert!(app
        .workspace_change_diff(&b.id().to_string(), checkpoint.id(), "file.txt")
        .is_err());
    assert!(app
        .workspace_change_diff(&a.id().to_string(), checkpoint.id(), "../file.txt")
        .is_err());
    let mut record = CheckpointStore::new(&db)
        .get(checkpoint.id())
        .unwrap()
        .unwrap();
    let mut manifest: serde_json::Value = serde_json::from_str(&record.manifest).unwrap();
    manifest["review_files"][0]["patch_file"] = serde_json::json!("../outside.patch");
    record.manifest = manifest.to_string();
    CheckpointStore::new(&db).put(&record).unwrap();
    assert!(app
        .workspace_change_diff(&a.id().to_string(), checkpoint.id(), "file.txt")
        .is_err());
}

#[test]
fn workspace_diff_compares_head_to_final_contents_including_staged_edits() {
    let repo = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .current_dir(repo.path())
            .args([
                "-c",
                "core.autocrlf=false",
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.invalid",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["init", "--quiet"]);
    let file = repo.path().join("file.txt");
    std::fs::write(&file, "original\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "--quiet", "-m", "fixture"]);
    std::fs::write(&file, "staged\n").unwrap();
    git(&["add", "."]);
    std::fs::write(&file, "final\nextra\n").unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let service =
        deepagent_app_core::GitService::new(Arc::new(deepagent_app_core::ProjectService::new(db)));
    let path = repo.path().to_str().unwrap();
    let summary = service.changes(path).unwrap();
    assert_eq!((summary.additions, summary.deletions), (2, 1));
    let diff = service.worktree_diff(path, "file.txt").unwrap();
    assert!(diff.text.contains("-original"));
    assert!(diff.text.contains("+final"));
    assert!(!diff.text.contains("staged"));
    assert!(service.worktree_diff(path, "../outside.txt").is_err());
}

#[test]
fn an_empty_new_turn_does_not_inherit_the_previous_turns_files() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let clock = FixedClock::new(1);
    let session = Session::create(&db, &clock, None).unwrap();
    let id = session.id().to_string();
    let workspace = tempfile::tempdir().unwrap();
    let storage = tempfile::tempdir().unwrap();
    RunStore::new(&db)
        .create("first-turn", &id, None, 1)
        .unwrap();
    let first = CheckpointManager::new(
        db.clone(),
        "first-turn",
        0,
        workspace.path(),
        storage.path(),
    )
    .unwrap();
    let file = workspace.path().join("file.txt");
    first.capture_before(&file).unwrap();
    std::fs::write(&file, "first\n").unwrap();
    first.capture_after(&[file]).unwrap();
    RunStore::new(&db)
        .finish("first-turn", "succeeded", None, 2)
        .unwrap();
    RunStore::new(&db)
        .create("empty-turn", &id, None, 2)
        .unwrap();
    let _empty = CheckpointManager::new(
        db.clone(),
        "empty-turn",
        0,
        workspace.path(),
        storage.path(),
    )
    .unwrap();
    RunStore::new(&db)
        .finish("empty-turn", "succeeded", None, 3)
        .unwrap();
    let app = AppService::from_shared(db);
    let turns = app.workspace_change_turns(&id).unwrap();
    assert_eq!(turns[0].run_id, "empty-turn");
    assert!(turns[0].files.is_empty());
}

#[test]
fn turn_review_survives_closing_and_reopening_the_database() {
    let root = tempfile::tempdir().unwrap();
    let database = root.path().join("state.db");
    let workspace = root.path().join("workspace");
    let storage = root.path().join("checkpoints");
    std::fs::create_dir_all(&workspace).unwrap();
    let file = workspace.join("saved.txt");
    let (session_id, checkpoint_id) = {
        let db = Arc::new(Database::open(&database).unwrap());
        let clock = FixedClock::new(1);
        let session = Session::create(&db, &clock, None).unwrap();
        let session_id = session.id().to_string();
        RunStore::new(&db)
            .create("persisted-turn", &session_id, None, 1)
            .unwrap();
        let checkpoint =
            CheckpointManager::new(db.clone(), "persisted-turn", 0, &workspace, &storage).unwrap();
        checkpoint.capture_before(&file).unwrap();
        std::fs::write(&file, "saved before restart\n").unwrap();
        checkpoint
            .capture_after(std::slice::from_ref(&file))
            .unwrap();
        RunStore::new(&db)
            .finish("persisted-turn", "succeeded", None, 2)
            .unwrap();
        (session_id, checkpoint.id().to_owned())
    };
    std::fs::write(&file, "changed after restart\n").unwrap();
    let app = AppService::new(Database::open(&database).unwrap());
    assert_eq!(app.workspace_change_turns(&session_id).unwrap().len(), 1);
    let diff = app
        .workspace_change_diff(&session_id, &checkpoint_id, "saved.txt")
        .unwrap();
    assert_eq!(diff.version, 1);
    assert!(diff.text.contains("+saved before restart"));
    assert!(!diff.text.contains("changed after restart"));
}
