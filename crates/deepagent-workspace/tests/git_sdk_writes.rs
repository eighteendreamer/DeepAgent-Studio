use deepagent_workspace::git_sdk::{ensure_repository, DiffScope, GitRepository, WriteRequest};
use std::{fs, path::Path, process::Command};

fn fixture() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    let out = Command::new("git")
        .arg("-C")
        .arg(root.path())
        .args(["init", "-q", "-b", "main"])
        .output()
        .unwrap();
    assert!(out.status.success());
    for (key, value) in [
        ("user.name", "Write Fixture"),
        ("user.email", "fixture@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
        ("core.hooksPath", "disabled-fixture-hooks"),
    ] {
        assert!(Command::new("git")
            .arg("-C")
            .arg(root.path())
            .args(["config", key, value])
            .status()
            .unwrap()
            .success());
    }
    root
}

fn write(root: &Path, request: WriteRequest) -> String {
    request.execute(root).unwrap()
}
fn stage(root: &Path, paths: &[&str]) {
    write(
        root,
        WriteRequest::Stage {
            paths: Some(paths.iter().map(|s| s.to_string()).collect()),
        },
    );
}
fn commit(root: &Path, message: &str) {
    write(
        root,
        WriteRequest::Commit {
            message: message.into(),
            paths: None,
        },
    );
}

#[test]
fn git_sdk_application_identity_is_a_default_not_a_config_write() {
    let temp = tempfile::tempdir().unwrap();
    ensure_repository(temp.path()).unwrap();
    let repo = git2::Repository::open(temp.path()).unwrap();
    let mut config = repo.config().unwrap();
    config.set_bool("commit.gpgsign", false).unwrap();
    config
        .set_str("core.hooksPath", "disabled-fixture-hooks")
        .unwrap();
    let config_path = repo.path().join("config");
    let before = fs::read(&config_path).unwrap();
    fs::write(temp.path().join("file.txt"), "application identity\n").unwrap();
    stage(temp.path(), &["file.txt"]);
    let request = WriteRequest::Commit {
        message: "application default".into(),
        paths: None,
    };
    request
        .execute_with_identity(temp.path(), Some(("App User", "app@example.invalid")))
        .unwrap();
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    assert_eq!(head.author().name().unwrap(), "App User");
    assert_eq!(head.committer().email().unwrap(), "app@example.invalid");
    assert_eq!(fs::read(&config_path).unwrap(), before);

    config.set_str("user.name", "Repository User").unwrap();
    config
        .set_str("user.email", "repository@example.invalid")
        .unwrap();
    let before = fs::read(&config_path).unwrap();
    fs::write(temp.path().join("file.txt"), "repository identity\n").unwrap();
    stage(temp.path(), &["file.txt"]);
    request
        .execute_with_identity(temp.path(), Some(("App User", "app@example.invalid")))
        .unwrap();
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    assert_eq!(head.author().name().unwrap(), "Repository User");
    assert_eq!(
        head.committer().email().unwrap(),
        "repository@example.invalid"
    );
    assert_eq!(fs::read(&config_path).unwrap(), before);
}

#[test]
fn git_sdk_initialization_preserves_existing_and_parent_repositories() {
    let root = tempfile::tempdir().unwrap();
    let project = root.path().join("project");
    fs::create_dir(&project).unwrap();
    fs::write(project.join("keep.txt"), "keep").unwrap();
    ensure_repository(&project).unwrap();
    let head = fs::read(project.join(".git/HEAD")).unwrap();
    let index = project.join(".git/index");
    assert!(!index.exists(), "initialization must not stage files");
    let nested = project.join("nested");
    fs::create_dir(&nested).unwrap();
    ensure_repository(&nested).unwrap();
    assert!(!nested.join(".git").exists());
    assert_eq!(fs::read(project.join(".git/HEAD")).unwrap(), head);
    assert_eq!(
        fs::read_to_string(project.join("keep.txt")).unwrap(),
        "keep"
    );
    assert!(ensure_repository(&root.path().join("missing")).is_err());
    let broken = root.path().join("broken");
    fs::create_dir(&broken).unwrap();
    fs::write(broken.join(".git"), "gitdir: missing-dir\n").unwrap();
    assert!(ensure_repository(&broken).is_err());
}

#[test]
fn git_sdk_writes_stage_unstage_commit_unicode_delete_and_preserve_other_staging() {
    let root = fixture();
    let path = root.path();
    fs::write(path.join("first.txt"), "base\n").unwrap();
    fs::write(path.join("other.txt"), "other\n").unwrap();
    stage(path, &["first.txt", "other.txt"]);
    write(
        path,
        WriteRequest::Unstage {
            paths: vec!["other.txt".into()],
        },
    );
    commit(path, "initial \"quoted\" 中文");
    let repo = GitRepository::discover(path).unwrap().unwrap();
    assert_eq!(repo.log(1).unwrap()[0].subject, "initial \"quoted\" 中文");
    stage(path, &["other.txt"]);
    fs::write(path.join("first.txt"), "current bytes\n").unwrap();
    write(
        path,
        WriteRequest::Commit {
            message: "selected".into(),
            paths: Some(vec!["first.txt".into()]),
        },
    );
    let staged = repo.diff(DiffScope::Staged, None, 96000).unwrap().text;
    assert!(staged.contains("other.txt"));
    assert!(!staged.contains("first.txt"));
    fs::remove_file(path.join("first.txt")).unwrap();
    stage(path, &["first.txt"]);
    assert!(repo
        .diff(DiffScope::Staged, None, 96000)
        .unwrap()
        .text
        .contains("deleted file"));
}

#[test]
fn git_sdk_writes_reject_escape_signing_hooks_and_secret_without_moving_head() {
    let root = fixture();
    let path = root.path();
    fs::write(path.join("file.txt"), "base\n").unwrap();
    stage(path, &["file.txt"]);
    commit(path, "baseline");
    let before = fs::read(path.join(".git/refs/heads/main")).unwrap();
    assert!(WriteRequest::Stage {
        paths: Some(vec!["../outside".into()])
    }
    .execute(path)
    .is_err());
    Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["config", "commit.gpgsign", "true"])
        .status()
        .unwrap();
    fs::write(path.join("file.txt"), "changed\n").unwrap();
    stage(path, &["file.txt"]);
    assert!(WriteRequest::Commit {
        message: "must sign".into(),
        paths: None
    }
    .execute(path)
    .unwrap_err()
    .message()
    .contains("sign"));
    Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["config", "commit.gpgsign", "false"])
        .status()
        .unwrap();
    fs::create_dir(path.join("disabled-fixture-hooks")).unwrap();
    fs::write(
        path.join("disabled-fixture-hooks/pre-commit"),
        "#!/bin/sh\nexit 1\n",
    )
    .unwrap();
    assert!(WriteRequest::Commit {
        message: "must honor hook".into(),
        paths: None
    }
    .execute(path)
    .unwrap_err()
    .message()
    .contains("hook"));
    assert_eq!(fs::read(path.join(".git/refs/heads/main")).unwrap(), before);
}

#[test]
fn git_sdk_writes_safe_switch_refuses_dirty_files_and_checked_out_worktree() {
    let root = fixture();
    let path = root.path();
    fs::write(path.join("file.txt"), "base\n").unwrap();
    stage(path, &["file.txt"]);
    commit(path, "base");
    write(
        path,
        WriteRequest::Switch {
            branch: "feature".into(),
            start: None,
            create: true,
        },
    );
    fs::write(path.join("file.txt"), "feature\n").unwrap();
    stage(path, &["file.txt"]);
    commit(path, "feature");
    write(
        path,
        WriteRequest::Switch {
            branch: "main".into(),
            start: None,
            create: false,
        },
    );
    assert_eq!(fs::read_to_string(path.join("file.txt")).unwrap(), "base\n");
    fs::write(path.join("file.txt"), "user dirty\n").unwrap();
    assert!(WriteRequest::Switch {
        branch: "feature".into(),
        start: None,
        create: false
    }
    .execute(path)
    .is_err());
    assert_eq!(
        fs::read_to_string(path.join("file.txt")).unwrap(),
        "user dirty\n"
    );
    assert_eq!(
        GitRepository::discover(path)
            .unwrap()
            .unwrap()
            .head()
            .unwrap()
            .branch
            .as_deref(),
        Some("main")
    );
    fs::write(path.join("file.txt"), "base\n").unwrap();
    // Keep the linked checkout inside a separate owned disposable directory.
    let owner = tempfile::tempdir().unwrap();
    let linked = owner.path().join("linked");
    assert!(Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["worktree", "add", "-q"])
        .arg(&linked)
        .arg("feature")
        .status()
        .unwrap()
        .success());
    assert!(WriteRequest::Switch {
        branch: "feature".into(),
        start: None,
        create: false
    }
    .execute(path)
    .unwrap_err()
    .message()
    .contains("another worktree"));
}

#[test]
fn git_sdk_p2_blocks_secrets_incomplete_scans_and_active_filters() {
    let root = fixture();
    let path = root.path();
    fs::write(path.join("file.txt"), "base\n").unwrap();
    stage(path, &["file.txt"]);
    commit(path, "base");
    let before = fs::read(path.join(".git/refs/heads/main")).unwrap();
    fs::write(path.join("file.txt"), "token=AKIAIOSFODNN7EXAMPLE\n").unwrap();
    stage(path, &["file.txt"]);
    let request = WriteRequest::Commit {
        message: "guard".into(),
        paths: None,
    };
    assert!(request
        .execute(path)
        .unwrap_err()
        .message()
        .contains("secrets"));
    fs::write(path.join("file.txt"), "x".repeat(4 * 1024 * 1024 + 64)).unwrap();
    stage(path, &["file.txt"]);
    assert!(request
        .execute(path)
        .unwrap_err()
        .message()
        .contains("4 MiB"));
    assert_eq!(fs::read(path.join(".git/refs/heads/main")).unwrap(), before);
    fs::write(path.join(".gitattributes"), "*.txt filter=fixture\n").unwrap();
    assert!(WriteRequest::Stage {
        paths: Some(vec!["file.txt".into()])
    }
    .execute(path)
    .unwrap_err()
    .message()
    .contains("filters"));
}

#[test]
fn git_sdk_p2_remote_tracking_branch_switch_is_native() {
    let root = fixture();
    let path = root.path();
    fs::write(path.join("file.txt"), "base\n").unwrap();
    stage(path, &["file.txt"]);
    commit(path, "base");
    for args in [
        vec![
            "remote",
            "add",
            "origin",
            "https://example.invalid/fixture.git",
        ],
        vec!["update-ref", "refs/remotes/origin/remote-feature", "HEAD"],
    ] {
        assert!(Command::new("git")
            .arg("-C")
            .arg(path)
            .args(args)
            .status()
            .unwrap()
            .success());
    }
    write(
        path,
        WriteRequest::Switch {
            branch: "refs/remotes/origin/remote-feature".into(),
            start: None,
            create: false,
        },
    );
    let head = GitRepository::discover(path)
        .unwrap()
        .unwrap()
        .head()
        .unwrap();
    assert_eq!(head.branch.as_deref(), Some("remote-feature"));
    assert_eq!(head.upstream.as_deref(), Some("origin/remote-feature"));
}

#[test]
fn git_sdk_p2_conflict_resolution_can_be_staged_without_creating_a_wrong_merge_commit() {
    let root = fixture();
    let path = root.path();
    fs::write(path.join("file.txt"), "base\n").unwrap();
    stage(path, &["file.txt"]);
    commit(path, "base");
    write(
        path,
        WriteRequest::Switch {
            branch: "feature".into(),
            start: None,
            create: true,
        },
    );
    fs::write(path.join("file.txt"), "feature\n").unwrap();
    stage(path, &["file.txt"]);
    commit(path, "feature");
    write(
        path,
        WriteRequest::Switch {
            branch: "main".into(),
            start: None,
            create: false,
        },
    );
    fs::write(path.join("file.txt"), "main\n").unwrap();
    stage(path, &["file.txt"]);
    commit(path, "main");
    let merge = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["merge", "feature"])
        .output()
        .unwrap();
    assert!(!merge.status.success());
    assert!(path.join(".git/MERGE_HEAD").exists());
    fs::write(path.join("file.txt"), "resolved\n").unwrap();
    stage(path, &["file.txt"]);
    let status = GitRepository::discover(path)
        .unwrap()
        .unwrap()
        .status()
        .unwrap();
    assert!(status.iter().all(|file| !file.status.contains('U')));
    let before = fs::read(path.join(".git/refs/heads/main")).unwrap();
    assert!(WriteRequest::Commit {
        message: "must not lose merge parent".into(),
        paths: None
    }
    .execute(path)
    .is_err());
    assert_eq!(fs::read(path.join(".git/refs/heads/main")).unwrap(), before);
}

#[test]
fn git_sdk_p2_an_old_lock_file_does_not_permanently_block_writes() {
    if let Some(path) = std::env::var_os("DEEPAGENT_NATIVE_LOCK_CHILD") {
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .unwrap();
        fs2::FileExt::lock_exclusive(&file).unwrap();
        // Exit without running Rust destructors: the OS must release the lock.
        std::process::exit(0);
    }
    let root = fixture();
    fs::write(root.path().join("file.txt"), "fixture\n").unwrap();
    fs::write(root.path().join(".git/deepagent-write.lock"), "").unwrap();
    stage(root.path(), &["file.txt"]);
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(root.path().join(".git/deepagent-write.lock"))
        .unwrap();
    fs2::FileExt::lock_exclusive(&lock).unwrap();
    assert!(WriteRequest::Stage { paths: None }
        .execute(root.path())
        .is_err());
    drop(lock);
    stage(root.path(), &["file.txt"]);
    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "git_sdk_p2_an_old_lock_file_does_not_permanently_block_writes",
        ])
        .env(
            "DEEPAGENT_NATIVE_LOCK_CHILD",
            root.path().join(".git/deepagent-write.lock"),
        )
        .output()
        .unwrap();
    assert!(child.status.success());
    stage(root.path(), &["file.txt"]);
}
