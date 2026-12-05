use super::{
    transport::{endpoint, local_error, Authentication},
    HttpCredential, NetworkError, VERSION,
};
use crate::git_sdk::{writes::WriteLock, GitRepository};
use git2::{
    Direction, ErrorCode, Oid, PushOptions, Reference, RemoteRedirect, Repository, RepositoryState,
};
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    path::{Path, PathBuf},
};

pub struct PushPlan {
    pub endpoint: String,
    pub commit: String,
    pub requires_cli: bool,
}

// No Debug: the request may carry a secret.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PushRequest {
    pub(super) version: u32,
    pub project_path: PathBuf,
    remote: String,
    branch: String,
    endpoint: String,
    commit: String,
    pub credential: Option<HttpCredential>,
}

impl PushRequest {
    pub fn new(
        project_path: PathBuf,
        remote: String,
        branch: String,
    ) -> Result<Self, NetworkError> {
        let plan = push_plan(&project_path, &remote, &branch)?;
        Ok(Self {
            version: VERSION,
            project_path,
            remote,
            branch,
            endpoint: plan.endpoint,
            commit: plan.commit,
            credential: None,
        })
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PushResult {
    pub commit: String,
}

pub fn push_plan(path: &Path, remote: &str, branch: &str) -> Result<PushPlan, String> {
    let repository = GitRepository::discover(path)
        .map_err(local_error)?
        .ok_or("not a Git repository")?;
    plan(&repository.repo, remote, branch)
}

fn plan(repo: &Repository, name: &str, branch: &str) -> Result<PushPlan, String> {
    if name.is_empty() || name.starts_with('-') || name.contains(['\n', '\r', '\0']) {
        return Err("invalid Git remote name".into());
    }
    if branch.starts_with(['+', '-'])
        || branch.starts_with("refs/")
        || !Reference::is_valid_name(&format!("refs/heads/{branch}"))
    {
        return Err(
            "push requires a branch name; force, deletion and refspec expressions are not allowed"
                .into(),
        );
    }
    if repo.head_detached().map_err(local_error)? || repo.state() != RepositoryState::Clean {
        return Err("push requires an attached branch without an active merge or rebase".into());
    }
    let config = repo.config().map_err(local_error)?;
    let count_urls = |key: &str| -> Result<usize, String> {
        let mut values = config.multivar(key, None).map_err(local_error)?;
        let mut count = 0;
        while let Some(value) = values.next() {
            value.map_err(local_error)?;
            count += 1;
        }
        Ok(count)
    };
    let push_urls = count_urls(&format!("remote.{name}.pushurl"))?;
    let count = if push_urls == 0 {
        count_urls(&format!("remote.{name}.url"))?
    } else {
        push_urls
    };
    if count > 1 {
        return Err("multiple Git push URLs require an explicit single destination".into());
    }
    let remote = repo.find_remote(name).map_err(local_error)?;
    let url = remote
        .pushurl()
        .map_err(local_error)?
        .unwrap_or(remote.url().map_err(local_error)?);
    let requires_cli = !endpoint(url)?;
    let commit = repo
        .head()
        .map_err(local_error)?
        .peel_to_commit()
        .map_err(local_error)?
        .id()
        .to_string();
    Ok(PushPlan {
        endpoint: url.into(),
        commit,
        requires_cli,
    })
}

pub(super) fn execute(request: &PushRequest) -> Result<PushResult, NetworkError> {
    let repository = GitRepository::discover(&request.project_path)
        .map_err(local_error)?
        .ok_or("not a Git repository")?;
    std::env::set_current_dir(repository.root())
        .map_err(|_| "cannot enter Git repository for push")?;
    let repo = &repository.repo;
    let _lock = WriteLock::acquire(repo).map_err(local_error)?;
    let plan = plan(repo, &request.remote, &request.branch)?;
    if plan.commit != request.commit || plan.endpoint != request.endpoint {
        return Err(
            "Git push source or endpoint changed; create a new preview before pushing".into(),
        );
    }
    if plan.requires_cli {
        return Err(
            "this Git transport still requires the optional Git CLI compatibility path".into(),
        );
    }
    let auth = Authentication::new(&plan.endpoint, request.credential.as_ref())?;
    let rejected = Cell::new(false);
    let acknowledged = Cell::new(false);
    let reference = format!("refs/heads/{}", request.branch);
    let mut callbacks = auth.callbacks();
    callbacks.push_update_reference(|name, status| {
        if name != reference || status.is_some() {
            rejected.set(true);
        } else {
            acknowledged.set(true);
        }
        Ok(())
    });
    let oid = Oid::from_str(&request.commit).map_err(local_error)?;
    let named = repo.find_remote(&request.remote).map_err(local_error)?;
    let mut tracking = Vec::new();
    for spec in named.refspecs() {
        if spec.direction() == Direction::Fetch && spec.src_matches(&reference) {
            let name = spec.transform(&reference).map_err(local_error)?;
            let name = name.as_str().map_err(local_error)?.to_owned();
            // Tracking must never turn into an unchecked local branch write.
            if !name.starts_with("refs/remotes/") {
                continue;
            }
            let old = match repo.find_reference(&name) {
                Ok(r) if r.symbolic_target().map_err(local_error)?.is_none() => r.target(),
                Ok(_) => return Err("symbolic tracking reference cannot be updated".into()),
                Err(e) if e.code() == ErrorCode::NotFound => None,
                Err(e) => return Err(local_error(e).into()),
            };
            if !tracking.iter().any(|(existing, _)| existing == &name) {
                tracking.push((name, old));
            }
        }
    }
    // An immutable source avoids accidentally sending a newer HEAD if another
    // application commits during upload. No leading '+' means no forced update.
    let refspec = format!("{oid}:{reference}");
    let mut options = PushOptions::new();
    options
        .remote_callbacks(callbacks)
        .follow_redirects(RemoteRedirect::None);
    // Bind both URL fields to the already-validated destination. In libgit2
    // 1.9.7 local transport, upload opens remote->url even when pushurl differs.
    // An anonymous handle avoids writing the fetch destination or user config.
    let mut remote = repo.remote_anonymous(&plan.endpoint).map_err(local_error)?;
    if remote.url().map_err(local_error)? != plan.endpoint {
        return Err("Git push endpoint changed by URL rewriting; update the remote configuration before pushing".into());
    }
    let outcome = remote.push(&[refspec], Some(&mut options));
    if rejected.get() {
        return Err("Git push rejected by server; remote branch was not accepted".into());
    }
    outcome.map_err(|error| auth.error("push", error))?;
    if !acknowledged.get() {
        return Err(
            "Git push did not acknowledge the target branch; verify remote before retrying".into(),
        );
    }
    for (name, old) in tracking {
        let updated = match old {
            Some(old) => repo.reference_matching(&name, oid, true, old, "DeepAgent SDK push"),
            None => repo.reference(&name, oid, false, "DeepAgent SDK push"),
        };
        updated.map_err(|_| NetworkError::Failed("Git push accepted, but local tracking reference changed or could not be updated; refresh before retrying".into()))?;
    }
    Ok(PushResult {
        commit: request.commit.clone(),
    })
}
