//! Controlled local mutations. No shell, hooks, signer or credential subprocess.
use super::{render_diff, validate_path, GitRepository};
use git2::{build::CheckoutBuilder, Error, ErrorCode, Index, IndexAddOption, Repository};
use std::{fs, path::Path};

mod hunks;

#[derive(Debug, Clone)]
pub enum WriteRequest {
    Stage {
        paths: Option<Vec<String>>,
    },
    Unstage {
        paths: Vec<String>,
    },
    Commit {
        message: String,
        paths: Option<Vec<String>>,
    },
    Switch {
        branch: String,
        start: Option<String>,
        create: bool,
    },
    ApplyHunk {
        path: String,
        patch: String,
        reverse: bool,
    },
    EnterWorktree {
        name: String,
        owner: Option<String>,
    },
    InspectWorktree {
        active: super::SessionWorktree,
    },
    RemoveWorktree {
        active: super::SessionWorktree,
        discard: bool,
    },
}

pub fn ensure_repository(path: &Path) -> Result<(), Error> {
    if !path.is_dir() {
        return Err(Error::from_str("project directory does not exist"));
    }
    // Discovery preserves ancestor repositories and linked worktrees. A broken
    // .git marker must never be overwritten by initialization.
    match Repository::discover(path) {
        Ok(_) => return Ok(()),
        Err(e) if e.code() == ErrorCode::NotFound => {}
        Err(e) => return Err(e),
    }
    for ancestor in path.ancestors() {
        if fs::symlink_metadata(ancestor.join(".git")).is_ok() {
            return Err(Error::from_str(
                "existing Git metadata cannot be opened; initialization refused",
            ));
        }
    }
    let _mutation = crate::GitContextMutation::new(path);
    Repository::init_opts(
        path,
        git2::RepositoryInitOptions::new().external_template(false),
    )?;
    tracing::info!("initialized project Git repository with native SDK");
    Ok(())
}

impl WriteRequest {
    /// Compatibility only for an executor that owns a remote/confined view.
    pub fn command(&self) -> Result<String, Error> {
        fn quoted(value: &str) -> Result<String, Error> {
            if value.contains(['"', '\'', '`', '$', '%', '!', '\n', '\r', '\0']) {
                return Err(Error::from_str(
                    "value cannot be safely represented by the command executor",
                ));
            }
            Ok(format!("\"{value}\""))
        }
        match self {
            Self::Stage { paths: None } => Ok("git add -A".into()),
            Self::Stage { paths: Some(paths) } | Self::Unstage { paths } => {
                validate_paths(paths)?;
                let prefix = if matches!(self, Self::Stage { .. }) {
                    "git --literal-pathspecs add --"
                } else {
                    "git --literal-pathspecs restore --staged --"
                };
                Ok(format!(
                    "{prefix} {}",
                    paths
                        .iter()
                        .map(|p| quoted(p))
                        .collect::<Result<Vec<_>, _>>()?
                        .join(" ")
                ))
            }
            Self::Commit {
                message,
                paths: None,
            } => Ok(format!("git commit -m {}", quoted(message)?)),
            _ => Err(Error::from_str(
                "this native Git operation has no command compatibility route",
            )),
        }
    }

    pub fn display_command(&self) -> String {
        match self {
            Self::Stage { .. } => "git add".into(),
            Self::Unstage { .. } => "git restore --staged".into(),
            Self::Commit { message, .. } => format!("git commit -m {message:?}"),
            Self::Switch { create, branch, .. } => {
                format!("git switch {}{branch}", if *create { "-c " } else { "" })
            }
            Self::ApplyHunk { reverse, .. } => format!(
                "git apply --cached{}",
                if *reverse { " --reverse" } else { "" }
            ),
            Self::EnterWorktree { name, .. } => format!("git worktree add {name}"),
            Self::InspectWorktree { active } => format!("git worktree inspect {}", active.name),
            Self::RemoveWorktree { active, .. } => format!("git worktree remove {}", active.name),
        }
    }

    pub fn execute(&self, path: &Path) -> Result<String, Error> {
        self.execute_with_identity(path, None)
    }

    /// Application default identity affects commit signatures only. It never
    /// rewrites a user's repository/global config or overrides local identity.
    pub fn execute_with_identity(
        &self,
        path: &Path,
        identity: Option<(&str, &str)>,
    ) -> Result<String, Error> {
        if matches!(
            self,
            Self::EnterWorktree { .. } | Self::RemoveWorktree { .. } | Self::InspectWorktree { .. }
        ) {
            let path = path.canonicalize().map_err(io_error)?;
            let manager = super::ManagedWorktrees::new(&path, path.join(".deepagent/worktrees"));
            return match self {
                Self::EnterWorktree { name, owner } => {
                    serde_json::to_string(&manager.enter_owned_session(name, owner.as_deref())?)
                }
                Self::InspectWorktree { active } => {
                    serde_json::to_string(&manager.inspect_session(active)?)
                }
                Self::RemoveWorktree { active, discard } => {
                    serde_json::to_string(&manager.remove_session(active, *discard)?)
                }
                _ => unreachable!(),
            }
            .map_err(|e| Error::from_str(&e.to_string()));
        }
        let repository = GitRepository::discover(path)?
            .ok_or_else(|| Error::from_str("not a Git repository"))?;
        let repo = &repository.repo;
        let _lock = WriteLock::acquire(repo)?;
        let _mutation = crate::GitContextMutation::new(&repository.root());
        if repo.state() != git2::RepositoryState::Clean
            && matches!(
                self,
                Self::Commit { .. } | Self::Switch { .. } | Self::ApplyHunk { .. }
            )
        {
            return Err(Error::from_str(
                "finish or abort the active Git operation before native writes",
            ));
        }
        match self {
            Self::Stage { paths } => {
                ensure_hooks_supported(repo, &["post-index-change"])?;
                ensure_no_external_filters(repo)?;
                let mut index = repo.index()?;
                update_paths(repo, &mut index, paths.as_deref())?;
                index.write()?;
                Ok("Changes staged".into())
            }
            Self::Unstage { paths } => {
                ensure_hooks_supported(repo, &["post-index-change"])?;
                validate_paths(paths)?;
                let mut index = repo.index()?;
                let head = head_commit(repo)?;
                let tree = head.as_ref().map(|c| c.tree()).transpose()?;
                for path in expanded_paths(repo, &index, paths)? {
                    match tree
                        .as_ref()
                        .and_then(|t| t.get_path(Path::new(&path)).ok())
                    {
                        Some(_) => {
                            // Read the HEAD entry from a separate index, retaining modes.
                            let mut baseline = Index::new()?;
                            baseline.read_tree(tree.as_ref().expect("tree exists"))?;
                            let entry = baseline
                                .get_path(Path::new(&path), 0)
                                .ok_or_else(|| Error::from_str("missing HEAD index entry"))?;
                            index.add(&entry)?;
                        }
                        None => {
                            index.remove_path(Path::new(&path))?;
                        }
                    }
                }
                index.write()?;
                Ok("Changes unstaged".into())
            }
            Self::Commit { message, paths } => commit(repo, message, paths.as_deref(), identity),
            Self::Switch {
                branch,
                start,
                create,
            } => switch(repo, branch, start.as_deref(), *create),
            Self::ApplyHunk {
                path,
                patch,
                reverse,
            } => hunks::apply(&repository, path, patch, *reverse),
            Self::EnterWorktree { .. }
            | Self::RemoveWorktree { .. }
            | Self::InspectWorktree { .. } => unreachable!(),
        }
    }
}

pub(super) struct WriteLock {
    _file: fs::File,
}
impl WriteLock {
    pub(super) fn acquire(repo: &Repository) -> Result<Self, Error> {
        Self::acquire_wait(repo, std::time::Duration::ZERO)
    }

    pub(super) fn acquire_wait(
        repo: &Repository,
        timeout: std::time::Duration,
    ) -> Result<Self, Error> {
        if repo.path().join("deepagent-checkout.json").exists() {
            return Err(Error::from_str(
                "native checkout recovery required before writing",
            ));
        }
        Self::acquire_recovery(repo, timeout)
    }

    pub(super) fn acquire_recovery(
        repo: &Repository,
        timeout: std::time::Duration,
    ) -> Result<Self, Error> {
        if repo.path().join("index.lock").exists() {
            return Err(Error::from_str("Git index is locked by another operation"));
        }
        let path = repo.commondir().join("deepagent-write.lock");
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|e| Error::from_str(&format!("native Git writer busy or unavailable: {e}")))?;
        let started = std::time::Instant::now();
        loop {
            match fs2::FileExt::try_lock_exclusive(&file) {
                Ok(()) => break,
                Err(error)
                    if error.raw_os_error() == fs2::lock_contended_error().raw_os_error()
                        && started.elapsed() < timeout =>
                {
                    std::thread::sleep(
                        std::time::Duration::from_millis(20)
                            .min(timeout.saturating_sub(started.elapsed())),
                    );
                }
                Err(error) => {
                    return Err(Error::from_str(&format!(
                        "native Git writer busy or unavailable: {error}"
                    )))
                }
            }
        }
        if repo.path().join("index.lock").exists() {
            return Err(Error::from_str("Git index is locked by another operation"));
        }
        // Keep one stable file: deleting it could let another process lock a
        // different inode. Closing this handle releases the OS lock, including
        // when the process exits unexpectedly.
        Ok(Self { _file: file })
    }
}

fn head_commit(repo: &Repository) -> Result<Option<git2::Commit<'_>>, Error> {
    match repo.head() {
        Ok(head) => Ok(Some(head.peel_to_commit()?)),
        Err(e) if e.code() == ErrorCode::UnbornBranch => Ok(None),
        Err(e) => Err(e),
    }
}

fn validate_paths(paths: &[String]) -> Result<(), Error> {
    if paths.is_empty() {
        return Err(Error::from_str("no files selected"));
    }
    for path in paths {
        validate_path(path)?;
        if Path::new(path)
            .components()
            .any(|c| c.as_os_str().eq_ignore_ascii_case(".git"))
        {
            return Err(Error::from_str("Git metadata is not a worktree path"));
        }
    }
    Ok(())
}

fn expanded_paths(
    repo: &Repository,
    index: &Index,
    paths: &[String],
) -> Result<Vec<String>, Error> {
    validate_paths(paths)?;
    let mut expanded = std::collections::BTreeSet::new();
    for path in paths {
        let prefix = format!("{}/", path.trim_end_matches('/'));
        let disk = repo.workdir().unwrap().join(path);
        // A parent symlink could read outside the repository. A final symlink
        // itself is staged by Git as a link, not followed.
        if let Some(parent) = disk.parent() {
            if parent.exists()
                && !parent
                    .canonicalize()
                    .map_err(io_error)?
                    .starts_with(repo.workdir().unwrap().canonicalize().map_err(io_error)?)
            {
                return Err(Error::from_str(
                    "selected path traverses outside repository",
                ));
            }
        }
        if disk.is_dir() {
            return Err(Error::from_str(
                "select individual files for native Git writes",
            ));
        }
        expanded.insert(path.clone());
        for entry in index.iter() {
            let name =
                std::str::from_utf8(&entry.path).map_err(|e| Error::from_str(&e.to_string()))?;
            if name.starts_with(&prefix) {
                expanded.insert(name.into());
            }
        }
    }
    Ok(expanded.into_iter().collect())
}

fn update_paths(
    repo: &Repository,
    index: &mut Index,
    paths: Option<&[String]>,
) -> Result<(), Error> {
    if let Some(paths) = paths {
        for path in expanded_paths(repo, index, paths)? {
            if fs::symlink_metadata(repo.workdir().unwrap().join(&path)).is_ok() {
                if repo.is_path_ignored(Path::new(&path))?
                    && index.get_path(Path::new(&path), 0).is_none()
                {
                    return Err(Error::from_str("selected file is ignored by Git"));
                }
                index.add_path(Path::new(&path))?;
            } else {
                index.remove_path(Path::new(&path))?;
            }
        }
    } else {
        index.add_all(["*"], IndexAddOption::DEFAULT, None)?;
        index.update_all(["*"], None)?;
    }
    Ok(())
}

fn io_error(e: std::io::Error) -> Error {
    Error::from_str(&e.to_string())
}

pub(super) fn ensure_no_external_filters(repo: &Repository) -> Result<(), Error> {
    let mut options = git2::StatusOptions::new();
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .update_index(false);
    for entry in repo.statuses(Some(&mut options))?.iter() {
        let value = repo.get_attr(
            Path::new(entry.path()?),
            "filter",
            git2::AttrCheckFlags::FILE_THEN_INDEX,
        )?;
        if matches!(
            git2::AttrValue::from_string(value),
            git2::AttrValue::String(_) | git2::AttrValue::True
        ) {
            return Err(Error::from_str(
                "native Git writes do not support active external filters/LFS yet",
            ));
        }
    }
    Ok(())
}

pub(super) fn ensure_commit_policy(repo: &Repository) -> Result<(), Error> {
    ensure_no_external_filters(repo)?;
    let config = repo.config()?;
    match config.get_bool("commit.gpgsign") {
        Ok(true) => {
            return Err(Error::from_str(
                "commit signing is required but native signing is not configured",
            ))
        }
        Ok(false) => {}
        Err(e) if e.code() == ErrorCode::NotFound => {}
        Err(e) => return Err(e),
    }
    ensure_hooks_supported(
        repo,
        &[
            "pre-commit",
            "prepare-commit-msg",
            "commit-msg",
            "post-commit",
            "reference-transaction",
        ],
    )
}

pub(super) fn ensure_hooks_supported(repo: &Repository, names: &[&str]) -> Result<(), Error> {
    let config = repo.config()?;
    let hooks = match config.get_path("core.hooksPath") {
        Ok(path) => {
            if path.is_absolute() {
                path
            } else {
                repo.workdir().unwrap().join(path)
            }
        }
        Err(e) if e.code() == ErrorCode::NotFound => repo.commondir().join("hooks"),
        Err(e) => return Err(e),
    };
    for name in names {
        if hooks.join(name).exists() {
            return Err(Error::from_str("repository commit hooks require an explicit native hook policy; refusing to skip hooks"));
        }
    }
    Ok(())
}

fn commit(
    repo: &Repository,
    message: &str,
    paths: Option<&[String]>,
    identity: Option<(&str, &str)>,
) -> Result<String, Error> {
    if message.trim().is_empty() || message.contains('\0') {
        return Err(Error::from_str(
            "commit message must not be empty or contain NUL",
        ));
    }
    ensure_commit_policy(repo)?;
    let local = repo.config()?.open_level(git2::ConfigLevel::Local)?;
    let default = identity.filter(|(name, email)| !name.is_empty() && !email.is_empty());
    let default = default
        .map(|(name, email)| -> Result<git2::Signature<'static>, Error> {
            let name = local.get_string("user.name").or_else(|e| {
                if e.code() == ErrorCode::NotFound {
                    Ok(name.into())
                } else {
                    Err(e)
                }
            })?;
            let email = local.get_string("user.email").or_else(|e| {
                if e.code() == ErrorCode::NotFound {
                    Ok(email.into())
                } else {
                    Err(e)
                }
            })?;
            git2::Signature::now(&name, &email)
        })
        .transpose()?;
    let author = default
        .clone()
        .map(Ok)
        .unwrap_or_else(|| repo.author_from_env())
        .map_err(|e| {
            Error::from_str(&format!("configure Git author and committer identity: {e}"))
        })?;
    let committer = default
        .map(Ok)
        .unwrap_or_else(|| repo.committer_from_env())?;
    let parent = head_commit(repo)?;
    let mut original = repo.index()?;
    if original.has_conflicts() {
        return Err(Error::from_str("resolve index conflicts before committing"));
    }
    let original_tree = original.write_tree_to(repo)?;
    let mut index = if paths.is_some() {
        let mut temporary = Index::new()?;
        if let Some(parent) = &parent {
            temporary.read_tree(&parent.tree()?)?;
        }
        repo.set_index(&mut temporary)?;
        update_paths(repo, &mut temporary, paths)?;
        temporary
    } else {
        repo.index()?
    };
    let tree = repo.find_tree(index.write_tree_to(repo)?)?;
    if parent.is_none() && tree.is_empty() {
        return Err(Error::from_str("nothing staged to commit"));
    }
    if parent.as_ref().is_some_and(|p| p.tree_id() == tree.id()) {
        return Err(Error::from_str("nothing staged to commit"));
    }
    let previous = parent.as_ref().map(|p| p.tree()).transpose()?;
    ensure_safe_tree_change(repo, previous.as_ref(), &tree)?;
    let oid = repo.commit(
        Some("HEAD"),
        &author,
        &committer,
        message,
        &tree,
        &parent.iter().collect::<Vec<_>>(),
    )?;
    if let Some(paths) = paths {
        // Update only committed entries in the real index, preserving unrelated
        // staged changes. Reopen to avoid the temporary repository index.
        let disk = Repository::open(repo.path())?;
        let mut actual = disk.index()?;
        if actual.write_tree_to(&disk)? != original_tree {
            return Err(Error::from_str(&format!(
                "commit {oid} created, but concurrent index change prevented index reconciliation"
            )));
        }
        for path in expanded_paths(repo, &original, paths)? {
            if let Some(entry) = index.get_path(Path::new(&path), 0) {
                actual.add(&entry)?;
            } else {
                actual.remove_path(Path::new(&path))?;
            }
        }
        actual.write().map_err(|e| {
            Error::from_str(&format!("commit {oid} created; index update failed: {e}"))
        })?;
    }
    tracing::info!(commit = %oid, "created native Git commit");
    Ok(oid.to_string())
}

fn switch(
    repo: &Repository,
    branch: &str,
    start: Option<&str>,
    create: bool,
) -> Result<String, Error> {
    ensure_hooks_supported(
        repo,
        &[
            "post-checkout",
            "post-index-change",
            "reference-transaction",
        ],
    )?;
    ensure_no_external_filters(repo)?;
    let branch = branch.trim();
    let mut tracking = None;
    let mut create = create;
    let mut start = start.map(str::to_owned);
    let mut name = branch.trim_start_matches("refs/heads/").to_owned();
    if !create
        && (branch.starts_with("refs/remotes/")
            || repo.find_branch(branch, git2::BranchType::Remote).is_ok())
    {
        let remote = branch.trim_start_matches("refs/remotes/");
        name = remote
            .split_once('/')
            .map(|(_, name)| name)
            .ok_or_else(|| Error::from_str("invalid remote branch"))?
            .to_owned();
        if repo.find_branch(&name, git2::BranchType::Local).is_err() {
            create = true;
            start = Some(format!("refs/remotes/{remote}"));
            tracking = Some(remote.to_owned());
        }
    }
    let name = name.as_str();
    if !git2::Branch::name_is_valid(name)? {
        return Err(Error::from_str("invalid branch name"));
    }
    // Conservative until multi-step checkout recovery is implemented. Never
    // move HEAD before files are safely checked out.
    let mut status = git2::StatusOptions::new();
    status.include_untracked(true).recurse_untracked_dirs(true);
    if !repo.statuses(Some(&mut status))?.is_empty() {
        return Err(Error::from_str(
            "working tree must be clean before switching branches",
        ));
    }
    let mut created = None;
    let reference = if create {
        let target = repo
            .revparse_single(start.as_deref().unwrap_or("HEAD"))?
            .peel_to_commit()?;
        created = Some(repo.reference_matching(
            &format!("refs/heads/{name}"),
            target.id(),
            false,
            git2::Oid::ZERO_SHA1,
            "DeepAgent native branch creation",
        )?);
        format!("refs/heads/{name}")
    } else {
        format!("refs/heads/{name}")
    };
    let root = repo.workdir().unwrap().canonicalize().map_err(io_error)?;
    let repository = GitRepository {
        repo: Repository::open(repo.path())?,
    };
    if repository.worktrees()?.iter().any(|w| {
        w.branch.as_deref() == Some(&reference)
            && Path::new(&w.path).canonicalize().ok().as_ref() != Some(&root)
    }) {
        return Err(Error::from_str("branch is checked out in another worktree"));
    }
    let target = repo.revparse_single(&reference)?;
    if let Err(error) = repo.checkout_tree(&target, Some(CheckoutBuilder::new().safe())) {
        if let Some(mut branch) = created {
            let _ = branch.delete();
        }
        return Err(error);
    }
    repo.set_head(&reference)?;
    if let Some(upstream) = tracking {
        repo.find_branch(name, git2::BranchType::Local)?
            .set_upstream(Some(&upstream))?;
    }
    Ok(format!("Switched to branch {name}"))
}

pub(super) fn ensure_safe_tree_change(
    repo: &Repository,
    previous: Option<&git2::Tree<'_>>,
    tree: &git2::Tree<'_>,
) -> Result<(), Error> {
    let diff = repo.diff_tree_to_tree(previous, Some(tree), None)?;
    let patch = render_diff(&diff, 4 * 1024 * 1024)?;
    if patch.truncated {
        return Err(Error::from_str(
            "commit secret scan exceeds 4 MiB; narrow the staged changes",
        ));
    }
    if deepagent_security::SecretScanner::default()
        .scan(&patch.text)
        .iter()
        .any(|f| f.severity >= deepagent_security::Severity::High)
    {
        return Err(Error::from_str(
            "refusing to commit: potential secrets detected in staged changes",
        ));
    }
    Ok(())
}
