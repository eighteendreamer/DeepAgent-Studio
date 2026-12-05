//! A bounded fetch followed by a separately supervised local fast-forward.
//! Checkout is never performed inside the killable network process.
use super::{fetch_plan, transport::local_error, FetchPlan, FetchRequest, NetworkError};
use crate::git_sdk::{
    writes::{ensure_hooks_supported, ensure_no_external_filters, WriteLock},
    GitRepository,
};
use git2::{build::CheckoutBuilder, ErrorCode, Oid, Repository, RepositoryState};
use std::path::{Path, PathBuf};

pub struct FastForwardPull {
    root: PathBuf,
    branch: String,
    previous: Oid,
    upstream: String,
    merge_ref: String,
    pub remote: String,
    pub endpoint: String,
    pub requires_cli: bool,
}

#[derive(Debug)]
pub struct PullResult {
    pub updated: bool,
    pub commit: String,
}

impl FastForwardPull {
    pub fn prepare(path: &Path) -> Result<Self, NetworkError> {
        let repository = GitRepository::discover(path)
            .map_err(local_error)?
            .ok_or("not a Git repository")?;
        let repo = &repository.repo;
        let _lock = WriteLock::acquire(repo).map_err(local_error)?;
        clean(&repository)?;
        let head = repo.head().map_err(local_error)?;
        let branch = head.name().map_err(local_error)?.to_owned();
        let previous = head.peel_to_commit().map_err(local_error)?.id();
        let (remote, upstream, merge_ref) = upstream(repo, &branch)?;
        let plan = fetch_plan(path, false)?;
        let target = only_target(&plan, &remote)?;
        Ok(Self {
            root: repository.root(),
            branch,
            previous,
            upstream,
            merge_ref,
            remote,
            endpoint: target.endpoint.clone(),
            requires_cli: plan.requires_cli,
        })
    }

    /// Revalidate the configured endpoint before handing credentials to fetch.
    pub fn fetch_request(&self) -> Result<FetchRequest, NetworkError> {
        let repository = self.repository()?;
        self.validate(&repository)?;
        Ok(FetchRequest::new(self.root.clone(), false))
    }

    pub fn apply(&self) -> Result<PullResult, NetworkError> {
        let _mutation = crate::GitContextMutation::new(&self.root);
        let repository = self.repository()?;
        let repo = &repository.repo;
        let _lock = WriteLock::acquire(repo).map_err(local_error)?;
        // Lock both HEAD and branch before modifying files. External Git
        // processes cannot switch branches or move either reference meanwhile.
        let mut transaction = repo.transaction().map_err(local_error)?;
        for name in ["HEAD", &self.branch, &self.upstream] {
            transaction.lock_ref(name).map_err(local_error)?;
        }
        self.validate(&repository)?;
        let target = repo
            .find_reference(&self.upstream)
            .map_err(local_error)?
            .peel_to_commit()
            .map_err(local_error)?;
        let oid = target.id();
        if oid == self.previous
            || repo
                .graph_descendant_of(self.previous, oid)
                .map_err(local_error)?
        {
            return Ok(PullResult {
                updated: false,
                commit: self.previous.to_string(),
            });
        }
        if !repo
            .graph_descendant_of(oid, self.previous)
            .map_err(local_error)?
        {
            return Err(
                "Git pull requires a fast-forward; local and remote histories have diverged".into(),
            );
        }
        let tree = target.tree().map_err(local_error)?;
        checkout_attributes(repo, &tree)?;
        // Dry-run catches tracked, untracked and ignored collisions before
        // checkout writes anything. The real checkout repeats safe checks.
        repo.checkout_tree(
            tree.as_object(),
            Some(CheckoutBuilder::new().dry_run().overwrite_ignored(false)),
        )
        .map_err(|e| {
            NetworkError::Failed(format!(
                "Git pull checkout preflight failed ({:?}/{:?}); local files were preserved",
                e.class(),
                e.code()
            ))
        })?;
        // Prepare the only ref update before checkout, so identity/config
        // errors cannot happen after files have been written.
        transaction
            .set_target(&self.branch, oid, None, "DeepAgent SDK pull --ff-only")
            .map_err(local_error)?;
        repo.checkout_tree(tree.as_object(), Some(CheckoutBuilder::new().safe().overwrite_ignored(false)))
            .map_err(|e| NetworkError::Failed(format!("Git pull checkout failed ({:?}/{:?}); HEAD was not advanced, inspect the working tree before retrying", e.class(), e.code())))?;
        transaction.commit().map_err(|e| NetworkError::Failed(format!("Git pull checked out {oid}, but branch update failed ({:?}/{:?}); inspect repository state before retrying", e.class(), e.code())))?;
        Ok(PullResult {
            updated: true,
            commit: oid.to_string(),
        })
    }

    fn repository(&self) -> Result<GitRepository, NetworkError> {
        GitRepository::discover(&self.root)
            .map_err(local_error)?
            .ok_or_else(|| "Git repository disappeared".into())
    }

    fn validate(&self, repository: &GitRepository) -> Result<(), NetworkError> {
        clean(repository)?;
        let repo = &repository.repo;
        let head = repo.head().map_err(local_error)?;
        if head.name().map_err(local_error)? != self.branch || head.target() != Some(self.previous)
        {
            return Err("Git branch changed during pull; refresh before updating".into());
        }
        let current = upstream(repo, &self.branch)?;
        if current
            != (
                self.remote.clone(),
                self.upstream.clone(),
                self.merge_ref.clone(),
            )
        {
            return Err("Git upstream changed during pull; refresh before updating".into());
        }
        let plan = fetch_plan(&self.root, false)?;
        if only_target(&plan, &self.remote)?.endpoint != self.endpoint {
            return Err(
                "Git remote endpoint changed during pull; authentication and update refused".into(),
            );
        }
        Ok(())
    }
}

fn checkout_attributes(repo: &Repository, tree: &git2::Tree<'_>) -> Result<(), NetworkError> {
    // Resolve target .gitattributes through libgit2's own attribute parser.
    // A detached in-memory index never changes the actual staging area.
    let inspection = Repository::open(repo.path()).map_err(local_error)?;
    let mut index = git2::Index::new().map_err(local_error)?;
    index.read_tree(tree).map_err(local_error)?;
    inspection.set_index(&mut index).map_err(local_error)?;
    for (position, entry) in index.iter().enumerate() {
        if position >= 100_000 {
            return Err("Git pull attribute inspection exceeds 100000 files".into());
        }
        let path = std::str::from_utf8(&entry.path)
            .map_err(|_| "non-UTF-8 checkout path is not supported")?;
        if entry.mode == 0o160000 {
            return Err("native pull does not support submodule checkout".into());
        }
        for name in ["filter", "working-tree-encoding"] {
            let value = inspection
                .get_attr(Path::new(path), name, git2::AttrCheckFlags::INDEX_ONLY)
                .map_err(local_error)?;
            if matches!(
                git2::AttrValue::from_string(value),
                git2::AttrValue::String(_) | git2::AttrValue::True
            ) {
                return Err("native pull cannot apply external filters/LFS or working-tree encoding; files were preserved".into());
            }
            let value = repo
                .get_attr(Path::new(path), name, git2::AttrCheckFlags::FILE_THEN_INDEX)
                .map_err(local_error)?;
            if matches!(
                git2::AttrValue::from_string(value),
                git2::AttrValue::String(_) | git2::AttrValue::True
            ) {
                return Err("native pull cannot apply external filters/LFS or working-tree encoding; files were preserved".into());
            }
        }
    }
    Ok(())
}

fn clean(repository: &GitRepository) -> Result<(), NetworkError> {
    let repo = &repository.repo;
    if repo.head_detached().map_err(local_error)? || repo.state() != RepositoryState::Clean {
        return Err(
            "Git pull requires an attached branch without an active merge or rebase".into(),
        );
    }
    if !repository.status().map_err(local_error)?.is_empty()
        || repo.index().map_err(local_error)?.has_conflicts()
    {
        return Err("commit or stash local changes before updating".into());
    }
    let config = repo.config().map_err(local_error)?;
    for name in ["core.sparseCheckout", "core.splitIndex"] {
        match config.get_bool(name) {
            Ok(true) => {
                return Err("native pull does not support sparse checkout or split index".into())
            }
            Ok(false) => {}
            Err(e) if e.code() == ErrorCode::NotFound => {}
            Err(e) => return Err(local_error(e).into()),
        }
    }
    ensure_no_external_filters(repo).map_err(local_error)?;
    ensure_hooks_supported(
        repo,
        &[
            "post-merge",
            "post-checkout",
            "post-index-change",
            "reference-transaction",
        ],
    )
    .map_err(local_error)?;
    Ok(())
}

fn upstream(repo: &Repository, branch: &str) -> Result<(String, String, String), NetworkError> {
    let remote = repo
        .branch_upstream_remote(branch)
        .map_err(local_error)?
        .as_str()
        .map_err(local_error)?
        .to_owned();
    if remote == "." {
        return Err("pull from a local branch is not supported by this view".into());
    }
    let upstream = repo
        .branch_upstream_name(branch)
        .map_err(local_error)?
        .as_str()
        .map_err(local_error)?
        .to_owned();
    if !upstream.starts_with("refs/remotes/") {
        return Err("pull requires a remote tracking upstream".into());
    }
    let merge_ref = repo
        .branch_upstream_merge(branch)
        .map_err(local_error)?
        .as_str()
        .map_err(local_error)?
        .to_owned();
    let config = repo.config().map_err(local_error)?;
    let mut entries = config
        .multivar(
            &format!("branch.{}.merge", branch.trim_start_matches("refs/heads/")),
            None,
        )
        .map_err(local_error)?;
    let mut count = 0;
    while let Some(entry) = entries.next() {
        entry.map_err(local_error)?;
        count += 1;
    }
    if count != 1 {
        return Err("pull requires exactly one configured upstream branch".into());
    }
    Ok((remote, upstream, merge_ref))
}

fn only_target<'a>(
    plan: &'a FetchPlan,
    name: &str,
) -> Result<&'a super::FetchTarget, NetworkError> {
    plan.targets
        .first()
        .filter(|target| plan.targets.len() == 1 && target.name == name)
        .ok_or_else(|| "pull remote does not match the configured upstream".into())
}
