//! Production GitService -> current host worker acceptance, in synthetic repos.
use deepagent_app_core::{
    git_service::{network_worker_entry, GitService},
    project_service::ProjectService,
};
use deepagent_persistence::Database;
use deepagent_workspace::git_sdk::{ensure_repository, GitRepository, WriteRequest};
use std::{fs, path::Path, process::Command, sync::Arc};

fn main() {
    if network_worker_entry() {
        return;
    }
    if std::env::var_os("DEEPAGENT_GIT_FETCH_ACCEPTANCE_CHILD").is_some() {
        exercise();
        return;
    }
    let output = Command::new(std::env::current_exe().unwrap())
        .env("DEEPAGENT_GIT_FETCH_ACCEPTANCE_CHILD", "1")
        .env("PATH", "")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    println!("Production GitService fetch, push and pull passed with an empty PATH; user repositories were not accessed.");
}

fn exercise() {
    assert!(Command::new("git").arg("--version").output().is_err());
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    let client = root.path().join("client");
    fs::create_dir(&source).unwrap();
    fs::create_dir(&client).unwrap();
    for directory in [&source, &client] {
        ensure_repository(directory).unwrap();
        append_config(directory, "[user]\nname = Fixture\nemail = fixture@example.invalid\n[commit]\ngpgsign = false\n[core]\nhooksPath = disabled-fixture-hooks\nautocrlf = false\n");
        fs::write(directory.join("file.txt"), "baseline\n").unwrap();
        WriteRequest::Stage { paths: None }
            .execute(directory)
            .unwrap();
        WriteRequest::Commit {
            message: "baseline".into(),
            paths: None,
        }
        .execute(directory)
        .unwrap();
    }
    fs::write(source.join("file.txt"), "new server revision\n").unwrap();
    WriteRequest::Stage { paths: None }
        .execute(&source)
        .unwrap();
    WriteRequest::Commit {
        message: "remote revision".into(),
        paths: None,
    }
    .execute(&source)
    .unwrap();
    append_config(
        &client,
        &format!(
            "[remote \"origin\"]\nurl = {}\nfetch = +refs/heads/*:refs/remotes/origin/*\n",
            source.to_string_lossy().replace('\\', "/")
        ),
    );
    fs::write(client.join("file.txt"), "unsaved local edits\n").unwrap();
    let projects = Arc::new(ProjectService::new(Arc::new(
        Database::open_in_memory().unwrap(),
    )));
    let service = GitService::new(projects).with_native_git_network();
    let result = service.fetch(client.to_str().unwrap(), false).unwrap();
    assert!(result.ok, "{}", result.stderr);
    assert_eq!(result.command, "git fetch --prune");
    assert!(result.stdout.contains("Git SDK"));
    assert_eq!(
        fs::read_to_string(client.join("file.txt")).unwrap(),
        "unsaved local edits\n"
    );
    let branches = GitRepository::discover(&client)
        .unwrap()
        .unwrap()
        .branches()
        .unwrap();
    assert!(branches
        .iter()
        .any(|b| b.remote && b.subject.as_deref() == Some("remote revision")));
    // Reopening the service uses the same production path; no sidecar file,
    // runtime initialization or remembered in-memory handle is necessary.
    let service = GitService::new(Arc::new(ProjectService::new(Arc::new(
        Database::open_in_memory().unwrap(),
    ))))
    .with_native_git_network();
    assert!(service.fetch(client.to_str().unwrap(), true).unwrap().ok);
    pull_acceptance(&source, &service);
    push_acceptance(&source, &client, service);
}

fn pull_acceptance(source: &Path, service: &GitService) {
    let root = source.parent().unwrap().join("pull-client");
    let repo = git2::Repository::clone(source.to_str().unwrap(), &root).unwrap();
    let mut config = repo.config().unwrap();
    config.set_bool("core.autocrlf", false).unwrap();
    config
        .set_str("core.hooksPath", "disabled-fixture-hooks")
        .unwrap();
    repo.reset(
        &repo.head().unwrap().peel_to_commit().unwrap().into_object(),
        git2::ResetType::Hard,
        None,
    )
    .unwrap();
    fs::write(source.join("file.txt"), "production pull revision\n").unwrap();
    WriteRequest::Stage { paths: None }.execute(source).unwrap();
    WriteRequest::Commit {
        message: "pull acceptance".into(),
        paths: None,
    }
    .execute(source)
    .unwrap();
    let path = root.to_str().unwrap();
    fs::write(root.join("file.txt"), "user editing\n").unwrap();
    assert!(!service.pull_update(path).unwrap().ok);
    assert_eq!(
        fs::read_to_string(root.join("file.txt")).unwrap(),
        "user editing\n"
    );
    repo.reset(
        &repo.head().unwrap().peel_to_commit().unwrap().into_object(),
        git2::ResetType::Hard,
        None,
    )
    .unwrap();
    let result = service.pull_update(path).unwrap();
    assert!(result.ok, "{}", result.stderr);
    assert_eq!(result.command, "git pull --ff-only");
    assert!(result.stdout.contains("Git SDK"));
    assert_eq!(
        fs::read_to_string(root.join("file.txt")).unwrap(),
        "production pull revision\n"
    );
    assert_eq!(service.project_status(path).unwrap().behind, 0);
    assert!(service
        .pull_update(path)
        .unwrap()
        .stdout
        .contains("Already up to date"));
}

fn push_acceptance(source: &Path, client: &Path, service: GitService) {
    let branch = GitRepository::discover(source)
        .unwrap()
        .unwrap()
        .head()
        .unwrap()
        .branch
        .unwrap();
    let local_branch = GitRepository::discover(client)
        .unwrap()
        .unwrap()
        .head()
        .unwrap()
        .branch
        .unwrap();
    // Point a fixture-only branch at the fetched commit so subsequent commits
    // are a true fast-forward of the simulated remote.
    WriteRequest::Switch {
        branch: "push-fixture".into(),
        start: Some(format!("origin/{branch}")),
        create: true,
    }
    .execute(client)
    .unwrap_err(); // dirty fixture is protected
    fs::write(client.join("file.txt"), "baseline\n").unwrap();
    WriteRequest::Switch {
        branch: "push-fixture".into(),
        start: Some(format!("origin/{branch}")),
        create: true,
    }
    .execute(client)
    .unwrap();
    // Fixture setup uses libgit2, never an installed Git executable.
    let bare = source.parent().unwrap().join("push.git");
    let destination = git2::Repository::init_bare(&bare).unwrap();
    append_config(client, &format!("[remote \"origin\"]\npushurl = {}\n[branch \"push-fixture\"]\nremote = origin\nmerge = refs/heads/{branch}\n", bare.to_string_lossy().replace('\\', "/")));
    fs::write(client.join("file.txt"), "ready to push\n").unwrap();
    WriteRequest::Stage { paths: None }.execute(client).unwrap();
    WriteRequest::Commit {
        message: "push acceptance".into(),
        paths: None,
    }
    .execute(client)
    .unwrap();
    fs::write(client.join("file.txt"), "preserve local work\n").unwrap();
    let result = service.push(client.to_str().unwrap(), None, None).unwrap();
    assert!(result.ok, "{}", result.stderr);
    assert!(result.stdout.contains("Git SDK"));
    let sent = GitRepository::discover(client)
        .unwrap()
        .unwrap()
        .head()
        .unwrap();
    assert!(destination
        .find_reference(&format!("refs/heads/{branch}"))
        .unwrap()
        .peel_to_commit()
        .is_ok());
    assert_eq!(
        service
            .project_status(client.to_str().unwrap())
            .unwrap()
            .ahead,
        0
    );
    assert!(service
        .push_preview(client.to_str().unwrap())
        .unwrap()
        .blocked_reason
        .unwrap()
        .contains("nothing to push"));
    assert_eq!(
        fs::read_to_string(client.join("file.txt")).unwrap(),
        "preserve local work\n"
    );
    assert_eq!(
        GitRepository::discover(source)
            .unwrap()
            .unwrap()
            .head()
            .unwrap()
            .branch,
        Some(branch)
    );
    assert_ne!(local_branch, "push-fixture");
    assert_eq!(sent.branch.as_deref(), Some("push-fixture"));
    authentication_compatibility(client, service);
}

fn authentication_compatibility(client: &Path, service: GitService) {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::atomic::{AtomicBool, Ordering},
        thread,
        time::Duration,
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = format!("http://{}/remote.git", listener.local_addr().unwrap());
    let stop = Arc::new(AtomicBool::new(false));
    let stopping = stop.clone();
    let server = thread::spawn(move || {
        while !stopping.load(Ordering::Acquire) {
            if let Ok((mut stream, _)) = listener.accept() {
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut request = [0u8; 8192];
                let _ = stream.read(&mut request);
                let _ = stream.write_all(b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"fixture\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            } else {
                thread::sleep(Duration::from_millis(10));
            }
        }
    });
    append_config(client, &format!("[remote \"origin\"]\nurl = {endpoint}\n"));
    let path = client.to_str().unwrap();
    let result = service.fetch(path, false).unwrap();
    assert!(!result.ok);
    assert!(
        result.stderr.contains("optional Git credential manager"),
        "{}",
        result.stderr
    );
    let service = service.with_git_credentials(Arc::new(
        deepagent_app_core::secret_store::MemorySecretStore::new(),
    ));
    service
        .set_http_credential(path, "origin", "fixture", "wrong-fixture-password")
        .unwrap();
    let result = service.fetch(path, false).unwrap();
    assert!(!result.ok);
    assert!(
        result.stderr.contains("Git SDK fetch failed"),
        "{}",
        result.stderr
    );
    assert!(
        !result.stderr.contains("credential manager"),
        "managed credentials must not fall back to an external helper"
    );
    assert!(!result.stderr.contains("wrong-fixture-password"));
    fs::write(client.join("file.txt"), "authentication push fixture\n").unwrap();
    WriteRequest::Stage { paths: None }.execute(client).unwrap();
    WriteRequest::Commit {
        message: "authentication fixture".into(),
        paths: None,
    }
    .execute(client)
    .unwrap();
    let push_endpoint = format!("{endpoint}/push.git");
    git2::Repository::open(client)
        .unwrap()
        .remote_set_pushurl("origin", Some(&push_endpoint))
        .unwrap();
    let result = service.push(path, None, None).unwrap();
    assert!(!result.ok);
    assert!(
        result.stderr.contains("optional Git credential manager"),
        "{}",
        result.stderr
    );
    service
        .set_push_http_credential(path, "origin", "fixture", "wrong-push-password")
        .unwrap();
    let result = service.push(path, None, None).unwrap();
    assert!(!result.ok);
    assert!(
        result.stderr.contains("Git SDK push failed"),
        "{}",
        result.stderr
    );
    assert!(!result.stderr.contains("credential manager"));
    assert!(!result.stderr.contains("wrong-push-password"));
    service.clear_push_http_credential(path, "origin").unwrap();
    service.clear_http_credential(path, "origin").unwrap();
    let result = service.pull_update(path).unwrap();
    assert!(!result.ok);
    assert!(
        result.stderr.contains("optional Git credential manager"),
        "{}",
        result.stderr
    );
    service
        .set_http_credential(path, "origin", "fixture", "wrong-pull-password")
        .unwrap();
    let result = service.pull_update(path).unwrap();
    assert!(!result.ok);
    assert!(
        result.stderr.contains("Git SDK fetch failed"),
        "{}",
        result.stderr
    );
    assert!(!result.stderr.contains("credential manager"));
    assert!(!result.stderr.contains("wrong-pull-password"));
    stop.store(true, Ordering::Release);
    server.join().unwrap();
}

fn append_config(root: &Path, value: &str) {
    use std::io::Write;
    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(root.join(".git/config"))
        .unwrap();
    writeln!(file, "\n{value}").unwrap();
}
