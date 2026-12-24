//! User-requested read projection over existing, branch-qualified checkpoints.
use deepagent_core::error::{CoreError, Result};
use deepagent_persistence::checkpoint_store::CheckpointStore;
use deepagent_persistence::event_store::EventStore;
use deepagent_persistence::run_store::RunStore;
use deepagent_runtime::checkpoint::CheckpointFileChange;
pub use deepagent_runtime::checkpoint::CheckpointReviewDiff;
use deepagent_runtime::CheckpointManager;
use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::AppService;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceChangeTurn {
    pub version: u32,
    pub checkpoint_id: String,
    pub run_id: String,
    pub workspace_root: String,
    pub created_at: i64,
    pub available: bool,
    pub running: bool,
    pub undone: bool,
    pub files: Vec<CheckpointFileChange>,
}

impl AppService {
    pub fn workspace_change_turns(&self, session_id: &str) -> Result<Vec<WorkspaceChangeTurn>> {
        let records = CheckpointStore::new(self.database())
            .list_for_session_after_sequence(session_id, -1)?;
        let store = RunStore::new(self.database());
        let mut turns = Vec::new();
        for record in records {
            let run = store.get(&record.run_id)?;
            // A checkpoint may be captured while tools are still running.
            // Keep it out of the user-facing change history until the run has
            // reached a terminal state, so its file list cannot look final
            // before the assistant has completed the turn.
            if run.as_ref().is_some_and(|run| run.finished_at.is_none()) {
                continue;
            }
            let files = CheckpointManager::review_files(&record)?;
            let undone = serde_json::from_str::<serde_json::Value>(&record.manifest)?
                ["review_undone"]
                == true;
            turns.push(WorkspaceChangeTurn {
                version: 1,
                checkpoint_id: record.id,
                run_id: record.run_id,
                workspace_root: record.workspace_root,
                created_at: run.as_ref().map_or(record.created_at, |r| r.created_at),
                available: files.is_some(),
                running: false,
                undone,
                files: files.unwrap_or_default(),
            });
            if turns.len() == 100 {
                break;
            }
        }
        turns.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| b.run_id.cmp(&a.run_id))
        });
        Ok(turns)
    }

    /// Undo file effects only. Conversation history, HEAD and the user's index
    /// stay intact. Existing session control excludes admission and rewind.
    pub fn workspace_change_undo(
        &self,
        session_id: &str,
        run_id: &str,
    ) -> Result<WorkspaceChangeTurn> {
        let store = RunStore::new(self.database());
        let run = store
            .get(run_id)?
            .filter(|r| r.session_id == session_id)
            .ok_or_else(|| CoreError::not_found("该轮次不属于当前会话"))?;
        if run.finished_at.is_none() {
            return Err(CoreError::invalid("运行尚未结束，不能撤销文件修改"));
        }
        let _control = EventStore::new(self.database()).begin_control(session_id.parse()?)?;
        store.require_session_open(session_id)?;
        let records = CheckpointStore::new(self.database())
            .list_for_session_after_sequence(session_id, -1)?;
        let matching = records
            .iter()
            .filter(|r| r.run_id == run_id)
            .collect::<Vec<_>>();
        if matching.len() != 1 {
            return Err(CoreError::invalid(
                "未找到唯一完整的本轮文件快照，无法安全撤销",
            ));
        }
        let record = matching[0];
        let mut manifest: serde_json::Value = serde_json::from_str(&record.manifest)?;
        if manifest["review_undone"] != true {
            let root = std::fs::canonicalize(&record.workspace_root).map_err(io_error)?;
            // Other sessions may share this project. Do not undo into a known
            // active writer's workspace, even when this particular run settled.
            for active in store.list_unfinished()? {
                for checkpoint in CheckpointStore::new(self.database()).list_for_run(&active.id)? {
                    if std::fs::canonicalize(checkpoint.workspace_root)
                        .ok()
                        .as_ref()
                        == Some(&root)
                    {
                        return Err(CoreError::invalid("工作区仍有运行中的任务，暂不能撤销"));
                    }
                }
            }
            // Detached SDK objects validate saved patches without invoking Git,
            // changing the user repository, or depending on its index/HEAD.
            let scratch = tempfile::tempdir().map_err(io_error)?;
            let repo = git2::Repository::init_opts(
                scratch.path(),
                git2::RepositoryInitOptions::new()
                    .bare(true)
                    .external_template(false),
            )
            .map_err(git_error)?;
            let _git_context = deepagent_workspace::GitContextMutation::new(&root);
            CheckpointManager::undo_review_with(
                record,
                |file, before, current, patch| verify_after(&repo, file, before, current, patch),
                |_| {
                    manifest["review_undone"] = true.into();
                    let saved = deepagent_persistence::checkpoint_store::CheckpointRecord {
                        manifest: manifest.to_string(),
                        ..record.clone()
                    };
                    CheckpointStore::new(self.database()).put(&saved)
                },
            )?;
            tracing::info!(%session_id, %run_id, checkpoint_id = %record.id, "user undid turn file changes");
        }
        self.workspace_change_turns(session_id)?
            .into_iter()
            .find(|t| t.run_id == run_id)
            .ok_or_else(|| CoreError::not_found("撤销后的变更记录不可用"))
    }

    pub fn workspace_change_diff(
        &self,
        session_id: &str,
        checkpoint_id: &str,
        file_path: &str,
    ) -> Result<CheckpointReviewDiff> {
        // Qualify against active session history, so another session or a
        // checkpoint abandoned by rewind cannot be read through a guessed ID.
        let record = CheckpointStore::new(self.database())
            .list_for_session_after_sequence(session_id, -1)?
            .into_iter()
            .find(|r| r.id == checkpoint_id)
            .ok_or_else(|| CoreError::not_found("该轮次不属于当前会话的有效历史"))?;
        CheckpointManager::review_diff(&record, file_path)
    }
}

fn verify_after(
    repo: &git2::Repository,
    file: &CheckpointFileChange,
    before: Option<&[u8]>,
    current: Option<&[u8]>,
    text: &str,
) -> Result<()> {
    let mut index = git2::Index::new().map_err(git_error)?;
    if let Some(bytes) = before {
        index
            .add(&git2::IndexEntry {
                ctime: git2::IndexTime::new(0, 0),
                mtime: git2::IndexTime::new(0, 0),
                dev: 0,
                ino: 0,
                mode: 0o100644,
                uid: 0,
                gid: 0,
                file_size: bytes.len() as u32,
                id: repo.blob(bytes).map_err(git_error)?,
                flags: 0,
                flags_extended: 0,
                path: b"file".to_vec(),
            })
            .map_err(git_error)?;
    }
    let tree_id = index.write_tree_to(repo).map_err(git_error)?;
    let tree = repo.find_tree(tree_id).map_err(git_error)?;
    let after = if text.is_empty() && file.additions == Some(0) && file.deletions == Some(0) {
        match file.kind {
            deepagent_runtime::checkpoint::MutationKind::Created => Some(Vec::new()),
            deepagent_runtime::checkpoint::MutationKind::Deleted => None,
            _ => return Err(CoreError::invalid("本轮差异记录为空，无法安全撤销")),
        }
    } else {
        // Standard unified headers store literal paths, whereas Git's extended
        // headers quote them. Verify ownership, then use a fixed scratch path;
        // all hunk parsing/application remains in libgit2, including CRLF/EOF.
        let deleted = matches!(
            file.kind,
            deepagent_runtime::checkpoint::MutationKind::Deleted
        );
        let old = if before.is_some() {
            format!("a/{}", file.path)
        } else {
            "/dev/null".into()
        };
        let new = if deleted {
            "/dev/null".into()
        } else {
            format!("b/{}", file.path)
        };
        let prefix = format!("--- {old}\n+++ {new}\n");
        let hunks = text
            .strip_prefix(&prefix)
            .ok_or_else(|| CoreError::invalid("差异文件路径与本轮快照不匹配"))?;
        let mode = if before.is_none() {
            "new file mode 100644\n"
        } else if deleted {
            "deleted file mode 100644\n"
        } else {
            ""
        };
        let extended = format!(
            "diff --git a/file b/file\n{mode}--- {}\n+++ {}\n{hunks}",
            if before.is_some() {
                "a/file"
            } else {
                "/dev/null"
            },
            if deleted { "/dev/null" } else { "b/file" }
        );
        let diff = git2::Diff::from_buffer(extended.as_bytes()).map_err(git_error)?;
        if diff.deltas().len() != 1
            || diff.deltas().any(|d| {
                [d.old_file(), d.new_file()]
                    .iter()
                    .any(|f| f.path().is_some_and(|p| p != Path::new("file")))
            })
        {
            return Err(CoreError::invalid("差异文件路径与本轮快照不匹配"));
        }
        let applied = repo.apply_to_tree(&tree, &diff, None).map_err(git_error)?;
        applied
            .get_path(Path::new("file"), 0)
            .map(|entry| {
                repo.find_blob(entry.id)
                    .map(|blob| blob.content().to_vec())
                    .map_err(git_error)
            })
            .transpose()?
    };
    if current != after.as_deref() {
        return Err(CoreError::invalid(format!(
            "{} 存在后续修改，未覆盖任何文件",
            file.path
        )));
    }
    Ok(())
}

fn io_error(error: std::io::Error) -> CoreError {
    CoreError::other(error.to_string())
}
fn git_error(error: git2::Error) -> CoreError {
    CoreError::other(format!("Git SDK 快照校验失败：{error}"))
}
