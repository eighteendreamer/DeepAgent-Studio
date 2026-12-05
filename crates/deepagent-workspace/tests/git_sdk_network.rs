#![cfg(feature = "git-network-worker")]

// Reuse the already-accepted reference server. Only that server needs Git.
#[allow(dead_code)]
#[path = "../../../tools/git-sdk-probe/tests/network_support/mod.rs"]
mod network_support;

#[path = "support/network_push.rs"]
mod push_tests;

#[path = "support/network_pull.rs"]
mod pull_tests;

#[test]
fn git_sdk_ssh_credentials_preserve_http_compatibility_and_validate_key_and_pin() {
    use deepagent_workspace::git_sdk::network::RemoteCredential;
    let old: RemoteCredential = serde_json::from_str(
        r#"{"endpoint":"https://example.invalid/repo","username":"fixture","password":"secret"}"#,
    )
    .unwrap();
    assert!(serde_json::to_string(&old).unwrap().contains("secret"));
    assert!(RemoteCredential::ssh(
        "ssh://git@example.invalid/repo".into(),
        "git".into(),
        None,
        "".into(),
        "invalid-pin".into()
    )
    .is_err());
    assert!(RemoteCredential::ssh(
        "ssh://git@example.invalid/repo".into(),
        "git".into(),
        None,
        "".into(),
        "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".into()
    )
    .is_ok());
}

#[test]
fn git_sdk_connection_settings_use_repository_identity_and_remote_endpoints() {
    let root = tempfile::tempdir().unwrap();
    let (repo, _) = seed(root.path());
    repo.remote("origin", "ssh://git@example.invalid/repo")
        .unwrap();
    let sdk = deepagent_workspace::git_sdk::GitRepository::discover(root.path())
        .unwrap()
        .unwrap();
    sdk.set_identity("Fixture Identity", "fixture@example.invalid")
        .unwrap();
    let info = sdk.connection_config().unwrap();
    assert_eq!(info.name, "Fixture Identity");
    assert_eq!(info.remotes[0].fetch_url, "ssh://git@example.invalid/repo");
    assert!(sdk
        .set_identity("bad\nname", "fixture@example.invalid")
        .is_err());
}

use deepagent_workspace::git_sdk::network::{FetchRequest, HttpCredential, NetworkWorker};
use git2::{Repository, Signature};
use std::{
    fs,
    io::Write,
    net::TcpListener,
    path::Path,
    process::Command,
    sync::{atomic::AtomicBool, Arc},
    thread,
    time::{Duration, Instant},
};

fn worker(timeout: Duration) -> NetworkWorker {
    NetworkWorker::new(
        env!("CARGO_BIN_EXE_deepagent-git-network-worker").into(),
        timeout,
    )
}

fn seed(root: &Path) -> (Repository, git2::Oid) {
    let repo = Repository::init_opts(
        root,
        git2::RepositoryInitOptions::new()
            .initial_head("main")
            .external_template(false),
    )
    .unwrap();
    fs::write(root.join("file.txt"), "remote content\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("file.txt")).unwrap();
    index.write().unwrap();
    let sig = Signature::now("Fixture", "fixture@example.invalid").unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let oid = repo
        .commit(Some("HEAD"), &sig, &sig, "fixture", &tree, &[])
        .unwrap();
    drop(tree);
    (repo, oid)
}

#[test]
fn git_sdk_network_fetch_prunes_without_touching_worktree_or_needing_git() {
    let root = tempfile::tempdir().unwrap();
    let (source, initial) = seed(&root.path().join("source"));
    source
        .reference("refs/heads/deleted", initial, false, "fixture")
        .unwrap();
    let (client, local) = seed(&root.path().join("client"));
    client
        .remote("origin", source.workdir().unwrap().to_str().unwrap())
        .unwrap();
    fs::write(client.workdir().unwrap().join("file.txt"), "local edits\n").unwrap();
    let request = FetchRequest::new(client.workdir().unwrap().into(), false);
    let worker = worker(Duration::from_secs(10));
    let result = worker.fetch(&request, &AtomicBool::new(false)).unwrap();
    assert_eq!(result.fetched, 1);
    assert_eq!(
        client
            .find_reference("refs/remotes/origin/main")
            .unwrap()
            .target(),
        Some(initial)
    );
    assert!(client.find_reference("refs/remotes/origin/deleted").is_ok());
    source
        .find_reference("refs/heads/deleted")
        .unwrap()
        .delete()
        .unwrap();
    worker.fetch(&request, &AtomicBool::new(false)).unwrap();
    assert!(client
        .find_reference("refs/remotes/origin/deleted")
        .is_err());
    assert_eq!(client.head().unwrap().target(), Some(local));
    assert_eq!(
        fs::read_to_string(client.workdir().unwrap().join("file.txt")).unwrap(),
        "local edits\n"
    );
}

#[test]
fn git_sdk_network_authentication_and_wrong_password_retry_use_same_production_worker() {
    let server = network_support::HttpFixture::new();
    let root = tempfile::tempdir().unwrap();
    let (source, oid) = seed(&root.path().join("source"));
    let mut callbacks = git2::RemoteCallbacks::new();
    callbacks.credentials(|_, _, _| git2::Cred::userpass_plaintext("fixture", "fixture"));
    source
        .remote_anonymous(&server.url)
        .unwrap()
        .push(
            &["refs/heads/main:refs/heads/main"],
            Some(git2::PushOptions::new().remote_callbacks(callbacks)),
        )
        .unwrap();
    let client = Repository::init(root.path().join("client")).unwrap();
    client.remote("origin", &server.url).unwrap();
    let mut request = FetchRequest::new(client.workdir().unwrap().into(), false);
    assert!(matches!(
        worker(Duration::from_secs(10)).fetch(&request, &AtomicBool::new(false)),
        Err(deepagent_workspace::git_sdk::network::NetworkError::AuthenticationRequired)
    ));
    request.credentials.insert(
        "origin".into(),
        HttpCredential::new(
            server.url.clone(),
            "fixture".into(),
            "secret-that-must-not-appear".into(),
        ),
    );
    let worker = worker(Duration::from_secs(10));
    let error = worker
        .fetch(&request, &AtomicBool::new(false))
        .unwrap_err()
        .to_string();
    assert!(
        !error.contains("secret-that-must-not-appear"),
        "credential exposed: {error}"
    );
    request.credentials.insert(
        "origin".into(),
        HttpCredential::new(server.url.clone(), "fixture".into(), "fixture".into()),
    );
    assert_eq!(
        worker
            .fetch(&request, &AtomicBool::new(false))
            .unwrap()
            .fetched,
        1
    );
    assert_eq!(
        client
            .find_reference("refs/remotes/origin/main")
            .unwrap()
            .target(),
        Some(oid)
    );
    assert!(server
        .authenticated
        .load(std::sync::atomic::Ordering::SeqCst));
}

#[test]
fn git_sdk_network_timeout_and_cancellation_kill_stalled_worker_and_release_writer() {
    // Accept a TCP connection, then send nothing: progress callbacks never run.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let root = tempfile::tempdir().unwrap();
    let client = Repository::init(root.path()).unwrap();
    client
        .remote(
            "origin",
            &format!("http://{}/remote.git", listener.local_addr().unwrap()),
        )
        .unwrap();
    let request = FetchRequest::new(root.path().into(), false);
    let started = Instant::now();
    let error = worker(Duration::from_millis(600))
        .fetch(&request, &AtomicBool::new(false))
        .unwrap_err()
        .to_string();
    assert!(error.contains("timed out"), "{error}");
    assert!(started.elapsed() < Duration::from_secs(5));
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let task = thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        flag.store(true, std::sync::atomic::Ordering::SeqCst);
    });
    let error = worker(Duration::from_secs(10))
        .fetch(&request, &cancel)
        .unwrap_err()
        .to_string();
    task.join().unwrap();
    assert!(error.contains("canceled"), "{error}");
    // The same repository must remain usable after killing both workers.
    let (source, _) = seed(&root.path().join("source"));
    client
        .remote_set_url("origin", source.workdir().unwrap().to_str().unwrap())
        .unwrap();
    assert_eq!(
        worker(Duration::from_secs(10))
            .fetch(&request, &AtomicBool::new(false))
            .unwrap()
            .fetched,
        1
    );
}

#[test]
fn git_sdk_network_rejects_redirected_credentials_and_embedded_secrets() {
    let destination = TcpListener::bind("127.0.0.1:0").unwrap();
    destination.set_nonblocking(true).unwrap();
    let redirected = format!("http://{}/stolen", destination.local_addr().unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}/remote.git", listener.local_addr().unwrap());
    let task = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Ok((mut stream, _)) = listener.accept() {
                stream.write_all(format!("HTTP/1.1 302 Found\r\nLocation: {redirected}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).unwrap();
                return;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        }
    });
    let root = tempfile::tempdir().unwrap();
    let client = Repository::init(root.path()).unwrap();
    client.remote("origin", &url).unwrap();
    let mut request = FetchRequest::new(root.path().into(), false);
    request.credentials.insert(
        "origin".into(),
        HttpCredential::new(url, "fixture".into(), "private-token".into()),
    );
    let result = worker(Duration::from_secs(6)).fetch(&request, &AtomicBool::new(false));
    task.join().unwrap();
    assert!(result.is_err());
    assert_eq!(
        destination.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock,
        "redirect target was contacted"
    );
    assert!(!result.unwrap_err().to_string().contains("private-token"));
    client
        .remote_set_url("origin", "https://user:private-token@example.invalid/repo")
        .unwrap();
    let error = worker(Duration::from_secs(2))
        .fetch(&request, &AtomicBool::new(false))
        .unwrap_err()
        .to_string();
    assert!(error.contains("embedded credentials"), "{error}");
    assert!(!error.contains("private-token"));
}

#[test]
fn git_sdk_network_worker_entrypoint_needs_no_git_on_path() {
    let output = Command::new(env!("CARGO_BIN_EXE_deepagent-git-network-worker"))
        .arg("--deepagent-git-network-worker")
        .env("PATH", "")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()["error"]["kind"]
            == "failed"
    );
}

#[test]
fn git_sdk_network_default_remote_all_and_skip_fetch_all_match_configuration() {
    let root = tempfile::tempdir().unwrap();
    let (source, oid) = seed(&root.path().join("source"));
    let (client, _) = seed(&root.path().join("client"));
    let path = client.workdir().unwrap();
    client
        .remote("origin", source.workdir().unwrap().to_str().unwrap())
        .unwrap();
    client
        .remote("selected", source.workdir().unwrap().to_str().unwrap())
        .unwrap();
    client
        .remote("skip", "ssh://git@example.invalid/repo")
        .unwrap();
    let mut config = client.config().unwrap();
    config.set_str("branch.main.remote", "selected").unwrap();
    config.set_bool("remote.skip.skipFetchAll", true).unwrap();
    let worker = worker(Duration::from_secs(10));
    let request = FetchRequest::new(path.into(), false);
    assert_eq!(
        worker
            .fetch(&request, &AtomicBool::new(false))
            .unwrap()
            .fetched,
        1
    );
    assert_eq!(
        client
            .find_reference("refs/remotes/selected/main")
            .unwrap()
            .target(),
        Some(oid)
    );
    assert!(client.find_reference("refs/remotes/origin/main").is_err());
    let request = FetchRequest::new(path.into(), true);
    assert_eq!(
        worker
            .fetch(&request, &AtomicBool::new(false))
            .unwrap()
            .fetched,
        2
    );
    assert_eq!(
        client
            .find_reference("refs/remotes/origin/main")
            .unwrap()
            .target(),
        Some(oid)
    );
    config.set_bool("remote.skip.skipFetchAll", false).unwrap();
    let plan = deepagent_workspace::git_sdk::network::fetch_plan(path, true).unwrap();
    assert!(!plan.requires_cli);
    assert_eq!(plan.targets.len(), 3);
}

#[test]
fn git_sdk_network_cannot_bypass_repository_writer_or_index_lock() {
    use fs2::FileExt;
    let root = tempfile::tempdir().unwrap();
    let (source, _) = seed(&root.path().join("source"));
    let client = Repository::init(root.path().join("client")).unwrap();
    client
        .remote("origin", source.workdir().unwrap().to_str().unwrap())
        .unwrap();
    let request = FetchRequest::new(client.workdir().unwrap().into(), false);
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(client.path().join("deepagent-write.lock"))
        .unwrap();
    lock.lock_exclusive().unwrap();
    assert!(worker(Duration::from_secs(10))
        .fetch(&request, &AtomicBool::new(false))
        .is_err());
    assert!(client.find_reference("refs/remotes/origin/main").is_err());
    drop(lock);
    let index_lock = client.path().join("index.lock");
    fs::write(&index_lock, "external operation").unwrap();
    assert!(worker(Duration::from_secs(10))
        .fetch(&request, &AtomicBool::new(false))
        .is_err());
    assert_eq!(
        fs::read_to_string(&index_lock).unwrap(),
        "external operation"
    );
    fs::remove_file(index_lock).unwrap();
    assert_eq!(
        worker(Duration::from_secs(10))
            .fetch(&request, &AtomicBool::new(false))
            .unwrap()
            .fetched,
        1
    );
}

#[test]
fn git_sdk_network_fetch_from_nested_project_resolves_relative_remote_at_repository_root() {
    let root = tempfile::tempdir().unwrap();
    let (_source, oid) = seed(&root.path().join("source"));
    let client = Repository::init(root.path().join("client")).unwrap();
    client.remote("origin", "../source").unwrap();
    let nested = client.workdir().unwrap().join("nested-project");
    fs::create_dir(&nested).unwrap();
    let request = FetchRequest::new(nested, false);
    assert_eq!(
        worker(Duration::from_secs(10))
            .fetch(&request, &AtomicBool::new(false))
            .unwrap()
            .fetched,
        1
    );
    assert_eq!(
        client
            .find_reference("refs/remotes/origin/main")
            .unwrap()
            .target(),
        Some(oid)
    );
}

#[test]
fn git_sdk_network_protocol_rejects_oversized_versioned_and_malformed_input() {
    use std::process::Stdio;
    let inputs = [
        vec![b'x'; 65 * 1024],
        b"not-json".to_vec(),
        br#"{"operation":"fetch","request":{"version":999,"project_path":"D:/unused","all":false,"credentials":{}}}"#.to_vec(),
    ];
    for input in inputs {
        let mut child = Command::new(env!("CARGO_BIN_EXE_deepagent-git-network-worker"))
            .arg("--deepagent-git-network-worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all(&input);
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["error"]["kind"], "failed");
        assert!(value["result"].is_null());
    }
    let request = FetchRequest::new("relative".into(), false);
    assert!(worker(Duration::from_secs(1))
        .fetch(&request, &AtomicBool::new(false))
        .unwrap_err()
        .to_string()
        .contains("absolute"));
}

#[test]
#[ignore = "opt-in public HTTPS acceptance; no credentials, no user repository"]
fn git_sdk_network_public_https_fetch_uses_native_tls_verification() {
    let root = tempfile::tempdir().unwrap();
    let client = Repository::init(root.path()).unwrap();
    client
        .remote("origin", "https://github.com/octocat/Hello-World.git")
        .unwrap();
    let request = FetchRequest::new(root.path().into(), false);
    assert_eq!(
        worker(Duration::from_secs(30))
            .fetch(&request, &AtomicBool::new(false))
            .unwrap()
            .fetched,
        1
    );
    assert!(client
        .find_reference("refs/remotes/origin/master")
        .unwrap()
        .peel_to_commit()
        .is_ok());
    assert!(
        !root.path().join("README").exists(),
        "fetch must not check out remote files"
    );
}
