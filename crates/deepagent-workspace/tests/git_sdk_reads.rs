use deepagent_workspace::git_sdk::{DiffScope, GitRepository};
use std::{fs, path::Path, process::Command};

fn git(root: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(root)
        .args([
            "-c",
            "user.name=SDK Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.autocrlf=false",
        ])
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}
fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    fs::write(dir.path().join("original.txt"), "one\ntwo\n").unwrap();
    fs::write(dir.path().join("deleted.txt"), "delete\n").unwrap();
    git(dir.path(), &["add", "."]);
    git(dir.path(), &["commit", "-q", "-m", "baseline"]);
    dir
}

#[test]
fn sdk_preserves_rename_destination_mixed_status_binary_and_untracked_counts() {
    let d = fixture();
    let root = d.path();
    git(root, &["mv", "original.txt", "中文 name.txt"]);
    fs::write(root.join("中文 name.txt"), "one\ntwo\nthree\n").unwrap();
    fs::remove_file(root.join("deleted.txt")).unwrap();
    fs::write(root.join("new.txt"), "new\n").unwrap();
    fs::write(root.join("new.bin"), b"\0binary").unwrap();
    let before = fs::read(root.join(".git/index")).unwrap();
    let repo = GitRepository::discover(root).unwrap().unwrap();
    let rows = repo.changes().unwrap();
    let renamed = rows.iter().find(|r| r.path == "中文 name.txt").unwrap();
    assert_eq!(renamed.old_path.as_deref(), Some("original.txt"));
    assert_eq!(renamed.status, "RM");
    assert_eq!(renamed.line_stats, Some((1, 0)));
    assert_eq!(
        rows.iter()
            .find(|r| r.path == "deleted.txt")
            .unwrap()
            .line_stats,
        Some((0, 1))
    );
    assert_eq!(
        rows.iter()
            .find(|r| r.path == "new.txt")
            .unwrap()
            .line_stats,
        Some((1, 0))
    );
    assert_eq!(
        rows.iter()
            .find(|r| r.path == "new.bin")
            .unwrap()
            .line_stats,
        None
    );
    assert_eq!(fs::read(root.join(".git/index")).unwrap(), before);
}

#[test]
fn sdk_handles_unborn_branch_and_current_worktree_content() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    git(root, &["init", "-q", "-b", "main"]);
    fs::write(root.join("new.txt"), "one\n").unwrap();
    git(root, &["add", "."]);
    fs::write(root.join("new.txt"), "one\ntwo\n").unwrap();
    let repo = GitRepository::discover(root).unwrap().unwrap();
    assert_eq!(repo.head().unwrap().branch.as_deref(), Some("main"));
    assert!(!repo.head().unwrap().detached);
    assert!(repo.log(10).unwrap().is_empty());
    assert_eq!(repo.changes().unwrap()[0].line_stats, Some((2, 0)));
}

#[test]
fn sdk_keeps_staged_unstaged_and_full_diffs_separate_and_bounded() {
    let d = fixture();
    let root = d.path();
    fs::write(root.join("original.txt"), "staged\ntwo\n").unwrap();
    git(root, &["add", "original.txt"]);
    fs::write(root.join("original.txt"), "staged\nunstaged\n").unwrap();
    let repo = GitRepository::discover(root).unwrap().unwrap();
    let staged = repo
        .diff(DiffScope::Staged, Some("original.txt"), 96000)
        .unwrap();
    let unstaged = repo
        .diff(DiffScope::Unstaged, Some("original.txt"), 96000)
        .unwrap();
    let full = repo
        .diff(DiffScope::Worktree, Some("original.txt"), 96000)
        .unwrap();
    assert!(staged.text.contains("+staged") && !staged.text.contains("+unstaged"));
    assert!(unstaged.text.contains("+unstaged") && !unstaged.text.contains("+staged"));
    assert!(full.text.contains("+staged") && full.text.contains("+unstaged"));
    assert!(repo
        .diff(DiffScope::Worktree, Some("../outside"), 96000)
        .is_err());
    assert!(
        repo.diff(DiffScope::Worktree, Some("original.txt"), 20)
            .unwrap()
            .truncated
    );
    assert_eq!(git(root, &["diff", "--", "original.txt"]), unstaged.text);
}

#[test]
fn sdk_branches_history_and_linked_worktree_state_are_consistent() {
    let d = fixture();
    let root = d.path();
    let child = d.path().join("child");
    git(
        root,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feature",
            child.to_str().unwrap(),
        ],
    );
    let repo = GitRepository::discover(&child).unwrap().unwrap();
    assert_eq!(repo.head().unwrap().branch.as_deref(), Some("feature"));
    assert!(repo
        .worktrees()
        .unwrap()
        .iter()
        .any(|w| w.branch.as_deref() == Some("refs/heads/main")));
    assert!(repo
        .branches()
        .unwrap()
        .iter()
        .any(|b| b.current && b.name == "feature"));
    let log = repo.log(1).unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].subject, "baseline");
    assert_eq!(log[0].files.len(), 2);
    assert_eq!(log[0].full_hash, git(root, &["rev-parse", "HEAD"]).trim());
    // Merge/rebase state belongs to this worktree, not the shared .git dir.
    let gitdir = git(&child, &["rev-parse", "--absolute-git-dir"]);
    fs::write(
        Path::new(gitdir.trim()).join("MERGE_HEAD"),
        format!("{}\n", log[0].full_hash),
    )
    .unwrap();
    assert!(repo.head().unwrap().merge);
    assert!(
        !GitRepository::discover(root)
            .unwrap()
            .unwrap()
            .head()
            .unwrap()
            .merge
    );
}

#[test]
fn corrupt_repository_errors_are_not_reported_as_clean_or_absent() {
    let d = fixture();
    fs::write(d.path().join(".git/index"), b"corrupt index").unwrap();
    let repo = GitRepository::discover(d.path()).unwrap().unwrap();
    assert!(repo.changes().is_err());
    assert!(GitRepository::discover(&d.path().join("missing")).is_err());
}

#[test]
fn sdk_reads_and_model_context_work_without_git_on_path() {
    if let Ok(root) = std::env::var("DEEPAGENT_GIT_SDK_READ_FIXTURE") {
        let repo = GitRepository::discover(Path::new(&root)).unwrap().unwrap();
        assert_eq!(repo.head().unwrap().branch.as_deref(), Some("main"));
        assert!(!repo.branches().unwrap().is_empty());
        assert_eq!(repo.log(1).unwrap()[0].subject, "baseline");
        assert_eq!(
            deepagent_workspace::detect_git_context(Path::new(&root))
                .unwrap()
                .branch,
            "main"
        );
        assert!(repo
            .status()
            .unwrap()
            .iter()
            .all(|f| f.line_stats.is_none()));
        assert!(repo.log_summaries(1).unwrap()[0].files.is_empty());
        return;
    }
    let d = fixture();
    let out = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "sdk_reads_and_model_context_work_without_git_on_path",
            "--nocapture",
        ])
        .env("DEEPAGENT_GIT_SDK_READ_FIXTURE", d.path())
        .env("PATH", "")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn upstream_counts_and_detached_head_are_projected_without_subprocesses() {
    let d = fixture();
    let root = d.path();
    git(root, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    git(root, &["config", "branch.main.remote", "origin"]);
    git(root, &["config", "branch.main.merge", "refs/heads/main"]);
    git(
        root,
        &[
            "config",
            "remote.origin.url",
            "https://example.invalid/fixture.git",
        ],
    );
    git(
        root,
        &[
            "config",
            "remote.origin.fetch",
            "+refs/heads/*:refs/remotes/origin/*",
        ],
    );
    git(root, &["commit", "--allow-empty", "-q", "-m", "ahead"]);
    let repo = GitRepository::discover(root).unwrap().unwrap();
    let head = repo.head().unwrap();
    assert_eq!(head.upstream.as_deref(), Some("origin/main"));
    assert_eq!((head.ahead, head.behind), (1, 0));
    git(root, &["checkout", "-q", "--detach"]);
    let head = repo.head().unwrap();
    assert!(head.detached);
    assert!(head.upstream.is_none());
}

#[test]
fn branch_comparison_uses_merge_base_and_omits_patch_equivalent_commits() {
    let d = fixture();
    let root = d.path();
    let base = git(root, &["rev-parse", "HEAD"]).trim().to_owned();
    git(root, &["checkout", "-q", "-b", "left"]);
    fs::write(root.join("left.txt"), "same patch\n").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-q", "-m", "left patch"]);
    let left = git(root, &["rev-parse", "HEAD"]).trim().to_owned();
    git(root, &["checkout", "-q", "-b", "right", &base]);
    fs::write(root.join("left.txt"), "same patch\n").unwrap();
    git(root, &["add", "."]);
    git(
        root,
        &["commit", "-q", "-m", "equivalent but different commit"],
    );
    fs::write(root.join("right.txt"), "target only\n").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-q", "-m", "target patch"]);
    let repo = GitRepository::discover(root).unwrap().unwrap();
    let compared = repo.compare(&left, "HEAD").unwrap();
    assert_eq!(compared.merge_base, base);
    assert_eq!((compared.ahead, compared.behind), (2, 1));
    assert_eq!(compared.commits.len(), 1);
    assert!(compared.commits[0].target);
    assert_eq!(compared.commits[0].commit.subject, "target patch");
    assert_eq!(compared.files.len(), 2);
    assert_eq!(repo.range_files(&left, "HEAD").unwrap().len(), 1);
    assert!(repo
        .range_patch(&left, "HEAD", true, Some("right.txt"), 96000)
        .unwrap()
        .text
        .contains("+target only"));
    assert_eq!(repo.blob_size("HEAD", "right.txt").unwrap(), Some(12));
    assert_eq!(repo.outgoing(&base, "HEAD").unwrap().len(), 2);
}

#[test]
fn literal_paths_do_not_expand_globs_and_diff_truncation_is_utf8_safe() {
    let d = fixture();
    let root = d.path();
    fs::write(root.join("[literal].txt"), "中文\n".repeat(100)).unwrap();
    fs::write(root.join("l.txt"), "not requested\n").unwrap();
    let repo = GitRepository::discover(root).unwrap().unwrap();
    let full = repo
        .diff(DiffScope::Worktree, Some("[literal].txt"), 96000)
        .unwrap();
    assert!(full.text.contains("中文"));
    assert!(!full.text.contains("not requested"));
    let cut = repo
        .diff(DiffScope::Worktree, Some("[literal].txt"), 200)
        .unwrap();
    assert!(cut.truncated);
    assert!(!cut.text.contains('\u{fffd}'));
}

#[test]
fn git_sdk_log_keeps_git_decorations_without_internal_output_refs() {
    let d = fixture();
    let root = d.path();
    git(
        root,
        &["update-ref", "refs/deepagent/dag-output/private", "HEAD"],
    );
    git(root, &["tag", "fixture-tag"]);
    let repo = GitRepository::discover(root).unwrap().unwrap();
    let log = repo.log(1).unwrap();
    assert!(log[0].refs.iter().all(|r| !r.contains("deepagent")));
    assert!(log[0].refs.contains(&"HEAD -> main".into()));
    assert!(log[0].refs.contains(&"tag: fixture-tag".into()));
}
