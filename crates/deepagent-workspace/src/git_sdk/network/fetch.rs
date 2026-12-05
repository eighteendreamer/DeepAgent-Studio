use super::transport::{endpoint, local_error, Authentication};
use super::{FetchRequest, FetchResult, NetworkError};
use crate::git_sdk::{writes::WriteLock, GitRepository};
use git2::{ErrorCode, FetchOptions, FetchPrune, RemoteRedirect, Repository};

pub struct FetchTarget {
    pub name: String,
    pub endpoint: String,
}

pub struct FetchPlan {
    pub targets: Vec<FetchTarget>,
    /// Unsupported transports retain an explicitly logged optional CLI path.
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
        let auth = Authentication::new(&url, credential)?;
        let mut options = FetchOptions::new();
        options
            .remote_callbacks(auth.callbacks())
            .prune(FetchPrune::On)
            // Never forward secrets to a redirected endpoint. TLS uses native
            // verification; no accept-all certificate callback is installed.
            .follow_redirects(RemoteRedirect::None);
        remote
            .fetch::<&str>(&[], Some(&mut options), None)
            .map_err(|error| auth.error("fetch", error))?;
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
