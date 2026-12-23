//! Durable self-management planning primitives.
//!
//! The planner is deliberately independent from concrete MCP, resource and
//! updater implementations. It owns scope validation, lifecycle transitions,
//! step construction and the redacted memory candidate that can be handed to
//! the existing knowledge vault after a verified operation.

use deepagent_core::error::{CoreError, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const PLAN_VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManagementScope {
    Global,
    Project,
    AllProjects,
    SelectedProjects(Vec<String>),
    Resource(String),
    System,
}

impl ManagementScope {
    pub fn parse(raw: Option<&str>) -> Result<Self> {
        let value = raw
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("global");
        match value {
            "global" => Ok(Self::Global),
            "project" => Ok(Self::Project),
            "all_projects" | "all-projects" => Ok(Self::AllProjects),
            "system" => Ok(Self::System),
            value if value.starts_with("resource:") && value.len() > "resource:".len() => {
                Ok(Self::Resource(value["resource:".len()..].to_owned()))
            }
            value if value.starts_with("projects:") => {
                let ids = value["projects:".len()..]
                    .split(',')
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>();
                if ids.is_empty() {
                    Err(CoreError::invalid("selected project scope requires at least one project"))
                } else {
                    Ok(Self::SelectedProjects(ids))
                }
            }
            _ => Err(CoreError::invalid(
                "invalid management scope; expected global, project, all_projects, system, resource:<id> or projects:<ids>",
            )),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Global => "global".into(),
            Self::Project => "project".into(),
            Self::AllProjects => "all_projects".into(),
            Self::SelectedProjects(ids) => format!("projects:{}", ids.join(",")),
            Self::Resource(id) => format!("resource:{id}"),
            Self::System => "system".into(),
        }
    }

    pub fn is_project_wide(&self) -> bool {
        matches!(
            self,
            Self::Project | Self::AllProjects | Self::SelectedProjects(_)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManagementState {
    Proposed,
    WaitingForClarification,
    WaitingForApproval,
    Running,
    Paused,
    Retrying,
    Succeeded,
    Failed,
    RolledBack,
    Cancelled,
}

impl ManagementState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Proposed => "proposed",
            Self::WaitingForClarification => "waiting_for_clarification",
            Self::WaitingForApproval => "waiting_for_approval",
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Retrying => "retrying",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::RolledBack => "rolled_back",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn can_transition(self, next: Self) -> bool {
        use ManagementState::*;
        matches!(
            (self, next),
            (Proposed, WaitingForClarification)
                | (Proposed, WaitingForApproval)
                | (Proposed, Running)
                | (WaitingForClarification, Proposed)
                | (WaitingForApproval, Running)
                | (WaitingForApproval, Cancelled)
                | (Running, Paused)
                | (Running, Retrying)
                | (Running, Succeeded)
                | (Running, Failed)
                | (Running, Cancelled)
                | (Paused, Running)
                | (Paused, Cancelled)
                | (Retrying, Running)
                | (Retrying, Failed)
                | (Failed, Retrying)
                | (Failed, RolledBack)
                | (Failed, Cancelled)
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManagementStep {
    pub id: String,
    pub kind: String,
    pub state: String,
    pub retryable: bool,
    pub attempts: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManagementPlan {
    pub version: u32,
    pub plan_id: String,
    pub operation: String,
    pub scope: ManagementScope,
    pub state: ManagementState,
    pub steps: Vec<ManagementStep>,
    pub supports: PlanSupports,
    pub memory_query: String,
    #[serde(default)]
    pub current_step: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub before: Option<Value>,
    #[serde(default)]
    pub after: Option<Value>,
    #[serde(default)]
    pub diff: Option<Value>,
    #[serde(default)]
    pub request: Value,
    #[serde(default)]
    pub checkpoint_id: Option<String>,
    #[serde(default)]
    pub outputs: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanSupports {
    pub clarification: bool,
    pub approval: bool,
    pub pause: bool,
    pub resume: bool,
    pub cancel: bool,
    pub retry: bool,
    pub rollback: bool,
    pub diff: bool,
    pub memory_capture: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManagementMemoryCandidate {
    pub title: String,
    pub body: String,
    pub tier: String,
    pub tags: Vec<String>,
    pub importance: f32,
    pub scope: String,
}

pub fn allowed_operations() -> [&'static str; 6] {
    ["mcp", "config", "resource", "backup", "update", "diagnosis"]
}

pub fn allowed_scopes() -> [&'static str; 6] {
    [
        "global",
        "project",
        "all_projects",
        "selected_projects",
        "resource:<id>",
        "system",
    ]
}

#[cfg(test)]
pub fn build_plan(
    operation: &str,
    scope: Option<&str>,
    plan_id: String,
    related_memories: Vec<Value>,
) -> Result<ManagementPlan> {
    build_plan_with_request(
        operation,
        scope,
        plan_id,
        related_memories,
        Value::Object(Default::default()),
    )
}

pub fn build_plan_with_request(
    operation: &str,
    scope: Option<&str>,
    plan_id: String,
    related_memories: Vec<Value>,
    request: Value,
) -> Result<ManagementPlan> {
    if !allowed_operations().contains(&operation) {
        return Err(CoreError::invalid("unsupported management operation"));
    }
    let scope = ManagementScope::parse(scope)?;
    let mut steps = vec![
        ManagementStep {
            id: "inspect".into(),
            kind: "dependency_check".into(),
            state: "pending".into(),
            retryable: true,
            attempts: 0,
        },
        ManagementStep {
            id: "snapshot".into(),
            kind: "backup".into(),
            state: "pending".into(),
            retryable: false,
            attempts: 0,
        },
        ManagementStep {
            id: "apply".into(),
            kind: operation.into(),
            state: "pending".into(),
            retryable: true,
            attempts: 0,
        },
        ManagementStep {
            id: "verify".into(),
            kind: "readback".into(),
            state: "pending".into(),
            retryable: true,
            attempts: 0,
        },
        ManagementStep {
            id: "rollback".into(),
            kind: "restore_on_failure".into(),
            state: "pending".into(),
            retryable: true,
            attempts: 0,
        },
        ManagementStep {
            id: "memory".into(),
            kind: "memory_candidate".into(),
            state: "pending".into(),
            retryable: true,
            attempts: 0,
        },
    ];
    if operation == "diagnosis" {
        steps.retain(|step| step.id != "snapshot" && step.id != "rollback");
    }
    let mut query = format!("{operation} {}", scope.label());
    for memory in related_memories {
        if let Some(title) = memory.get("title").and_then(Value::as_str) {
            query.push(' ');
            query.push_str(title);
        }
    }
    Ok(ManagementPlan {
        version: PLAN_VERSION,
        plan_id,
        operation: operation.into(),
        scope,
        state: ManagementState::Proposed,
        steps,
        supports: PlanSupports {
            clarification: true,
            approval: operation != "diagnosis",
            pause: true,
            resume: true,
            cancel: true,
            retry: true,
            rollback: operation != "diagnosis",
            diff: true,
            memory_capture: true,
        },
        memory_query: query,
        current_step: None,
        error: None,
        before: None,
        after: None,
        diff: None,
        request,
        checkpoint_id: None,
        outputs: Vec::new(),
    })
}

pub fn transition(plan: &mut ManagementPlan, next: ManagementState) -> Result<()> {
    if plan.state == next {
        return Ok(());
    }
    if !plan.state.can_transition(next) {
        return Err(CoreError::invalid(format!(
            "invalid management transition {} -> {}",
            plan.state.label(),
            next.label()
        )));
    }
    plan.state = next;
    Ok(())
}

pub fn plan_to_value(plan: &ManagementPlan, related_memories: Vec<Value>) -> Value {
    json!({
        "version": plan.version,
        "state": plan.state.label(),
        "plan_id": plan.plan_id,
        "operation": plan.operation,
        "scope": plan.scope.label(),
        "steps": plan.steps,
        "supports": plan.supports,
        "memoryQuery": plan.memory_query,
        "currentStep": plan.current_step,
        "error": plan.error,
        "before": plan.before,
        "after": plan.after,
        "diff": plan.diff,
        "request": plan.request,
        "checkpointId": plan.checkpoint_id,
        "outputs": plan.outputs,
        "relatedMemories": related_memories,
        "execution": "run each step through existing self-management tools and append lifecycle events",
    })
}

/// Rehydrate a plan from a persisted event. The parser accepts both the
/// original snake-case fields and the camelCase projection used by the tool.
pub fn plan_from_value(value: &Value) -> Result<ManagementPlan> {
    let scope = ManagementScope::parse(value.get("scope").and_then(Value::as_str))?;
    let state = match value
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or("proposed")
    {
        "proposed" => ManagementState::Proposed,
        "waiting_for_clarification" | "needs_clarification" => {
            ManagementState::WaitingForClarification
        }
        "waiting_for_approval" => ManagementState::WaitingForApproval,
        "running" => ManagementState::Running,
        "paused" => ManagementState::Paused,
        "retrying" => ManagementState::Retrying,
        "succeeded" => ManagementState::Succeeded,
        "failed" => ManagementState::Failed,
        "rolled_back" => ManagementState::RolledBack,
        "cancelled" => ManagementState::Cancelled,
        other => {
            return Err(CoreError::invalid(format!(
                "invalid management state {other}"
            )))
        }
    };
    let steps = value
        .get("steps")
        .and_then(Value::as_array)
        .ok_or_else(|| CoreError::invalid("management plan has no steps"))?
        .iter()
        .map(|step| {
            serde_json::from_value(step.clone())
                .map_err(|_| CoreError::invalid("management plan contains an invalid step"))
        })
        .collect::<Result<Vec<ManagementStep>>>()?;
    let supports = value
        .get("supports")
        .cloned()
        .ok_or_else(|| CoreError::invalid("management plan has no supports"))?;
    Ok(ManagementPlan {
        version: value.get("version").and_then(Value::as_u64).unwrap_or(1) as u32,
        plan_id: value
            .get("plan_id")
            .or_else(|| value.get("planId"))
            .and_then(Value::as_str)
            .ok_or_else(|| CoreError::invalid("management plan has no plan id"))?
            .to_owned(),
        operation: value
            .get("operation")
            .and_then(Value::as_str)
            .ok_or_else(|| CoreError::invalid("management plan has no operation"))?
            .to_owned(),
        scope,
        state,
        steps,
        supports: serde_json::from_value(supports)
            .map_err(|_| CoreError::invalid("management plan has invalid supports"))?,
        memory_query: value
            .get("memoryQuery")
            .or_else(|| value.get("memory_query"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        current_step: value
            .get("currentStep")
            .or_else(|| value.get("current_step"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        error: value
            .get("error")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        before: value.get("before").cloned().filter(|v| !v.is_null()),
        after: value.get("after").cloned().filter(|v| !v.is_null()),
        diff: value.get("diff").cloned().filter(|v| !v.is_null()),
        request: value.get("request").cloned().unwrap_or_else(|| json!({})),
        checkpoint_id: value
            .get("checkpointId")
            .or_else(|| value.get("checkpoint_id"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        outputs: value
            .get("outputs")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
    })
}

pub fn mark_running(plan: &mut ManagementPlan, step_id: &str) -> Result<()> {
    if plan.state != ManagementState::Running {
        transition(plan, ManagementState::Running)?;
    }
    let step = plan
        .steps
        .iter_mut()
        .find(|step| step.id == step_id)
        .ok_or_else(|| CoreError::invalid("unknown management step"))?;
    if matches!(step.state.as_str(), "succeeded" | "skipped") {
        return Err(CoreError::invalid("management step is already complete"));
    }
    step.state = "running".into();
    step.attempts = step.attempts.saturating_add(1);
    plan.current_step = Some(step_id.to_owned());
    Ok(())
}

pub fn mark_step_succeeded(
    plan: &mut ManagementPlan,
    step_id: &str,
    before: Option<Value>,
    after: Option<Value>,
) -> Result<()> {
    if plan.state != ManagementState::Running {
        return Err(CoreError::invalid("management plan is not running"));
    }
    let step = plan
        .steps
        .iter_mut()
        .find(|step| step.id == step_id)
        .ok_or_else(|| CoreError::invalid("unknown management step"))?;
    if step.state != "running" {
        return Err(CoreError::invalid("management step is not running"));
    }
    step.state = "succeeded".into();
    plan.before = before.or_else(|| plan.before.clone());
    plan.after = after.or_else(|| plan.after.clone());
    if let (Some(before), Some(after)) = (&plan.before, &plan.after) {
        plan.diff = Some(json!({"changed": before != after, "before": before, "after": after}));
    }
    // Rollback is a failure path. Once verification succeeds it must be
    // explicitly skipped so the normal path can reach the memory step and a
    // plan can become terminal. Keeping it pending made every successful plan
    // look unfinished.
    if step_id == "verify" {
        if let Some(rollback) = plan.steps.iter_mut().find(|step| step.id == "rollback") {
            rollback.state = "skipped".into();
        }
    }
    plan.current_step = plan
        .steps
        .iter()
        .find(|step| step.state == "pending")
        .map(|step| step.id.clone());
    if plan
        .steps
        .iter()
        .all(|step| matches!(step.state.as_str(), "succeeded" | "skipped"))
    {
        transition(plan, ManagementState::Succeeded)?;
    }
    Ok(())
}

pub fn mark_step_failed(plan: &mut ManagementPlan, step_id: &str, error: &str) -> Result<()> {
    if plan.state != ManagementState::Running {
        return Err(CoreError::invalid("management plan is not running"));
    }
    let step = plan
        .steps
        .iter_mut()
        .find(|step| step.id == step_id)
        .ok_or_else(|| CoreError::invalid("unknown management step"))?;
    if step.state != "running" {
        return Err(CoreError::invalid("management step is not running"));
    }
    step.state = "failed".into();
    plan.error = Some(redact_text(error));
    transition(plan, ManagementState::Failed)
}

pub fn pause(plan: &mut ManagementPlan) -> Result<()> {
    transition(plan, ManagementState::Paused)
}

pub fn resume(plan: &mut ManagementPlan) -> Result<()> {
    transition(plan, ManagementState::Running)
}

pub fn cancel(plan: &mut ManagementPlan) -> Result<()> {
    transition(plan, ManagementState::Cancelled)?;
    if let Some(step_id) = &plan.current_step {
        if let Some(step) = plan.steps.iter_mut().find(|step| &step.id == step_id) {
            step.state = "cancelled".into();
        }
    }
    Ok(())
}

pub fn retry(plan: &mut ManagementPlan) -> Result<()> {
    transition(plan, ManagementState::Retrying)?;
    if let Some(step_id) = &plan.current_step {
        if let Some(step) = plan.steps.iter_mut().find(|step| &step.id == step_id) {
            if !step.retryable {
                return Err(CoreError::invalid("management step is not retryable"));
            }
            step.state = "pending".into();
        }
    }
    plan.error = None;
    transition(plan, ManagementState::Running)
}

pub fn rollback(plan: &mut ManagementPlan) -> Result<()> {
    transition(plan, ManagementState::RolledBack)?;
    for step in &mut plan.steps {
        if step.id == "rollback" {
            step.state = "succeeded".into();
        } else if step.state == "running" || step.state == "pending" {
            step.state = "skipped".into();
        }
    }
    Ok(())
}

pub fn memory_candidate(
    plan: &ManagementPlan,
    outcome: &str,
    verified: bool,
    error: Option<&str>,
) -> Option<ManagementMemoryCandidate> {
    let outcome = outcome.trim();
    if outcome.is_empty() {
        return None;
    }
    let (tier, importance, tag) = if verified && plan.state == ManagementState::Succeeded {
        ("procedural", 0.75, "management-success")
    } else if plan.state == ManagementState::RolledBack || plan.state == ManagementState::Failed {
        ("failure", 0.8, "management-failure")
    } else {
        return None;
    };
    let mut body = format!(
        "操作：{}。\n范围：{}。\n结果：{}。\n已验证：{}。",
        plan.operation,
        plan.scope.label(),
        redact_text(outcome),
        if verified { "是" } else { "否" }
    );
    if let Some(error) = error.filter(|value| !value.trim().is_empty()) {
        body.push_str("\n原因：");
        body.push_str(&redact_text(error));
    }
    Some(ManagementMemoryCandidate {
        title: format!("系统管理经验 · {} · {}", plan.operation, plan.scope.label()),
        body,
        tier: tier.into(),
        tags: vec!["self-management".into(), tag.into(), plan.operation.clone()],
        importance,
        scope: if plan.scope.is_project_wide() {
            "project".into()
        } else {
            "global".into()
        },
    })
}

fn redact_text(input: &str) -> String {
    input
        .split_whitespace()
        .map(|token| {
            let lower = token.to_ascii_lowercase();
            if lower.contains("token=")
                || lower.contains("password=")
                || lower.contains("secret=")
                || lower.contains("api_key=")
                || lower.contains("private_key=")
                || lower.contains("authorization=")
            {
                "<redacted>".to_owned()
            } else {
                token.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_supports_global_and_multi_project_targets() {
        assert_eq!(ManagementScope::parse(None).unwrap().label(), "global");
        assert_eq!(
            ManagementScope::parse(Some("all_projects"))
                .unwrap()
                .label(),
            "all_projects"
        );
        assert_eq!(
            ManagementScope::parse(Some("projects:a,b"))
                .unwrap()
                .label(),
            "projects:a,b"
        );
        assert!(ManagementScope::parse(Some("projects:")).is_err());
    }

    #[test]
    fn lifecycle_rejects_skipping_approval_and_accepts_retry_rollback() {
        let mut plan = build_plan("config", Some("global"), "p".into(), vec![]).unwrap();
        assert!(transition(&mut plan, ManagementState::Running).is_ok());
        assert!(transition(&mut plan, ManagementState::Failed).is_ok());
        assert!(transition(&mut plan, ManagementState::Retrying).is_ok());
        assert!(transition(&mut plan, ManagementState::Running).is_ok());
        assert!(transition(&mut plan, ManagementState::Failed).is_ok());
        assert!(transition(&mut plan, ManagementState::RolledBack).is_ok());
        assert!(transition(&mut plan, ManagementState::Succeeded).is_err());
    }

    #[test]
    fn diagnosis_omits_backup_and_rollback_steps() {
        let plan = build_plan("diagnosis", Some("global"), "p".into(), vec![]).unwrap();
        assert!(plan.steps.iter().all(|step| step.id != "snapshot"));
        assert!(plan.steps.iter().all(|step| step.id != "rollback"));
        assert_eq!(plan.steps.last().unwrap().id, "memory");
    }

    #[test]
    fn successful_and_failed_outcomes_become_redacted_memory_candidates() {
        let mut success = build_plan("resource", Some("global"), "p".into(), vec![]).unwrap();
        transition(&mut success, ManagementState::Running).unwrap();
        transition(&mut success, ManagementState::Succeeded).unwrap();
        let candidate =
            memory_candidate(&success, "installed with token=private-value", true, None).unwrap();
        assert_eq!(candidate.tier, "procedural");
        assert!(candidate.body.contains("<redacted>"));

        let mut failed = build_plan("update", Some("global"), "p2".into(), vec![]).unwrap();
        transition(&mut failed, ManagementState::Running).unwrap();
        transition(&mut failed, ManagementState::Failed).unwrap();
        assert_eq!(
            memory_candidate(
                &failed,
                "signature check failed",
                false,
                Some("bad token=x")
            )
            .unwrap()
            .tier,
            "failure"
        );
    }

    #[test]
    fn execution_lifecycle_is_replayable_and_captures_diff() {
        let mut plan = build_plan("config", Some("global"), "p3".to_owned(), vec![]).unwrap();
        mark_running(&mut plan, "inspect").unwrap();
        mark_step_succeeded(
            &mut plan,
            "inspect",
            Some(json!({"workspace_tools_enabled": false})),
            Some(json!({"workspace_tools_enabled": true})),
        )
        .unwrap();
        assert_eq!(plan.steps[0].state, "succeeded");
        assert_eq!(plan.current_step.as_deref(), Some("snapshot"));
        assert_eq!(plan.diff.as_ref().unwrap()["changed"], true);
        pause(&mut plan).unwrap();
        resume(&mut plan).unwrap();
        cancel(&mut plan).unwrap();
        let restored = plan_from_value(&plan_to_value(&plan, vec![])).unwrap();
        assert_eq!(restored.state, ManagementState::Cancelled);
        assert_eq!(restored.plan_id, "p3");
    }

    #[test]
    fn failed_step_can_retry_and_rollback() {
        let mut plan = build_plan("resource", Some("global"), "p4".to_owned(), vec![]).unwrap();
        mark_running(&mut plan, "apply").unwrap();
        mark_step_failed(&mut plan, "apply", "download token=private").unwrap();
        assert_eq!(plan.error.as_deref(), Some("download <redacted>"));
        retry(&mut plan).unwrap();
        assert_eq!(plan.steps[2].state, "pending");
        mark_running(&mut plan, "apply").unwrap();
        mark_step_failed(&mut plan, "apply", "still failed").unwrap();
        rollback(&mut plan).unwrap();
        assert_eq!(plan.state, ManagementState::RolledBack);
        assert_eq!(
            plan.steps
                .iter()
                .find(|s| s.id == "rollback")
                .unwrap()
                .state,
            "succeeded"
        );
    }

    #[test]
    fn verified_path_skips_rollback_and_reaches_memory() {
        let mut plan = build_plan("config", Some("global"), "p5".to_owned(), vec![]).unwrap();
        transition(&mut plan, ManagementState::Running).unwrap();
        for step_id in ["inspect", "snapshot", "apply", "verify"] {
            mark_running(&mut plan, step_id).unwrap();
            mark_step_succeeded(&mut plan, step_id, None, None).unwrap();
        }
        assert_eq!(
            plan.steps
                .iter()
                .find(|s| s.id == "rollback")
                .unwrap()
                .state,
            "skipped"
        );
        assert_eq!(plan.current_step.as_deref(), Some("memory"));
        mark_running(&mut plan, "memory").unwrap();
        mark_step_succeeded(&mut plan, "memory", None, None).unwrap();
        assert_eq!(plan.state, ManagementState::Succeeded);
    }
}
