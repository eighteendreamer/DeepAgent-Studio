use deepagent_workspace::git_sdk::ManagedWorktrees;
use git2::{Repository, Signature};
use std::{fs, path::Path};

fn fixture() -> (tempfile::TempDir, Repository, ManagedWorktrees) {
    let root = tempfile::tempdir().unwrap();
    let repo = Repository::init_opts(
        root.path(),
        git2::RepositoryInitOptions::new().external_template(false),
    )
    .unwrap();
    let mut config = repo.config().unwrap();
    config
        .set_str("core.hooksPath", "disabled-fixture-hooks")
        .unwrap();
    config.set_bool("commit.gpgsign", false).unwrap();
    config.set_bool("core.autocrlf", false).unwrap();
    commit(&repo, "initial");
    let manager = ManagedWorktrees::new(root.path(), root.path().join(".deepagent/worktrees"));
    (root, repo, manager)
}
fn commit(repo: &Repository, message: &str) -> git2::Oid {
    let mut index = repo.index().unwrap();
    index
        .add_all(["*"], git2::IndexAddOption::DEFAULT, None)
        .unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let parent = repo.head().ok().and_then(|r| r.peel_to_commit().ok());
    let sig = Signature::now("Fixture", "fixture@example.invalid").unwrap();
    repo.commit(
        Some("HEAD"),
        &sig,
        &sig,
        message,
        &tree,
        &parent.iter().collect::<Vec<_>>(),
    )
    .unwrap()
}

#[test]
fn git_sdk_session_creates_branch_and_local_ignore_without_changing_user_file() {
    let (root, repo, manager) = fixture();
    fs::write(root.path().join(".gitignore"), "# user rules\n").unwrap();
    let active = manager.enter_session("feature-1_x.2").unwrap();
    assert_eq!(active.branch, "wt/feature-1_x.2");
    assert!(!Repository::open(&active.path)
        .unwrap()
        .head_detached()
        .unwrap());
    assert!(repo.is_path_ignored(".deepagent/worktrees").unwrap());
    assert_eq!(
        fs::read_to_string(root.path().join(".gitignore")).unwrap(),
        "# user rules\n"
    );
    assert!(manager
        .snapshot(&active.name, Path::new(&active.path))
        .is_err());
    assert!(manager.remove(&active.name).is_err());
    assert!(manager.remove_session(&active, false).unwrap().removed);
    assert!(repo
        .find_branch(&active.branch, git2::BranchType::Local)
        .is_err());
    fs::write(root.path().join(".gitignore"), "!/.deepagent/worktrees/\n").unwrap();
    let ignored = std::process::Command::new("git")
        .arg("-C")
        .arg(root.path())
        .args(["check-ignore", "-q", ".deepagent/worktrees"])
        .output()
        .unwrap();
    assert!(
        !ignored.status.success(),
        "test pattern did not unignore the fixture"
    );
    assert!(manager.enter_session("negated").is_err());
    assert!(!root.path().join(".deepagent/worktrees/negated").exists());
    assert_eq!(
        fs::read_to_string(root.path().join(".gitignore")).unwrap(),
        "!/.deepagent/worktrees/\n"
    );
}

#[test]
fn git_sdk_session_dirty_and_ignored_files_require_explicit_discard() {
    let (_root, _repo, manager) = fixture();
    let active = manager.enter_session("dirty").unwrap();
    let path = Path::new(&active.path);
    fs::write(path.join(".gitignore"), "ignored.txt\n").unwrap();
    fs::write(path.join("ignored.txt"), "keep ignored").unwrap();
    let refused = manager.remove_session(&active, false).unwrap();
    assert!(!refused.removed);
    assert_eq!(refused.uncommitted_count, 2);
    assert!(path.join("ignored.txt").is_file());
    assert!(manager.remove_session(&active, true).unwrap().removed);
    assert!(!path.exists());
}

#[test]
fn git_sdk_session_unmerged_commits_are_preserved_until_another_branch_contains_them() {
    let (_root, repo, manager) = fixture();
    let active = manager.enter_session("commits").unwrap();
    let child = Repository::open(&active.path).unwrap();
    fs::write(Path::new(&active.path).join("new.txt"), "committed").unwrap();
    let tip = commit(&child, "child");
    drop(child);
    let refused = manager.remove_session(&active, false).unwrap();
    assert!(!refused.removed);
    assert_eq!(refused.unmerged_commits, 1);
    repo.reference("refs/heads/retained", tip, false, "fixture")
        .unwrap();
    assert!(manager.remove_session(&active, false).unwrap().removed);
    assert_eq!(
        repo.find_reference("refs/heads/retained").unwrap().target(),
        Some(tip)
    );
}

#[test]
fn git_sdk_session_discard_cannot_bypass_ownership_locks_or_corrupt_index() {
    let (_root, repo, manager) = fixture();
    let active = manager.enter_session("protected").unwrap();
    let child = Repository::open(&active.path).unwrap();
    let mut forged = active.clone();
    forged.base_commit = "0".repeat(40);
    assert!(manager.remove_session(&forged, true).is_err());
    repo.find_worktree(&active.name)
        .unwrap()
        .lock(Some("user lock"))
        .unwrap();
    assert!(manager.remove_session(&active, true).is_err());
    repo.find_worktree(&active.name).unwrap().unlock().unwrap();
    let branch_lock = repo.commondir().join("refs/heads/wt/protected.lock");
    fs::write(&branch_lock, "fixture lock").unwrap();
    assert!(manager.remove_session(&active, true).is_err());
    fs::remove_file(branch_lock).unwrap();
    fs::write(child.path().join("index"), "corrupt index").unwrap();
    assert!(manager.remove_session(&active, true).is_err());
    assert!(Path::new(&active.path).is_dir());
}

#[test]
fn git_sdk_session_nested_workspace_ignore_escapes_literal_path_and_refuses_shared_branch() {
    let (root, repo, manager) = fixture();
    let nested = root.path().join("nested [x] space");
    fs::create_dir(&nested).unwrap();
    let nested_manager = ManagedWorktrees::new(&nested, nested.join(".deepagent/worktrees"));
    let active = nested_manager.enter_session("one").unwrap();
    assert!(repo
        .is_path_ignored("nested [x] space/.deepagent/worktrees")
        .unwrap());
    let other = manager.enter_session("other").unwrap();
    // Simulate an external client forcing a second checkout; the SDK's normal
    // set_head correctly prevents creating this condition itself.
    fs::write(
        Repository::open(&other.path).unwrap().path().join("HEAD"),
        format!("ref: refs/heads/{}\n", active.branch),
    )
    .unwrap();
    assert!(nested_manager.remove_session(&active, true).is_err());
    assert!(Path::new(&active.path).is_dir() && Path::new(&other.path).is_dir());
}

#[test]
fn git_sdk_session_validates_base_before_creating_any_outside_directory() {
    let (root, _repo, _manager) = fixture();
    let outside = tempfile::tempdir().unwrap();
    let base = outside.path().join("not-created");
    let manager = ManagedWorktrees::new(root.path(), &base);
    assert!(manager.enter_session("outside").is_err());
    assert!(
        !base.exists(),
        "invalid base must be rejected before filesystem mutation"
    );
}

#[test]
fn git_sdk_session_owned_creation_is_idempotent_and_does_not_adopt_another_owner() {
    let (_root, _repo, manager) = fixture();
    let first = manager
        .enter_owned_session("owned", Some("session-operation-a"))
        .unwrap();
    let again = manager
        .enter_owned_session("owned", Some("session-operation-a"))
        .unwrap();
    assert_eq!(first.base_commit, again.base_commit);
    assert_eq!(first.path, again.path);
    assert!(manager
        .enter_owned_session("owned", Some("session-operation-b"))
        .is_err());
    let mut forged = first.clone();
    forged.owner = Some("session-operation-b".into());
    assert!(manager.inspect_session(&forged).is_err());
    assert!(manager.remove_session(&forged, true).is_err());
    assert!(manager.remove_session(&first, false).unwrap().removed);
    // Replaying the already-approved removal is a no-op after a process crash.
    assert!(manager.remove_session(&first, false).unwrap().removed);
}
