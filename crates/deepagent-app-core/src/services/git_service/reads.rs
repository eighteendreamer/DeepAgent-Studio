//! DTO projection only; repository inspection belongs to deepagent-workspace.
use super::*;
use deepagent_workspace::git_sdk::{self as sdk, DiffScope, GitRepository};

pub(super) fn sdk_error(error: impl std::fmt::Display) -> deepagent_core::CoreError {
    deepagent_core::CoreError::other(format!("Git SDK query failed: {error}"))
}
fn discover(path: &str) -> Result<Option<GitRepository>> {
    GitRepository::discover(Path::new(path)).map_err(sdk_error)
}
fn changed(row: sdk::ChangedFile) -> GitChangedFileDto {
    let (additions, deletions) = row.line_stats.unwrap_or_default();
    GitChangedFileDto {
        category: status_category(&row.status).into(),
        path: row.path,
        old_path: row.old_path,
        status: row.status,
        additions,
        deletions,
        line_stats_available: row.line_stats.is_some(),
    }
}

impl GitService {
    pub(super) fn sdk_changes(&self, path: &str) -> Result<GitChangesDto> {
        let repo = discover(path)?;
        let mut files = repo
            .as_ref()
            .map(|r| r.changes())
            .transpose()
            .map_err(sdk_error)?
            .unwrap_or_default()
            .into_iter()
            .map(changed)
            .collect::<Vec<_>>();
        files.sort_by_key(|f| (category_order(&f.category), f.path.to_lowercase()));
        Ok(GitChangesDto {
            version: 1,
            project_path: path.into(),
            repo_root: repo
                .as_ref()
                .map(|r| r.root().to_string_lossy().into_owned()),
            is_repo: repo.is_some(),
            additions: files.iter().map(|f| f.additions).sum(),
            deletions: files.iter().map(|f| f.deletions).sum(),
            files,
        })
    }

    pub(super) fn sdk_status(&self, path: &str) -> Result<GitProjectStatusDto> {
        let repo = discover(path)?;
        let head = repo
            .as_ref()
            .map(|r| r.head())
            .transpose()
            .map_err(sdk_error)?;
        let changes = self.changes(path)?;
        let repo_id = repo
            .as_ref()
            .map(|r| {
                r.origin_url().map(|url| {
                    format!(
                        "{}|{}",
                        normalize_path(&r.common_dir()),
                        url.unwrap_or_default().to_lowercase()
                    )
                })
            })
            .transpose()
            .map_err(sdk_error)?;
        Ok(GitProjectStatusDto {
            project_path: path.into(),
            repo_root: changes.repo_root,
            repo_id,
            is_repo: repo.is_some(),
            current_branch: head.as_ref().and_then(|h| h.branch.clone()),
            detached_head: head.as_ref().is_some_and(|h| h.detached),
            upstream: head.as_ref().and_then(|h| h.upstream.clone()),
            ahead: head.as_ref().map_or(0, |h| h.ahead),
            behind: head.as_ref().map_or(0, |h| h.behind),
            has_changes: !changes.files.is_empty(),
            files_changed: changes.files.len() as u32,
            additions: changes.additions,
            deletions: changes.deletions,
            rebase_state: head.as_ref().and_then(|h| h.rebase.clone()),
            merge_state: head.as_ref().is_some_and(|h| h.merge),
            gh_available: gh_available(path),
        })
    }

    pub(super) fn sdk_branches(&self, path: &str) -> Result<Vec<GitBranchDto>> {
        let Some(repo) = discover(path)? else {
            return Ok(Vec::new());
        };
        Ok(repo
            .branches()
            .map_err(sdk_error)?
            .into_iter()
            .map(|b| GitBranchDto {
                name: b.name,
                full_name: b.full_name,
                kind: if b.remote { "remote" } else { "local" }.into(),
                current: b.current,
                upstream: b.upstream,
                ahead: b.ahead,
                behind: b.behind,
                commit: b.commit,
                subject: b.subject,
                worktree_path: b.worktree_path,
            })
            .collect())
    }

    pub(super) fn sdk_diff(&self, path: &str, file: &str, scope: DiffScope) -> Result<GitDiffDto> {
        let repo = discover(path)?;
        let result = repo
            .as_ref()
            .map(|r| r.diff(scope, Some(file), MAX_DIFF_BYTES))
            .transpose()
            .map_err(sdk_error)?;
        Ok(diff_dto(
            path,
            file,
            matches!(scope, DiffScope::Staged),
            repo.as_ref(),
            result,
        ))
    }
    pub(super) fn sdk_commit_diff(
        &self,
        path: &str,
        revision: &str,
        file: &str,
    ) -> Result<GitDiffDto> {
        let repo = discover(path)?;
        let result = repo
            .as_ref()
            .map(|r| r.commit_diff(revision, file, MAX_DIFF_BYTES))
            .transpose()
            .map_err(sdk_error)?;
        Ok(diff_dto(path, file, false, repo.as_ref(), result))
    }
    pub(super) fn sdk_log(&self, path: &str, limit: Option<u32>) -> Result<Vec<GitLogEntryDto>> {
        let Some(repo) = discover(path)? else {
            return Ok(Vec::new());
        };
        Ok(repo
            .log(limit.unwrap_or(200).clamp(1, 1000) as usize)
            .map_err(sdk_error)?
            .into_iter()
            .map(|c| GitLogEntryDto {
                hash: c.hash,
                full_hash: c.full_hash,
                parents: c.parents,
                author_name: c.author_name,
                author_email: c.author_email,
                date: c.date,
                refs: c.refs,
                subject: c.subject,
                files: c
                    .files
                    .into_iter()
                    .map(|f| {
                        let (a, d) = f.line_stats.unwrap_or_default();
                        GitCommitFileDto {
                            path: f.path,
                            old_path: f.old_path,
                            status: f.status,
                            additions: a,
                            deletions: d,
                        }
                    })
                    .collect(),
            })
            .collect())
    }
    pub(super) fn sdk_worktrees(&self, path: &str) -> Result<Vec<GitWorktreeDto>> {
        let Some(repo) = discover(path)? else {
            return Ok(Vec::new());
        };
        Ok(repo
            .worktrees()
            .map_err(sdk_error)?
            .into_iter()
            .map(|w| GitWorktreeDto {
                path: w.path,
                head: w.head,
                branch: w.branch,
                detached: w.detached,
                bare: w.bare,
            })
            .collect())
    }
}

fn diff_dto(
    path: &str,
    file: &str,
    staged: bool,
    repo: Option<&GitRepository>,
    result: Option<sdk::DiffText>,
) -> GitDiffDto {
    let result = result.unwrap_or(sdk::DiffText {
        text: String::new(),
        truncated: false,
    });
    let mut text = result.text;
    if result.truncated {
        text.push_str("\n... diff truncated ...\n");
    }
    GitDiffDto {
        project_path: path.into(),
        repo_root: repo.map(|r| r.root().to_string_lossy().into_owned()),
        file_path: file.into(),
        staged,
        is_repo: repo.is_some(),
        text,
        truncated: result.truncated,
    }
}
