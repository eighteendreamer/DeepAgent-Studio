//! Opt-in transport acceptance. Git is used only by the reference HTTP server;
//! the client runs in a separate process with an empty PATH.
#![cfg(feature = "network")]
mod network_support;

use git2::{Cred, FetchOptions, PushOptions, RemoteCallbacks, Repository, Signature};
use std::{
    fs,
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

fn callbacks(password: &'static str) -> RemoteCallbacks<'static> {
    let mut callbacks = RemoteCallbacks::new();
    let mut attempts = 0;
    callbacks.credentials(move |_, _, _| {
        attempts += 1;
        if attempts > 3 {
            return Err(git2::Error::from_str(
                "fixture credential retry budget exceeded",
            ));
        }
        Cred::userpass_plaintext("fixture", password)
    });
    callbacks
}

fn commit(repo: &Repository, text: &str) -> git2::Oid {
    fs::write(repo.workdir().unwrap().join("file.txt"), text).unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(std::path::Path::new("file.txt")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let signature = Signature::now("Network Fixture", "fixture@example.invalid").unwrap();
    let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    repo.commit(
        Some("HEAD"),
        &signature,
        &signature,
        "fixture",
        &tree,
        &parent.iter().collect::<Vec<_>>(),
    )
    .unwrap()
}

#[test]
fn sdk_http_push_fetch_authentication_and_rejection_need_no_git_client() {
    let Some(url) = std::env::var("DEEPAGENT_NETWORK_URL").ok() else {
        let fixture = network_support::HttpFixture::new();
        network_support::child(
            "sdk_http_push_fetch_authentication_and_rejection_need_no_git_client",
            Some(&fixture.url),
        );
        assert!(fixture.authenticated.load(Ordering::SeqCst));
        return;
    };
    assert!(Command::new("git").arg("--version").output().is_err());
    assert!(git2::Version::get().https() && git2::Version::get().ssh());
    let root = tempfile::tempdir().unwrap();
    for level in [
        git2::ConfigLevel::System,
        git2::ConfigLevel::Global,
        git2::ConfigLevel::XDG,
        git2::ConfigLevel::ProgramData,
    ] {
        // SAFETY: isolated child, one selected test, before repository access.
        unsafe {
            git2::opts::set_search_path(level, root.path()).unwrap();
        }
    }
    let repo = Repository::init_opts(
        root.path().join("source"),
        git2::RepositoryInitOptions::new().initial_head("main"),
    )
    .unwrap();
    let initial = commit(&repo, "initial\n");
    let mut remote = repo.remote("origin", &url).unwrap();
    remote
        .push(
            &["refs/heads/main:refs/heads/main"],
            Some(PushOptions::new().remote_callbacks(callbacks("fixture"))),
        )
        .unwrap();
    let mut fetch = FetchOptions::new();
    fetch.remote_callbacks(callbacks("fixture"));
    let clone = git2::build::RepoBuilder::new()
        .fetch_options(fetch)
        .clone(&url, &root.path().join("clone"))
        .unwrap();
    assert_eq!(clone.head().unwrap().target(), Some(initial));
    let newer = commit(&clone, "newer server revision\n");
    clone
        .find_remote("origin")
        .unwrap()
        .push(
            &["refs/heads/main:refs/heads/main"],
            Some(PushOptions::new().remote_callbacks(callbacks("fixture"))),
        )
        .unwrap();
    let diverged = commit(&repo, "divergent client revision\n");
    assert_ne!(newer, diverged);
    let rejected = Arc::new(AtomicBool::new(false));
    let record = rejected.clone();
    let mut cb = callbacks("fixture");
    cb.push_update_reference(move |_, status| {
        if status.is_some() {
            record.store(true, Ordering::SeqCst);
        }
        Ok(())
    });
    let outcome = remote.push(
        &["refs/heads/main:refs/heads/main"],
        Some(PushOptions::new().remote_callbacks(cb)),
    );
    assert!(
        outcome.is_err() || rejected.load(Ordering::SeqCst),
        "non-fast-forward must be observable"
    );
    let mut fetch = FetchOptions::new();
    fetch.remote_callbacks(callbacks("fixture"));
    remote
        .fetch(
            &["refs/heads/main:refs/remotes/origin/main"],
            Some(&mut fetch),
            None,
        )
        .unwrap();
    assert_eq!(
        repo.find_reference("refs/remotes/origin/main")
            .unwrap()
            .target(),
        Some(newer)
    );
    let mut bad = FetchOptions::new();
    bad.remote_callbacks(callbacks("wrong-fixture-password"));
    let denied = Repository::init(root.path().join("unauthorized")).unwrap();
    assert!(denied
        .remote_anonymous(&url)
        .unwrap()
        .fetch(&["refs/heads/main"], Some(&mut bad), None)
        .is_err());
    let canceled = Repository::init(root.path().join("canceled")).unwrap();
    let progress = Arc::new(AtomicBool::new(false));
    let record = progress.clone();
    let mut cb = callbacks("fixture");
    cb.transfer_progress(move |_| {
        record.store(true, Ordering::SeqCst);
        false
    });
    let mut options = FetchOptions::new();
    options.remote_callbacks(cb);
    let mut remote = canceled.remote("origin", &url).unwrap();
    assert!(remote
        .fetch(
            &["refs/heads/main:refs/remotes/origin/main"],
            Some(&mut options),
            None
        )
        .is_err());
    assert!(progress.load(Ordering::SeqCst));
    assert!(canceled.find_reference("refs/remotes/origin/main").is_err());
    // A canceled transport can retain unread protocol bytes. Operation-local
    // remote handles prevent the next operation reusing that connection.
    drop(remote);
    let mut remote = canceled.find_remote("origin").unwrap();
    let mut options = FetchOptions::new();
    options.remote_callbacks(callbacks("fixture"));
    remote
        .fetch(
            &["refs/heads/main:refs/remotes/origin/main"],
            Some(&mut options),
            None,
        )
        .unwrap();
    assert_eq!(
        canceled
            .find_reference("refs/remotes/origin/main")
            .unwrap()
            .target(),
        Some(newer)
    );
}

#[test]
#[ignore = "explicit read-only public HTTPS acceptance; requires internet"]
fn sdk_public_https_ref_advertisement_without_git_client() {
    if std::env::var_os("DEEPAGENT_NETWORK_CHILD").is_none() {
        network_support::child(
            "sdk_public_https_ref_advertisement_without_git_client",
            None,
        );
        return;
    }
    assert!(Command::new("git").arg("--version").output().is_err());
    let root = tempfile::tempdir().unwrap();
    let repo = Repository::init(root.path()).unwrap();
    let mut remote = repo
        .remote_anonymous("https://github.com/rust-lang/git2-rs.git")
        .unwrap();
    // Default TLS validation stays enabled. No certificate-accept callback.
    let connection = remote
        .connect_auth(git2::Direction::Fetch, None, None)
        .unwrap();
    assert!(connection
        .list()
        .unwrap()
        .iter()
        .any(|head| head.name() == "HEAD"));
}
