use deepagent_workspace::git_sdk::ManagedWorktrees;
use git2::{IndexAddOption, Repository, Signature};
use std::{fs, path::Path};

const TEXT: &str = "first\n1\n2\n3\n4\n5\n6\nlast\n";

#[test]
fn git_p4_preflight_and_apply_share_exact_target_and_candidate_guards() {
    let (_temp, repo, manager) = fixture();
    let base = manager.baseline().unwrap();
    let source = manager.create("source", &base, &[]).unwrap();
    fs::write(
        source.join("shared.txt"),
        TEXT.replace("first", "delivered"),
    )
    .unwrap();
    let output = manager.snapshot("source", &source).unwrap();
    let candidate = manager.prepare_integration("candidate", &[output]).unwrap();
    manager.check_integration(&candidate).unwrap();
    fs::write(candidate.path.join("shared.txt"), "user candidate edits\n").unwrap();
    assert!(manager.check_integration(&candidate).is_err());
    assert!(manager
        .apply_integration(&candidate, &candidate.revision)
        .is_err());
    assert_eq!(manager.baseline().unwrap(), base);
    assert_eq!(
        fs::read_to_string(candidate.path.join("shared.txt")).unwrap(),
        "user candidate edits\n"
    );
    fs::write(
        candidate.path.join("shared.txt"),
        TEXT.replace("first", "delivered"),
    )
    .unwrap();
    fs::write(repo.workdir().unwrap().join("main-only"), "newer main\n").unwrap();
    commit(&repo);
    assert!(manager.check_integration(&candidate).is_err());
    assert!(manager
        .apply_integration(&candidate, &candidate.revision)
        .is_err());
    assert!(repo.workdir().unwrap().join("main-only").exists());
}

fn fixture() -> (tempfile::TempDir, Repository, ManagedWorktrees) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("repo");
    let repo = Repository::init_opts(
        &root,
        git2::RepositoryInitOptions::new().external_template(false),
    )
    .unwrap();
    let mut config = repo.config().unwrap();
    config
        .set_str("core.hooksPath", "disabled-fixture-hooks")
        .unwrap();
    config.set_bool("commit.gpgsign", false).unwrap();
    config.set_bool("core.autocrlf", false).unwrap();
    fs::write(root.join("shared.txt"), TEXT).unwrap();
    fs::write(root.join(".gitignore"), "ignored.txt\n").unwrap();
    commit(&repo);
    let manager = ManagedWorktrees::new(&root, temp.path().join("worktrees"));
    (temp, repo, manager)
}

fn commit(repo: &Repository) -> String {
    let mut index = repo.index().unwrap();
    index.add_all(["*"], IndexAddOption::DEFAULT, None).unwrap();
    index.update_all(["*"], None).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = Signature::now("Fixture", "fixture@example.invalid").unwrap();
    let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    repo.commit(
        Some("HEAD"),
        &sig,
        &sig,
        "fixture",
        &tree,
        &parent.iter().collect::<Vec<_>>(),
    )
    .unwrap()
    .to_string()
}

fn content(repo: &Repository, oid: &str, path: &str) -> String {
    let tree = repo
        .find_commit(oid.parse().unwrap())
        .unwrap()
        .tree()
        .unwrap();
    let entry = tree.get_path(Path::new(path)).unwrap();
    String::from_utf8(repo.find_blob(entry.id()).unwrap().content().to_vec()).unwrap()
}

#[test]
fn git_sdk_p3_freezes_output_reachability_and_delivery_branch_before_queue_processing() {
    let (_temp, repo, manager) = fixture();
    let base = manager.baseline().unwrap();
    let source = manager.create("source", &base, &[]).unwrap();
    fs::write(source.join("shared.txt"), TEXT.replace("first", "agent-a")).unwrap();
    let output = manager.snapshot("source", &source).unwrap();
    let branch = repo.head().unwrap().name().unwrap().to_owned();
    let frozen = manager
        .freeze_integration(&"a".repeat(64), std::slice::from_ref(&output))
        .unwrap();
    assert_eq!(frozen.branch, branch);
    assert_eq!(frozen.baseline, base);
    fs::write(
        source.join("shared.txt"),
        "later source edits must not be delivered",
    )
    .unwrap();
    // A source publication can disappear independently. The queued copy must
    // remain pinned and still deliver exactly the originally published bytes.
    repo.find_reference("refs/deepagent/dag-output/source")
        .unwrap()
        .delete()
        .unwrap();
    let other = repo
        .branch(
            "other",
            &repo.head().unwrap().peel_to_commit().unwrap(),
            false,
        )
        .unwrap();
    repo.set_head(other.get().name().unwrap()).unwrap();
    assert!(manager
        .prepare_frozen_integration("wrong_target", &frozen)
        .is_err());
    repo.set_head(&branch).unwrap();
    let candidate = manager
        .prepare_frozen_integration("delivery", &frozen)
        .unwrap();
    assert_eq!(
        fs::read_to_string(candidate.path.join("shared.txt")).unwrap(),
        TEXT.replace("first", "agent-a")
    );
    manager
        .apply_integration(&candidate, &candidate.revision)
        .unwrap();
    manager.release_integration(&frozen).unwrap();
    assert!(manager
        .prepare_frozen_integration("released", &frozen)
        .is_err());
    assert_eq!(
        fs::read_to_string(source.join("shared.txt")).unwrap(),
        "later source edits must not be delivered"
    );
}

#[test]
fn git_sdk_p3_freeze_rejects_unpublished_inputs_and_changed_pins() {
    let (_temp, repo, manager) = fixture();
    let base = manager.baseline().unwrap();
    assert!(manager
        .freeze_integration(&"b".repeat(64), std::slice::from_ref(&base))
        .is_err());
    let source = manager.create("source", &base, &[]).unwrap();
    fs::write(source.join("shared.txt"), "published\n").unwrap();
    let output = manager.snapshot("source", &source).unwrap();
    let frozen = manager
        .freeze_integration(&"b".repeat(64), &[output])
        .unwrap();
    let reference = format!("refs/deepagent/integration/{}/input-000", frozen.id);
    repo.find_reference(&reference)
        .unwrap()
        .set_target(base.parse().unwrap(), "foreign update")
        .unwrap();
    assert!(manager
        .prepare_frozen_integration("ref_changed", &frozen)
        .is_err());
    assert!(manager.release_integration(&frozen).is_err());
    assert_eq!(
        repo.find_reference(&reference)
            .unwrap()
            .target()
            .unwrap()
            .to_string(),
        base
    );
}

#[test]
fn git_sdk_p3_delivery_keeps_the_target_chosen_before_agent_execution() {
    let (_temp, repo, manager) = fixture();
    let target = manager.baseline_state().unwrap();
    let source = manager.create("source", &target.revision, &[]).unwrap();
    fs::write(source.join("shared.txt"), "agent result\n").unwrap();
    let output = manager.snapshot("source", &source).unwrap();
    let other = repo
        .branch(
            "other",
            &repo.head().unwrap().peel_to_commit().unwrap(),
            false,
        )
        .unwrap();
    repo.set_head(other.get().name().unwrap()).unwrap();
    assert!(manager
        .freeze_integration_for(&"c".repeat(64), std::slice::from_ref(&output), &target)
        .is_err());
    repo.set_head(target.branch.as_deref().unwrap()).unwrap();
    fs::write(
        repo.workdir().unwrap().join("main-only"),
        "main can advance without changing the delivery target\n",
    )
    .unwrap();
    commit(&repo);
    let frozen = manager
        .freeze_integration_for(&"c".repeat(64), &[output], &target)
        .unwrap();
    assert_eq!(frozen.baseline, target.revision);
    let candidate = manager
        .prepare_frozen_integration("delivery", &frozen)
        .unwrap();
    manager
        .apply_integration(&candidate, &candidate.revision)
        .unwrap();
    assert!(repo.workdir().unwrap().join("main-only").is_file());
}

#[test]
fn git_sdk_integration_requires_exact_review_and_serializes_against_main_changes() {
    let (_temp, repo, manager) = fixture();
    let base = manager.baseline().unwrap();
    let source = manager.create("source", &base, &[]).unwrap();
    fs::write(source.join("shared.txt"), TEXT.replace("first", "agent")).unwrap();
    let revision = manager.snapshot("source", &source).unwrap();
    let candidate = manager
        .prepare_integration("delivery", &[revision])
        .unwrap();
    assert_eq!(manager.baseline().unwrap(), base);
    assert_eq!(
        fs::read_to_string(repo.workdir().unwrap().join("shared.txt")).unwrap(),
        TEXT
    );
    assert!(manager.apply_integration(&candidate, "unreviewed").is_err());
    fs::write(repo.workdir().unwrap().join("other.txt"), "main advanced").unwrap();
    let advanced = commit(&repo);
    assert!(manager
        .apply_integration(&candidate, &candidate.revision)
        .is_err());
    assert_eq!(manager.baseline().unwrap(), advanced);
    let next = manager
        .prepare_integration("rebuilt", &candidate.inputs)
        .unwrap();
    manager.apply_integration(&next, &next.revision).unwrap();
    assert_eq!(
        fs::read_to_string(repo.workdir().unwrap().join("shared.txt")).unwrap(),
        TEXT.replace("first", "agent")
    );
    assert_eq!(
        fs::read_to_string(repo.workdir().unwrap().join("other.txt")).unwrap(),
        "main advanced"
    );
}

#[test]
fn git_sdk_integration_refuses_modified_candidate_and_unmerged_output_collection() {
    let (_temp, _repo, manager) = fixture();
    let source = manager
        .create("source", &manager.baseline().unwrap(), &[])
        .unwrap();
    fs::write(source.join("shared.txt"), "agent change").unwrap();
    let revision = manager.snapshot("source", &source).unwrap();
    assert!(manager.collect_output("source", &revision).is_err());
    let candidate = manager
        .prepare_integration("delivery", std::slice::from_ref(&revision))
        .unwrap();
    fs::write(candidate.path.join("shared.txt"), "unreviewed change").unwrap();
    assert!(manager
        .apply_integration(&candidate, &candidate.revision)
        .is_err());
    fs::write(candidate.path.join("shared.txt"), "agent change").unwrap();
    manager
        .apply_integration(&candidate, &candidate.revision)
        .unwrap();
    manager.remove("source").unwrap();
    manager.collect_output("source", &revision).unwrap();
}

#[test]
fn git_sdk_execution_recovery_cannot_unlock_a_live_lease_or_a_user_lock() {
    let (_temp, repo, manager) = fixture();
    let path = manager
        .create("live", &manager.baseline().unwrap(), &[])
        .unwrap();
    let lease = manager.begin_execution("live", &path).unwrap();
    assert!(manager.recover_execution("live", &path).is_err());
    drop(lease); // process/future owner gone; durable protection remains
    assert!(manager.remove("live").is_err());
    manager.recover_execution("live", &path).unwrap();
    let worktree = repo.find_worktree("live").unwrap();
    worktree.lock(Some("user lock")).unwrap();
    assert!(manager.recover_execution("live", &path).is_err());
    worktree.unlock().unwrap();
    manager.remove("live").unwrap();
}

#[test]
fn git_sdk_legacy_adoption_is_explicit_and_preserves_user_files_and_index() {
    let (_temp, _repo, manager) = fixture();
    let base = manager.baseline().unwrap();
    let path = manager.create("legacy", &base, &[]).unwrap();
    let child = Repository::open(&path).unwrap();
    fs::remove_file(child.path().join("deepagent-managed.json")).unwrap();
    fs::write(path.join("shared.txt"), "retained edit").unwrap();
    let index = fs::read(child.path().join("index")).unwrap();
    assert!(manager.snapshot("legacy", &path).is_err());
    assert!(manager
        .adopt_legacy("legacy", &path, &"0".repeat(40))
        .is_err());
    manager.adopt_legacy("legacy", &path, &base).unwrap();
    assert_eq!(fs::read(child.path().join("index")).unwrap(), index);
    assert_eq!(
        fs::read_to_string(path.join("shared.txt")).unwrap(),
        "retained edit"
    );
    assert!(manager.adopt_legacy("legacy", &path, &base).is_err());
    assert!(manager.snapshot("legacy", &path).is_ok());
}

#[test]
fn git_sdk_worktrees_isolate_snapshot_merge_and_preserve_user_indexes() {
    let (_temp, repo, manager) = fixture();
    let base = manager.baseline().unwrap();
    fs::write(repo.workdir().unwrap().join("shared.txt"), "main dirty\n").unwrap();
    let main_index = fs::read(repo.path().join("index")).unwrap();
    let mut outputs = Vec::new();
    for (name, old, new) in [("a", "first", "A"), ("b", "last", "B")] {
        let path = manager.create(name, &base, &[]).unwrap();
        let child = Repository::open(&path).unwrap();
        assert!(child.head_detached().unwrap());
        fs::write(path.join("shared.txt"), TEXT.replace(old, new)).unwrap();
        fs::write(path.join("ignored.txt"), "retain").unwrap();
        let index = fs::read(child.path().join("index")).unwrap();
        let output = manager.snapshot(name, &path).unwrap();
        assert_eq!(fs::read(child.path().join("index")).unwrap(), index);
        assert_eq!(child.head().unwrap().target().unwrap().to_string(), base);
        assert!(
            manager.snapshot(name, &path).is_err(),
            "immutable publication"
        );
        outputs.push(output);
    }
    let merged = manager.create("merged", &base, &outputs).unwrap();
    assert_eq!(
        fs::read_to_string(merged.join("shared.txt")).unwrap(),
        TEXT.replace("first", "A").replace("last", "B")
    );
    assert!(!merged.join("ignored.txt").exists());
    assert_eq!(fs::read(repo.path().join("index")).unwrap(), main_index);
    assert_eq!(
        fs::read_to_string(repo.workdir().unwrap().join("shared.txt")).unwrap(),
        "main dirty\n"
    );
}

#[test]
fn git_sdk_worktrees_conflicts_retain_sources_and_never_create_destination() {
    let (temp, repo, manager) = fixture();
    let base = manager.baseline().unwrap();
    let mut outputs = Vec::new();
    for name in ["a", "b"] {
        let path = manager.create(name, &base, &[]).unwrap();
        fs::write(path.join("shared.txt"), name).unwrap();
        outputs.push(manager.snapshot(name, &path).unwrap());
    }
    assert!(manager.create("conflict", &base, &outputs).is_err());
    assert!(!temp.path().join("worktrees/conflict").exists());
    for (name, oid) in ["a", "b"].into_iter().zip(outputs) {
        assert_eq!(content(&repo, &oid, "shared.txt"), name);
        assert!(temp.path().join("worktrees").join(name).is_dir());
    }
}

#[test]
fn git_sdk_worktrees_cleanup_refuses_live_ignored_dirty_and_unpublished_commits() {
    let (_temp, _repo, manager) = fixture();
    let base = manager.baseline().unwrap();
    let path = manager.create("protected", &base, &[]).unwrap();
    manager.set_running("protected", &path, true).unwrap();
    assert!(manager.remove("protected").is_err());
    manager.set_running("protected", &path, false).unwrap();
    for file in ["untracked.txt", "ignored.txt"] {
        fs::write(path.join(file), "keep").unwrap();
        assert!(manager.remove("protected").is_err());
        assert!(path.join(file).exists());
        fs::remove_file(path.join(file)).unwrap();
    }
    let child = Repository::open(&path).unwrap();
    fs::write(path.join("shared.txt"), "unpublished commit").unwrap();
    commit(&child);
    assert!(manager.remove("protected").is_err());
    let oid = manager.snapshot("protected", &path).unwrap();
    drop(child);
    manager.remove("protected").unwrap();
    assert!(!path.exists());
    assert_eq!(content(&_repo, &oid, "shared.txt"), "unpublished commit");
    assert_eq!(
        _repo
            .find_reference("refs/deepagent/dag-output/protected")
            .unwrap()
            .target()
            .unwrap()
            .to_string(),
        oid
    );
}

#[test]
fn git_sdk_worktrees_validate_ownership_paths_and_symbolic_output_refs() {
    let (temp, repo, manager) = fixture();
    let base = manager.baseline().unwrap();
    for name in ["../escape", "nested/path", ".git", ""] {
        assert!(manager.create(name, &base, &[]).is_err());
        assert!(manager.remove(name).is_err());
    }
    let path = manager.create("source", &base, &[]).unwrap();
    assert!(manager.snapshot("source", temp.path()).is_err());
    repo.reference_symbolic("refs/deepagent/dag-output/source", "HEAD", false, "fixture")
        .unwrap();
    assert!(manager.snapshot("source", &path).is_err());
    assert_eq!(repo.head().unwrap().target().unwrap().to_string(), base);
    fs::remove_file(
        Repository::open(&path)
            .unwrap()
            .path()
            .join("deepagent-managed.json"),
    )
    .unwrap();
    assert!(manager.remove("source").is_err());
    assert!(path.exists());
}

#[test]
fn git_sdk_worktrees_cleanup_preserves_staged_alternative_and_later_edits() {
    let (_temp, _repo, manager) = fixture();
    let path = manager
        .create("alternatives", &manager.baseline().unwrap(), &[])
        .unwrap();
    let child = Repository::open(&path).unwrap();
    fs::write(path.join("shared.txt"), "staged alternative\n").unwrap();
    let mut index = child.index().unwrap();
    index.add_path(Path::new("shared.txt")).unwrap();
    index.write().unwrap();
    fs::write(path.join("shared.txt"), "published bytes\n").unwrap();
    manager.snapshot("alternatives", &path).unwrap();
    assert!(manager.remove("alternatives").is_err());
    index
        .read_tree(&child.head().unwrap().peel_to_tree().unwrap())
        .unwrap();
    index.write().unwrap();
    fs::write(path.join("shared.txt"), "later edit\n").unwrap();
    assert!(manager.remove("alternatives").is_err());
    fs::write(path.join("shared.txt"), "published bytes\n").unwrap();
    drop(index);
    drop(child);
    manager.remove("alternatives").unwrap();
}

#[test]
fn git_sdk_worktrees_reject_unsupported_checkout_policy_and_expired_operations() {
    let (temp, repo, manager) = fixture();
    fs::write(
        repo.workdir().unwrap().join(".gitattributes"),
        "*.txt filter=custom\n",
    )
    .unwrap();
    let base = commit(&repo);
    assert!(manager
        .create("filtered", &base, &[])
        .unwrap_err()
        .to_string()
        .contains("filter"));
    assert!(!temp.path().join("worktrees/filtered").exists());
    let expired = manager.with_timeout(std::time::Duration::ZERO);
    assert!(expired.create("expired", &base, &[]).is_err());
    assert!(!temp.path().join("worktrees/expired").exists());
}

#[test]
fn git_sdk_worktrees_publication_checks_committed_secrets_since_initial_baseline() {
    let (_temp, repo, manager) = fixture();
    let path = manager
        .create("secret", &manager.baseline().unwrap(), &[])
        .unwrap();
    let child = Repository::open(&path).unwrap();
    fs::write(path.join("secret.txt"), "aws_key = AKIAIOSFODNN7EXAMPLE\n").unwrap();
    commit(&child);
    assert!(manager
        .snapshot("secret", &path)
        .unwrap_err()
        .to_string()
        .contains("secrets"));
    assert!(repo
        .find_reference("refs/deepagent/dag-output/secret")
        .is_err());
    assert!(path.join("secret.txt").is_file());
}

#[test]
fn git_sdk_worktrees_wait_for_shared_mutation_lock_instead_of_failing_sibling() {
    let (_temp, repo, manager) = fixture();
    let baseline = manager.baseline().unwrap();
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(repo.commondir().join("deepagent-write.lock"))
        .unwrap();
    fs2::FileExt::lock_exclusive(&lock).unwrap();
    assert!(manager
        .clone()
        .with_timeout(std::time::Duration::from_millis(20))
        .create("timeout", &baseline, &[])
        .is_err());
    let worker = std::thread::spawn(move || manager.create("queued", &baseline, &[]));
    std::thread::sleep(std::time::Duration::from_millis(150));
    fs2::FileExt::unlock(&lock).unwrap();
    assert!(worker.join().unwrap().unwrap().is_dir());
}
