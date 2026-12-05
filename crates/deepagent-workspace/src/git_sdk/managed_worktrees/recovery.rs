use super::*;

/// OS-backed liveness, released on process exit; the Git lock survives for review.
#[derive(Debug)]
pub struct ExecutionLease {
    _file: fs::File,
}

fn lease(child: &Repository) -> Result<ExecutionLease, Error> {
    let path = child.path().join("deepagent-execution.lock");
    no_links(&path)?;
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(io)?;
    fs2::FileExt::try_lock_exclusive(&file)
        .map_err(|_| Error::from_str("worktree still has a live executor"))?;
    Ok(ExecutionLease { _file: file })
}

impl ManagedWorktrees {
    pub fn begin_execution(&self, name: &str, expected: &Path) -> Result<ExecutionLease, Error> {
        let (repository, operation) = self.operation()?;
        let _lock = operation.lock(&repository.repo)?;
        let (child, _, worktree) = self.open(&repository.repo, name, Some(expected))?;
        let lease = lease(&child)?;
        unlocked(&worktree)?;
        worktree.lock(Some(RUN_LOCK))?;
        Ok(lease)
    }

    /// Explicit recovery is possible only after all new executors have released
    /// their kernel locks. Pre-lease legacy executions require a stopped host.
    pub fn recover_execution(&self, name: &str, expected: &Path) -> Result<(), Error> {
        let (repository, operation) = self.operation()?;
        let _lock = operation.lock(&repository.repo)?;
        let (child, _, worktree) = self.open(&repository.repo, name, Some(expected))?;
        if !child.path().join("deepagent-execution.lock").is_file() {
            return Err(Error::from_str(
                "legacy execution has no liveness lease; stop its host before migration",
            ));
        }
        let _lease = lease(&child)?;
        match worktree.is_locked()? {
            WorktreeLockStatus::Locked(Some(reason)) if reason == RUN_LOCK => worktree.unlock(),
            // A host can exit after releasing the Git lock but before saving
            // its terminal stage. Ownership and dead OS lease were checked.
            WorktreeLockStatus::Unlocked => Ok(()),
            _ => Err(Error::from_str(
                "worktree has no recoverable DeepAgent execution lock",
            )),
        }
    }

    /// Adopt one explicitly selected pre-SDK detached worktree. This only writes
    /// ownership metadata, retaining its HEAD, index, branches and user files.
    pub fn adopt_legacy(
        &self,
        name: &str,
        expected: &Path,
        expected_head: &str,
    ) -> Result<(), Error> {
        let path = self.path(name)?;
        let (repository, operation) = self.operation()?;
        let repo = &repository.repo;
        let _lock = operation.lock(repo)?;
        let worktree = repo.find_worktree(name)?;
        worktree.validate()?;
        unlocked(&worktree)?;
        let canonical = path.canonicalize().map_err(io)?;
        if canonical != expected.canonicalize().map_err(io)?
            || canonical != worktree.path().canonicalize().map_err(io)?
        {
            return Err(Error::from_str("legacy worktree path mismatch"));
        }
        let child = Repository::open(&path)?;
        let metadata = repo.commondir().join("worktrees").join(name);
        no_links(&metadata)?;
        if child.path().canonicalize().map_err(io)? != metadata.canonicalize().map_err(io)?
            || child.commondir().canonicalize().map_err(io)?
                != repo.commondir().canonicalize().map_err(io)?
            || !child.head_detached()?
            || child.head()?.target() != Some(Oid::from_str(expected_head)?)
            || child.state() != git2::RepositoryState::Clean
            || child.path().join("index.lock").exists()
        {
            return Err(Error::from_str(
                "legacy worktree identity, HEAD or operation changed",
            ));
        }
        let _lease = lease(&child)?;
        let marker = Ownership {
            version: 1,
            path: canonical,
            common: repo.commondir().canonicalize().map_err(io)?,
            initial: expected_head.into(),
            branch: None,
            owner: None,
        };
        let marker_path = child.path().join(MARKER);
        no_links(&marker_path)?;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(marker_path)
            .map_err(io)?;
        file.write_all(&serde_json::to_vec(&marker).map_err(|e| Error::from_str(&e.to_string()))?)
            .map_err(io)?;
        file.sync_all().map_err(io)
    }
}
