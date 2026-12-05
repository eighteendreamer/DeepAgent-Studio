use super::{seed, worker};
use deepagent_workspace::git_sdk::{network::FastForwardPull, GitRepository};
use git2::{Repository, Signature};
use std::{fs, path::Path, sync::atomic::AtomicBool, time::Duration};

fn commit(repo: &Repository, file: &str, text: &str) -> git2::Oid {
    fs::write(repo.workdir().unwrap().join(file), text).unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new(file)).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let parent = repo.head().unwrap().peel_to_commit().unwrap();
    let sig = Signature::now("Pull Fixture", "fixture@example.invalid").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "advance", &tree, &[&parent])
        .unwrap()
}

fn fixture() -> (tempfile::TempDir, Repository, Repository) {
    let root = tempfile::tempdir().unwrap();
    let (source, _) = seed(&root.path().join("source"));
    let client = Repository::clone(
        source.workdir().unwrap().to_str().unwrap(),
        root.path().join("client"),
    )
    .unwrap();
    client
        .config()
        .unwrap()
        .set_bool("core.autocrlf", false)
        .unwrap();
    client
        .config()
        .unwrap()
        .set_str("core.hooksPath", "disabled-fixture-hooks")
        .unwrap();
    let head = client
        .head()
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .into_object();
    client.reset(&head, git2::ResetType::Hard, None).unwrap();
    drop(head);
    assert!(client.statuses(None).unwrap().is_empty());
    (root, source, client)
}

fn fetch(pull: &FastForwardPull, client: &Repository) {
    let request = pull.fetch_request().unwrap();
    worker(Duration::from_secs(10))
        .fetch(&request, &AtomicBool::new(false))
        .unwrap();
    assert!(GitRepository::discover(client.workdir().unwrap())
        .unwrap()
        .is_some());
}

#[test]
fn git_sdk_pull_fast_forward_updates_files_index_branch_and_is_idempotent() {
    let (_root, source, client) = fixture();
    let newer = commit(&source, "file.txt", "new server revision\n");
    let pull = FastForwardPull::prepare(client.workdir().unwrap()).unwrap();
    fetch(&pull, &client);
    let result = pull.apply().unwrap();
    assert!(result.updated);
    assert_eq!(
        client.reflog("HEAD").unwrap().get(0).unwrap().id_new(),
        newer
    );
    assert_eq!(result.commit, newer.to_string());
    assert_eq!(
        Repository::open(client.path())
            .unwrap()
            .head()
            .unwrap()
            .target(),
        Some(newer)
    );
    assert_eq!(
        fs::read_to_string(client.workdir().unwrap().join("file.txt")).unwrap(),
        "new server revision\n"
    );
    assert!(client.statuses(None).unwrap().is_empty());
    let pull = FastForwardPull::prepare(client.workdir().unwrap()).unwrap();
    fetch(&pull, &client);
    assert!(!pull.apply().unwrap().updated);
}

#[test]
fn git_sdk_pull_dirty_staged_untracked_and_ignored_files_are_preserved() {
    let (_root, source, client) = fixture();
    let root = client.workdir().unwrap();
    fs::write(root.join("file.txt"), "user changes\n").unwrap();
    assert!(FastForwardPull::prepare(root).is_err());
    let mut index = client.index().unwrap();
    index.add_path(Path::new("file.txt")).unwrap();
    index.write().unwrap();
    assert!(FastForwardPull::prepare(root).is_err());
    client
        .reset(
            &client
                .head()
                .unwrap()
                .peel_to_commit()
                .unwrap()
                .into_object(),
            git2::ResetType::Hard,
            None,
        )
        .unwrap();
    fs::write(root.join("untracked.txt"), "untracked user file").unwrap();
    assert!(FastForwardPull::prepare(root).is_err());
    fs::remove_file(root.join("untracked.txt")).unwrap();
    fs::write(client.path().join("info/exclude"), "private.txt\n").unwrap();
    fs::write(root.join("private.txt"), "ignored user content").unwrap();
    commit(&source, "private.txt", "remote tracked content");
    let before = client.head().unwrap().target();
    let pull = FastForwardPull::prepare(root).unwrap();
    fetch(&pull, &client);
    assert!(pull.apply().is_err());
    assert_eq!(client.head().unwrap().target(), before);
    assert_eq!(
        fs::read_to_string(root.join("private.txt")).unwrap(),
        "ignored user content"
    );
}

#[test]
fn git_sdk_pull_diverged_and_rewound_remote_never_reset_local_branch() {
    let (_root, source, client) = fixture();
    let initial = source.head().unwrap().target().unwrap();
    commit(&client, "local.txt", "local commit");
    commit(&source, "remote.txt", "remote commit");
    let local = client.head().unwrap().target();
    let pull = FastForwardPull::prepare(client.workdir().unwrap()).unwrap();
    fetch(&pull, &client);
    assert!(pull
        .apply()
        .unwrap_err()
        .to_string()
        .contains("fast-forward"));
    assert_eq!(client.head().unwrap().target(), local);
    source
        .find_reference("refs/heads/main")
        .unwrap()
        .set_target(initial, "fixture remote rewind")
        .unwrap();
    let pull = FastForwardPull::prepare(client.workdir().unwrap()).unwrap();
    fetch(&pull, &client);
    assert!(!pull.apply().unwrap().updated);
    assert_eq!(client.head().unwrap().target(), local);
}

#[test]
fn git_sdk_pull_refuses_changes_during_download_and_stale_branch_or_upstream() {
    let (_root, source, client) = fixture();
    commit(&source, "file.txt", "new remote revision");
    let root = client.workdir().unwrap();
    let pull = FastForwardPull::prepare(root).unwrap();
    fetch(&pull, &client);
    fs::write(root.join("file.txt"), "typed while downloading").unwrap();
    assert!(pull.apply().is_err());
    assert_eq!(
        fs::read_to_string(root.join("file.txt")).unwrap(),
        "typed while downloading"
    );
    client
        .reset(
            &client
                .head()
                .unwrap()
                .peel_to_commit()
                .unwrap()
                .into_object(),
            git2::ResetType::Hard,
            None,
        )
        .unwrap();
    let pull = FastForwardPull::prepare(root).unwrap();
    commit(&client, "local.txt", "commit during download");
    assert!(pull.apply().is_err());
    let pull = FastForwardPull::prepare(root).unwrap();
    client
        .config()
        .unwrap()
        .set_str("branch.main.merge", "refs/heads/other")
        .unwrap();
    assert!(pull.apply().is_err());
}

#[test]
fn git_sdk_pull_ref_locks_and_checkout_policy_fail_before_changing_files() {
    let (_root, source, client) = fixture();
    commit(&source, "file.txt", "remote change");
    let root = client.workdir().unwrap();
    let pull = FastForwardPull::prepare(root).unwrap();
    fetch(&pull, &client);
    let before = fs::read(root.join("file.txt")).unwrap();
    fs::write(client.path().join("refs/heads/main.lock"), "another writer").unwrap();
    assert!(pull.apply().is_err());
    assert_eq!(fs::read(root.join("file.txt")).unwrap(), before);
    fs::remove_file(client.path().join("refs/heads/main.lock")).unwrap();
    fs::create_dir_all(root.join("disabled-fixture-hooks")).unwrap();
    fs::write(
        root.join("disabled-fixture-hooks/post-merge"),
        "do not execute",
    )
    .unwrap();
    assert!(FastForwardPull::prepare(root).is_err());
}

#[test]
fn git_sdk_pull_checkout_policy_and_remote_replacement_are_revalidated() {
    let (_root, source, client) = fixture();
    let root = client.workdir().unwrap();
    commit(&source, "file.txt", "downloaded revision");
    let pull = FastForwardPull::prepare(root).unwrap();
    fetch(&pull, &client);
    let before = fs::read(root.join("file.txt")).unwrap();
    client
        .remote_set_url("origin", "https://example.invalid/replacement")
        .unwrap();
    assert!(pull.apply().is_err());
    assert_eq!(fs::read(root.join("file.txt")).unwrap(), before);
    client
        .remote_set_url("origin", source.workdir().unwrap().to_str().unwrap())
        .unwrap();
    client
        .config()
        .unwrap()
        .set_bool("core.sparseCheckout", true)
        .unwrap();
    assert!(FastForwardPull::prepare(root).is_err());
    client
        .config()
        .unwrap()
        .set_bool("core.sparseCheckout", false)
        .unwrap();
    client
        .config()
        .unwrap()
        .set_multivar("branch.main.merge", "^$", "refs/heads/another")
        .unwrap();
    assert!(FastForwardPull::prepare(root).is_err());
}

#[test]
fn git_sdk_pull_http_auth_failure_preserves_local_state_and_retry_fast_forwards() {
    use deepagent_workspace::git_sdk::network::{HttpCredential, PushRequest};
    let server = super::network_support::HttpFixture::new();
    let root = tempfile::tempdir().unwrap();
    let (source, initial) = seed(&root.path().join("source"));
    source.remote("origin", &server.url).unwrap();
    let publish = || {
        let mut request = PushRequest::new(
            source.workdir().unwrap().into(),
            "origin".into(),
            "main".into(),
        )
        .unwrap();
        request.credential = Some(HttpCredential::new(
            server.url.clone(),
            "fixture".into(),
            "fixture".into(),
        ));
        worker(Duration::from_secs(10))
            .push(&request, &AtomicBool::new(false))
            .unwrap();
    };
    publish();
    let mut callbacks = git2::RemoteCallbacks::new();
    callbacks.credentials(|_, _, _| git2::Cred::userpass_plaintext("fixture", "fixture"));
    let mut options = git2::FetchOptions::new();
    options.remote_callbacks(callbacks);
    let client = git2::build::RepoBuilder::new()
        .fetch_options(options)
        .clone(&server.url, &root.path().join("client"))
        .unwrap();
    client
        .config()
        .unwrap()
        .set_bool("core.autocrlf", false)
        .unwrap();
    client
        .config()
        .unwrap()
        .set_str("core.hooksPath", "disabled-fixture-hooks")
        .unwrap();
    client
        .reset(
            &client
                .head()
                .unwrap()
                .peel_to_commit()
                .unwrap()
                .into_object(),
            git2::ResetType::Hard,
            None,
        )
        .unwrap();
    // reset(Hard) can retain clean CRLF bytes from clone; capture the exact
    // pre-fetch bytes when proving failed authentication makes no file writes.
    let before = fs::read(client.workdir().unwrap().join("file.txt")).unwrap();
    let newer = commit(&source, "file.txt", "HTTP remote update\n");
    publish();
    let pull = FastForwardPull::prepare(client.workdir().unwrap()).unwrap();
    let mut request = pull.fetch_request().unwrap();
    request.credentials.insert(
        "origin".into(),
        HttpCredential::new(
            server.url.clone(),
            "fixture".into(),
            "private-wrong-password".into(),
        ),
    );
    let error = worker(Duration::from_secs(10))
        .fetch(&request, &AtomicBool::new(false))
        .unwrap_err()
        .to_string();
    assert!(!error.contains("private-wrong-password"));
    assert_eq!(client.head().unwrap().target(), Some(initial));
    assert_eq!(
        fs::read(client.workdir().unwrap().join("file.txt")).unwrap(),
        before
    );
    request.credentials.insert(
        "origin".into(),
        HttpCredential::new(server.url.clone(), "fixture".into(), "fixture".into()),
    );
    worker(Duration::from_secs(10))
        .fetch(&request, &AtomicBool::new(false))
        .unwrap();
    assert_eq!(pull.apply().unwrap().commit, newer.to_string());
    assert_eq!(
        fs::read_to_string(client.workdir().unwrap().join("file.txt")).unwrap(),
        "HTTP remote update\n"
    );
}

#[test]
fn git_sdk_pull_rejects_incoming_filter_attributes_before_checkout() {
    let (_root, source, client) = fixture();
    commit(&source, ".gitattributes", "* filter=lfs\n");
    let before = client.head().unwrap().target();
    let pull = FastForwardPull::prepare(client.workdir().unwrap()).unwrap();
    fetch(&pull, &client);
    assert!(pull.apply().unwrap_err().to_string().contains("filter"));
    assert_eq!(client.head().unwrap().target(), before);
    assert!(!client.workdir().unwrap().join(".gitattributes").exists());
}

#[test]
fn git_sdk_pull_linked_worktree_only_updates_its_own_branch_and_files() {
    let (root, source, client) = fixture();
    let original_file = fs::read(client.workdir().unwrap().join("file.txt")).unwrap();
    let initial = client.head().unwrap().target().unwrap();
    let commit = client.find_commit(initial).unwrap();
    let branch = client.branch("linked", &commit, false).unwrap();
    let mut options = git2::WorktreeAddOptions::new();
    options.reference(Some(branch.get()));
    let path = root.path().join("linked");
    client.worktree("linked", &path, Some(&options)).unwrap();
    let linked = Repository::open(&path).unwrap();
    linked
        .find_branch("linked", git2::BranchType::Local)
        .unwrap()
        .set_upstream(Some("origin/main"))
        .unwrap();
    linked
        .reset(
            &linked
                .head()
                .unwrap()
                .peel_to_commit()
                .unwrap()
                .into_object(),
            git2::ResetType::Hard,
            None,
        )
        .unwrap();
    let newer = super::pull_tests::commit(&source, "file.txt", "linked update\n");
    let pull = FastForwardPull::prepare(&path).unwrap();
    fetch(&pull, &linked);
    assert_eq!(pull.apply().unwrap().commit, newer.to_string());
    assert_eq!(linked.head().unwrap().target(), Some(newer));
    assert_eq!(client.head().unwrap().target(), Some(initial));
    assert_eq!(
        fs::read(client.workdir().unwrap().join("file.txt")).unwrap(),
        original_file
    );
    assert_eq!(
        fs::read_to_string(path.join("file.txt")).unwrap(),
        "linked update\n"
    );
}
