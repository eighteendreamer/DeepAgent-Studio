//! Git service for the desktop Git Workbench.
//!
//! This is the UI-facing Git boundary for branch chips, changes panels, branch
//! comparison, and lightweight multi-project commit/upload flows.
//! Reads use the shared SDK boundary; writes retain their existing controlled
//! CLI path until the write/credentials phase of the migration.

mod reads;

use std::collections::HashMap;
#[cfg(test)]
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use deepagent_core::error::Result;
pub use deepagent_workspace::GitContextMutation;

use crate::dto::{
    GitBatchCommitPreviewItemDto, GitBatchCommitTargetDto, GitBatchProjectResultDto, GitBranchDto,
    GitChangedFileDto, GitChangesDto, GitCommitFileDto, GitCommitMessageDraftDto,
    GitCompareCommitDto, GitDiffDto, GitLogEntryDto, GitOperationResultDto, GitProjectStatusDto,
    GitPushCommitDto, GitPushPreviewDto, GitPushRiskItemDto, GitPushRiskScanDto, GitRefCompareDto,
    GitWorktreeDto,
};
use crate::project_service::ProjectService;
use std::sync::Arc;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;
const MAX_DIFF_BYTES: usize = 96_000;
#[cfg(test)]
const MAX_NEW_FILE_STATS_BYTES: u64 = 8 * 1024 * 1024;
const GIT_COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
const GIT_POLL_INTERVAL: Duration = Duration::from_millis(20);
const GIT_CHANGES_CACHE_TTL: Duration = Duration::from_millis(250);
const DISABLED_HOOKS_PATH: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

/// SDK-backed inspection and existing controlled Git operations.
pub struct GitService {
    projects: Arc<ProjectService>,
    changes_cache: Mutex<HashMap<String, CachedChanges>>,
}

struct CachedChanges {
    created: Instant,
    value: GitChangesDto,
    stamp: Option<deepagent_workspace::git_sdk::ChangeStamp>,
}

impl GitService {
    pub fn new(projects: Arc<ProjectService>) -> Self {
        Self {
            projects,
            changes_cache: Mutex::new(HashMap::new()),
        }
    }

    /// Status for one project path. Non-repositories return a negative status
    /// rather than an error so the UI can simply hide Git affordances.
    pub fn project_status(&self, project_path: &str) -> Result<GitProjectStatusDto> {
        self.sdk_status(project_path)
    }

    /// Status for all opened projects, or for an explicit path list.
    pub fn projects_status(&self, paths: Option<Vec<String>>) -> Result<Vec<GitProjectStatusDto>> {
        let paths = match paths {
            Some(paths) => paths,
            None => self.projects.list()?.into_iter().map(|p| p.path).collect(),
        };
        // A stale project entry must not hide every other project's status.
        Ok(paths
            .into_iter()
            .map(|path| self.status_for(&path))
            .collect())
    }

    /// Branch rows for the popup. Non-repositories return an empty list.
    pub fn branch_list(&self, project_path: &str) -> Result<Vec<GitBranchDto>> {
        self.sdk_branches(project_path)
    }

    /// Changed files and +/- summary. Non-repositories return an empty result.
    pub fn changes(&self, project_path: &str) -> Result<GitChangesDto> {
        let stamp = deepagent_workspace::git_sdk::GitRepository::discover(Path::new(project_path))
            .map_err(reads::sdk_error)?
            .map(|repo| repo.change_stamp())
            .transpose()
            .map_err(reads::sdk_error)?;
        // `project_status` and the UI's detailed changes query arrive together
        // during navigation. Share the short-lived result so one switch cannot
        // launch two identical worktree scans (the mature Codex path shares an
        // in-flight status future for the same repository).
        let mut cache = self
            .changes_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(entry) = cache.get(project_path) {
            if entry.created.elapsed() < GIT_CHANGES_CACHE_TTL && entry.stamp == stamp {
                return Ok(entry.value.clone());
            }
        }
        let value = self.compute_changes(project_path)?;
        cache.insert(
            project_path.to_string(),
            CachedChanges {
                created: Instant::now(),
                value: value.clone(),
                stamp,
            },
        );
        Ok(value)
    }

    fn compute_changes(&self, project_path: &str) -> Result<GitChangesDto> {
        self.sdk_changes(project_path)
    }

    /// Unified diff for one changed file. Non-repositories return an empty diff.
    pub fn diff(&self, project_path: &str, file_path: &str, staged: bool) -> Result<GitDiffDto> {
        self.sdk_diff(
            project_path,
            file_path,
            if staged {
                deepagent_workspace::git_sdk::DiffScope::Staged
            } else {
                deepagent_workspace::git_sdk::DiffScope::Unstaged
            },
        )
    }

    /// Compare HEAD to the complete working tree, matching `changes` numstat.
    /// The old staged/unstaged diff API stays available to Git Workbench.
    pub fn worktree_diff(&self, project_path: &str, file_path: &str) -> Result<GitDiffDto> {
        self.sdk_diff(
            project_path,
            file_path,
            deepagent_workspace::git_sdk::DiffScope::Worktree,
        )
    }

    /// Recent commit log with changed files for the Log view.
    pub fn log(&self, project_path: &str, limit: Option<u32>) -> Result<Vec<GitLogEntryDto>> {
        self.sdk_log(project_path, limit)
    }

    /// Diff for one file within a commit.
    pub fn commit_diff(
        &self,
        project_path: &str,
        commit: &str,
        file_path: &str,
    ) -> Result<GitDiffDto> {
        self.sdk_commit_diff(project_path, commit, file_path)
    }

    /// Stage one or more paths.
    pub fn stage(&self, project_path: &str, files: &[String]) -> Result<GitOperationResultDto> {
        let Some(repo_root) = repo_root(project_path) else {
            return Ok(operation_failure("git add", "not a git repository"));
        };
        if files.is_empty() {
            return Ok(operation_failure("git add", "no files selected"));
        }
        let mut args = vec!["add".to_string(), "--".to_string()];
        args.extend(files.iter().cloned());
        Ok(run_git_operation(&repo_root, args))
    }

    /// Unstage one or more paths.
    pub fn unstage(&self, project_path: &str, files: &[String]) -> Result<GitOperationResultDto> {
        let Some(repo_root) = repo_root(project_path) else {
            return Ok(operation_failure(
                "git restore --staged",
                "not a git repository",
            ));
        };
        if files.is_empty() {
            return Ok(operation_failure(
                "git restore --staged",
                "no files selected",
            ));
        }
        let mut args = vec![
            "restore".to_string(),
            "--staged".to_string(),
            "--".to_string(),
        ];
        args.extend(files.iter().cloned());
        Ok(run_git_operation(&repo_root, args))
    }

    /// Apply one unified diff hunk to the index. When `staged` is false this
    /// stages the hunk; when true it reverses a staged hunk back out of the
    /// index. The working tree is intentionally left untouched.
    pub fn apply_hunk(
        &self,
        project_path: &str,
        file_path: &str,
        patch: &str,
        staged: bool,
    ) -> Result<GitOperationResultDto> {
        let Some(repo_root) = repo_root(project_path) else {
            return Ok(operation_failure(
                "git apply --cached",
                "not a git repository",
            ));
        };
        if safe_repo_file_path(&repo_root, file_path).is_none() {
            return Ok(operation_failure(
                "git apply --cached",
                "invalid repository-relative path",
            ));
        }
        if !validate_single_file_hunk_patch(file_path, patch) {
            return Ok(operation_failure(
                "git apply --cached",
                "patch must contain hunks for the selected file only",
            ));
        }
        let status = self.status_for(project_path);
        if status.merge_state {
            return Ok(operation_failure(
                "git apply --cached",
                "finish or abort the active merge before staging hunks",
            ));
        }
        if status.rebase_state.is_some() {
            return Ok(operation_failure(
                "git apply --cached",
                "finish or abort the active rebase before staging hunks",
            ));
        }

        let mut args = vec!["apply".to_string(), "--cached".to_string()];
        if staged {
            args.push("--reverse".to_string());
        }
        Ok(run_git_operation_with_stdin(&repo_root, args, patch))
    }

    /// Switch to an existing local branch, or create a tracking branch for a
    /// remote branch. This intentionally never uses force checkout.
    pub fn checkout_branch(
        &self,
        project_path: &str,
        branch: &str,
    ) -> Result<GitOperationResultDto> {
        let branch = branch.trim();
        let Some(repo_root) = repo_root(project_path) else {
            return Ok(operation_failure("git switch", "not a git repository"));
        };
        if branch.is_empty() {
            return Ok(operation_failure("git switch", "branch must not be empty"));
        }
        let status = self.status_for(project_path);
        if status.merge_state {
            return Ok(operation_failure(
                "git switch",
                "finish or abort the active merge before switching branches",
            ));
        }
        if status.rebase_state.is_some() {
            return Ok(operation_failure(
                "git switch",
                "finish or abort the active rebase before switching branches",
            ));
        }
        let normalized = normalize_branch_ref(branch);
        if !ref_exists(&repo_root, &normalized) {
            return Ok(operation_failure("git switch", "branch does not exist"));
        }
        if normalized.starts_with("refs/remotes/") || remote_branch_exists(&repo_root, &normalized)
        {
            let remote_ref = if normalized.starts_with("refs/remotes/") {
                normalized.trim_start_matches("refs/remotes/").to_string()
            } else {
                normalized.to_string()
            };
            let Some(local_branch) = local_branch_for_remote_ref(&remote_ref) else {
                return Ok(operation_failure(
                    "git switch --track",
                    "remote branch name is invalid",
                ));
            };
            if ref_exists(&repo_root, &format!("refs/heads/{local_branch}")) {
                return Ok(run_git_operation(
                    &repo_root,
                    vec!["switch".to_string(), local_branch.to_string()],
                ));
            }
            return Ok(run_git_operation(
                &repo_root,
                vec![
                    "switch".to_string(),
                    "--track".to_string(),
                    "-c".to_string(),
                    local_branch.to_string(),
                    remote_ref,
                ],
            ));
        }
        Ok(run_git_operation(
            &repo_root,
            vec!["switch".to_string(), normalized],
        ))
    }

    /// Create a local branch at `start_point` and switch to it. The branch name
    /// is validated by Git before any mutation happens.
    pub fn create_branch(
        &self,
        project_path: &str,
        name: &str,
        start_point: Option<&str>,
    ) -> Result<GitOperationResultDto> {
        let name = name.trim();
        let start_point = start_point.and_then(empty_to_none);
        let Some(repo_root) = repo_root(project_path) else {
            return Ok(operation_failure("git switch -c", "not a git repository"));
        };
        if name.is_empty() {
            return Ok(operation_failure(
                "git switch -c",
                "branch name must not be empty",
            ));
        }
        if !valid_branch_name(&repo_root, name) {
            return Ok(operation_failure("git switch -c", "invalid branch name"));
        }
        if ref_exists(&repo_root, name) || ref_exists(&repo_root, &format!("refs/heads/{name}")) {
            return Ok(operation_failure("git switch -c", "branch already exists"));
        }
        let status = self.status_for(project_path);
        if status.merge_state {
            return Ok(operation_failure(
                "git switch -c",
                "finish or abort the active merge before creating a branch",
            ));
        }
        if status.rebase_state.is_some() {
            return Ok(operation_failure(
                "git switch -c",
                "finish or abort the active rebase before creating a branch",
            ));
        }
        let mut args = vec!["switch".to_string(), "-c".to_string(), name.to_string()];
        if let Some(start) = start_point {
            let start = normalize_branch_ref(&start);
            if !ref_exists(&repo_root, &start) {
                return Ok(operation_failure(
                    "git switch -c",
                    "start point does not exist",
                ));
            }
            args.push(start);
        }
        Ok(run_git_operation(&repo_root, args))
    }

    /// Create a local commit from the current index. The UI is responsible for
    /// user confirmation before invoking this operation.
    pub fn commit(
        &self,
        project_path: &str,
        message: &str,
        files: Option<&[String]>,
    ) -> Result<GitOperationResultDto> {
        let Some(repo_root) = repo_root(project_path) else {
            return Ok(operation_failure("git commit", "not a git repository"));
        };
        let message = message.trim();
        if message.is_empty() {
            return Ok(operation_failure(
                "git commit",
                "commit message must not be empty",
            ));
        }
        let mut args = vec!["commit".to_string(), "-m".to_string(), message.to_string()];
        if let Some(files) = files.filter(|files| !files.is_empty()) {
            args.push("--".to_string());
            args.extend(files.iter().cloned());
        }
        Ok(run_git_operation(&repo_root, args))
    }

    /// Produce a commit-message draft from staged changes, falling back to the
    /// whole working tree when nothing is staged. This is deliberately read-only
    /// and does not create a commit.
    pub fn commit_message_draft(&self, project_path: &str) -> Result<GitCommitMessageDraftDto> {
        let Some(repo_root) = repo_root(project_path) else {
            return Ok(GitCommitMessageDraftDto {
                project_path: project_path.to_string(),
                repo_root: None,
                is_repo: false,
                source: "none".to_string(),
                title: String::new(),
                body: String::new(),
                files: Vec::new(),
                blocked_reason: Some("not a git repository".to_string()),
            });
        };

        let changes = self.changes(project_path)?;
        let staged: Vec<GitChangedFileDto> = changes
            .files
            .iter()
            .filter(|file| file.category == "staged")
            .cloned()
            .collect();
        let (source, files) = if staged.is_empty() {
            ("working_tree", changes.files.clone())
        } else {
            ("staged", staged)
        };
        if files.is_empty() {
            return Ok(GitCommitMessageDraftDto {
                project_path: project_path.to_string(),
                repo_root: Some(repo_root.to_string_lossy().into_owned()),
                is_repo: true,
                source: source.to_string(),
                title: String::new(),
                body: String::new(),
                files,
                blocked_reason: Some("no Git changes to summarize".to_string()),
            });
        }
        let (title, body) = build_commit_message_draft(&files);
        Ok(GitCommitMessageDraftDto {
            project_path: project_path.to_string(),
            repo_root: Some(repo_root.to_string_lossy().into_owned()),
            is_repo: true,
            source: source.to_string(),
            title,
            body,
            files,
            blocked_reason: None,
        })
    }

    /// Preview what a normal push would send to the configured upstream.
    pub fn push_preview(&self, project_path: &str) -> Result<GitPushPreviewDto> {
        let Some(repo_root) = repo_root(project_path) else {
            return Ok(GitPushPreviewDto {
                project_path: project_path.to_string(),
                repo_root: None,
                is_repo: false,
                current_branch: None,
                upstream: None,
                remote: None,
                remote_branch: None,
                ahead: 0,
                behind: 0,
                commits: Vec::new(),
                blocked_reason: Some("not a git repository".to_string()),
            });
        };

        let status = self.status_for(project_path);
        let (remote, remote_branch) = status
            .upstream
            .as_deref()
            .and_then(parse_upstream)
            .unwrap_or((None, None));
        let mut blocked_reason = None;
        if status.detached_head {
            blocked_reason = Some("detached HEAD cannot be pushed from this view".to_string());
        } else if status.merge_state {
            blocked_reason = Some("finish or abort the active merge before pushing".to_string());
        } else if status.rebase_state.is_some() {
            blocked_reason = Some("finish or abort the active rebase before pushing".to_string());
        } else if status.upstream.is_none() {
            blocked_reason = Some("no upstream branch is configured".to_string());
        } else if status.behind > 0 {
            blocked_reason = Some("upstream has new commits; update before pushing".to_string());
        } else if status.ahead == 0 {
            blocked_reason = Some("nothing to push".to_string());
        }

        let commits = if status.upstream.is_some() && status.ahead > 0 {
            let repo = deepagent_workspace::git_sdk::GitRepository::discover(&repo_root)
                .map_err(reads::sdk_error)?
                .ok_or_else(|| deepagent_core::CoreError::other("repository disappeared"))?;
            repo.outgoing("@{u}", "HEAD")
                .map_err(reads::sdk_error)?
                .into_iter()
                .map(|c| GitPushCommitDto {
                    hash: c.hash,
                    full_hash: c.full_hash,
                    author_name: c.author_name,
                    date: c.date,
                    subject: c.subject,
                })
                .collect()
        } else {
            Vec::new()
        };

        Ok(GitPushPreviewDto {
            project_path: project_path.to_string(),
            repo_root: Some(repo_root.to_string_lossy().into_owned()),
            is_repo: true,
            current_branch: status.current_branch,
            upstream: status.upstream,
            remote,
            remote_branch,
            ahead: status.ahead,
            behind: status.behind,
            commits,
            blocked_reason,
        })
    }

    /// Read-only pre-push risk scan over outgoing commits and patches.
    pub fn push_risk_scan(&self, project_path: &str) -> Result<GitPushRiskScanDto> {
        let Some(repo_root) = repo_root(project_path) else {
            return Ok(GitPushRiskScanDto {
                project_path: project_path.to_string(),
                repo_root: None,
                is_repo: false,
                current_branch: None,
                upstream: None,
                ahead: 0,
                scanned_files: 0,
                risks: Vec::new(),
                blocked_reason: Some("not a git repository".to_string()),
            });
        };
        let preview = self.push_preview(project_path)?;
        if let Some(reason) = preview.blocked_reason.as_deref() {
            return Ok(GitPushRiskScanDto {
                project_path: project_path.to_string(),
                repo_root: Some(repo_root.to_string_lossy().into_owned()),
                is_repo: true,
                current_branch: preview.current_branch,
                upstream: preview.upstream,
                ahead: preview.ahead,
                scanned_files: 0,
                risks: Vec::new(),
                blocked_reason: Some(reason.to_string()),
            });
        }

        let repo = deepagent_workspace::git_sdk::GitRepository::discover(&repo_root)
            .map_err(reads::sdk_error)?
            .ok_or_else(|| deepagent_core::CoreError::other("repository disappeared"))?;
        let files = repo.range_files("@{u}", "HEAD").map_err(reads::sdk_error)?;
        let changed_files: Vec<_> = files.iter().map(|f| f.path.clone()).collect();
        let mut risks = Vec::new();
        for file in &changed_files {
            risks.extend(risks_for_file_name(file));
            if let Some(size) = repo.blob_size("HEAD", file).map_err(reads::sdk_error)? {
                if size > 5 * 1024 * 1024 {
                    risks.push(GitPushRiskItemDto {
                        severity: "high".to_string(),
                        category: "large_file".to_string(),
                        title: "Large file in outgoing commit".to_string(),
                        detail: format!("{} is {:.1} MB in HEAD.", file, size as f64 / 1_048_576.0),
                        file_path: Some(file.clone()),
                    });
                }
            }
        }

        for file in &files {
            if file.line_stats.is_none() {
                risks.push(GitPushRiskItemDto {
                    severity: "medium".into(),
                    category: "binary_file".into(),
                    title: "Binary or oversized file in outgoing changes".into(),
                    detail: "Text inspection unavailable".into(),
                    file_path: Some(file.path.clone()),
                });
            }
        }
        let patch = repo
            .range_patch("@{u}", "HEAD", false, None, 4 * 1024 * 1024)
            .map_err(reads::sdk_error)?;
        if patch.truncated {
            return Err(deepagent_core::CoreError::other(
                "push risk scan exceeded patch budget; push blocked",
            ));
        }
        let patch = patch.text;
        risks.extend(scan_patch_risks(&patch));
        dedupe_risks(&mut risks);

        Ok(GitPushRiskScanDto {
            project_path: project_path.to_string(),
            repo_root: Some(repo_root.to_string_lossy().into_owned()),
            is_repo: true,
            current_branch: preview.current_branch,
            upstream: preview.upstream,
            ahead: preview.ahead,
            scanned_files: changed_files.len() as u32,
            risks,
            blocked_reason: None,
        })
    }

    /// Execute a normal push to the configured or explicitly supplied target.
    /// Force-push is intentionally not exposed here; the UI should add a
    /// separate, heavily confirmed flow if it ever needs that operation.
    pub fn push(
        &self,
        project_path: &str,
        remote: Option<&str>,
        branch: Option<&str>,
    ) -> Result<GitOperationResultDto> {
        let Some(repo_root) = repo_root(project_path) else {
            return Ok(operation_failure("git push", "not a git repository"));
        };
        let preview = self.push_preview(project_path)?;
        if let Some(reason) = preview.blocked_reason.as_deref() {
            return Ok(operation_failure("git push", reason));
        }
        let remote = remote
            .and_then(empty_to_none)
            .or(preview.remote)
            .unwrap_or_else(|| "origin".to_string());
        let branch = branch
            .and_then(empty_to_none)
            .or(preview.remote_branch)
            .or(preview.current_branch)
            .unwrap_or_default();
        if branch.is_empty() {
            return Ok(operation_failure("git push", "no target branch resolved"));
        }
        Ok(run_git_operation(
            &repo_root,
            vec!["push".to_string(), remote, format!("HEAD:{branch}")],
        ))
    }

    /// Fetch remotes for the repository containing this project.
    pub fn fetch(&self, project_path: &str, all: bool) -> Result<GitOperationResultDto> {
        let Some(repo_root) = repo_root(project_path) else {
            return Ok(operation_failure("git fetch", "not a git repository"));
        };
        let mut args = vec!["fetch".to_string()];
        if all {
            args.push("--all".to_string());
        }
        args.push("--prune".to_string());
        Ok(run_git_operation(&repo_root, args))
    }

    /// Update the current branch from upstream using fast-forward only.
    pub fn pull_update(&self, project_path: &str) -> Result<GitOperationResultDto> {
        let Some(repo_root) = repo_root(project_path) else {
            return Ok(operation_failure(
                "git pull --ff-only",
                "not a git repository",
            ));
        };
        let status = self.status_for(project_path);
        if status.detached_head {
            return Ok(operation_failure(
                "git pull --ff-only",
                "detached HEAD cannot be updated from this view",
            ));
        }
        if status.merge_state {
            return Ok(operation_failure(
                "git pull --ff-only",
                "finish or abort the active merge before updating",
            ));
        }
        if status.rebase_state.is_some() {
            return Ok(operation_failure(
                "git pull --ff-only",
                "finish or abort the active rebase before updating",
            ));
        }
        if status.has_changes {
            return Ok(operation_failure(
                "git pull --ff-only",
                "commit or stash local changes before updating",
            ));
        }
        if status.upstream.is_none() {
            return Ok(operation_failure(
                "git pull --ff-only",
                "no upstream branch is configured",
            ));
        }
        Ok(run_git_operation(
            &repo_root,
            vec!["pull".to_string(), "--ff-only".to_string()],
        ))
    }

    /// Worktrees belonging to the current repository.
    pub fn worktrees(&self, project_path: &str) -> Result<Vec<GitWorktreeDto>> {
        self.sdk_worktrees(project_path)
    }

    /// Compare two refs without changing the working tree. `ahead` is measured
    /// as commits reachable from `target_ref` but not `base_ref`.
    pub fn compare_refs(
        &self,
        project_path: &str,
        base_ref: &str,
        target_ref: &str,
    ) -> Result<GitRefCompareDto> {
        let base_ref = base_ref.trim();
        let target_ref = target_ref.trim();
        let Some(repo_root) = repo_root(project_path) else {
            return Ok(GitRefCompareDto {
                project_path: project_path.to_string(),
                repo_root: None,
                is_repo: false,
                base_ref: base_ref.to_string(),
                target_ref: target_ref.to_string(),
                merge_base: None,
                ahead: 0,
                behind: 0,
                commits: Vec::new(),
                files: Vec::new(),
                blocked_reason: Some("not a git repository".to_string()),
            });
        };

        let mut blocked_reason = None;
        if base_ref.is_empty() {
            blocked_reason = Some("choose a base ref to compare".to_string());
        } else if target_ref.is_empty() {
            blocked_reason = Some("choose a target ref to compare".to_string());
        } else if !ref_exists(&repo_root, base_ref) {
            blocked_reason = Some("base ref does not exist".to_string());
        } else if !ref_exists(&repo_root, target_ref) {
            blocked_reason = Some("target ref does not exist".to_string());
        }

        let result = if blocked_reason.is_none() {
            let repo = deepagent_workspace::git_sdk::GitRepository::discover(&repo_root)
                .map_err(reads::sdk_error)?
                .ok_or_else(|| deepagent_core::CoreError::other("repository disappeared"))?;
            Some(
                repo.compare(base_ref, target_ref)
                    .map_err(reads::sdk_error)?,
            )
        } else {
            None
        };
        let (merge_base, ahead, behind, commits, files) = result
            .map(|r| {
                (
                    Some(r.merge_base),
                    r.ahead,
                    r.behind,
                    r.commits
                        .into_iter()
                        .map(|c| GitCompareCommitDto {
                            side: if c.target { "target" } else { "base" }.into(),
                            hash: c.commit.hash,
                            full_hash: c.commit.full_hash,
                            author_name: c.commit.author_name,
                            date: c.commit.date,
                            subject: c.commit.subject,
                        })
                        .collect(),
                    r.files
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
                )
            })
            .unwrap_or((None, 0, 0, Vec::new(), Vec::new()));

        Ok(GitRefCompareDto {
            project_path: project_path.to_string(),
            repo_root: Some(repo_root.to_string_lossy().into_owned()),
            is_repo: true,
            base_ref: base_ref.to_string(),
            target_ref: target_ref.to_string(),
            merge_base,
            ahead,
            behind,
            commits,
            files,
            blocked_reason,
        })
    }

    /// Diff between two refs, optionally limited to one repository-relative file.
    pub fn ref_diff(
        &self,
        project_path: &str,
        base_ref: &str,
        target_ref: &str,
        file_path: Option<&str>,
    ) -> Result<GitDiffDto> {
        let base_ref = base_ref.trim();
        let target_ref = target_ref.trim();
        let file_path = file_path.and_then(empty_to_none);
        let display_path = file_path.clone().unwrap_or_default();
        let Some(repo_root) = repo_root(project_path) else {
            return Ok(GitDiffDto {
                project_path: project_path.to_string(),
                repo_root: None,
                file_path: display_path,
                staged: false,
                is_repo: false,
                text: String::new(),
                truncated: false,
            });
        };
        let error = if base_ref.is_empty() {
            Some("choose a base ref to compare")
        } else if target_ref.is_empty() {
            Some("choose a target ref to compare")
        } else if !ref_exists(&repo_root, base_ref) {
            Some("base ref does not exist")
        } else if !ref_exists(&repo_root, target_ref) {
            Some("target ref does not exist")
        } else if file_path
            .as_deref()
            .is_some_and(|path| safe_repo_file_path(&repo_root, path).is_none())
        {
            Some("invalid repository-relative path")
        } else {
            None
        };
        if let Some(error) = error {
            return Ok(GitDiffDto {
                project_path: project_path.to_string(),
                repo_root: Some(repo_root.to_string_lossy().into_owned()),
                file_path: display_path,
                staged: false,
                is_repo: true,
                text: error.to_string(),
                truncated: false,
            });
        }

        let repo = deepagent_workspace::git_sdk::GitRepository::discover(&repo_root)
            .map_err(reads::sdk_error)?
            .ok_or_else(|| deepagent_core::CoreError::other("repository disappeared"))?;
        let result = repo
            .range_patch(
                base_ref,
                target_ref,
                true,
                file_path.as_deref(),
                MAX_DIFF_BYTES,
            )
            .map_err(reads::sdk_error)?;
        let (text, truncated) = (result.text, result.truncated);
        Ok(GitDiffDto {
            project_path: project_path.to_string(),
            repo_root: Some(repo_root.to_string_lossy().into_owned()),
            file_path: display_path,
            staged: false,
            is_repo: true,
            text,
            truncated,
        })
    }

    /// Preview project targets selected for batch commit/upload.
    pub fn batch_commit_preview(
        &self,
        targets: &[String],
    ) -> Result<Vec<GitBatchCommitPreviewItemDto>> {
        Ok(targets
            .iter()
            .map(|project_path| self.batch_preview_item(project_path))
            .collect())
    }

    pub fn batch_commit(
        &self,
        targets: &[GitBatchCommitTargetDto],
        message: &str,
        stage_all: bool,
    ) -> Result<Vec<GitBatchProjectResultDto>> {
        Ok(targets
            .iter()
            .map(|target| self.commit_batch_target(target, message, stage_all))
            .collect())
    }

    pub fn batch_push(&self, targets: &[String]) -> Result<Vec<GitBatchProjectResultDto>> {
        Ok(targets
            .iter()
            .map(|project_path| self.push_batch_target(project_path))
            .collect())
    }

    pub fn batch_commit_and_push(
        &self,
        targets: &[GitBatchCommitTargetDto],
        message: &str,
        stage_all: bool,
    ) -> Result<Vec<GitBatchProjectResultDto>> {
        Ok(targets
            .iter()
            .map(|target| {
                let mut result = self.commit_batch_target(target, message, stage_all);
                if result.ok && result.committed {
                    match self.push_risk_scan(&target.project_path) {
                        Ok(scan) => {
                            if let Some(reason) = scan.blocked_reason {
                                result.ok = false;
                                result.message =
                                    format!("Committed, but push risk scan failed: {reason}");
                                return result;
                            }
                            if !scan.risks.is_empty() {
                                result.ok = false;
                                result.message = format!(
                                    "Committed, but push blocked by {} risk finding(s)",
                                    scan.risks.len()
                                );
                                return result;
                            }
                        }
                        Err(error) => {
                            result.ok = false;
                            result.message =
                                format!("Committed, but push risk scan failed: {error}");
                            return result;
                        }
                    }
                    let push = self.push_batch_target(&target.project_path);
                    result.pushed = push.pushed;
                    result.push_result = push.push_result;
                    result.ok = push.ok;
                    if !push.ok {
                        result.message = format!("Committed, but push failed: {}", push.message);
                    } else {
                        result.message = "Committed and pushed".to_string();
                    }
                }
                result
            })
            .collect())
    }

    fn batch_preview_item(&self, project_path: &str) -> GitBatchCommitPreviewItemDto {
        let status = self.status_for(project_path);
        let changes = self.changes(project_path).ok();
        let staged_files = changes
            .as_ref()
            .map(|changes| {
                changes
                    .files
                    .iter()
                    .filter(|file| file.category == "staged")
                    .count() as u32
            })
            .unwrap_or(0);
        let blocked_reason = batch_commit_blocked_reason(&status, changes.as_ref(), false);
        GitBatchCommitPreviewItemDto {
            project_path: project_path.to_string(),
            repo_root: status.repo_root,
            is_repo: status.is_repo,
            current_branch: status.current_branch,
            files_changed: status.files_changed,
            staged_files,
            additions: status.additions,
            deletions: status.deletions,
            ahead: status.ahead,
            behind: status.behind,
            blocked_reason,
        }
    }

    fn commit_batch_target(
        &self,
        target: &GitBatchCommitTargetDto,
        default_message: &str,
        stage_all: bool,
    ) -> GitBatchProjectResultDto {
        let status = self.status_for(&target.project_path);
        let branch = status.current_branch.clone();
        let message = target
            .message
            .as_deref()
            .and_then(empty_to_none)
            .unwrap_or_else(|| default_message.trim().to_string());
        if message.trim().is_empty() {
            return batch_result_failure(
                &target.project_path,
                branch,
                "commit message must not be empty",
            );
        }
        let changes = self.changes(&target.project_path).ok();
        if let Some(reason) = batch_commit_blocked_reason(&status, changes.as_ref(), stage_all) {
            return batch_result_failure(&target.project_path, branch, &reason);
        }
        if stage_all {
            let Some(repo_root) = repo_root(&target.project_path) else {
                return batch_result_failure(&target.project_path, branch, "not a git repository");
            };
            let stage = run_git_operation(&repo_root, vec!["add".to_string(), "-A".to_string()]);
            if !stage.ok {
                return GitBatchProjectResultDto {
                    project_path: target.project_path.clone(),
                    current_branch: branch,
                    ok: false,
                    committed: false,
                    pushed: false,
                    skipped: false,
                    message: stage.stderr.clone(),
                    commit_result: Some(stage),
                    push_result: None,
                };
            }
        }
        let commit = self
            .commit(&target.project_path, &message, None)
            .unwrap_or_else(|error| operation_failure("git commit", &error.to_string()));
        GitBatchProjectResultDto {
            project_path: target.project_path.clone(),
            current_branch: branch,
            ok: commit.ok,
            committed: commit.ok,
            pushed: false,
            skipped: false,
            message: if commit.ok {
                "Committed".to_string()
            } else {
                commit.stderr.clone()
            },
            commit_result: Some(commit),
            push_result: None,
        }
    }

    fn push_batch_target(&self, project_path: &str) -> GitBatchProjectResultDto {
        let status = self.status_for(project_path);
        let branch = status.current_branch.clone();
        let push = self
            .push(project_path, None, None)
            .unwrap_or_else(|error| operation_failure("git push", &error.to_string()));
        GitBatchProjectResultDto {
            project_path: project_path.to_string(),
            current_branch: branch,
            ok: push.ok,
            committed: false,
            pushed: push.ok,
            skipped: false,
            message: if push.ok {
                "Pushed".to_string()
            } else {
                push.stderr.clone()
            },
            commit_result: None,
            push_result: Some(push),
        }
    }

    fn status_for(&self, project_path: &str) -> GitProjectStatusDto {
        let Some(repo_root) = repo_root(project_path) else {
            return GitProjectStatusDto {
                project_path: project_path.to_string(),
                repo_root: None,
                repo_id: None,
                is_repo: false,
                current_branch: None,
                detached_head: false,
                upstream: None,
                ahead: 0,
                behind: 0,
                has_changes: false,
                files_changed: 0,
                additions: 0,
                deletions: 0,
                rebase_state: None,
                merge_state: false,
                gh_available: gh_available(project_path),
            };
        };

        match self.sdk_status(project_path) {
            Ok(status) => status,
            Err(error) => {
                // Mutation preflights must fail closed when repository inspection fails.
                tracing::warn!(%error, "Git mutation preflight query failed");
                GitProjectStatusDto {
                    project_path: project_path.into(),
                    repo_root: Some(repo_root.to_string_lossy().into_owned()),
                    repo_id: None,
                    is_repo: true,
                    current_branch: None,
                    detached_head: true,
                    upstream: None,
                    ahead: 0,
                    behind: 0,
                    has_changes: true,
                    files_changed: 0,
                    additions: 0,
                    deletions: 0,
                    rebase_state: None,
                    merge_state: false,
                    gh_available: false,
                }
            }
        }
    }
}

fn repo_root(path: impl AsRef<Path>) -> Option<PathBuf> {
    deepagent_workspace::git_sdk::GitRepository::discover(path.as_ref())
        .ok()
        .flatten()
        .map(|repo| repo.root())
}

fn normalize_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").to_lowercase()
}

fn parse_upstream(upstream: &str) -> Option<(Option<String>, Option<String>)> {
    let (remote, branch) = upstream.split_once('/')?;
    Some((empty_to_none(remote), empty_to_none(branch)))
}

fn gh_available(cwd: &str) -> bool {
    run_command(Path::new(cwd), "gh", &["--version"])
        .map(|out| out.status.success())
        .unwrap_or(false)
}

fn ref_exists(repo_root: &Path, name: &str) -> bool {
    deepagent_workspace::git_sdk::GitRepository::discover(repo_root)
        .ok()
        .flatten()
        .is_some_and(|repo| repo.has_commit(name))
}

fn remote_branch_exists(repo_root: &Path, name: &str) -> bool {
    let name = name.trim();
    if name.is_empty() || name.starts_with("refs/remotes/") {
        return false;
    }
    ref_exists(repo_root, &format!("refs/remotes/{name}"))
}

fn valid_branch_name(_repo_root: &Path, name: &str) -> bool {
    deepagent_workspace::git_sdk::GitRepository::valid_branch_name(name)
}

fn normalize_branch_ref(name: &str) -> String {
    let name = name.trim();
    name.strip_prefix("refs/heads/").unwrap_or(name).to_string()
}

fn local_branch_for_remote_ref(remote_ref: &str) -> Option<&str> {
    let short = remote_ref
        .trim()
        .strip_prefix("refs/remotes/")
        .unwrap_or(remote_ref.trim());
    let (_, branch) = short.split_once('/')?;
    (!branch.is_empty()).then_some(branch)
}

fn safe_repo_file_path(repo_root: &Path, file_path: &str) -> Option<PathBuf> {
    let rel = Path::new(file_path);
    if rel.is_absolute() {
        return None;
    }
    if rel.components().any(|component| {
        matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        return None;
    }
    Some(repo_root.join(rel))
}

fn validate_single_file_hunk_patch(file_path: &str, patch: &str) -> bool {
    if patch.trim().is_empty() || patch.len() > MAX_DIFF_BYTES {
        return false;
    }
    let normalized = file_path.replace('\\', "/");
    if normalized.trim().is_empty()
        || normalized.starts_with('/')
        || normalized.contains("../")
        || normalized == ".."
    {
        return false;
    }
    let mut saw_hunk = false;
    let mut saw_file_header = false;
    for line in patch.lines() {
        if line.starts_with("@@ ") || line.starts_with("@@-") {
            saw_hunk = true;
            continue;
        }
        if let Some(rest) = line.strip_prefix("diff --git ") {
            let mut parts = rest.split_whitespace();
            let left = parts.next().unwrap_or("");
            let right = parts.next().unwrap_or("");
            if !diff_path_matches(left, &normalized, Some("a/"))
                || !diff_path_matches(right, &normalized, Some("b/"))
                || parts.next().is_some()
            {
                return false;
            }
            saw_file_header = true;
            continue;
        }
        if let Some(path) = line.strip_prefix("--- ") {
            if path != "/dev/null" && !diff_path_matches(path, &normalized, Some("a/")) {
                return false;
            }
            continue;
        }
        if let Some(path) = line.strip_prefix("+++ ") {
            if path != "/dev/null" && !diff_path_matches(path, &normalized, Some("b/")) {
                return false;
            }
        }
    }
    saw_file_header && saw_hunk
}

fn diff_path_matches(path: &str, file_path: &str, prefix: Option<&str>) -> bool {
    let path = path.trim();
    let path = path.split('\t').next().unwrap_or(path);
    let Some(prefix) = prefix else {
        return path == file_path;
    };
    path.strip_prefix(prefix) == Some(file_path)
}

fn run_command(cwd: &Path, program: &str, args: &[&str]) -> std::io::Result<std::process::Output> {
    let mut cmd = Command::new(program);
    cmd.current_dir(cwd);
    configure_command(&mut cmd, program);
    cmd.args(args);
    configure_hidden_process(&mut cmd);
    spawn_and_capture(cmd)
}

fn run_command_owned(
    cwd: &Path,
    program: &str,
    args: &[String],
) -> std::io::Result<std::process::Output> {
    let mut cmd = Command::new(program);
    cmd.current_dir(cwd);
    configure_command(&mut cmd, program);
    cmd.args(args);
    configure_hidden_process(&mut cmd);
    spawn_and_capture(cmd)
}

/// Run a child with bounded lifetime and drained pipes. Git is an external
/// boundary: repository hooks, fsmonitor helpers, locks, and credential
/// prompts must never be able to hold an IPC request indefinitely.
fn spawn_and_capture(mut cmd: Command) -> std::io::Result<std::process::Output> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    capture_child(cmd.spawn()?)
}

fn capture_child(mut child: std::process::Child) -> std::io::Result<std::process::Output> {
    let stdout = child.stdout.take().map(|mut pipe| {
        thread::spawn(move || {
            let mut bytes = Vec::new();
            pipe.read_to_end(&mut bytes).map(|_| bytes)
        })
    });
    let stderr = child.stderr.take().map(|mut pipe| {
        thread::spawn(move || {
            let mut bytes = Vec::new();
            pipe.read_to_end(&mut bytes).map(|_| bytes)
        })
    });

    let deadline = Instant::now() + GIT_COMMAND_TIMEOUT;
    let mut timed_out = false;
    let mut failure = None;
    let mut status = None;
    loop {
        match child.try_wait() {
            Ok(Some(exit)) => {
                status = Some(exit);
                break;
            }
            Ok(None) if Instant::now() < deadline => {
                thread::sleep(GIT_POLL_INTERVAL);
            }
            Ok(None) => {
                timed_out = true;
                terminate_child(&mut child);
                if let Err(error) = child.wait() {
                    failure = Some(error);
                }
                break;
            }
            Err(error) => {
                // `try_wait` can fail after the process has already become
                // unobservable. Always clean up before returning the error so
                // no child or pipe reader survives the IPC request.
                failure = Some(error);
                terminate_child(&mut child);
                let _ = child.wait();
                break;
            }
        }
    }

    let stdout = stdout
        .map(|reader| {
            reader
                .join()
                .unwrap_or_else(|_| Err(std::io::Error::other("git stdout reader panicked")))
        })
        .transpose();
    let stderr = stderr
        .map(|reader| {
            reader
                .join()
                .unwrap_or_else(|_| Err(std::io::Error::other("git stderr reader panicked")))
        })
        .transpose();
    if timed_out {
        return Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            format!(
                "git command timed out after {}ms",
                GIT_COMMAND_TIMEOUT.as_millis()
            ),
        ));
    }
    if let Some(error) = failure {
        return Err(error);
    }
    let stdout = stdout?.unwrap_or_default();
    let stderr = stderr?.unwrap_or_default();
    Ok(std::process::Output {
        status: status.ok_or_else(|| std::io::Error::other("git process exited without status"))?,
        stdout,
        stderr,
    })
}

fn terminate_child(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        // Git can hand work to a credential helper or hook. Kill the process
        // tree so inherited pipes are closed and the reader/writer threads can
        // finish when the hard timeout fires.
        let _ = Command::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
    let _ = child.kill();
}

fn configure_command(cmd: &mut Command, program: &str) {
    if program != "git" {
        return;
    }
    cmd.env("GIT_CONFIG_COUNT", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .arg("-c")
        .arg(format!("core.hooksPath={DISABLED_HOOKS_PATH}"))
        .arg("-c")
        .arg("core.fsmonitor=");
}

fn run_git_operation(repo_root: &Path, args: Vec<String>) -> GitOperationResultDto {
    let _git_context = GitContextMutation::new(repo_root);
    let command = format!("git {}", args.join(" "));
    match run_command_owned(repo_root, "git", &args) {
        Ok(output) => GitOperationResultDto {
            ok: output.status.success(),
            command,
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
        },
        Err(error) => GitOperationResultDto {
            ok: false,
            command,
            stdout: String::new(),
            stderr: error.to_string(),
        },
    }
}

fn run_git_operation_with_stdin(
    repo_root: &Path,
    args: Vec<String>,
    stdin: &str,
) -> GitOperationResultDto {
    let _git_context = GitContextMutation::new(repo_root);
    let command = format!("git {}", args.join(" "));
    let mut cmd = Command::new("git");
    cmd.current_dir(repo_root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_command(&mut cmd, "git");
    cmd.args(&args);
    configure_hidden_process(&mut cmd);
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(error) => {
            return GitOperationResultDto {
                ok: false,
                command,
                stdout: String::new(),
                stderr: error.to_string(),
            }
        }
    };
    let stdin_writer = child.stdin.take().map(|mut child_stdin| {
        let input = stdin.as_bytes().to_vec();
        thread::spawn(move || child_stdin.write_all(&input))
    });
    let output = capture_child(child);
    let stdin_result = stdin_writer
        .map(|writer| {
            writer
                .join()
                .unwrap_or_else(|_| Err(std::io::Error::other("git stdin writer panicked")))
        })
        .unwrap_or(Ok(()));
    match (output, stdin_result) {
        (Ok(output), Ok(())) => GitOperationResultDto {
            ok: output.status.success(),
            command,
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
        },
        (Ok(_output), Err(error)) => GitOperationResultDto {
            ok: false,
            command,
            stdout: String::new(),
            stderr: error.to_string(),
        },
        (Err(error), _) => GitOperationResultDto {
            ok: false,
            command,
            stdout: String::new(),
            stderr: error.to_string(),
        },
    }
}

fn operation_failure(command: &str, stderr: &str) -> GitOperationResultDto {
    GitOperationResultDto {
        ok: false,
        command: command.to_string(),
        stdout: String::new(),
        stderr: stderr.to_string(),
    }
}

fn batch_commit_blocked_reason(
    status: &GitProjectStatusDto,
    changes: Option<&GitChangesDto>,
    stage_all: bool,
) -> Option<String> {
    if !status.is_repo {
        return Some("not a git repository".to_string());
    }
    if status.merge_state {
        return Some("finish or abort the active merge before committing".to_string());
    }
    if status.rebase_state.is_some() {
        return Some("finish or abort the active rebase before committing".to_string());
    }
    if status.files_changed == 0 {
        return Some("no Git changes to commit".to_string());
    }
    if !stage_all {
        let staged = changes
            .map(|changes| changes.files.iter().any(|file| file.category == "staged"))
            .unwrap_or(false);
        if !staged {
            return Some("no staged files; enable stage all or stage files first".to_string());
        }
    }
    None
}

fn batch_result_failure(
    project_path: &str,
    current_branch: Option<String>,
    message: &str,
) -> GitBatchProjectResultDto {
    GitBatchProjectResultDto {
        project_path: project_path.to_string(),
        current_branch,
        ok: false,
        committed: false,
        pushed: false,
        skipped: false,
        message: message.to_string(),
        commit_result: None,
        push_result: None,
    }
}

fn configure_hidden_process(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

fn empty_to_none(s: &str) -> Option<String> {
    let s = s.trim();
    if s.is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

fn status_category(xy: &str) -> &'static str {
    if xy == "??" {
        return "untracked";
    }
    if xy.contains('U') || xy == "AA" || xy == "DD" {
        return "conflicted";
    }
    let bytes = xy.as_bytes();
    if bytes.first().copied().unwrap_or(b' ') != b' ' {
        "staged"
    } else {
        "unstaged"
    }
}

fn category_order(category: &str) -> u8 {
    match category {
        "conflicted" => 0,
        "staged" => 1,
        "unstaged" => 2,
        "untracked" => 3,
        _ => 4,
    }
}

fn risks_for_file_name(file_path: &str) -> Vec<GitPushRiskItemDto> {
    let lower = file_path.to_lowercase();
    let mut risks = Vec::new();
    if lower == ".env"
        || lower.starts_with(".env.")
        || lower.ends_with("/.env")
        || lower.ends_with("\\.env")
        || lower.contains("/.env.")
        || lower.contains("\\.env.")
    {
        risks.push(GitPushRiskItemDto {
            severity: "high".to_string(),
            category: "secret_file".to_string(),
            title: "Environment file in outgoing commit".to_string(),
            detail: "Environment files often contain secrets. Verify this file is safe to publish."
                .to_string(),
            file_path: Some(file_path.to_string()),
        });
    }
    if lower.ends_with(".pem")
        || lower.ends_with(".key")
        || lower.ends_with(".p12")
        || lower.ends_with(".pfx")
    {
        risks.push(GitPushRiskItemDto {
            severity: "high".to_string(),
            category: "secret_file".to_string(),
            title: "Key or certificate file in outgoing commit".to_string(),
            detail:
                "Private keys and certificates should not be pushed unless intentionally public."
                    .to_string(),
            file_path: Some(file_path.to_string()),
        });
    }
    risks
}

fn scan_patch_risks(patch: &str) -> Vec<GitPushRiskItemDto> {
    let mut risks = Vec::new();
    let mut current_file: Option<String> = None;
    for line in patch.lines() {
        if let Some(path) = line.strip_prefix("+++ b/") {
            current_file = Some(path.to_string());
            continue;
        }
        if !line.starts_with('+') || line.starts_with("+++") {
            continue;
        }
        let added = &line[1..];
        if looks_like_secret(added) {
            risks.push(GitPushRiskItemDto {
                severity: "high".to_string(),
                category: "secret".to_string(),
                title: "Possible secret added".to_string(),
                detail: redact_risk_line(added),
                file_path: current_file.clone(),
            });
        } else if looks_like_debug_log(added) {
            risks.push(GitPushRiskItemDto {
                severity: "low".to_string(),
                category: "debug_log".to_string(),
                title: "Debug output added".to_string(),
                detail: added.trim().chars().take(160).collect(),
                file_path: current_file.clone(),
            });
        }
    }
    risks
}

fn looks_like_secret(line: &str) -> bool {
    let lower = line.to_lowercase();
    if lower.contains("-----begin ") && lower.contains("private key") {
        return true;
    }
    let keys = [
        "api_key",
        "apikey",
        "access_token",
        "auth_token",
        "secret_key",
        "client_secret",
        "password",
        "passwd",
        "token",
    ];
    let has_key = keys.iter().any(|key| lower.contains(key));
    let has_assignment = lower.contains('=') || lower.contains(':');
    let has_long_value = line
        .split(['=', ':'])
        .nth(1)
        .map(|value| value.trim_matches(['"', '\'', ' ', ',']).len() >= 12)
        .unwrap_or(false);
    has_key && has_assignment && has_long_value
}

fn looks_like_debug_log(line: &str) -> bool {
    let lower = line.to_lowercase();
    lower.contains("console.log(")
        || lower.contains("debugger;")
        || lower.contains("println!(")
        || lower.contains("dbg!(")
        || lower.contains("todo!(")
}

fn redact_risk_line(line: &str) -> String {
    let trimmed = line.trim();
    if let Some((key, _)) = trimmed.split_once('=') {
        return format!("{}=<redacted>", key.trim());
    }
    if let Some((key, _)) = trimmed.split_once(':') {
        return format!("{}: <redacted>", key.trim());
    }
    "<redacted possible secret>".to_string()
}

fn dedupe_risks(risks: &mut Vec<GitPushRiskItemDto>) {
    let mut seen = std::collections::HashSet::new();
    risks.retain(|risk| {
        seen.insert(format!(
            "{}:{}:{}:{}",
            risk.severity,
            risk.category,
            risk.title,
            risk.file_path.as_deref().unwrap_or("")
        ))
    });
}

fn build_commit_message_draft(files: &[GitChangedFileDto]) -> (String, String) {
    let change_type = infer_commit_type(files);
    let scope = infer_commit_scope(files);
    let action = infer_commit_action(files);
    let file_label = summarize_file_targets(files);
    let mut title = if let Some(scope) = scope {
        format!("{change_type}({scope}): {action} {file_label}")
    } else {
        format!("{change_type}: {action} {file_label}")
    };
    title = compact_spaces(&title);
    title = truncate_title(title, 72);

    let additions: u32 = files.iter().map(|file| file.additions).sum();
    let deletions: u32 = files.iter().map(|file| file.deletions).sum();
    let mut lines = Vec::new();
    lines.push(format!(
        "- Update {} file(s) (+{}, -{})",
        files.len(),
        additions,
        deletions
    ));
    for file in files.iter().take(6) {
        lines.push(format!(
            "- {} {} (+{}, -{})",
            file.status.trim(),
            file.path,
            file.additions,
            file.deletions
        ));
    }
    if files.len() > 6 {
        lines.push(format!("- Include {} more file(s)", files.len() - 6));
    }
    (title, lines.join("\n"))
}

fn infer_commit_type(files: &[GitChangedFileDto]) -> &'static str {
    if files.iter().all(|file| is_doc_path(&file.path)) {
        return "docs";
    }
    if files.iter().any(|file| is_test_path(&file.path)) {
        return "test";
    }
    if files.iter().all(|file| is_config_path(&file.path)) {
        return "chore";
    }
    if files
        .iter()
        .any(|file| file.status.contains('A') || file.status == "??")
    {
        return "feat";
    }
    if files.iter().any(|file| file.status.contains('D')) {
        return "fix";
    }
    "chore"
}

fn infer_commit_scope(files: &[GitChangedFileDto]) -> Option<String> {
    let mut parts = files
        .iter()
        .filter_map(|file| file.path.split(['/', '\\']).next())
        .filter(|part| !part.is_empty());
    let first = parts.next()?.to_string();
    if parts.all(|part| part == first) {
        Some(scope_from_path_part(&first))
    } else {
        None
    }
}

fn infer_commit_action(files: &[GitChangedFileDto]) -> &'static str {
    if files
        .iter()
        .all(|file| file.status == "??" || file.status.contains('A'))
    {
        "add"
    } else if files.iter().all(|file| file.status.contains('D')) {
        "remove"
    } else {
        "update"
    }
}

fn summarize_file_targets(files: &[GitChangedFileDto]) -> String {
    if files.len() == 1 {
        return display_file_name(&files[0].path);
    }
    if let Some(scope) = infer_commit_scope(files) {
        return format!("{scope} files");
    }
    format!("{} files", files.len())
}

fn display_file_name(path: &str) -> String {
    path.split(['/', '\\'])
        .rfind(|part| !part.is_empty())
        .unwrap_or(path)
        .to_string()
}

fn scope_from_path_part(part: &str) -> String {
    part.trim_matches('.')
        .replace(['_', ' '], "-")
        .to_lowercase()
}

fn compact_spaces(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_title(mut title: String, max_len: usize) -> String {
    if title.len() <= max_len {
        return title;
    }
    let mut end = max_len.saturating_sub(3);
    while !title.is_char_boundary(end) {
        end -= 1;
    }
    title.truncate(end);
    title.push_str("...");
    title
}

fn is_doc_path(path: &str) -> bool {
    let path = path.to_lowercase();
    path.ends_with(".md")
        || path.ends_with(".mdx")
        || path.ends_with(".rst")
        || path.starts_with("docs/")
        || path.starts_with("docs\\")
}

fn is_test_path(path: &str) -> bool {
    let path = path.to_lowercase();
    path.contains("/test")
        || path.contains("\\test")
        || path.contains(".test.")
        || path.contains(".spec.")
        || path.ends_with("_test.rs")
}

fn is_config_path(path: &str) -> bool {
    let path = path.to_lowercase();
    path.ends_with(".json")
        || path.ends_with(".toml")
        || path.ends_with(".yaml")
        || path.ends_with(".yml")
        || path.ends_with(".lock")
        || path.ends_with(".config.js")
        || path.ends_with(".config.ts")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_git(root: &Path, args: &[&str]) {
        let mut command = vec![
            "-c",
            "core.autocrlf=false",
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
        ];
        command.extend_from_slice(args);
        let output = run_command(root, "git", &command).unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn fixture_service() -> GitService {
        GitService::new(Arc::new(ProjectService::new(Arc::new(
            deepagent_persistence::Database::open_in_memory().unwrap(),
        ))))
    }

    #[test]
    fn sdk_read_projections_work_without_git_on_path() {
        if let Ok(path) = std::env::var("DEEPAGENT_GIT_SERVICE_FIXTURE") {
            let service = fixture_service();
            assert!(service.project_status(&path).unwrap().is_repo);
            assert!(!service.branch_list(&path).unwrap().is_empty());
            assert_eq!(service.changes(&path).unwrap().files.len(), 1);
            assert_eq!(service.log(&path, Some(1)).unwrap()[0].subject, "baseline");
            assert_eq!(service.worktrees(&path).unwrap().len(), 1);
            assert!(service
                .worktree_diff(&path, "new.txt")
                .unwrap()
                .text
                .contains("+sdk only"));
            assert!(service
                .commit_diff(&path, "HEAD", "base.txt")
                .unwrap()
                .text
                .contains("+base"));
            assert!(service
                .compare_refs(&path, "HEAD", "HEAD")
                .unwrap()
                .files
                .is_empty());
            assert!(
                !service
                    .ref_diff(&path, "HEAD", "HEAD", None)
                    .unwrap()
                    .truncated
            );
            assert!(service
                .push_preview(&path)
                .unwrap()
                .blocked_reason
                .is_some());
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fixture_git(root, &["init", "-q", "-b", "main"]);
        fs::write(root.join("base.txt"), "base\n").unwrap();
        fixture_git(root, &["add", "."]);
        fixture_git(root, &["commit", "-q", "-m", "baseline"]);
        fs::write(root.join("new.txt"), "sdk only\n").unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "git_service::tests::sdk_read_projections_work_without_git_on_path",
                "--nocapture",
            ])
            .env("DEEPAGENT_GIT_SERVICE_FIXTURE", root)
            .env("PATH", "")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn sdk_push_risk_scan_reads_local_refs_and_blocks_incomplete_inspection() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fixture_git(root, &["init", "-q", "-b", "main"]);
        fs::write(root.join("base.txt"), "base\n").unwrap();
        fixture_git(root, &["add", "."]);
        fixture_git(root, &["commit", "-q", "-m", "base"]);
        fixture_git(
            root,
            &[
                "config",
                "remote.origin.url",
                "https://example.invalid/fixture.git",
            ],
        );
        fixture_git(
            root,
            &[
                "config",
                "remote.origin.fetch",
                "+refs/heads/*:refs/remotes/origin/*",
            ],
        );
        fixture_git(root, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        fixture_git(root, &["config", "branch.main.remote", "origin"]);
        fixture_git(root, &["config", "branch.main.merge", "refs/heads/main"]);
        fs::write(root.join("debug.js"), "console.log('fixture');\n").unwrap();
        fixture_git(root, &["add", "."]);
        fixture_git(root, &["commit", "-q", "-m", "outgoing"]);
        let service = fixture_service();
        let path = root.to_str().unwrap();
        let scan = service.push_risk_scan(path).unwrap();
        assert_eq!(scan.scanned_files, 1);
        assert!(!scan.risks.is_empty());
        fs::write(
            root.join("large.txt"),
            "long fixture line\n".repeat(280_000),
        )
        .unwrap();
        fixture_git(root, &["add", "."]);
        fixture_git(root, &["commit", "-q", "-m", "oversized review"]);
        assert!(
            service.push_risk_scan(path).is_err(),
            "a truncated risk scan must not authorize a push"
        );
    }

    #[test]
    fn git_operations_invalidate_cached_model_context_before_the_next_turn() {
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path();
        fixture_git(root, &["init", "-q", "-b", "main"]);
        fixture_git(root, &["commit", "--allow-empty", "-q", "-m", "initial"]);
        assert_eq!(
            deepagent_workspace::cached_git_context(root)
                .unwrap()
                .branch,
            "main"
        );
        let service = fixture_service();
        let result = service
            .create_branch(&root.display().to_string(), "changed", None)
            .unwrap();
        assert!(result.ok, "{result:?}");
        assert_eq!(
            deepagent_workspace::cached_git_context(root)
                .unwrap()
                .branch,
            "changed"
        );
    }

    #[test]
    fn real_git_changes_include_unicode_rename_deleted_new_and_binary_files() {
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path();
        fixture_git(root, &["init", "--quiet"]);
        fs::write(root.join("中文 空格.txt"), "old\nsame\n").unwrap();
        fs::write(root.join("deleted.txt"), "one\ntwo\n").unwrap();
        fs::write(root.join("rename.txt"), "rename\n").unwrap();
        fs::write(root.join("tracked.bin"), b"\0old").unwrap();
        fixture_git(root, &["add", "."]);
        fixture_git(root, &["commit", "--quiet", "-m", "fixture"]);
        fs::write(root.join("中文 空格.txt"), "new\nsame\nextra\n").unwrap();
        fs::remove_file(root.join("deleted.txt")).unwrap();
        fixture_git(root, &["mv", "rename.txt", "新 名.txt"]);
        fs::create_dir(root.join("new-folder")).unwrap();
        fs::write(root.join("new-folder/new.txt"), "one\ntwo\n").unwrap();
        fs::write(root.join("literal name.txt"), "one\n").unwrap();
        fs::write(root.join("tracked.bin"), b"\0changed").unwrap();
        fs::write(root.join("fresh.bin"), b"\0new").unwrap();
        let service = fixture_service();
        let path = root.to_str().unwrap();
        let changes = service.changes(path).unwrap();
        assert_eq!(changes.version, 1);
        assert_eq!((changes.additions, changes.deletions), (5, 3));
        assert_eq!(changes.files.len(), 7);
        let renamed = changes
            .files
            .iter()
            .find(|file| file.path == "新 名.txt")
            .unwrap();
        assert_eq!(renamed.old_path.as_deref(), Some("rename.txt"));
        assert!(renamed.line_stats_available);
        assert!(changes
            .files
            .iter()
            .any(|file| file.path == "literal name.txt" && file.additions == 1));
        assert!(changes
            .files
            .iter()
            .filter(|file| file.path.ends_with(".bin"))
            .all(|file| !file.line_stats_available));
        let status = service.project_status(path).unwrap();
        fixture_git(root, &["add", "."]);
        fixture_git(root, &["commit", "--quiet", "-m", "finish"]);
        let clean = service.changes(path).unwrap();
        assert!(clean.files.is_empty());
        // Optional, sanitized backend payload for the browser integration fixture.
        if let Ok(output_path) = std::env::var("DEEPAGENT_COMPOSER_GIT_FIXTURE") {
            fs::write(
                output_path,
                serde_json::to_vec_pretty(&serde_json::json!({
                    "status": status, "changes": changes, "clean": clean,
                }))
                .unwrap(),
            )
            .unwrap();
        }
    }

    #[test]
    fn real_git_unborn_stats_use_current_content_and_errors_are_not_clean_results() {
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path();
        fixture_git(root, &["init", "--quiet"]);
        fs::write(root.join("first.txt"), "one\n").unwrap();
        fixture_git(root, &["add", "."]);
        fs::write(root.join("first.txt"), "one\ntwo\n").unwrap();
        fs::write(root.join("new.txt"), "new\n").unwrap();
        let service = fixture_service();
        assert_eq!(
            service.changes(root.to_str().unwrap()).unwrap().additions,
            3
        );
        assert!(service
            .changes(root.join("missing").to_str().unwrap())
            .is_err());
        let non_repo = tempfile::tempdir().unwrap();
        assert!(
            !service
                .changes(non_repo.path().to_str().unwrap())
                .unwrap()
                .is_repo
        );
        let large = root.join("large.txt");
        fs::File::create(&large)
            .unwrap()
            .set_len(MAX_NEW_FILE_STATS_BYTES + 1)
            .unwrap();
        let bounded = fixture_service().changes(root.to_str().unwrap()).unwrap();
        assert!(
            !bounded
                .files
                .iter()
                .find(|f| f.path == "large.txt")
                .unwrap()
                .line_stats_available
        );
        assert!(service
            .worktree_diff(root.to_str().unwrap(), "../outside.txt")
            .is_err());
        let legacy: GitChangesDto = serde_json::from_value(serde_json::json!({
            "project_path": "legacy", "repo_root": null, "is_repo": true,
            "additions": 0, "deletions": 0,
            "files": [{ "path": "old", "old_path": null, "status": " M",
                "category": "unstaged", "additions": 0, "deletions": 0 }],
        }))
        .unwrap();
        assert_eq!(legacy.version, 0);
        assert!(!legacy.files[0].line_stats_available);
    }

    #[test]
    fn validates_single_file_hunk_patch() {
        let patch = "diff --git a/src/app.rs b/src/app.rs\nindex 111..222 100644\n--- a/src/app.rs\n+++ b/src/app.rs\n@@ -1,2 +1,2 @@\n fn main() {\n-    old();\n+    new();\n }\n";
        assert!(validate_single_file_hunk_patch("src/app.rs", patch));
    }

    #[test]
    fn rejects_cross_file_hunk_patch() {
        let patch = "diff --git a/src/app.rs b/src/app.rs\n--- a/src/app.rs\n+++ b/src/app.rs\n@@ -1 +1 @@\n-old\n+new\ndiff --git a/src/other.rs b/src/other.rs\n--- a/src/other.rs\n+++ b/src/other.rs\n@@ -1 +1 @@\n-old\n+new\n";
        assert!(!validate_single_file_hunk_patch("src/app.rs", patch));
    }

    #[test]
    fn rejects_header_only_hunk_patch() {
        let patch = "diff --git a/src/app.rs b/src/app.rs\n--- a/src/app.rs\n+++ b/src/app.rs\n";
        assert!(!validate_single_file_hunk_patch("src/app.rs", patch));
    }

    #[test]
    fn parses_upstream_remote_and_branch() {
        let (remote, branch) = parse_upstream("origin/feature/git-workbench").unwrap();
        assert_eq!(remote.as_deref(), Some("origin"));
        assert_eq!(branch.as_deref(), Some("feature/git-workbench"));
        assert!(parse_upstream("main").is_none());
    }

    #[test]
    fn normalizes_local_branch_refs_for_switch() {
        assert_eq!(
            normalize_branch_ref("refs/heads/feature/git"),
            "feature/git"
        );
        assert_eq!(normalize_branch_ref("origin/main"), "origin/main");
        assert_eq!(normalize_branch_ref("  main  "), "main");
    }

    #[test]
    fn derives_local_branch_name_from_remote_ref() {
        assert_eq!(local_branch_for_remote_ref("origin/main"), Some("main"));
        assert_eq!(
            local_branch_for_remote_ref("refs/remotes/upstream/feature/git"),
            Some("feature/git")
        );
        assert_eq!(local_branch_for_remote_ref("origin"), None);
    }

    #[test]
    fn builds_commit_message_draft_for_single_added_file() {
        let files = vec![GitChangedFileDto {
            path: "apps/desktop/src/components/git/GitAssistant.tsx".to_string(),
            old_path: None,
            status: "A ".to_string(),
            category: "staged".to_string(),
            additions: 25,
            deletions: 0,
            line_stats_available: true,
        }];
        let (title, body) = build_commit_message_draft(&files);
        assert_eq!(title, "feat(apps): add GitAssistant.tsx");
        assert!(body.contains("A apps/desktop/src/components/git/GitAssistant.tsx"));
    }

    #[test]
    fn builds_commit_message_draft_for_docs_scope() {
        let files = vec![
            GitChangedFileDto {
                path: "docs/index.md".to_string(),
                old_path: None,
                status: " M".to_string(),
                category: "unstaged".to_string(),
                additions: 3,
                deletions: 1,
                line_stats_available: true,
            },
            GitChangedFileDto {
                path: "docs/guide.md".to_string(),
                old_path: None,
                status: " M".to_string(),
                category: "unstaged".to_string(),
                additions: 2,
                deletions: 0,
                line_stats_available: true,
            },
        ];
        let (title, body) = build_commit_message_draft(&files);
        assert_eq!(title, "docs(docs): update docs files");
        assert!(body.contains("Update 2 file(s) (+5, -1)"));
    }

    #[test]
    fn truncates_commit_message_title() {
        let title = truncate_title("x".repeat(100), 72);
        assert_eq!(title.len(), 72);
        assert!(title.ends_with("..."));
    }

    #[test]
    fn detects_push_patch_risks() {
        let patch =
            "+++ b/src/app.ts\n+const api_key = \"123456789012345\";\n+console.log('debug');\n";
        let risks = scan_patch_risks(patch);
        assert_eq!(risks.len(), 2);
        assert_eq!(risks[0].category, "secret");
        assert_eq!(risks[0].file_path.as_deref(), Some("src/app.ts"));
        assert_eq!(risks[1].category, "debug_log");
    }

    #[test]
    fn detects_secret_file_names() {
        let risks = risks_for_file_name(".env.production");
        assert_eq!(risks.len(), 1);
        assert_eq!(risks[0].severity, "high");
    }

    #[test]
    fn rejects_unsafe_repo_paths() {
        let repo = Path::new("/repo");
        assert!(safe_repo_file_path(repo, "src/main.rs").is_some());
        assert!(safe_repo_file_path(repo, "../secret.txt").is_none());
        assert!(safe_repo_file_path(repo, "/tmp/secret.txt").is_none());
    }
}
