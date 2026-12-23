//! Native repository queries and controlled writes shared by tools and Desktop.
//! Handles are operation-local; Git subprocesses and repository scripts are not run.
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

mod checkout;
mod config;
pub use checkout::CheckoutRecovery;
mod history;
pub use config::{ConnectionConfig, RemoteConfig};
mod managed_worktrees;
pub mod network;
mod ranges;
mod requests;
mod types;
mod writes;
pub use managed_worktrees::{
    validate_session_name, ExecutionLease, FrozenIntegration, IntegrationCandidate,
    ManagedWorktrees, SessionRemoval, SessionWorktree, WorktreeBaseline, MAX_SESSION_LISTED_FILES,
};
pub use ranges::{Comparison, RangeCommit};
pub use requests::ReadRequest;
pub use types::{Branch, ChangedFile, Commit, DiffScope, DiffText, Head, Worktree};
pub use writes::{ensure_repository, WriteRequest};

use git2::{BranchType, Delta, Diff, DiffOptions, Error, Oid, Patch, Repository, Status};

const MAX_FILE_BYTES: i64 = 8 * 1024 * 1024;

pub fn library_version() -> (u32, u32, u32) {
    git2::Version::get().libgit2_version()
}

pub struct GitRepository {
    repo: Repository,
}

/// Cheap cache discriminator for external staging/commit operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeStamp {
    head: Option<Oid>,
    index: Option<(std::time::SystemTime, u64)>,
}

impl GitRepository {
    pub fn discover(path: &Path) -> Result<Option<Self>, Error> {
        // A missing/inaccessible path is an error, not a clean non-repository.
        std::fs::metadata(path).map_err(|e| Error::from_str(&format!("repository path: {e}")))?;
        match Repository::discover(path) {
            Ok(repo) if repo.workdir().is_some() => Ok(Some(Self { repo })),
            Ok(_) => Ok(None),
            Err(e) if e.code() == git2::ErrorCode::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn root(&self) -> PathBuf {
        self.repo
            .workdir()
            .expect("worktree checked at discovery")
            .to_path_buf()
    }
    pub fn common_dir(&self) -> PathBuf {
        self.repo.commondir().to_path_buf()
    }

    pub fn change_stamp(&self) -> Result<ChangeStamp, Error> {
        let head = match self.repo.head() {
            Ok(head) => head.target(),
            Err(e) if e.code() == git2::ErrorCode::UnbornBranch => None,
            Err(e) => return Err(e),
        };
        let index = match std::fs::metadata(self.repo.path().join("index")) {
            Ok(meta) => Some((
                meta.modified()
                    .map_err(|e| Error::from_str(&e.to_string()))?,
                meta.len(),
            )),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(Error::from_str(&format!("index metadata: {e}"))),
        };
        Ok(ChangeStamp { head, index })
    }

    pub fn origin_url(&self) -> Result<Option<String>, Error> {
        match self.repo.find_remote("origin") {
            Ok(remote) => Ok(Some(remote.url()?.to_owned())),
            Err(e) if e.code() == git2::ErrorCode::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn head(&self) -> Result<Head, Error> {
        let head = match self.repo.head() {
            Ok(head) => Some(head),
            Err(e) if e.code() == git2::ErrorCode::UnbornBranch => None,
            Err(e) => return Err(e),
        };
        let detached = self.repo.head_detached()?;
        let branch = if let Some(head) = &head {
            if detached {
                head.target()
                    .map(|oid| short_id(&self.repo, oid))
                    .transpose()?
            } else {
                Some(head.shorthand()?.to_owned())
            }
        } else {
            self.repo
                .find_reference("HEAD")?
                .symbolic_target()?
                .map(|name| name.trim_start_matches("refs/heads/").to_owned())
        };
        let (upstream, ahead, behind) = self.tracking(branch.as_deref(), detached)?;
        let dir = self.repo.path();
        Ok(Head {
            branch,
            detached,
            upstream,
            ahead,
            behind,
            merge: dir.join("MERGE_HEAD").is_file(),
            rebase: if dir.join("rebase-merge").exists() {
                Some("merge".into())
            } else if dir.join("rebase-apply").exists() {
                Some("apply".into())
            } else {
                None
            },
        })
    }

    fn tracking(
        &self,
        branch: Option<&str>,
        detached: bool,
    ) -> Result<(Option<String>, u32, u32), Error> {
        if detached {
            return Ok((None, 0, 0));
        }
        let Some(name) = branch else {
            return Ok((None, 0, 0));
        };
        let local = match self.repo.find_branch(name, BranchType::Local) {
            Ok(b) => b,
            Err(e) if e.code() == git2::ErrorCode::NotFound => return Ok((None, 0, 0)),
            Err(e) => return Err(e),
        };
        let upstream = match local.upstream() {
            Ok(b) => b,
            Err(e) if e.code() == git2::ErrorCode::NotFound => return Ok((None, 0, 0)),
            Err(e) => return Err(e),
        };
        let name = upstream.name()?.map(str::to_owned);
        let (ahead, behind) = self.repo.graph_ahead_behind(
            local.get().peel_to_commit()?.id(),
            upstream.get().peel_to_commit()?.id(),
        )?;
        Ok((name, count(ahead), count(behind)))
    }

    /// Lightweight status for model context; never materializes diff statistics.
    pub fn status(&self) -> Result<Vec<ChangedFile>, Error> {
        let mut opts = git2::StatusOptions::new();
        opts.include_untracked(true)
            .recurse_untracked_dirs(true)
            .renames_head_to_index(true)
            .sort_case_sensitively(true)
            .update_index(false)
            .include_unreadable(true);
        let statuses = self.repo.statuses(Some(&mut opts))?;
        let mut files = Vec::new();
        for entry in statuses.iter() {
            let flags = entry.status();
            let rename = entry
                .head_to_index()
                .filter(|d| d.status() == Delta::Renamed)
                .or_else(|| {
                    entry
                        .index_to_workdir()
                        .filter(|d| d.status() == Delta::Renamed)
                });
            let (path, old_path) = if let Some(delta) = rename {
                (
                    delta_path(delta.new_file().path())?,
                    Some(delta_path(delta.old_file().path())?),
                )
            } else {
                (entry.path()?.to_owned(), None)
            };
            let status = if flags.is_conflicted() {
                conflict_xy(&self.repo, &path)?
            } else if flags.is_wt_new() {
                "??".into()
            } else {
                format!("{}{}", index_flag(flags), work_flag(flags))
            };
            files.push(ChangedFile {
                path,
                old_path,
                status,
                line_stats: None,
            });
        }
        // Match porcelain ordering: tracked records first, then untracked.
        files.sort_by(|a, b| (a.status == "??", &a.path).cmp(&(b.status == "??", &b.path)));
        Ok(files)
    }

    pub fn changes(&self) -> Result<Vec<ChangedFile>, Error> {
        let mut files = self.status()?;
        if files.is_empty() {
            return Ok(files);
        }
        let mut combined = self.make_diff(DiffScope::Worktree, None, true)?;
        combined.find_similar(Some(git2::DiffFindOptions::new().renames(true)))?;
        let counts = diff_files(&combined)?
            .into_iter()
            .map(|f| (f.path, f.line_stats))
            .collect::<HashMap<_, _>>();
        for file in &mut files {
            if file.status != "??"
                && (file.status.contains('U')
                    || matches!(file.status.as_str(), "AA" | "DD")
                    || file.status.contains('!'))
            {
                continue;
            }
            file.line_stats = counts.get(&file.path).copied().flatten();
        }
        Ok(files)
    }

    pub fn branches(&self) -> Result<Vec<Branch>, Error> {
        let active = self
            .repo
            .head()
            .ok()
            .and_then(|h| h.name().ok().map(str::to_owned));
        let worktrees = self.worktrees()?;
        let mut out = Vec::new();
        for row in self.repo.branches(None)? {
            let (branch, kind) = row?;
            let full_name = branch.get().name()?.to_owned();
            if full_name.starts_with("refs/remotes/") && full_name.ends_with("/HEAD") {
                continue;
            }
            let name = branch
                .name()?
                .ok_or_else(|| Error::from_str("non-UTF8 branch name"))?
                .to_owned();
            let commit = branch.get().peel_to_commit()?;
            let remote = kind == BranchType::Remote;
            let (upstream, ahead, behind) = self.tracking(Some(&name), remote)?;
            out.push(Branch {
                current: active.as_deref() == Some(&full_name),
                worktree_path: worktrees
                    .iter()
                    .find(|w| w.branch.as_deref() == Some(&full_name))
                    .map(|w| w.path.clone()),
                name,
                full_name,
                remote,
                upstream,
                ahead,
                behind,
                commit: Some(short_id(&self.repo, commit.id())?),
                subject: commit.summary()?.map(str::to_owned),
            });
        }
        out.sort_by_key(|b| (!b.current, b.remote, b.name.to_lowercase()));
        Ok(out)
    }

    pub fn worktrees(&self) -> Result<Vec<Worktree>, Error> {
        let main = Repository::open(self.repo.commondir())?;
        let mut out = vec![worktree_row(&main)?];
        for name in main.worktrees()?.iter() {
            let name = name?.ok_or_else(|| Error::from_str("non-UTF8 worktree name"))?;
            let wt = main.find_worktree(name)?;
            let linked = Repository::open_from_worktree(&wt)?;
            out.push(worktree_row(&linked)?);
        }
        Ok(out)
    }

    pub fn diff(
        &self,
        scope: DiffScope,
        path: Option<&str>,
        limit: usize,
    ) -> Result<DiffText, Error> {
        let path = path.map(|p| p.replace('\\', "/"));
        let path = path.as_deref();
        if let Some(path) = path {
            validate_path(path)?;
        }
        // Untracked files are shown only by file-scoped Desktop queries.
        let mut diff = self.make_diff(scope, path, path.is_some())?;
        diff.find_similar(Some(git2::DiffFindOptions::new().renames(true)))?;
        render_diff(&diff, limit)
    }

    pub fn commit_diff(&self, revision: &str, path: &str, limit: usize) -> Result<DiffText, Error> {
        let normalized = path.replace('\\', "/");
        let path = normalized.as_str();
        validate_path(path)?;
        let commit = self.repo.revparse_single(revision)?.peel_to_commit()?;
        let tree = commit.tree()?;
        let parent = if commit.parent_count() > 0 {
            Some(commit.parent(0)?.tree()?)
        } else {
            None
        };
        let mut opts = diff_options(false);
        opts.pathspec(path).disable_pathspec_match(true);
        let diff = self
            .repo
            .diff_tree_to_tree(parent.as_ref(), Some(&tree), Some(&mut opts))?;
        render_diff(&diff, limit)
    }

    fn make_diff(
        &self,
        scope: DiffScope,
        path: Option<&str>,
        untracked: bool,
    ) -> Result<Diff<'_>, Error> {
        let tree = match self.repo.head() {
            Ok(head) => Some(head.peel_to_tree()?),
            Err(e) if e.code() == git2::ErrorCode::UnbornBranch => None,
            Err(e) => return Err(e),
        };
        let mut opts = diff_options(untracked);
        if let Some(path) = path {
            opts.pathspec(path).disable_pathspec_match(true);
            // Include both rename endpoints, preserving one-file diff semantics.
            let mut status_opts = git2::StatusOptions::new();
            status_opts.renames_head_to_index(true);
            for entry in self.repo.statuses(Some(&mut status_opts))?.iter() {
                if let Some(d) = entry
                    .head_to_index()
                    .filter(|d| d.status() == Delta::Renamed)
                {
                    if d.new_file().path() == Some(Path::new(path)) {
                        if let Some(old) = d.old_file().path() {
                            opts.pathspec(old);
                        }
                    }
                }
            }
        }
        match scope {
            DiffScope::Staged => self
                .repo
                .diff_tree_to_index(tree.as_ref(), None, Some(&mut opts)),
            DiffScope::Unstaged => self.repo.diff_index_to_workdir(None, Some(&mut opts)),
            DiffScope::Worktree => self
                .repo
                .diff_tree_to_workdir_with_index(tree.as_ref(), Some(&mut opts)),
        }
    }
}

fn diff_options(untracked: bool) -> DiffOptions {
    let mut opts = DiffOptions::new();
    opts.include_untracked(untracked)
        .recurse_untracked_dirs(untracked)
        .show_untracked_content(untracked)
        .include_typechange(true)
        .max_size(MAX_FILE_BYTES)
        .id_abbrev(7);
    opts
}

fn diff_files(diff: &Diff<'_>) -> Result<Vec<ChangedFile>, Error> {
    let mut out = Vec::new();
    for (i, d) in diff.deltas().enumerate() {
        let path = delta_path(d.new_file().path().or(d.old_file().path()))?;
        let old_path = if matches!(d.status(), Delta::Renamed | Delta::Copied) {
            Some(delta_path(d.old_file().path())?)
        } else {
            None
        };
        let patch = Patch::from_diff(diff, i)?;
        let measured = diff
            .get_delta(i)
            .ok_or_else(|| Error::from_str("diff entry disappeared"))?;
        let line_stats = match patch {
            Some(patch) if !patch.delta().flags().contains(git2::DiffFlags::BINARY) => {
                let (_, a, b) = patch.line_stats()?;
                Some((count(a), count(b)))
            }
            None if !measured.flags().contains(git2::DiffFlags::BINARY)
                && d.old_file().size() <= MAX_FILE_BYTES as u64
                && d.new_file().size() <= MAX_FILE_BYTES as u64 =>
            {
                Some((0, 0))
            }
            _ => None,
        };
        out.push(ChangedFile {
            path,
            old_path,
            status: match d.status() {
                Delta::Added | Delta::Untracked => "A",
                Delta::Deleted => "D",
                Delta::Renamed => "R",
                Delta::Copied => "C",
                Delta::Typechange => "T",
                _ => "M",
            }
            .into(),
            line_stats,
        });
    }
    Ok(out)
}

fn render_diff(diff: &Diff<'_>, limit: usize) -> Result<DiffText, Error> {
    let mut bytes = Vec::new();
    let mut truncated = false;
    let result = diff.print(git2::DiffFormat::Patch, |_, _, line| {
        let prefix = matches!(line.origin(), '+' | '-' | ' ').then_some(line.origin() as u8);
        let required = line.content().len() + usize::from(prefix.is_some());
        if bytes.len().saturating_add(required) > limit {
            truncated = true;
            return false;
        }
        if let Some(p) = prefix {
            bytes.push(p);
        }
        bytes.extend_from_slice(line.content());
        true
    });
    if !truncated {
        result?;
    }
    Ok(DiffText {
        text: String::from_utf8_lossy(&bytes).into_owned(),
        truncated,
    })
}
fn validate_path(path: &str) -> Result<(), Error> {
    if path.is_empty()
        || path.contains('\0')
        || path.contains('\\')
        || Path::new(path)
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err(Error::from_str("invalid repository-relative path"));
    }
    Ok(())
}
fn delta_path(path: Option<&Path>) -> Result<String, Error> {
    path.and_then(Path::to_str)
        .map(|p| p.replace('\\', "/"))
        .ok_or_else(|| Error::from_str("non-UTF8 Git path"))
}
fn short_id(repo: &Repository, id: Oid) -> Result<String, Error> {
    let buf = repo.find_object(id, None)?.short_id()?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}
fn count(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}
fn index_flag(s: Status) -> char {
    if s.is_index_new() {
        'A'
    } else if s.is_index_deleted() {
        'D'
    } else if s.is_index_renamed() {
        'R'
    } else if s.is_index_typechange() {
        'T'
    } else if s.is_index_modified() {
        'M'
    } else {
        ' '
    }
}
fn work_flag(s: Status) -> char {
    if s.is_wt_deleted() {
        'D'
    } else if s.is_wt_renamed() {
        'R'
    } else if s.is_wt_typechange() {
        'T'
    } else if s.is_wt_modified() {
        'M'
    } else if s.contains(Status::WT_UNREADABLE) {
        '!'
    } else {
        ' '
    }
}
fn conflict_xy(repo: &Repository, path: &str) -> Result<String, Error> {
    let conflict = repo.index()?.conflict_get(Path::new(path))?;
    Ok(match (
        conflict.ancestor.is_some(),
        conflict.our.is_some(),
        conflict.their.is_some(),
    ) {
        (true, true, true) => "UU",
        (false, true, true) => "AA",
        (true, false, false) => "DD",
        (true, true, false) => "UD",
        (true, false, true) => "DU",
        (false, true, false) => "AU",
        (false, false, true) => "UA",
        _ => "UU",
    }
    .into())
}
fn worktree_row(repo: &Repository) -> Result<Worktree, Error> {
    let head = repo.head().ok();
    let detached = repo.head_detached()?;
    Ok(Worktree {
        path: repo
            .workdir()
            .unwrap_or(repo.path())
            .to_string_lossy()
            .into_owned(),
        head: head
            .as_ref()
            .and_then(|h| h.target())
            .map(|id| id.to_string()),
        branch: if detached {
            None
        } else {
            head.as_ref()
                .map(|h| h.name())
                .transpose()?
                .map(str::to_owned)
        },
        detached,
        bare: repo.is_bare(),
    })
}
