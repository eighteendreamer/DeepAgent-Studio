use super::{network_support, seed, worker};
use deepagent_workspace::git_sdk::network::{push_plan, HttpCredential, NetworkError, PushRequest};
use git2::{Oid, Repository, Signature};
use std::{fs, path::Path, sync::atomic::AtomicBool, time::Duration};

fn advance(repo: &Repository, text: &str) -> Oid {
    fs::write(repo.workdir().unwrap().join("file.txt"), text).unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("file.txt")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let parent = repo.head().unwrap().peel_to_commit().unwrap();
    let sig = Signature::now("Push fixture", "fixture@example.invalid").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "advance", &tree, &[&parent])
        .unwrap()
}

fn request(repo: &Repository) -> PushRequest {
    PushRequest::new(
        repo.workdir().unwrap().into(),
        "origin".into(),
        "main".into(),
    )
    .unwrap()
}

#[test]
fn git_sdk_push_uses_pushurl_and_preserves_dirty_worktree_and_index() {
    let root = tempfile::tempdir().unwrap();
    let (repo, oid) = seed(&root.path().join("client"));
    let fetch = Repository::init_bare(root.path().join("fetch.git")).unwrap();
    let destination = Repository::init_bare(root.path().join("push.git")).unwrap();
    repo.remote("origin", fetch.path().to_str().unwrap())
        .unwrap();
    repo.remote_set_pushurl("origin", Some(destination.path().to_str().unwrap()))
        .unwrap();
    assert_eq!(
        push_plan(repo.workdir().unwrap(), "origin", "main")
            .unwrap()
            .endpoint,
        destination.path().to_str().unwrap()
    );
    let index = fs::read(repo.path().join("index")).unwrap();
    fs::write(repo.workdir().unwrap().join("file.txt"), "unsaved work\n").unwrap();
    let result = worker(Duration::from_secs(10))
        .push(&request(&repo), &AtomicBool::new(false))
        .unwrap();
    assert_eq!(result.commit, oid.to_string());
    assert_eq!(
        Repository::open_bare(destination.path())
            .unwrap()
            .find_reference("refs/heads/main")
            .unwrap()
            .target(),
        Some(oid)
    );
    assert!(fetch.find_reference("refs/heads/main").is_err());
    assert_eq!(
        repo.find_reference("refs/remotes/origin/main")
            .unwrap()
            .target(),
        Some(oid)
    );
    worker(Duration::from_secs(10))
        .push(&request(&repo), &AtomicBool::new(false))
        .unwrap();
    assert_eq!(repo.head().unwrap().target(), Some(oid));
    assert_eq!(fs::read(repo.path().join("index")).unwrap(), index);
    assert_eq!(
        fs::read_to_string(repo.workdir().unwrap().join("file.txt")).unwrap(),
        "unsaved work\n"
    );
}

#[test]
fn git_sdk_push_non_fast_forward_is_rejected_without_forcing_remote() {
    let root = tempfile::tempdir().unwrap();
    let (repo, initial) = seed(&root.path().join("client"));
    let destination = Repository::init_bare(root.path().join("remote.git")).unwrap();
    repo.remote("origin", destination.path().to_str().unwrap())
        .unwrap();
    let worker = worker(Duration::from_secs(10));
    worker
        .push(&request(&repo), &AtomicBool::new(false))
        .unwrap();
    let newer = advance(&repo, "newer\n");
    worker
        .push(&request(&repo), &AtomicBool::new(false))
        .unwrap();
    repo.find_reference("refs/heads/main")
        .unwrap()
        .set_target(initial, "fixture reset")
        .unwrap();
    advance(&repo, "diverged\n");
    assert!(worker
        .push(&request(&repo), &AtomicBool::new(false))
        .is_err());
    assert_eq!(
        destination
            .find_reference("refs/heads/main")
            .unwrap()
            .target(),
        Some(newer)
    );
}

#[test]
fn git_sdk_push_http_auth_retries_and_server_reference_rejection_is_not_success() {
    let server = network_support::HttpFixture::new();
    let root = tempfile::tempdir().unwrap();
    let (repo, oid) = seed(root.path());
    repo.remote("origin", &server.url).unwrap();
    let worker = worker(Duration::from_secs(10));
    let mut request = request(&repo);
    assert!(matches!(
        worker.push(&request, &AtomicBool::new(false)),
        Err(NetworkError::AuthenticationRequired)
    ));
    request.credential = Some(HttpCredential::new(
        server.url.clone(),
        "fixture".into(),
        "private-password".into(),
    ));
    let error = worker
        .push(&request, &AtomicBool::new(false))
        .unwrap_err()
        .to_string();
    assert!(!error.contains("private-password"));
    request.credential = Some(HttpCredential::new(
        server.url.clone(),
        "fixture".into(),
        "fixture".into(),
    ));
    worker.push(&request, &AtomicBool::new(false)).unwrap();
    assert_eq!(server.reference_oid("refs/heads/main"), Some(oid));
    server.set_config("receive.hideRefs", "refs/heads/main");
    advance(&repo, "blocked update\n");
    // The upstream convenience call itself returns Ok for this server-side
    // rejection. Our worker must inspect push_update_reference instead.
    let mut callbacks = git2::RemoteCallbacks::new();
    callbacks.credentials(|_, _, _| git2::Cred::userpass_plaintext("fixture", "fixture"));
    repo.find_remote("origin")
        .unwrap()
        .push(
            &["HEAD:refs/heads/main"],
            Some(git2::PushOptions::new().remote_callbacks(callbacks)),
        )
        .unwrap();
    let mut request = super::push_tests::request(&repo);
    request.credential = Some(HttpCredential::new(
        server.url.clone(),
        "fixture".into(),
        "fixture".into(),
    ));
    let error = worker
        .push(&request, &AtomicBool::new(false))
        .unwrap_err()
        .to_string();
    assert!(error.contains("rejected"), "{error}");
    assert_eq!(server.reference_oid("refs/heads/main"), Some(oid));
}

#[test]
fn git_sdk_push_rejects_stale_head_endpoint_force_and_multiple_destinations() {
    let root = tempfile::tempdir().unwrap();
    let (repo, _) = seed(&root.path().join("client"));
    let destination = Repository::init_bare(root.path().join("remote.git")).unwrap();
    repo.remote("origin", destination.path().to_str().unwrap())
        .unwrap();
    let old = request(&repo);
    advance(&repo, "changed after request\n");
    assert!(worker(Duration::from_secs(10))
        .push(&old, &AtomicBool::new(false))
        .unwrap_err()
        .to_string()
        .contains("changed"));
    let old = request(&repo);
    repo.remote_set_pushurl("origin", Some("https://example.invalid/changed.git"))
        .unwrap();
    assert!(worker(Duration::from_secs(10))
        .push(&old, &AtomicBool::new(false))
        .unwrap_err()
        .to_string()
        .contains("changed"));
    for name in [
        "+main",
        "main:refs/heads/other",
        "refs/tags/release",
        "main\nmalicious",
    ] {
        assert!(
            PushRequest::new(repo.workdir().unwrap().into(), "origin".into(), name.into()).is_err(),
            "{name}"
        );
    }
    repo.config()
        .unwrap()
        .set_multivar(
            "remote.origin.pushurl",
            "^$",
            "https://example.invalid/second.git",
        )
        .unwrap();
    assert!(push_plan(repo.workdir().unwrap(), "origin", "main").is_err());
    repo.config()
        .unwrap()
        .remove_multivar("remote.origin.pushurl", ".*")
        .unwrap();
    repo.config()
        .unwrap()
        .set_multivar(
            "remote.origin.url",
            "^$",
            "https://example.invalid/additional.git",
        )
        .unwrap();
    assert!(push_plan(repo.workdir().unwrap(), "origin", "main").is_err());
    assert!(destination.find_reference("refs/heads/main").is_err());
}

#[test]
fn git_sdk_push_does_not_reuse_credentials_for_another_endpoint_or_follow_chained_rewrites() {
    let root = tempfile::tempdir().unwrap();
    let (repo, _) = seed(&root.path().join("client"));
    let destination = Repository::init_bare(root.path().join("remote.git")).unwrap();
    repo.remote("origin", destination.path().to_str().unwrap())
        .unwrap();
    let mut request = request(&repo);
    request.credential = Some(HttpCredential::new(
        "https://example.invalid/other".into(),
        "fixture".into(),
        "private-token".into(),
    ));
    let error = worker(Duration::from_secs(10))
        .push(&request, &AtomicBool::new(false))
        .unwrap_err()
        .to_string();
    assert!(error.contains("endpoint changed"));
    assert!(!error.contains("private-token"));
    assert!(destination.find_reference("refs/heads/main").is_err());
    repo.remote_set_url("origin", "da-push://initial").unwrap();
    let mut config = repo.config().unwrap();
    config
        .set_str(
            "url.https://example.invalid/start.insteadOf",
            "da-push://initial",
        )
        .unwrap();
    config
        .set_str(
            "url.https://example.invalid/final.insteadOf",
            "https://example.invalid/start",
        )
        .unwrap();
    let request = super::push_tests::request(&repo);
    let error = worker(Duration::from_secs(2))
        .push(&request, &AtomicBool::new(false))
        .unwrap_err()
        .to_string();
    assert!(error.contains("rewriting"), "{error}");
}

#[test]
fn git_sdk_push_timeout_and_cancellation_report_uncertain_outcome_without_retry() {
    use std::{
        net::TcpListener,
        sync::{atomic::Ordering, Arc},
        thread,
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let root = tempfile::tempdir().unwrap();
    let (repo, _) = seed(root.path());
    repo.remote(
        "origin",
        &format!("http://{}/remote.git", listener.local_addr().unwrap()),
    )
    .unwrap();
    let request = request(&repo);
    let error = worker(Duration::from_millis(600))
        .push(&request, &AtomicBool::new(false))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("timed out") && error.contains("may be unknown"),
        "{error}"
    );
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let task = thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        flag.store(true, Ordering::Release);
    });
    let error = worker(Duration::from_secs(10))
        .push(&request, &cancel)
        .unwrap_err()
        .to_string();
    task.join().unwrap();
    assert!(
        error.contains("canceled") && error.contains("may be unknown"),
        "{error}"
    );
}

#[test]
fn git_sdk_push_rejects_detached_state_and_writer_lock_before_network() {
    use fs2::FileExt;
    let root = tempfile::tempdir().unwrap();
    let (repo, initial) = seed(&root.path().join("client"));
    let destination = Repository::init_bare(root.path().join("remote.git")).unwrap();
    repo.remote("origin", destination.path().to_str().unwrap())
        .unwrap();
    let request = request(&repo);
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(repo.path().join("deepagent-write.lock"))
        .unwrap();
    lock.lock_exclusive().unwrap();
    assert!(worker(Duration::from_secs(10))
        .push(&request, &AtomicBool::new(false))
        .is_err());
    drop(lock);
    repo.set_head_detached(initial).unwrap();
    assert!(worker(Duration::from_secs(10))
        .push(&request, &AtomicBool::new(false))
        .is_err());
    assert!(destination.find_reference("refs/heads/main").is_err());
}
