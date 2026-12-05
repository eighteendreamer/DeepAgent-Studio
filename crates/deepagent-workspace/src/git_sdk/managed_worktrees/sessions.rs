use super::*;
pub const MAX_SESSION_LISTED_FILES: usize = 20;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionWorktree {
    pub name: String,
    pub path: String,
    pub branch: String,
    pub base_commit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SessionRemoval {
    pub removed: bool,
    pub uncommitted_files: Vec<String>,
    pub uncommitted_count: usize,
    pub unmerged_commits: usize,
    pub warning: Option<String>,
}

pub fn validate_session_name(name: &str) -> Result<(), Error> {
    if name.is_empty()
        || name.len() > 64
        || name.starts_with('.')
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(Error::from_str("worktree name must be 1-64 ASCII letters, digits, dots, underscores or dashes, and must not start with a dot"));
    }
    if !git2::Branch::name_is_valid(&format!("wt/{name}"))? {
        return Err(Error::from_str("invalid worktree branch name"));
    }
    Ok(())
}

impl ManagedWorktrees {
    pub fn enter_session(&self, name: &str) -> Result<SessionWorktree, Error> {
        self.enter_owned_session(name, None)
    }

    pub fn enter_owned_session(
        &self,
        name: &str,
        owner: Option<&str>,
    ) -> Result<SessionWorktree, Error> {
        validate_session_name(name)?;
        if owner.is_some_and(|owner| {
            owner.is_empty()
                || owner.len() > 128
                || !owner
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        }) {
            return Err(Error::from_str("invalid session operation ownership token"));
        }
        let branch = format!("wt/{name}");
        let path = self.checked_path(name)?;
        let (repository, operation) = self.operation()?;
        let repo = &repository.repo;
        let _lock = operation.lock(repo)?;
        let _mutation = crate::GitContextMutation::all_workspaces();
        if owner.is_some() && repo.find_worktree(name).is_ok() {
            let (_, marker, worktree) = self.open_managed(repo, name, Some(&path))?;
            unlocked(&worktree)?;
            if marker.owner.as_deref() != owner || marker.branch.as_deref() != Some(branch.as_str())
            {
                return Err(Error::from_str(
                    "existing worktree belongs to another session operation",
                ));
            }
            return Ok(SessionWorktree {
                name: name.into(),
                path: path.to_string_lossy().into_owned(),
                branch,
                base_commit: marker.initial,
                owner: owner.map(str::to_owned),
            });
        }
        if path.exists()
            || repo.find_worktree(name).is_ok()
            || repo.find_reference(&format!("refs/heads/{branch}")).is_ok()
        {
            return Err(Error::from_str(
                "worktree path, metadata or branch already exists",
            ));
        }
        let base = repo.head()?.peel_to_commit()?.id();
        local_ignore(repo, &path)?;
        operation.check()?;
        let path = self.provision(
            repo,
            name,
            path,
            base,
            Some(SessionIdentity {
                branch: branch.clone(),
                owner: owner.map(str::to_owned),
            }),
            &operation,
        )?;
        Ok(SessionWorktree {
            name: name.into(),
            path: path.to_string_lossy().into_owned(),
            branch,
            base_commit: base.to_string(),
            owner: owner.map(str::to_owned),
        })
    }

    pub fn inspect_session(&self, active: &SessionWorktree) -> Result<SessionWorktree, Error> {
        let (repository, operation) = self.operation()?;
        let _lock = operation.lock(&repository.repo)?;
        let (_, marker, worktree) = self.open_managed(
            &repository.repo,
            &active.name,
            Some(Path::new(&active.path)),
        )?;
        validate_identity(active, &marker)?;
        unlocked(&worktree)?;
        Ok(active.clone())
    }

    pub fn remove_session(
        &self,
        active: &SessionWorktree,
        discard: bool,
    ) -> Result<SessionRemoval, Error> {
        validate_session_name(&active.name)?;
        let (repository, operation) = self.operation()?;
        let repo = &repository.repo;
        let _lock = operation.lock(repo)?;
        let _mutation = crate::GitContextMutation::all_workspaces();
        let planned = self.checked_path(&active.name)?;
        if active.owner.is_some()
            && !planned.exists()
            && repo
                .find_worktree(&active.name)
                .is_err_and(|e| e.code() == git2::ErrorCode::NotFound)
        {
            if Path::new(&active.path) != planned || active.branch != format!("wt/{}", active.name)
            {
                return Err(Error::from_str(
                    "removed worktree identity does not match its planned path",
                ));
            }
            return Ok(SessionRemoval {
                removed: true,
                uncommitted_files: Vec::new(),
                uncommitted_count: 0,
                unmerged_commits: 0,
                warning: match repo.find_reference(&format!("refs/heads/{}", active.branch)) {
                    Ok(_) => Some(format!(
                        "worktree already absent; branch {} retained",
                        active.branch
                    )),
                    Err(error) if error.code() == git2::ErrorCode::NotFound => None,
                    Err(error) => return Err(error),
                },
            });
        }
        let (child, marker, worktree) =
            self.open_managed(repo, &active.name, Some(Path::new(&active.path)))?;
        validate_identity(active, &marker)?;
        unlocked(&worktree)?;
        writes::ensure_hooks_supported(repo, &["reference-transaction"])?;
        let reference = format!("refs/heads/{}", active.branch);
        let canonical = Path::new(&active.path).canonicalize().map_err(io)?;
        for tree in repository.worktrees()? {
            if tree.branch.as_deref() == Some(reference.as_str())
                && Path::new(&tree.path).canonicalize().ok().as_ref() != Some(&canonical)
            {
                return Err(Error::from_str(
                    "worktree branch is checked out elsewhere; removal refused",
                ));
            }
        }
        let head = child.head()?.peel_to_commit()?.id();
        let mut outcome = inspect_removal(repo, &child, active, &marker, head, &operation)?;
        if !discard && (outcome.uncommitted_count > 0 || outcome.unmerged_commits > 0) {
            return Ok(outcome);
        }
        snapshots::check_tree(&child, &child.head()?.peel_to_tree()?, &operation)?;
        let path = self.checked_path(&active.name)?;
        check_directory(&path, &operation)?;
        // Hold the branch lock across prune, so deleting the owned branch cannot
        // race a new commit. The filesystem and ref are still separate steps.
        let mut transaction = repo.transaction()?;
        transaction.lock_ref(&reference)?;
        if repo.find_reference(&reference)?.target() != Some(head) {
            return Err(Error::from_str(
                "worktree branch changed during cleanup; retained",
            ));
        }
        transaction.remove(&reference)?;
        operation.check()?;
        drop(child);
        let mut prune = git2::WorktreePruneOptions::new();
        prune.valid(true).working_tree(true);
        worktree.prune(Some(&mut prune))?;
        outcome.removed = true;
        if let Err(error) = transaction.commit() {
            outcome.warning = Some(format!(
                "worktree removed; branch {} retained because reference cleanup failed: {error}",
                active.branch
            ));
        }
        tracing::info!(
            worktree = active.name,
            discard,
            "removed owned session worktree"
        );
        Ok(outcome)
    }
}

fn inspect_removal(
    repo: &Repository,
    child: &Repository,
    active: &SessionWorktree,
    marker: &Ownership,
    head: Oid,
    operation: &Operation,
) -> Result<SessionRemoval, Error> {
    // Never treat an unreadable index or failed history walk as zero changes.
    if child.index()?.has_conflicts() {
        return Err(Error::from_str(
            "worktree index has conflicts; retain until resolved",
        ));
    }
    let mut options = git2::StatusOptions::new();
    options
        .include_untracked(true)
        .include_ignored(true)
        .recurse_untracked_dirs(true)
        .recurse_ignored_dirs(true)
        .update_index(false);
    let statuses = child.statuses(Some(&mut options))?;
    let count = statuses.len();
    let listed = statuses
        .iter()
        .take(MAX_SESSION_LISTED_FILES)
        .map(|entry| entry.path().map(str::to_string))
        .collect::<Result<Vec<_>, Error>>()?;
    drop(statuses);
    let commits = unmerged_commits(
        repo,
        &active.branch,
        head,
        Oid::from_str(&marker.initial)?,
        operation,
    )?;
    let outcome = SessionRemoval {
        removed: false,
        uncommitted_files: listed,
        uncommitted_count: count,
        unmerged_commits: commits,
        warning: None,
    };
    Ok(outcome)
}

fn unmerged_commits(
    repo: &Repository,
    branch: &str,
    head: Oid,
    initial: Oid,
    operation: &Operation,
) -> Result<usize, Error> {
    let (ahead, _) = repo.graph_ahead_behind(head, initial)?;
    if ahead == 0 {
        return Ok(0);
    }
    for candidate in repo.branches(Some(git2::BranchType::Local))? {
        operation.check()?;
        let (candidate, _) = candidate?;
        if candidate.name()? == Some(branch) {
            continue;
        }
        let tip = candidate.get().peel_to_commit()?.id();
        if tip == head || repo.graph_descendant_of(tip, head)? {
            return Ok(0);
        }
    }
    Ok(ahead)
}

/// Persistent repository-local ignore rules avoid editing tracked .gitignore.
fn local_ignore(repo: &Repository, path: &Path) -> Result<(), Error> {
    use std::io::{Read, Seek, SeekFrom};
    let root = repo
        .workdir()
        .ok_or_else(|| Error::from_str("bare repository"))?
        .canonicalize()
        .map_err(io)?;
    let base = path
        .parent()
        .ok_or_else(|| Error::from_str("missing worktree base"))?;
    no_links(base)?;
    let mut ancestor = base;
    while !ancestor.exists() {
        ancestor = ancestor
            .parent()
            .ok_or_else(|| Error::from_str("worktree base has no existing ancestor"))?;
    }
    let suffix = base
        .strip_prefix(ancestor)
        .map_err(|e| Error::from_str(&e.to_string()))?;
    let base = ancestor.canonicalize().map_err(io)?.join(suffix);
    let relative = base
        .strip_prefix(&root)
        .map_err(|_| Error::from_str("session worktree base must be inside its repository"))?;
    if relative.as_os_str().is_empty() {
        return Err(Error::from_str(
            "session worktree base cannot be the repository root",
        ));
    }
    fs::create_dir_all(&base).map_err(io)?;
    no_links(&base)?;
    respect_explicit_unignore(&root, &base)?;
    if repo.is_path_ignored(relative)? {
        return Ok(());
    }
    let exclude = repo.commondir().join("info/exclude");
    no_links(&exclude)?;
    fs::create_dir_all(exclude.parent().unwrap()).map_err(io)?;
    let mut pattern = String::from("/");
    for ch in relative.to_string_lossy().replace('\\', "/").chars() {
        if matches!(ch, '\\' | '!' | '#' | '[' | ']' | '*' | '?' | ' ') {
            pattern.push('\\');
        }
        pattern.push(ch);
    }
    pattern.push_str("/\n");
    let mut file = fs::OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(&exclude)
        .map_err(io)?;
    if file.metadata().map_err(io)?.len() > 0 {
        file.seek(SeekFrom::End(-1)).map_err(io)?;
        let mut last = [0];
        file.read_exact(&mut last).map_err(io)?;
        if last != *b"\n" {
            file.write_all(b"\n").map_err(io)?;
        }
    }
    file.write_all(pattern.as_bytes()).map_err(io)?;
    file.sync_all().map_err(io)?;
    if !repo.is_path_ignored(relative)? {
        return Err(Error::from_str(
            "worktree directory is explicitly unignored; update its ignore rule before entering",
        ));
    }
    Ok(())
}

// libgit2 1.9.7 can optimize away a literal whitelist in .gitignore when the
// positive rule lives in info/exclude. Use the project's existing matcher to
// protect explicit user intent before adding our repository-local ignore.
fn respect_explicit_unignore(root: &Path, base: &Path) -> Result<(), Error> {
    let mut ancestors: Vec<_> = base
        .ancestors()
        .take_while(|path| path.starts_with(root))
        .collect();
    ancestors.reverse();
    for directory in ancestors {
        let path = directory.join(".gitignore");
        no_links(&path)?;
        match fs::metadata(&path) {
            Ok(metadata) if metadata.len() > 4 * 1024 * 1024 => {
                return Err(Error::from_str(
                    "ignore policy exceeds the 4 MiB verification budget",
                ))
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(io(e)),
        }
        let mut builder = ignore::gitignore::GitignoreBuilder::new(directory);
        if let Some(error) = builder.add(&path) {
            return Err(Error::from_str(&format!(
                "ignore policy cannot be read completely: {error}"
            )));
        }
        let rules = builder
            .build()
            .map_err(|e| Error::from_str(&e.to_string()))?;
        if rules.matched_path_or_any_parents(base, true).is_whitelist() {
            return Err(Error::from_str("worktree directory is explicitly unignored; update its ignore rule before entering"));
        }
    }
    Ok(())
}

fn validate_identity(active: &SessionWorktree, marker: &Ownership) -> Result<(), Error> {
    if marker.branch.as_deref() != Some(active.branch.as_str())
        || marker.initial != active.base_commit
        || marker.owner != active.owner
    {
        return Err(Error::from_str(
            "session worktree identity or initial revision changed",
        ));
    }
    Ok(())
}
