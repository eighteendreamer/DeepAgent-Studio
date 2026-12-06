//! Explicit retries are ordinary kernel runs, with no planning/model turn.
use super::*;
use crate::git_integration::{GitIntegrationQueue, IntegrationEntry};
use deepagent_core::{clock::SystemClock, SessionMode};
use deepagent_persistence::run_store::RunStore;
use deepagent_session::Session;
use std::path::Path;

impl ChatService {
    pub async fn validate_git_integration<F, A>(
        &self,
        path: &Path,
        id: &str,
        reviewed_revision: &str,
        run_id: &str,
        on_event: F,
        on_approval: A,
    ) -> Result<IntegrationEntry>
    where
        F: Fn(RuntimeEvent) + Send + 'static,
        A: Fn(ApprovalRequestDto) + Send + Sync + 'static,
    {
        if run_id.is_empty() || run_id.len() > 128 || RunStore::new(&self.db).get(run_id)?.is_some()
        {
            return Err(CoreError::invalid("验证运行标识无效或已使用"));
        }
        let db = self.db.clone();
        let project = path.to_path_buf();
        let delivery = id.to_owned();
        let revision = reviewed_revision.to_owned();
        let (queue, candidate, steps) = tokio::task::spawn_blocking(move || {
            let queue = Arc::new(GitIntegrationQueue::for_project(db, &project)?);
            let candidate = queue.validation_candidate(&delivery, &revision)?;
            let steps = crate::completion_plan::discover_steps(&candidate.path);
            if steps.is_empty() {
                return Err(CoreError::invalid(
                    "未识别到构建检查方案；请在候选目录中手动验证",
                ));
            }
            Ok((queue, candidate, steps))
        })
        .await
        .map_err(|error| CoreError::other(format!("validation preparation worker: {error}")))??;
        // Session identity is bound to the candidate, never the active chat or
        // the selected project. Output artifacts stay in the host's data root.
        let session_id = Session::create_in_project(
            &self.db,
            &SystemClock,
            Some("Git 组合验证"),
            SessionMode::Normal,
            candidate.path.to_str(),
        )?
        .id()
        .to_string();
        self.coordinator.admit(run_id, &session_id)?;
        let registration = self.coordinator.take_admission(run_id)?;
        let result = self
            .run_assembler()
            .execute_git_validation(
                crate::run_assembler::GitValidationRun {
                    queue: queue.clone(),
                    id: id.into(),
                    candidate,
                    project: path.to_path_buf(),
                    steps,
                    run_id: run_id.into(),
                    session_id: session_id.clone(),
                },
                &registration,
                on_event,
                on_approval,
            )
            .await;
        let completion = crate::run_assembler::finish_admitted_run(
            &self.db,
            run_id,
            session_id,
            &registration.cancellation(),
            result,
        );
        let row = queue
            .list()?
            .into_iter()
            .find(|row| row.id == id)
            .ok_or_else(|| CoreError::not_found("integration item"))?;
        // Failed checks are valid results, while admission/policy/storage
        // failures without evidence must still surface their original error.
        if !matches!(&completion, Err(CoreError::Persistence(_)))
            && row.verification.as_ref().and_then(|v| v.run_id.as_deref()) == Some(run_id)
        {
            return Ok(row);
        }
        completion?;
        Err(CoreError::other("验证未生成结果，请查看运行记录"))
    }
}
