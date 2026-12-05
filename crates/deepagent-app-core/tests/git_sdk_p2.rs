//! UI-facing service acceptance without a resolvable Git executable.
use deepagent_app_core::{git_service::GitService, project_service::ProjectService};
use deepagent_persistence::Database;
use std::{fs, process::Command, sync::Arc};

#[test]
fn git_sdk_p2_project_open_and_local_writes_need_no_git() {
    if let Ok(root) = std::env::var("DEEPAGENT_GIT_P2_PROJECT") {
        assert!(Command::new("git").arg("--version").output().is_err());
        let db = Arc::new(Database::open_in_memory().unwrap());
        let projects = Arc::new(ProjectService::new(db.clone()));
        projects.add_project(&root).unwrap();
        assert!(std::path::Path::new(&root).join(".git/HEAD").is_file());
        let git = GitService::new(projects.clone());
        let mut config =
            fs::read_to_string(std::path::Path::new(&root).join(".git/config")).unwrap();
        config.push_str("\n[user]\nname = Service Fixture\nemail = fixture@example.invalid\n[commit]\ngpgsign = false\n[core]\nhooksPath = disabled-fixture-hooks\n");
        fs::write(std::path::Path::new(&root).join(".git/config"), config).unwrap();
        fs::write(std::path::Path::new(&root).join("new.txt"), "new\n").unwrap();
        let result = git.stage(&root, &["new.txt".into()]).unwrap();
        assert!(result.ok, "{result:?}");
        let result = git.commit(&root, "initial 中文 \"quoted\"", None).unwrap();
        assert!(result.ok, "{result:?}");
        let first = git.project_status(&root).unwrap();
        let branch = first.current_branch.unwrap();
        assert!(!first.has_changes);
        let result = git.create_branch(&root, "feature", None).unwrap();
        assert!(result.ok, "{result:?}");
        let result = git.checkout_branch(&root, &branch).unwrap();
        assert!(result.ok, "{result:?}");
        let head = fs::read(std::path::Path::new(&root).join(".git/HEAD")).unwrap();
        projects.add_project(&root).unwrap();
        let nested = std::path::Path::new(&root).join("nested");
        fs::create_dir(&nested).unwrap();
        projects.add_project(nested.to_str().unwrap()).unwrap();
        assert!(!nested.join(".git").exists());
        assert_eq!(
            fs::read(std::path::Path::new(&root).join(".git/HEAD")).unwrap(),
            head
        );
        fs::write(std::path::Path::new(&root).join("new.txt"), "new\nsecond\n").unwrap();
        let patch = git.diff(&root, "new.txt", false).unwrap().text;
        let result = git.apply_hunk(&root, "new.txt", &patch, false).unwrap();
        assert!(result.ok, "{result:?}");
        let patch = git.diff(&root, "new.txt", true).unwrap().text;
        let result = git.apply_hunk(&root, "new.txt", &patch, true).unwrap();
        assert!(result.ok, "{result:?}");
        assert!(git.diff(&root, "new.txt", true).unwrap().text.is_empty());
        assert_eq!(
            fs::read_to_string(std::path::Path::new(&root).join("new.txt")).unwrap(),
            "new\nsecond\n"
        );
        let reopened = ProjectService::new(db);
        assert!(reopened.registered_paths().unwrap().contains(&root));
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "git_sdk_p2_project_open_and_local_writes_need_no_git",
            "--nocapture",
        ])
        .env("DEEPAGENT_GIT_P2_PROJECT", root.path())
        .env("PATH", "")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn git_sdk_p2_invalid_git_metadata_does_not_register_or_overwrite_project() {
    let root = tempfile::tempdir().unwrap();
    let projects = ProjectService::new(Arc::new(Database::open_in_memory().unwrap()));
    fs::write(root.path().join(".git"), "gitdir: missing\n").unwrap();
    assert!(projects.add_project(root.path().to_str().unwrap()).is_err());
    assert!(projects.registered_paths().unwrap().is_empty());
    assert_eq!(
        fs::read_to_string(root.path().join(".git")).unwrap(),
        "gitdir: missing\n"
    );
}
