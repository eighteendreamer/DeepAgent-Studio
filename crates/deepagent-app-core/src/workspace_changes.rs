//! User-requested read projection over existing, branch-qualified checkpoints.
use deepagent_core::error::{CoreError, Result};
use deepagent_persistence::checkpoint_store::CheckpointStore;
use deepagent_persistence::run_store::RunStore;
use deepagent_runtime::checkpoint::CheckpointFileChange;
pub use deepagent_runtime::checkpoint::CheckpointReviewDiff;
use deepagent_runtime::CheckpointManager;
use serde::{Deserialize, Serialize};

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
    pub files: Vec<CheckpointFileChange>,
}

impl AppService {
    pub fn workspace_change_turns(&self, session_id: &str) -> Result<Vec<WorkspaceChangeTurn>> {
        let records = CheckpointStore::new(self.database())
            .list_for_session_after_sequence(session_id, -1)?;
        let store = RunStore::new(self.database());
        let mut turns = records
            .into_iter()
            .take(100)
            .map(|record| {
                let files = CheckpointManager::review_files(&record)?;
                let run = store.get(&record.run_id)?;
                Ok(WorkspaceChangeTurn {
                    version: 1,
                    checkpoint_id: record.id,
                    run_id: record.run_id,
                    workspace_root: record.workspace_root,
                    created_at: run.as_ref().map_or(record.created_at, |r| r.created_at),
                    available: files.is_some(),
                    running: run.is_some_and(|r| r.finished_at.is_none()),
                    files: files.unwrap_or_default(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        turns.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| b.run_id.cmp(&a.run_id))
        });
        Ok(turns)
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
