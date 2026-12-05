use super::{FetchRequest, FetchResult, NetworkError};
use crate::git_sdk::{writes::WriteLock, GitRepository};
use git2::{
    Cred, CredentialType, Error, ErrorCode, FetchOptions, FetchPrune, RemoteCallbacks,
    RemoteRedirect, Repository,
};
use url::Url;

pub struct FetchTarget {
    pub name: String,
    pub endpoint: String,
}

pub struct FetchPlan {
    pub targets: Vec<FetchTarget>,
    /// SSH still uses the existing explicitly logged compatibility path.
    pub requires_cli: bool,
}

pub fn fetch_plan(path: &std::path::Path, all: bool) -> Result<FetchPlan, String> {
    let repository = GitRepository::discover(path)
        .map_err(local_error)?
        .ok_or("not a Git repository")?;
    plan(&repository.repo, all)
}

fn plan(repo: &Repository, all: bool) -> Result<FetchPlan, String> {
    let mut targets = Vec::new();
    let mut requires_cli = false;
    for name in remotes(repo, all)? {
        let remote = repo.find_remote(&name).map_err(local_error)?;
        let url = remote.url().map_err(local_error)?;
        requires_cli |= !endpoint(url)?;
        targets.push(FetchTarget {
            name,
            endpoint: url.to_owned(),
        });
    }
    Ok(FetchPlan {
        targets,
        requires_cli,
    })
}

pub(super) fn execute(request: &FetchRequest) -> Result<FetchResult, NetworkError> {
    let repository = GitRepository::discover(&request.project_path)
        .map_err(local_error)?
        .ok_or("not a Git repository")?;
    // This runs only inside the single-operation worker, never the host. A
    // nested project must resolve relative remotes like the old root-based CLI.
    std::env::set_current_dir(repository.root())
        .map_err(|_| "cannot enter Git repository for fetch")?;
    let repo = &repository.repo;
    let _lock = WriteLock::acquire(repo).map_err(local_error)?;
    // Validate the whole plan before updating the first remote.
    let plan = plan(repo, request.all)?;
    if plan.requires_cli {
        return Err(
            "this Git transport still requires the optional Git CLI compatibility path".into(),
        );
    }
    for target in &plan.targets {
        // Each attempt owns a fresh handle, including after auth failure or cancellation.
        let mut remote = repo.find_remote(&target.name).map_err(local_error)?;
        let url = remote.url().map_err(local_error)?.to_owned();
        let credential = request.credentials.get(&target.name);
        if credential.is_some_and(|c| c.endpoint != url) {
            return Err("Git credential endpoint changed; authentication refused".into());
        }
        let mut attempts = 0;
        let authentication_requested = std::cell::Cell::new(false);
        let mut callbacks = RemoteCallbacks::new();
        callbacks.credentials(|target, _, allowed| {
            authentication_requested.set(true);
            attempts += 1;
            if target != url || attempts > 3 {
                return Err(Error::from_str(
                    "Git authentication scope or retry limit exceeded",
                ));
            }
            let credential =
                credential.ok_or_else(|| Error::from_str("Git authentication required"))?;
            if !allowed.contains(CredentialType::USER_PASS_PLAINTEXT) {
                return Err(Error::from_str("Git authentication type is not supported"));
            }
            Cred::userpass_plaintext(&credential.username, &credential.password)
        });
        let mut options = FetchOptions::new();
        options
            .remote_callbacks(callbacks)
            .prune(FetchPrune::On)
            // Never forward secrets to a redirected endpoint. TLS uses native
            // verification; no accept-all certificate callback is installed.
            .follow_redirects(RemoteRedirect::None);
        remote
            .fetch::<&str>(&[], Some(&mut options), None)
            .map_err(|error| {
                if credential.is_none() && authentication_requested.get() {
                    return NetworkError::AuthenticationRequired;
                }
                // URLs and server-provided text may contain secrets. Keep the
                // structured SDK category without echoing an untrusted message.
                NetworkError::Failed(format!(
                    "Git SDK fetch failed ({:?}/{:?}); check remote access and authentication",
                    error.class(),
                    error.code()
                ))
            })?;
    }
    Ok(FetchResult {
        fetched: plan.targets.len(),
    })
}

fn remotes(repo: &Repository, all: bool) -> Result<Vec<String>, String> {
    let config = repo.config().map_err(local_error)?;
    let names = repo
        .remotes()
        .map_err(local_error)?
        .iter()
        .map(|n| {
            n.map_err(local_error)?
                .map(str::to_owned)
                .ok_or_else(|| "non-UTF-8 Git remote name".into())
        })
        .collect::<Result<Vec<_>, String>>()?;
    if all {
        return names
            .into_iter()
            .filter_map(
                |name| match config.get_bool(&format!("remote.{name}.skipFetchAll")) {
                    Ok(true) => None,
                    Ok(false) => Some(Ok(name)),
                    Err(e) if e.code() == ErrorCode::NotFound => Some(Ok(name)),
                    Err(e) => Some(Err(local_error(e))),
                },
            )
            .collect();
    }
    let branch = match repo.head() {
        Ok(head) if head.is_branch() => Some(head.shorthand().map_err(local_error)?.to_owned()),
        Ok(_) => None,
        Err(e) if matches!(e.code(), ErrorCode::UnbornBranch | ErrorCode::NotFound) => None,
        Err(e) => return Err(local_error(e)),
    };
    if let Some(branch) = branch {
        match config.get_string(&format!("branch.{branch}.remote")) {
            Ok(remote) if remote != "." => return Ok(vec![remote]),
            Ok(_) => return Err("fetch from the current repository is not supported".into()),
            Err(e) if e.code() == ErrorCode::NotFound => {}
            Err(e) => return Err(local_error(e)),
        }
    }
    if names.iter().any(|n| n == "origin") {
        Ok(vec!["origin".into()])
    } else if names.len() == 1 {
        Ok(names)
    } else {
        Err("no default Git remote is configured".into())
    }
}

fn endpoint(value: &str) -> Result<bool, String> {
    // Absolute native paths are supported by libgit2's local transport.
    if std::path::Path::new(value).is_absolute() {
        return Ok(true);
    }
    // SCP syntax belongs to the existing SSH compatibility route. Relative
    // filesystem paths are interpreted from the project directory by the worker.
    if !value.contains("://") {
        return Ok(!value.contains(':'));
    }
    let url = Url::parse(value).map_err(|_| "invalid Git remote URL")?;
    if url.password().is_some() || (url.scheme() != "ssh" && !url.username().is_empty()) {
        return Err("embedded credentials in Git URLs are not allowed".into());
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err("Git URL queries and fragments are not supported".into());
    }
    match url.scheme() {
        "https" | "file" => Ok(true),
        "ssh" | "git" => Ok(false),
        "http" if matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost")) => Ok(true),
        _ => Err("unsupported Git transport; use HTTPS or a local path".into()),
    }
}

fn local_error(error: Error) -> String {
    format!(
        "Git SDK repository operation failed ({:?}/{:?})",
        error.class(),
        error.code()
    )
}
