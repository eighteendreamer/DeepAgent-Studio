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
    println!("Production GitService fetch passed with an empty PATH; user repositories were not accessed.");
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
    authentication_compatibility(&client, service);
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
