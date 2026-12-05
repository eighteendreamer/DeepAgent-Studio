mod support;

use std::fs;

use git2::{ErrorCode, Repository, Status};
use support::*;

#[test]
fn report_linked_library_version() {
    println!(
        "git2=0.21.0; libgit2={:?}; host={}-{}",
        git2::Version::get().libgit2_version(),
        std::env::consts::OS,
        std::env::consts::ARCH
    );
}

#[test]
fn status_agrees_with_cli_for_dirty_staged_deleted_untracked_and_ignored_paths() {
    let f = Fixture::new();
    f.write("shared.txt", "staged\n");
    stage(&f.repo, "shared.txt");
    f.write("shared.txt", "unstaged\n");
    fs::remove_file(f.root().join("deleted.txt")).unwrap();
    f.write("中文 space.txt", "untracked\n");
    f.write("ignored.txt", "ignored\n");
    let before = f.fingerprint();
    let status = status(&f.repo);
    assert!(status["shared.txt"].contains(Status::INDEX_MODIFIED | Status::WT_MODIFIED));
    assert_eq!(status["deleted.txt"], Status::WT_DELETED);
    assert_eq!(status["中文 space.txt"], Status::WT_NEW);
    assert!(!status.contains_key("ignored.txt"));
    assert_status_matches_cli(&f.repo);
    assert_eq!(
        f.fingerprint(),
        before,
        "read-only inspection must preserve index bytes"
    );
}

#[test]
fn linked_worktrees_are_independent_and_share_only_committed_history() {
    let f = Fixture::new();
    f.write("main-only.txt", "user's unsaved change\n");
    let main = f.fingerprint();
    let a = f.child("a", f.base);
    let b = f.child("b", f.base);
    assert!(a.is_worktree() && b.is_worktree());
    assert_ne!(a.path(), b.path());
    assert!(!a.workdir().unwrap().join("main-only.txt").exists());
    fs::write(a.workdir().unwrap().join("shared.txt"), "A only\n").unwrap();
    assert_eq!(read(&b, "shared.txt"), BASE);
    assert_eq!(read(&f.repo, "shared.txt"), BASE);
    assert_eq!(f.fingerprint(), main);
    assert!(f
        .cli(&["worktree", "list", "--porcelain"])
        .contains("refs/heads/probe/a"));
}

#[test]
fn snapshot_includes_latest_bytes_and_deletions_without_changing_either_index_or_head() {
    let f = Fixture::new();
    f.write("shared.txt", "main staged\n");
    stage(&f.repo, "shared.txt");
    f.write("main-only.txt", "keep\n");
    let main = f.fingerprint();
    let a = f.child("snapshot", f.base);
    fs::write(a.workdir().unwrap().join("shared.txt"), "child staged\n").unwrap();
    stage(&a, "shared.txt");
    fs::write(a.workdir().unwrap().join("shared.txt"), "child newest\n").unwrap();
    fs::write(a.workdir().unwrap().join("new.txt"), "new\n").unwrap();
    fs::write(a.workdir().unwrap().join("ignored.txt"), "ignored\n").unwrap();
    fs::remove_file(a.workdir().unwrap().join("deleted.txt")).unwrap();
    let child_before = fingerprint(&a);
    let oid = snapshot(&a, "refs/deepagent/probe/snapshot").unwrap();
    let tree = a.find_commit(oid).unwrap().tree().unwrap();
    assert_eq!(blob(&a, &tree, "shared.txt"), "child newest\n");
    assert_eq!(blob(&a, &tree, "new.txt"), "new\n");
    assert!(tree.get_name("deleted.txt").is_none());
    assert!(tree.get_name("ignored.txt").is_none());
    assert_eq!(fingerprint(&a), child_before);
    assert_eq!(f.fingerprint(), main);
    assert_eq!(
        f.cli(&["show", &format!("{oid}:shared.txt")]),
        "child newest\n"
    );
}

#[test]
fn independent_edits_in_the_same_file_merge_without_last_writer_overwrite() {
    let f = Fixture::new();
    let a = f.child("a", f.base);
    let b = f.child("b", f.base);
    fs::write(
        a.workdir().unwrap().join("shared.txt"),
        BASE.replace("first", "A"),
    )
    .unwrap();
    fs::write(
        b.workdir().unwrap().join("shared.txt"),
        BASE.replace("last", "B"),
    )
    .unwrap();
    let ao = snapshot(&a, "refs/deepagent/probe/a").unwrap();
    let bo = snapshot(&b, "refs/deepagent/probe/b").unwrap();
    let before = f.fingerprint();
    let merged = merge(&f.repo, ao, bo).unwrap();
    let tree = f.repo.find_commit(merged).unwrap().tree().unwrap();
    assert_eq!(
        blob(&f.repo, &tree, "shared.txt"),
        BASE.replace("first", "A").replace("last", "B")
    );
    assert_eq!(f.fingerprint(), before);
    assert_eq!(
        f.cli(&["show", &format!("{merged}:shared.txt")]),
        blob(&f.repo, &tree, "shared.txt")
    );
}

#[test]
fn overlapping_edits_report_all_three_conflict_stages_and_keep_both_sources() {
    let f = Fixture::new();
    let a = f.child("a", f.base);
    let b = f.child("b", f.base);
    fs::write(a.workdir().unwrap().join("shared.txt"), "A intent\n").unwrap();
    fs::write(b.workdir().unwrap().join("shared.txt"), "B intent\n").unwrap();
    let ao = snapshot(&a, "refs/deepagent/probe/a").unwrap();
    let bo = snapshot(&b, "refs/deepagent/probe/b").unwrap();
    let before = (f.fingerprint(), fingerprint(&a), fingerprint(&b));
    let ac = f.repo.find_commit(ao).unwrap();
    let bc = f.repo.find_commit(bo).unwrap();
    let idx = f.repo.merge_commits(&ac, &bc, None).unwrap();
    assert!(idx.has_conflicts());
    let conflict = idx.conflicts().unwrap().next().unwrap().unwrap();
    assert!(conflict.ancestor.is_some() && conflict.our.is_some() && conflict.their.is_some());
    assert!(merge(&f.repo, ao, bo).is_err());
    assert_eq!((f.fingerprint(), fingerprint(&a), fingerprint(&b)), before);
    let cli = f.cli_out(&[
        "merge-tree",
        "--write-tree",
        &ao.to_string(),
        &bo.to_string(),
    ]);
    assert_eq!(
        cli.status.code(),
        Some(1),
        "CLI also reports a content conflict"
    );
}

#[test]
fn dependent_child_starts_from_a_result_not_a_stale_head() {
    let f = Fixture::new();
    let a = f.child("a", f.base);
    fs::write(a.workdir().unwrap().join("api.txt"), "A interface\n").unwrap();
    let ao = snapshot(&a, "refs/deepagent/probe/a").unwrap();
    let stale = f.child("stale", f.base);
    assert!(!stale.workdir().unwrap().join("api.txt").exists());
    let b = f.child("b", ao);
    assert_eq!(read(&b, "api.txt"), "A interface\n");
    fs::write(b.workdir().unwrap().join("usage.txt"), "uses A interface\n").unwrap();
    let bo = snapshot(&b, "refs/deepagent/probe/b").unwrap();
    assert!(f.repo.graph_descendant_of(bo, ao).unwrap());
    assert_eq!(f.repo.merge_base(ao, bo).unwrap(), ao);
}

#[test]
fn stale_reference_publication_is_rejected_without_overwriting_newer_work() {
    let f = Fixture::new();
    let a = f.child("a", f.base);
    fs::write(a.workdir().unwrap().join("new.txt"), "new\n").unwrap();
    let ao = snapshot(&a, "refs/deepagent/probe/a").unwrap();
    let target = "refs/heads/probe-target";
    f.repo.reference(target, f.base, false, "fixture").unwrap();
    f.repo
        .reference_matching(target, ao, true, f.base, "publish")
        .unwrap();
    let error = f
        .repo
        .reference_matching(target, f.base, true, f.base, "stale")
        .err()
        .expect("stale publication must fail");
    assert_eq!(error.code(), ErrorCode::Modified);
    assert_eq!(f.repo.find_reference(target).unwrap().target(), Some(ao));
    assert_eq!(f.repo.head().unwrap().target(), Some(f.base));
}

#[test]
fn sdk_default_prune_refuses_valid_worktrees_and_explicit_prune_keeps_branch() {
    let f = Fixture::new();
    let a = f.child("cleanup", f.base);
    let path = a.workdir().unwrap().to_path_buf();
    fs::write(path.join("new.txt"), "retain\n").unwrap();
    drop(a);
    let wt = f.repo.find_worktree("agent-cleanup").unwrap();
    assert!(wt.prune(None).is_err());
    assert!(path.join("new.txt").is_file());
    wt.lock(Some("probe in progress")).unwrap();
    assert!(wt.prune(None).is_err());
    assert!(matches!(
        wt.is_locked().unwrap(),
        git2::WorktreeLockStatus::Locked(_)
    ));
    wt.unlock().unwrap();
    fs::remove_file(path.join("new.txt")).unwrap();
    let mut opts = git2::WorktreePruneOptions::new();
    opts.valid(true).working_tree(true);
    wt.prune(Some(&mut opts)).unwrap();
    assert!(!path.exists());
    assert!(f.repo.find_worktree("agent-cleanup").is_err());
    assert!(
        f.repo
            .find_branch("probe/cleanup", git2::BranchType::Local)
            .is_ok(),
        "pruning is not branch deletion"
    );
}

#[test]
fn force_prune_can_delete_dirty_files_so_application_policy_is_required() {
    let f = Fixture::new();
    let a = f.child("force", f.base);
    let path = a.workdir().unwrap().to_path_buf();
    fs::write(
        path.join("unpublished.txt"),
        "must never be silently discarded in production",
    )
    .unwrap();
    drop(a);
    let mut opts = git2::WorktreePruneOptions::new();
    opts.valid(true).working_tree(true);
    f.repo
        .find_worktree("agent-force")
        .unwrap()
        .prune(Some(&mut opts))
        .unwrap();
    assert!(
        !path.exists(),
        "raw SDK prune has no dirty-file protection once valid worktrees are allowed"
    );
}

#[test]
fn delete_modify_and_binary_conflicts_are_not_silently_resolved() {
    let f = Fixture::new();
    f.write("image.bin", "\0base");
    let base = commit_all(&f.repo, "binary base");
    let a = f.child("a", base);
    let b = f.child("b", base);
    fs::remove_file(a.workdir().unwrap().join("deleted.txt")).unwrap();
    fs::write(
        b.workdir().unwrap().join("deleted.txt"),
        "B still needs it\n",
    )
    .unwrap();
    fs::write(a.workdir().unwrap().join("image.bin"), b"\0A").unwrap();
    fs::write(b.workdir().unwrap().join("image.bin"), b"\0B").unwrap();
    let ao = snapshot(&a, "refs/deepagent/probe/a").unwrap();
    let bo = snapshot(&b, "refs/deepagent/probe/b").unwrap();
    let idx = f
        .repo
        .merge_commits(
            &f.repo.find_commit(ao).unwrap(),
            &f.repo.find_commit(bo).unwrap(),
            None,
        )
        .unwrap();
    let conflicts: Vec<_> = idx.conflicts().unwrap().map(|c| c.unwrap()).collect();
    assert_eq!(conflicts.len(), 2);
    assert!(
        conflicts
            .iter()
            .any(|c| c.our.is_none() && c.their.is_some()),
        "delete/modify must preserve both interpretations"
    );
    assert!(merge(&f.repo, ao, bo).is_err());
}

#[test]
fn textual_merge_success_does_not_prove_semantic_correctness() {
    let f = Fixture::new();
    let source = "pub fn old_api() -> i32 { 1 }\n// gap1\n// gap2\n// gap3\n// gap4\n// gap5\n// gap6\n// gap7\npub fn consumer() -> i32 { 0 }\n";
    f.write("lib.rs", source);
    let base = commit_all(&f.repo, "semantic base");
    let a = f.child("a", base);
    let b = f.child("b", base);
    fs::write(
        a.workdir().unwrap().join("lib.rs"),
        source.replace("old_api", "new_api"),
    )
    .unwrap();
    fs::write(
        b.workdir().unwrap().join("lib.rs"),
        source.replace("consumer() -> i32 { 0 }", "consumer() -> i32 { old_api() }"),
    )
    .unwrap();
    let ao = snapshot(&a, "refs/deepagent/probe/a").unwrap();
    let bo = snapshot(&b, "refs/deepagent/probe/b").unwrap();
    let merged = merge(&f.repo, ao, bo).unwrap();
    let integrated = f.child("integrated", merged);
    let mut command = std::process::Command::new("rustc");
    command.current_dir(integrated.workdir().unwrap()).args([
        "--crate-type=lib",
        "--emit=metadata",
        "lib.rs",
        "-o",
        "probe.rmeta",
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let output = command
        .output()
        .expect("rustc required for semantic regression");
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("E0425"),
        "compiler must detect A's rename breaking B's new use"
    );
}

#[test]
fn sdk_fetch_and_push_to_local_bare_remote_are_visible_to_cli() {
    let f = Fixture::new();
    let remote_dir = tempfile::tempdir().unwrap();
    let bare = Repository::init_bare(remote_dir.path().join("origin.git")).unwrap();
    let mut remote = f
        .repo
        .remote("origin", bare.path().to_str().unwrap())
        .unwrap();
    let head = f.repo.head().unwrap().name().unwrap().to_owned();
    remote
        .push(&[&format!("{head}:refs/heads/trunk")], None)
        .unwrap();
    assert_eq!(
        bare.find_reference("refs/heads/trunk").unwrap().target(),
        Some(f.base)
    );
    remote
        .fetch(&["refs/heads/trunk:refs/remotes/origin/trunk"], None, None)
        .unwrap();
    assert_eq!(
        f.cli(&["rev-parse", "refs/remotes/origin/trunk"]).trim(),
        f.base.to_string()
    );
    assert_eq!(f.repo.head().unwrap().target(), Some(f.base));
}

#[test]
fn detached_worktree_and_immutable_output_survive_repository_reopen() {
    let f = Fixture::new();
    let a = f.child("detached", f.base);
    a.set_head_detached(f.base).unwrap();
    f.repo
        .find_branch("probe/detached", git2::BranchType::Local)
        .unwrap()
        .delete()
        .unwrap();
    assert!(a.head_detached().unwrap());
    fs::write(a.workdir().unwrap().join("result.txt"), "persisted\n").unwrap();
    let reference = "refs/deepagent/probe/detached";
    let oid = snapshot(&a, reference).unwrap();
    let path = a.workdir().unwrap().to_path_buf();
    drop(a);
    let reopened = Repository::open(&path).unwrap();
    assert!(reopened.head_detached().unwrap());
    assert_eq!(
        reopened.find_reference(reference).unwrap().target(),
        Some(oid)
    );
    assert_eq!(read(&reopened, "result.txt"), "persisted\n");
    fs::write(path.join("result.txt"), "later output\n").unwrap();
    let repeated = snapshot(&reopened, reference);
    assert!(
        repeated.is_err(),
        "existing immutable output must not be overwritten: first={oid}, second={repeated:?}"
    );
    assert_eq!(
        reopened.find_reference(reference).unwrap().target(),
        Some(oid)
    );
    assert!(f
        .cli(&["worktree", "list", "--porcelain"])
        .contains("detached"));
}

#[test]
fn explicit_crlf_attributes_normalize_blobs_and_checkout_without_false_modification() {
    let f = Fixture::new();
    f.write(".gitattributes", "windows.txt text eol=crlf\n");
    f.write("windows.txt", "one\r\ntwo\r\n");
    let base = commit_all(&f.repo, "attributes");
    let tree = f.repo.find_commit(base).unwrap().tree().unwrap();
    assert_eq!(blob(&f.repo, &tree, "windows.txt"), "one\ntwo\n");
    assert_eq!(
        f.cli(&["show", &format!("{base}:windows.txt")]),
        "one\ntwo\n"
    );
    let a = f.child("crlf", base);
    assert_eq!(read(&a, "windows.txt"), "one\r\ntwo\r\n");
    assert!(status(&a).is_empty());
    assert_status_matches_cli(&a);
}

#[test]
fn raw_reference_update_of_checked_out_branch_does_not_update_files() {
    let f = Fixture::new();
    let a = f.child("a", f.base);
    fs::write(a.workdir().unwrap().join("shared.txt"), "replacement\n").unwrap();
    let oid = snapshot(&a, "refs/deepagent/probe/a").unwrap();
    let target = f.repo.head().unwrap().name().unwrap().to_owned();
    f.repo
        .reference_matching(&target, oid, true, f.base, "demonstrate unsafe publication")
        .unwrap();
    assert_eq!(f.repo.head().unwrap().target(), Some(oid));
    assert_eq!(
        read(&f.repo, "shared.txt"),
        BASE,
        "updating a ref alone cannot deliver into a checked-out worktree"
    );
    assert!(!status(&f.repo).is_empty());
}

#[test]
fn two_publishers_cannot_both_replace_the_same_expected_reference() {
    use std::sync::{Arc, Barrier};
    let f = Fixture::new();
    let target = "refs/heads/concurrent-target";
    f.repo.reference(target, f.base, false, "fixture").unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let mut workers = Vec::new();
    for name in ["a", "b"] {
        let a = f.child(name, f.base);
        fs::write(a.workdir().unwrap().join("result.txt"), name).unwrap();
        let oid = snapshot(&a, &format!("refs/deepagent/probe/{name}")).unwrap();
        let root = f.root().to_path_buf();
        let barrier = barrier.clone();
        let base = f.base;
        workers.push(std::thread::spawn(move || {
            let repo = Repository::open(root).unwrap();
            barrier.wait();
            match repo
                .reference_matching(target, oid, true, base, "parallel publish")
                .map(|_| ())
            {
                Ok(_) => Some(oid),
                Err(e) => {
                    assert!(
                        matches!(e.code(), ErrorCode::Modified | ErrorCode::Locked),
                        "unexpected CAS failure: {e}"
                    );
                    None
                }
            }
        }));
    }
    let winners: Vec<_> = workers
        .into_iter()
        .filter_map(|w| w.join().unwrap())
        .collect();
    assert_eq!(winners.len(), 1);
    assert_eq!(
        f.repo.find_reference(target).unwrap().target(),
        Some(winners[0])
    );
}

#[test]
fn sdk_commit_does_not_automatically_execute_cli_pre_commit_hook() {
    let f = Fixture::new();
    let hooks = f.root().join("probe-hooks");
    fs::create_dir(&hooks).unwrap();
    let hook = hooks.join("pre-commit");
    fs::write(&hook, "#!/bin/sh\necho ran > hook-marker.txt\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    f.repo
        .config()
        .unwrap()
        .set_str("core.hooksPath", hooks.to_str().unwrap())
        .unwrap();
    f.write("sdk.txt", "sdk commit\n");
    commit_all(&f.repo, "SDK skips hook");
    assert!(!f.root().join("hook-marker.txt").exists());
    // Deliberate CLI mutation solely to prove the same fixture's hook works.
    f.cli(&[
        "-c",
        "user.name=SDK Probe",
        "-c",
        "user.email=probe@example.invalid",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--allow-empty",
        "-m",
        "CLI runs hook",
    ]);
    assert!(f.root().join("hook-marker.txt").is_file());
}

#[test]
fn linked_worktree_non_forced_reference_creation_needs_expected_oid_guard() {
    let f = Fixture::new();
    let a = f.child("a", f.base);
    fs::write(a.workdir().unwrap().join("result.txt"), "new output\n").unwrap();
    let oid = snapshot(&a, "refs/deepagent/probe/a").unwrap();
    let target = "refs/deepagent/probe/non-forced";
    f.repo.reference(target, f.base, false, "initial").unwrap();
    // Pinned libgit2 1.9.7 behavior: the exists check uses the linked gitdir,
    // while writing a shared ref uses commondir (refdb_fs.c).
    a.reference(target, oid, false, "non-forced overwrite")
        .unwrap();
    assert_eq!(f.repo.find_reference(target).unwrap().target(), Some(oid));
    let error = a
        .reference_matching(
            target,
            f.base,
            true,
            git2::Oid::ZERO_SHA1,
            "create-only CAS",
        )
        .err()
        .expect("create-only CAS must refuse an existing output");
    assert_eq!(error.code(), ErrorCode::Modified);
    assert_eq!(f.repo.find_reference(target).unwrap().target(), Some(oid));
}
