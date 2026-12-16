//! A schedule occurrence is one normal prepared admission, not another executor.
use super::*;
use deepagent_persistence::run_store::{RunStore, ScheduledRunOrigin};
use deepagent_runtime::schedule::{DispatchReceipt, ScheduledOccurrence, ScheduledTask};

impl ChatService {
    pub(crate) fn validate_scheduled_project(
        &self,
        execution: &crate::AutomationExecution,
    ) -> Result<()> {
        if let Some(path) = &execution.project {
            let root = std::path::Path::new(path);
            let projects = self
                .projects
                .as_ref()
                .ok_or_else(|| CoreError::invalid("项目服务不可用"))?;
            if !root.is_absolute() || !projects.registered_paths()?.contains(path) || !root.is_dir()
            {
                return Err(CoreError::invalid("任务项目已移除或目录不可用，请重新选择"));
            }
        }
        Ok(())
    }

    pub(crate) fn scheduled_overrides(
        &self,
        execution: &crate::AutomationExecution,
    ) -> Result<HarnessRunOverrides> {
        self.validate_scheduled_project(execution)?;
        let mut overrides = HarnessRunOverrides {
            permission_profile: execution.read_only.then(|| "read_only".into()),
            ..Default::default()
        };
        if let Some(route) = &execution.model {
            let effort = route.reasoning_effort.as_deref().unwrap_or("auto");
            let settings = self
                .settings
                .load()?
                .ok_or_else(|| CoreError::invalid("模型设置未初始化"))?;
            crate::model_runtime::resolve_run_model(
                &self.db,
                &settings,
                Some(&route.provider_id),
                Some(&route.model_name),
                Some(effort),
            )
            .map_err(|error| {
                CoreError::invalid(format!("任务模型或推理强度不可用，请重新选择：{error}"))
            })?;
            overrides.provider = Some(route.provider_id.clone());
            overrides.model = Some(route.model_name.clone());
            overrides.reasoning_effort = Some(effort.to_owned());
        }
        Ok(overrides)
    }

    fn scheduled_session(
        &self,
        id: &str,
        execution: &crate::AutomationExecution,
    ) -> Result<String> {
        let project = match &execution.project {
            Some(path) => Some(path.clone()),
            None => {
                crate::run_assembler::resolve_run_location(
                    &self.db,
                    self.projects.as_deref(),
                    &self.workspace,
                    None,
                )?
                .1
            }
        };
        if execution.reuse_session {
            if let Some((last, _)) = RunStore::new(&self.db)
                .scheduled_history(id, None, 1)?
                .pop()
            {
                let sessions = deepagent_persistence::event_store::EventStore::new(&self.db);
                if sessions
                    .get_session(last.session_id.parse()?)?
                    .is_some_and(|session| {
                        session.project == project
                            && session.ended_at.is_none()
                            && session.mode == deepagent_core::SessionMode::Normal
                    })
                {
                    return Ok(last.session_id);
                }
            }
        }
        let session = deepagent_session::Session::create_in_project(
            &self.db,
            &deepagent_core::clock::SystemClock,
            None,
            deepagent_core::SessionMode::Normal,
            project.as_deref(),
        )?;
        Ok(session.id().to_string())
    }

    /// Caller holds the scheduler's stable file lease. An existing admission
    /// (active, interrupted, failed or completed) is reconciled, never executed
    /// again. Startup recovery remains the existing RunStore/Kernel boundary.
    pub(crate) fn admit_scheduled(
        &self,
        task: &ScheduledTask,
        occurrence: &ScheduledOccurrence,
    ) -> Result<(
        DispatchReceipt,
        Option<crate::run_assembler::PreparedChatRun>,
    )> {
        if let Some(origin) = RunStore::new(&self.db).scheduled_origin(&occurrence.run_id)? {
            if origin.task_id != task.id
                || origin.schedule_anchor_ms != occurrence.schedule_anchor_ms
                || origin.scheduled_for != occurrence.scheduled_for
            {
                return Err(CoreError::Persistence(
                    "scheduled admission identity conflict; do not redispatch".into(),
                ));
            }
            tracing::info!(run_id = %occurrence.run_id, task_id = %task.id, "reconciled existing scheduled admission without redispatch");
            return Ok((
                DispatchReceipt {
                    accepted_at_ms: origin.accepted_at_ms,
                },
                None,
            ));
        }
        let defaults = crate::AutomationExecution::default();
        let execution = task
            .automation
            .as_ref()
            .map(|a| &a.execution)
            .unwrap_or(&defaults);
        let overrides = self.scheduled_overrides(execution)?;
        let session_id = self.scheduled_session(&task.id, execution)?;
        let origin = ScheduledRunOrigin {
            version: 1,
            occurrence_id: occurrence.run_id.clone(),
            task_id: task.id.clone(),
            schedule_anchor_ms: occurrence.schedule_anchor_ms,
            scheduled_for: occurrence.scheduled_for.clone(),
            accepted_at_ms: occurrence.polled_at_ms,
        };
        let mut prepared = self
            .admit_prepared_chat(
                &occurrence.run_id,
                &session_id,
                Some(&task.prompt),
                None,
                Some(&origin),
                overrides,
                None,
            )?
            .ok_or_else(|| CoreError::invalid("scheduled prepared admission was rejected"))?;
        prepared.scheduled = true;
        Ok((
            DispatchReceipt {
                accepted_at_ms: origin.accepted_at_ms,
            },
            Some(prepared),
        ))
    }
}
