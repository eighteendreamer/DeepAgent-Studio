//! Follow-up research only: SDK operations with no resolvable Git executable.
//! Each scenario runs in a fresh child so libgit2 search paths cannot leak.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use git2::{build::CheckoutBuilder, ConfigLevel, Oid, Repository, RepositoryInitOptions};

const CHILD_ROOT: &str = "DEEPAGENT_SDK_NO_GIT_ROOT";

fn child_command(name: &str, root: &Path) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", name, "--test-threads=1", "--nocapture"])
        .current_dir(root)
        .env(CHILD_ROOT, root)
        .env("PATH", "");
    // Do not inherit another checkout/index or command-line config injection.
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
}

fn completed(output: Output) {
    assert!(
        output.status.success(),
        "child failed: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn isolated(name: &str, scenario: impl FnOnce(&Path)) {
    if let Some(root) = std::env::var_os(CHILD_ROOT) {
        assert_git_unavailable();
        let root = PathBuf::from(root);
        for (level, directory) in [
            (ConfigLevel::System, "system"),
            (ConfigLevel::Global, "global"),
            (ConfigLevel::XDG, "xdg"),
            (ConfigLevel::ProgramData, "program-data"),
        ] {
            let path = root.join(directory);
            fs::create_dir_all(&path).unwrap();
            // SAFETY: fresh process, one test thread, before repository access.
            // These paths point exclusively to this disposable fixture.
            unsafe { git2::opts::set_search_path(level, path.as_path()).unwrap() };
        }
        fs::write(
            root.join("global/.gitconfig"),
            "[user]\nname = SDK Fixture\nemail = fixture@example.invalid\n",
        )
        .unwrap();
        scenario(&root);
    } else {
        let directory = tempfile::tempdir().unwrap();
        completed(child_command(name, directory.path()).output().unwrap());
    }
}

fn assert_git_unavailable() {
    let error = Command::new("git").arg("--version").output().unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
}

fn init(path: &Path) -> Repository {
    Repository::init_opts(path, RepositoryInitOptions::new().initial_head("main")).unwrap()
}

fn commit_file(repo: &Repository, path: &str, text: &str) -> Oid {
    fs::write(repo.workdir().unwrap().join(path), text).unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new(path)).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
    let signature = repo.signature().unwrap();
    repo.commit(
        Some("HEAD"),
        &signature,
        &signature,
        "SDK-only fixture commit",
        &tree,
        &parent.iter().collect::<Vec<_>>(),
    )
    .unwrap()
}

fn switch(repo: &Repository, reference: &str) {
    // Check out relative to the old HEAD before changing the reference. Moving
    // HEAD first changes checkout's baseline and can leave the old file bytes.
    let target = repo.revparse_single(reference).unwrap();
    repo.checkout_tree(&target, Some(CheckoutBuilder::new().safe()))
        .unwrap();
    repo.set_head(reference).unwrap();
}

#[test]
fn local_version_control_works_without_git_executable() {
    isolated(
        "local_version_control_works_without_git_executable",
        |root| {
            let repo = init(&root.join("repo"));
            let first = commit_file(&repo, "中文 file.txt", "initial\n");
            repo.branch("feature", &repo.find_commit(first).unwrap(), false)
                .unwrap();
            switch(&repo, "refs/heads/feature");
            let second = commit_file(&repo, "中文 file.txt", "changed\n");
            let diff = repo
                .diff_tree_to_tree(
                    Some(&repo.find_commit(first).unwrap().tree().unwrap()),
                    Some(&repo.find_commit(second).unwrap().tree().unwrap()),
                    None,
                )
                .unwrap();
            assert_eq!(diff.stats().unwrap().insertions(), 1);
            assert_eq!(diff.stats().unwrap().deletions(), 1);
            repo.tag_lightweight("v1", repo.find_commit(second).unwrap().as_object(), false)
                .unwrap();
            switch(&repo, "refs/heads/main");
            assert_eq!(
                fs::read_to_string(root.join("repo/中文 file.txt")).unwrap(),
                "initial\n"
            );
            switch(&repo, "refs/heads/feature");
            let mut walk = repo.revwalk().unwrap();
            walk.push_head().unwrap();
            assert_eq!(walk.count(), 2);
            let mut index = repo.index().unwrap();
            index.remove_path(Path::new("中文 file.txt")).unwrap();
            index.write().unwrap();
            assert!(repo
                .statuses(None)
                .unwrap()
                .iter()
                .any(|entry| entry.status().is_index_deleted()));
            repo.reset_default(
                Some(repo.find_commit(second).unwrap().as_object()),
                ["中文 file.txt"],
            )
            .unwrap();
            assert!(repo.statuses(None).unwrap().is_empty());
            let reopened = Repository::open(root.join("repo")).unwrap();
            assert_eq!(reopened.head().unwrap().target(), Some(second));
            assert_eq!(reopened.revparse_single("v1").unwrap().id(), second);
            let version = git2::Version::get();
            assert!(version.vendored());
            assert_eq!(version.https(), cfg!(feature = "network"));
            assert_eq!(version.ssh(), cfg!(feature = "network"));
        },
    );
}

#[test]
fn config_layers_include_if_and_commit_identity_are_inherited() {
    isolated(
        "config_layers_include_if_and_commit_identity_are_inherited",
        |root| {
            fs::write(
                root.join("system/gitconfig"),
                "[probe]\npriority = system\nsystemSeen = true\n",
            )
            .unwrap();
            fs::write(
                root.join("xdg/config"),
                "[probe]\npriority = xdg\nxdgSeen = true\n",
            )
            .unwrap();
            fs::write(
                root.join("global/.gitconfig"),
                "[user]\nname = Global Fixture\nemail = global@example.invalid\n\
                 [probe]\npriority = global\n\
                 [include]\npath = shared.cfg\n\
                 [includeIf \"onbranch:feature\"]\npath = feature.cfg\n",
            )
            .unwrap();
            fs::write(root.join("global/shared.cfg"), "[probe]\nincluded = yes\n").unwrap();
            fs::write(
                root.join("global/feature.cfg"),
                "[user]\nemail = feature@example.invalid\n",
            )
            .unwrap();
            let repo = init(&root.join("repo"));
            assert_eq!(
                repo.config().unwrap().get_string("probe.priority").unwrap(),
                "global"
            );
            assert!(repo.config().unwrap().get_bool("probe.included").unwrap());
            assert!(repo.config().unwrap().get_bool("probe.systemSeen").unwrap());
            assert!(repo.config().unwrap().get_bool("probe.xdgSeen").unwrap());
            let first = commit_file(&repo, "file.txt", "one\n");
            let first = repo.find_commit(first).unwrap();
            assert_eq!(first.author().name().unwrap(), "Global Fixture");
            assert_eq!(first.author().email().unwrap(), "global@example.invalid");
            repo.branch("feature", &first, false).unwrap();
            switch(&repo, "refs/heads/feature");
            // Reopen so the configuration is evaluated in the new branch context.
            let repo = Repository::open(root.join("repo")).unwrap();
            assert_eq!(
                repo.signature().unwrap().email().unwrap(),
                "feature@example.invalid"
            );
            let mut config = repo.config().unwrap();
            config
                .set_str("user.email", "local@example.invalid")
                .unwrap();
            config.set_str("probe.priority", "local").unwrap();
            let second = commit_file(&repo, "file.txt", "two\n");
            assert_eq!(
                repo.find_commit(second).unwrap().author().email().unwrap(),
                "local@example.invalid"
            );
            assert_eq!(
                repo.config().unwrap().get_string("probe.priority").unwrap(),
                "local"
            );
            assert!(fs::read_to_string(root.join("global/.gitconfig"))
                .unwrap()
                .contains("global@example.invalid"));
        },
    );
}

#[test]
fn missing_identity_is_explicit_and_environment_override_is_a_separate_api() {
    isolated(
        "missing_identity_is_explicit_and_environment_override_is_a_separate_api",
        |root| {
            fs::write(root.join("global/.gitconfig"), "").unwrap();
            let repo = init(&root.join("repo"));
            assert_eq!(
                repo.signature().err().unwrap().code(),
                git2::ErrorCode::NotFound
            );
            // This process is isolated and serial; no production environment changes.
            std::env::set_var("GIT_AUTHOR_NAME", "Environment Fixture");
            std::env::set_var("GIT_AUTHOR_EMAIL", "env@example.invalid");
            assert!(repo.signature().is_err());
            // In 0.21.0 this wrapper asks libgit2 to resolve BOTH signatures.
            assert!(repo.author_from_env().is_err());
            std::env::set_var("GIT_COMMITTER_NAME", "Environment Committer");
            std::env::set_var("GIT_COMMITTER_EMAIL", "committer@example.invalid");
            assert_eq!(
                repo.author_from_env().unwrap().email().unwrap(),
                "env@example.invalid"
            );
            assert_eq!(
                repo.committer_from_env().unwrap().email().unwrap(),
                "committer@example.invalid"
            );
        },
    );
}

#[test]
fn linked_worktrees_share_objects_but_keep_files_index_and_worktree_config_separate() {
    isolated(
        "linked_worktrees_share_objects_but_keep_files_index_and_worktree_config_separate",
        |root| {
            let repo = init(&root.join("repo"));
            let baseline = commit_file(&repo, "base.txt", "base\n");
            let branch = repo
                .branch("agent", &repo.find_commit(baseline).unwrap(), false)
                .unwrap();
            let mut options = git2::WorktreeAddOptions::new();
            options.reference(Some(branch.get()));
            let worktree = repo
                .worktree("agent", &root.join("agent"), Some(&options))
                .unwrap();
            let agent = Repository::open_from_worktree(&worktree).unwrap();
            assert_eq!(agent.commondir(), repo.commondir());
            assert_ne!(agent.path(), repo.path());
            let mut config = repo.config().unwrap();
            config.set_bool("extensions.worktreeConfig", true).unwrap();
            config
                .set_str("user.email", "shared@example.invalid")
                .unwrap();
            fs::write(
                agent.path().join("config.worktree"),
                "[user]\nemail = agent@example.invalid\n",
            )
            .unwrap();
            let agent = Repository::open(root.join("agent")).unwrap();
            let agent_commit = commit_file(&agent, "agent.txt", "agent only\n");
            assert_eq!(
                agent
                    .find_commit(agent_commit)
                    .unwrap()
                    .author()
                    .email()
                    .unwrap(),
                "agent@example.invalid"
            );
            assert_eq!(
                repo.signature().unwrap().email().unwrap(),
                "shared@example.invalid"
            );
            assert!(!root.join("repo/agent.txt").exists());
            assert_eq!(repo.head().unwrap().target(), Some(baseline));
            assert!(repo.statuses(None).unwrap().is_empty());
            assert!(repo.find_commit(agent_commit).is_ok());
        },
    );
}

#[test]
fn three_way_merge_and_compare_and_swap_need_no_git_executable() {
    isolated(
        "three_way_merge_and_compare_and_swap_need_no_git_executable",
        |root| {
            let repo = init(&root.join("repo"));
            let base = commit_file(&repo, "base.txt", "base\n");
            repo.branch("left", &repo.find_commit(base).unwrap(), false)
                .unwrap();
            repo.branch("right", &repo.find_commit(base).unwrap(), false)
                .unwrap();
            switch(&repo, "refs/heads/left");
            let left = commit_file(&repo, "left.txt", "left\n");
            switch(&repo, "refs/heads/right");
            let right = commit_file(&repo, "right.txt", "right\n");
            let left = repo.find_commit(left).unwrap();
            let right = repo.find_commit(right).unwrap();
            let mut index = repo.merge_commits(&left, &right, None).unwrap();
            assert!(!index.has_conflicts());
            let tree = repo.find_tree(index.write_tree_to(&repo).unwrap()).unwrap();
            assert!(tree.get_name("left.txt").is_some() && tree.get_name("right.txt").is_some());
            let signature = repo.signature().unwrap();
            let merged = repo
                .commit(
                    None,
                    &signature,
                    &signature,
                    "integration",
                    &tree,
                    &[&left, &right],
                )
                .unwrap();
            let reference = "refs/deepagent/probe/result";
            repo.reference_matching(
                reference,
                merged,
                false,
                Oid::ZERO_SHA1,
                "first publication",
            )
            .unwrap();
            assert!(repo
                .reference_matching(reference, base, true, left.id(), "stale publication")
                .is_err());
            assert_eq!(
                repo.find_reference(reference).unwrap().target(),
                Some(merged)
            );
        },
    );
}

#[test]
fn clone_fetch_and_push_work_for_local_bare_remotes_without_git() {
    isolated(
        "clone_fetch_and_push_work_for_local_bare_remotes_without_git",
        |root| {
            let repo = init(&root.join("repo"));
            let first = commit_file(&repo, "file.txt", "one\n");
            let bare = Repository::init_bare(root.join("origin.git")).unwrap();
            bare.set_head("refs/heads/main").unwrap();
            let mut remote = repo
                .remote("origin", bare.path().to_str().unwrap())
                .unwrap();
            remote
                .push(&["refs/heads/main:refs/heads/main"], None)
                .unwrap();
            let clone =
                Repository::clone(bare.path().to_str().unwrap(), root.join("clone")).unwrap();
            assert_eq!(clone.head().unwrap().target(), Some(first));
            let second = commit_file(&repo, "file.txt", "two\n");
            remote
                .push(&["refs/heads/main:refs/heads/main"], None)
                .unwrap();
            clone
                .find_remote("origin")
                .unwrap()
                .fetch(&["refs/heads/main:refs/remotes/origin/main"], None, None)
                .unwrap();
            assert_eq!(
                clone
                    .find_reference("refs/remotes/origin/main")
                    .unwrap()
                    .target(),
                Some(second)
            );
            assert_eq!(clone.head().unwrap().target(), Some(first));
        },
    );
}

#[test]
fn reading_hook_and_signing_configuration_does_not_enforce_it() {
    isolated(
        "reading_hook_and_signing_configuration_does_not_enforce_it",
        |root| {
            let repo = init(&root.join("repo"));
            let mut config = repo.config().unwrap();
            config.set_bool("commit.gpgsign", true).unwrap();
            config
                .set_str("user.signingkey", "nonexistent-fixture-key")
                .unwrap();
            config
                .set_str("gpg.program", "nonexistent-fixture-signer")
                .unwrap();
            config
                .set_str("core.hooksPath", "nonexistent-fixture-hooks")
                .unwrap();
            assert!(repo.config().unwrap().get_bool("commit.gpgsign").unwrap());
            let oid = commit_file(&repo, "file.txt", "unsigned\n");
            assert!(repo.extract_signature(&oid, None).is_err());
            // Raw commit succeeds despite these requirements. A production service
            // must explicitly implement or reject them, rather than silently bypass.
            assert_eq!(repo.head().unwrap().target(), Some(oid));
        },
    );
}

#[test]
fn actual_user_identity_matches_git_cli_without_modifying_configuration() {
    let keys = ["user.name", "user.email", "core.autocrlf"];
    if let Some(root) = std::env::var_os(CHILD_ROOT) {
        assert_git_unavailable();
        let repo = Repository::open(PathBuf::from(root)).unwrap();
        let config = repo.config().unwrap();
        for (i, key) in keys.iter().enumerate() {
            let expected = std::env::var(format!("DEEPAGENT_SDK_EXPECTED_{i}")).ok();
            let actual = match config.get_string(key) {
                Ok(value) => Some(value),
                Err(error) if error.code() == git2::ErrorCode::NotFound => None,
                Err(_) => panic!("SDK cannot read selected configuration key"),
            };
            assert!(
                actual == expected,
                "SDK/CLI configuration differs for {key}; values redacted"
            );
        }
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let repo = Repository::open(&root).unwrap();
    let mut files = vec![
        repo.path().join("config"),
        repo.path().join("index"),
        repo.path().join("HEAD"),
    ];
    for path in [
        git2::Config::find_global(),
        git2::Config::find_xdg(),
        git2::Config::find_system(),
    ]
    .into_iter()
    .flatten()
    {
        files.push(path);
    }
    let before: Vec<_> = files.iter().map(fs::read).map(Result::ok).collect();
    let mut child = child_command(
        "actual_user_identity_matches_git_cli_without_modifying_configuration",
        &root,
    );
    for (i, key) in keys.iter().enumerate() {
        let output = Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["config", "--get", key])
            .output()
            .unwrap();
        if output.status.success() {
            child.env(
                format!("DEEPAGENT_SDK_EXPECTED_{i}"),
                String::from_utf8(output.stdout)
                    .unwrap()
                    .trim_end_matches(['\r', '\n']),
            );
        } else {
            assert_eq!(
                output.status.code(),
                Some(1),
                "CLI configuration query failed; output redacted"
            );
            child.env_remove(format!("DEEPAGENT_SDK_EXPECTED_{i}"));
        }
    }
    completed(child.output().unwrap());
    let after: Vec<_> = files.iter().map(fs::read).map(Result::ok).collect();
    assert!(
        before == after,
        "read-only probe changed configuration or index"
    );
}
