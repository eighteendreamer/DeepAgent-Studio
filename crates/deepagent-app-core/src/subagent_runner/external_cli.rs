use super::*;
use crate::agent_cli::AgentCliCallbacks;
use deepagent_tools::ToolExecutionContext;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Mutex,
};

struct Callbacks {
    gate: Option<Arc<dyn deepagent_runtime::ApprovalGate>>,
    id: String,
    db: Arc<Database>,
    session_id: deepagent_core::id::SessionId,
    count: AtomicUsize,
    error: Mutex<Option<String>>,
}

#[async_trait::async_trait]
impl AgentCliCallbacks for Callbacks {
    async fn approve(&self, _call_id: &str, tool: &str, arguments: serde_json::Value) -> bool {
        let Some(gate) = &self.gate else {
            return false;
        };
        gate.request(deepagent_runtime::ApprovalRequest {
            call_id: format!("{}:{}", self.id, deepagent_core::id::EventId::new()),
            tool: format!(
                "external_cli:{}",
                tool.chars().take(128).collect::<String>()
            ),
            reason: "External CLI requested an individual tool permission; no session-wide grant"
                .into(),
            risk: "high".into(),
            arguments: deepagent_core::redaction::scrub_secrets_value(arguments),
        })
        .await
        .is_allowed()
    }
    fn progress(&self, stage: &str, detail: &str) {
        if stage != "result" && self.count.fetch_add(1, Ordering::Relaxed) >= 128 {
            return;
        }
        let content = deepagent_core::redaction::scrub_secret_literals(
            &detail
                .chars()
                .take(if stage == "result" {
                    256 * 1024
                } else {
                    16_000
                })
                .collect::<String>(),
        );
        let result =
            Session::recover(&self.db, &SystemClock, self.session_id).and_then(|mut session| {
                session.append_response_item(ResponseInputItem::Message {
                    role: "assistant".into(),
                    content: format!("[{stage}] {content}"),
                })
            });
        if let Err(error) = result {
            *self.error.lock().unwrap_or_else(|p| p.into_inner()) = Some(error.to_string());
        }
    }
}

impl ChatSubagentRunner {
    pub(super) fn admit_external_cli(
        &self,
        request: &deepagent_builtins::SubagentRequest,
    ) -> Result<()> {
        if request.cli_id.is_none() {
            return Ok(());
        }
        if !self.external_cli_allowed
            || !self.bash_full_access
            || self.local_execution_mode != crate::settings::LocalExecutionMode::Direct
        {
            return Err(CoreError::invalid("External CLI requires a local FullAccess task with Direct execution, no explicit sandbox and no untranslatable custom permission rules; current constraints are preserved"));
        }
        if request.subagent_type.is_some()
            || !request.allowed_tools.is_empty()
            || request.fork
            || !request.skills.is_empty()
            || request.effort.is_some()
            || request.schema.is_some()
        {
            return Err(CoreError::invalid("External CLI does not support native profiles, tool allowlists, fork, skills, effort or schema overrides"));
        }
        Ok(())
    }
    pub(super) async fn run_external_cli(
        &self,
        request: deepagent_builtins::SubagentRequest,
        cancel: Option<Arc<AtomicBool>>,
        cancel_token: Option<CancellationToken>,
        root: &Path,
        tracked: &mut TrackedSubagent<'_>,
    ) -> Result<deepagent_builtins::SubagentOutcome> {
        self.admit_external_cli(&request)?;
        let id = request
            .cli_id
            .as_deref()
            .ok_or_else(|| CoreError::invalid("missing CLI id"))?;
        let service = self
            .host
            .agent_cli_service()
            .ok_or_else(|| CoreError::invalid("CLI management is not configured"))?;
        let db = Arc::new(Database::open_in_memory()?);
        let mut session = Session::create(&db, &SystemClock, None)?;
        session.append_response_item(ResponseInputItem::Message {
            role: "user".into(),
            content: request.prompt.clone(),
        })?;
        let session_id = session.id();
        tracked.surface = Some(crate::context_runtime::SessionSurfaceStore {
            db: db.clone(),
            session_id,
        });
        if tracked.persist {
            tracked.view = Some(self.views.insert(
                &tracked.id,
                &self.parent_run_id,
                &request.prompt,
                db.clone(),
                session_id,
                0,
            ));
        }
        let callbacks = Arc::new(Callbacks {
            gate: self.parent_approvals.get().cloned(),
            id: tracked.id.clone(),
            db,
            session_id,
            count: AtomicUsize::new(0),
            error: Mutex::new(None),
        });
        let context = ToolExecutionContext::from_token_and_flag(
            cancel_token.unwrap_or_default().child_token(),
            cancel.unwrap_or_else(|| Arc::new(AtomicBool::new(false))),
        )
        .with_timeout(
            deepagent_runtime::RuntimeConfig::default()
                .task_timeout
                .unwrap_or(ToolExecutionContext::DEFAULT_TIMEOUT),
        );
        let result = service
            .execute(
                id,
                root,
                &request.prompt,
                request.model,
                callbacks.clone(),
                context.clone(),
            )
            .await;
        tracked.execution_cancelled = context.is_cancelled();
        if let Ok(outcome) = &result {
            callbacks.progress("result", &outcome.result);
        }
        if let Some(error) = callbacks
            .error
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
        {
            return Err(CoreError::Persistence(format!(
                "external CLI transcript: {error}"
            )));
        }
        result
    }
}
