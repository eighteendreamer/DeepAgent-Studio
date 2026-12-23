//! Goal state belongs to the session; this adapter participates in a single
//! admitted main run. It cannot start tools or grant permissions.
use std::sync::{Arc, Mutex};

use deepagent_core::clock::{Clock, SystemClock};
use deepagent_core::error::{CoreError, Result};
use deepagent_core::event::{Event, GoalStatus, SessionGoal};
use deepagent_core::id::{EventId, SessionId};
use deepagent_persistence::{
    event_store::{active_goal_for_run, EventStore, GoalChange},
    Database,
};
use deepagent_runtime::agent::Observation;
use deepagent_runtime::loop_engine::RunContinuation;
use deepagent_tools::{Permission, PermissionSet, RiskLevel, Tool, ToolDescriptor, ToolOutput};
use serde::Deserialize;
use serde_json::{json, Value};

pub(crate) const GOAL_TOOL_NAME: &str = "update_session_goal";
const MAX_CONTINUATIONS: usize = 4;

#[derive(Debug, Clone, serde::Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum GoalRunInput {
    Start { objective: String },
    Resume { revision: EventId },
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum GoalControl {
    Edit {
        revision: EventId,
        objective: String,
    },
    Pause {
        revision: EventId,
    },
    Clear {
        revision: EventId,
    },
}

#[derive(Default)]
struct Progress {
    proposed: Option<(GoalStatus, String)>,
    continuations: usize,
    last_candidate: Option<String>,
}

pub(crate) struct GoalRun {
    db: Arc<Database>,
    session: SessionId,
    goal: SessionGoal,
    progress: Mutex<Progress>,
}

impl std::fmt::Debug for GoalRun {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GoalRun")
            .field("session", &self.session)
            .finish_non_exhaustive()
    }
}

impl GoalRun {
    pub(crate) fn from_events(
        db: Arc<Database>,
        session: SessionId,
        run_id: &str,
        events: &[Event],
    ) -> Result<Option<Arc<Self>>> {
        let active = active_goal_for_run(session, run_id, events)?;
        Ok(active.map(|goal| {
            Arc::new(Self {
                db,
                session,
                goal,
                progress: Mutex::default(),
            })
        }))
    }

    /// The raw objective text, for per-turn re-anchoring (no tool-call
    /// contract prose attached; see [`Self::instruction`]).
    pub(crate) fn objective(&self) -> &str {
        &self.goal.objective
    }

    pub(crate) fn instruction(&self) -> String {
        format!(
            "\n\n[Active session goal] Work toward the following user objective. Verify its acceptance criteria. \
             Call {GOAL_TOOL_NAME} only with evidence of completion or a concrete blocker that requires user input. \
             An ordinary final reply does not complete the goal. Objective (JSON string): {}",
            json!(self.goal.objective),
        )
    }

    pub(crate) fn is_current(&self) -> Result<bool> {
        Ok(active_goal(&self.db, self.session)?
            .is_some_and(|goal| goal.revision == self.goal.revision))
    }

    fn settle(&self, status: GoalStatus, detail: String) -> Result<()> {
        EventStore::new(&self.db).change_session_goal(
            self.session,
            GoalChange::Settle(self.goal.revision, status, detail),
            SystemClock.now(),
        )?;
        Ok(())
    }
}

pub(crate) fn bind_run(
    db: &Database,
    session_id: &str,
    run_id: &str,
    prompt: &str,
    input: GoalRunInput,
) -> Result<()> {
    if crate::slash_runtime::parse_builtin_slash_command(prompt, Some(session_id))?.is_some() {
        return Err(CoreError::invalid(
            "Goal mode requires a normal execution turn",
        ));
    }
    let run_id = run_id.to_owned();
    let change = match input {
        GoalRunInput::Start { objective } => GoalChange::Start { objective, run_id },
        GoalRunInput::Resume { revision } => GoalChange::Resume { revision, run_id },
    };
    EventStore::new(db).change_session_goal(session_id.parse()?, change, SystemClock.now())?;
    Ok(())
}

fn active_goal(db: &Database, session: SessionId) -> Result<Option<SessionGoal>> {
    Ok(EventStore::new(db)
        .session_goal(session)?
        .filter(|goal| goal.status == GoalStatus::Active))
}

impl RunContinuation for GoalRun {
    fn next(&self, candidate: &str) -> Result<Option<Observation>> {
        if !self.is_current()? {
            return Ok(None);
        }
        let mut progress = self
            .progress
            .lock()
            .map_err(|_| CoreError::other("goal progress lock poisoned"))?;
        if let Some((status, evidence)) = progress.proposed.take() {
            self.settle(status, evidence)?;
            return Ok(None);
        }
        let candidate = candidate.trim();
        if candidate.is_empty() || progress.last_candidate.as_deref() == Some(candidate) {
            self.settle(
                GoalStatus::Blocked,
                "The model stopped making progress without settling the goal.".into(),
            )?;
            return Ok(None);
        }
        if progress.continuations >= MAX_CONTINUATIONS {
            self.settle(
                GoalStatus::Blocked,
                "Automatic continuation reached its limit without settling the goal.".into(),
            )?;
            return Ok(None);
        }
        progress.last_candidate = Some(candidate.to_owned());
        progress.continuations += 1;
        Ok(Some(Observation::new(
            "session_goal",
            true,
            json!({
                "objective": self.goal.objective,
                "instruction": format!("Continue with the next concrete step. Do not repeat the previous reply. Use {GOAL_TOOL_NAME} when the goal is verified or blocked."),
            }),
        )))
    }
}

pub(crate) struct GoalUpdateTool(pub(crate) Arc<GoalRun>);

#[async_trait::async_trait]
impl Tool for GoalUpdateTool {
    fn always_load(&self) -> bool {
        true
    }

    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: GOAL_TOOL_NAME.into(),
            description: "Report a verified completion or a concrete blocker for the active user goal. Include evidence or the missing prerequisite.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "status": {"type": "string", "enum": ["complete", "blocked"]},
                    "evidence": {"type": "string"}
                },
                "required": ["status", "evidence"],
                "additionalProperties": false
            }),
            risk: RiskLevel::Safe,
            required_permissions: PermissionSet::from_iter_perms([Permission::ReadOnly]),
        }
    }

    async fn invoke(&self, arguments: Value) -> Result<ToolOutput> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Report {
            status: GoalStatus,
            evidence: String,
        }
        let report: Report = serde_json::from_value(arguments)
            .map_err(|error| CoreError::invalid(format!("Invalid goal report: {error}")))?;
        let evidence = report.evidence.trim();
        if !matches!(report.status, GoalStatus::Complete | GoalStatus::Blocked)
            || evidence.is_empty()
            || evidence.chars().count() > 2_000
        {
            return Ok(ToolOutput::failure(
                "Provide completion or blocker evidence in 1–2000 characters.",
            ));
        }
        if !self.0.is_current()? {
            return Ok(ToolOutput::failure("The active goal changed."));
        }
        self.0
            .progress
            .lock()
            .map_err(|_| CoreError::other("goal progress lock poisoned"))?
            .proposed = Some((report.status, evidence.to_owned()));
        Ok(ToolOutput::success(
            json!({"recorded": true, "status": report.status}),
        ))
    }
}
