//! Multi-agent control plane: LLM-driven plan generation + the production
//! [`deepagent_builtins::PlanExecutor`].
//!
//! This is the runtime half of the `plan_execute` tool (D1). It:
//! 1. asks the model to decompose a goal into a validated [`PlanDag`]
//!    ([`plan_dag_via_model`]) — a real, goal-tailored decomposition, not the
//!    model-free [`deepagent_planner::HeuristicPlanner`] canned template, and
//! 2. runs that DAG through [`deepagent_subagents::DagScheduler`] over
//!    [`crate::subagent_runner::DagSubagentExecutor`], i.e. the SAME sub-agent
//!    loop the `task` tool uses — one executor, not a second orchestration
//!    stack.
//!
//! Worktree isolation is owned by the scheduler (fan-out/fan-in with per-node
//! git worktrees); per-node lifecycle events reach the UI through the sub-agent
//! runner's existing `Subagent*` [`deepagent_runtime::RuntimeEvent`]s.

use async_trait::async_trait;
use serde::Deserialize;
use std::sync::Arc;

use deepagent_core::error::{CoreError, Result};
use deepagent_models::chat::ResponseRequest;
use deepagent_models::ModelClient;
use deepagent_planner::{PlanDag, PlanNode};
use deepagent_subagents::{DagScheduler, GitWorktrees};

use crate::subagent_runner::{ChatSubagentRunner, DagSubagentExecutor};

const PLAN_SYSTEM_PROMPT: &str = concat!(
    "You are the planning module of a coding agent. Decompose the user's goal into a ",
    "directed acyclic graph (DAG) of concrete, self-contained subtasks that specialized ",
    "sub-agents can each execute independently.\n",
    "Output rules (STRICT):\n",
    "- Output ONLY a JSON array. No prose, no markdown code fences.\n",
    "- Each element: {\"id\": string, \"goal\": string, \"role\": string|null, \"depends_on\": [string], \"read_only\": boolean}.\n",
    "- Set read_only=true for research, search, planning or code review that needs no writes or commands. These agents only get read/search tools. Any build/test or editing task must use false.\n",
    "- ids are short, unique, lowercase, no spaces (e.g. \"schema\", \"api\", \"review\").\n",
    "- depends_on lists ids that MUST finish before this node; keep the graph acyclic.\n",
    "- Subtasks with no ordering constraint MUST have empty depends_on so they run in parallel.\n",
    "- Prefer 2-6 nodes. Each goal must be fully self-contained: a sub-agent sees only that ",
    "goal, upstream summaries, and an isolated baseline containing upstream file outputs.\n",
);

/// One planned subtask as emitted by the model.
#[derive(Debug, Deserialize)]
struct PlannedNode {
    id: String,
    goal: String,
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    depends_on: Vec<String>,
    #[serde(default)]
    read_only: bool,
}

/// Ask the model to decompose `goal` into a validated [`PlanDag`].
///
/// Errors (rather than falling back to a canned plan) when the model output is
/// not parseable or the resulting graph is invalid, so a bad plan surfaces
/// instead of silently running the wrong work.
pub(crate) async fn plan_dag_via_model(
    client: &ModelClient,
    model: &str,
    goal: &str,
) -> Result<PlanDag> {
    let mut request = ResponseRequest::with_instructions_and_user_input(
        model.to_string(),
        PLAN_SYSTEM_PROMPT,
        format!("Goal:\n{goal}"),
    )
    .streaming()
    .with_max_output_tokens(1024);
    request.reasoning_effort = crate::model_runtime::auxiliary_reasoning_effort(client, model);
    let response = client
        .stream_response(request)
        .await?
        .into_generation_result()?;
    let planned = parse_planned_nodes(&response.output_text_projection())?;
    if planned.is_empty() {
        return Err(CoreError::invalid("planner returned no subtasks"));
    }
    let nodes = planned.into_iter().map(|planned| {
        let mut node = PlanNode::new(planned.id, planned.goal).depends_on(planned.depends_on);
        if planned.read_only {
            node = node.read_only();
        }
        if let Some(role) = planned.role.filter(|role| !role.trim().is_empty()) {
            node = node.with_role(role);
        }
        node
    });
    PlanDag::new(nodes)
}

/// Extract and parse the JSON array of planned nodes from a raw model response,
/// tolerating accidental markdown fences or surrounding prose.
fn parse_planned_nodes(text: &str) -> Result<Vec<PlannedNode>> {
    let start = text.find('[');
    let end = text.rfind(']');
    let body = match (start, end) {
        (Some(start), Some(end)) if end >= start => &text[start..=end],
        _ => {
            return Err(CoreError::invalid(
                "planner output did not contain a JSON array",
            ))
        }
    };
    serde_json::from_str::<Vec<PlannedNode>>(body)
        .map_err(|error| CoreError::invalid(format!("planner output was not valid JSON: {error}")))
}

/// The production [`PlanExecutor`](deepagent_builtins::PlanExecutor): plan a
/// goal with the model, then run the DAG over the shared sub-agent loop.
pub(crate) struct ChatPlanExecutor {
    runner: ChatSubagentRunner,
    max_concurrency: usize,
}

impl ChatPlanExecutor {
    pub(crate) fn new(runner: ChatSubagentRunner) -> Self {
        Self {
            runner,
            max_concurrency: deepagent_subagents::scheduler::DEFAULT_LAYER_CONCURRENCY,
        }
    }

    async fn verify_delivery(
        &self,
        queue: Arc<crate::git_integration::GitIntegrationQueue>,
        entry: &crate::git_integration::IntegrationEntry,
        outputs: Vec<deepagent_subagents::WorktreeOutput>,
    ) -> String {
        let id = entry.id.clone();
        let prepare_queue = queue.clone();
        let prepared = tokio::task::spawn_blocking(move || prepare_queue.prepare(&id)).await;
        let candidate = match prepared {
            Ok(Ok(row)) if row.state == "prepared" => row.candidate,
            _ => return "Candidate was not prepared; inspect task results in the Git panel. Outputs are retained.".into(),
        };
        let Some(candidate) = candidate else {
            return "Candidate is missing; outputs are retained.".into();
        };
        let steps = crate::completion_plan::discover_steps(&candidate.path);
        if steps.is_empty() {
            return "Candidate prepared; no supported verification plan was found. No combination check passed; inspect and test this exact revision before review.".into();
        }
        let (runner, controls) = match self.runner.integration_verifier(&candidate.path) {
            Ok(context) => context,
            Err(_) => return "Candidate prepared; its authorized verification context is unavailable. No combination check passed.".into(),
        };
        match queue.clone().validate(entry.id.clone(), steps, runner, controls.token()).await {
            Ok(row) => match row.verification.as_ref().map(|evidence| evidence.status.as_str()) {
                Some("passed") => match self.runner.deliver_integration(queue, &row, outputs).await {
                    Ok(result) => format!("Combination checks passed; delivery result: {result}. This is the discovered build/type-check plan, not a claim that all project tests ran."),
                    Err(error) => format!("Combination checks passed; delivery needs attention in the Git panel: {error}. Sources are retained."),
                },
                _ => "Combination verification did not pass. Candidate and sources are retained; inspect the existing run's tool results and Git panel.".into(),
            },
            Err(_) => "Combination verification could not finish; candidate and sources are retained for explicit recovery.".into(),
        }
    }
}

#[async_trait]
impl deepagent_builtins::PlanExecutor for ChatPlanExecutor {
    async fn execute_plan(&self, goal: String) -> Result<deepagent_builtins::PlanExecutionResult> {
        let worktrees = GitWorktrees::new(&self.runner.root, self.runner.worktree_base());
        let dag = plan_dag_via_model(&self.runner.client, &self.runner.model, &goal).await?;
        let target = if dag.nodes().any(|node| !node.read_only) {
            Some(worktrees.baseline_state().await?.clone())
        } else {
            None
        };
        let executor = DagSubagentExecutor::new(self.runner.clone());

        let start_time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;

        let report = DagScheduler::new(&executor, &worktrees)
            .with_max_concurrency(self.max_concurrency)
            .run(&dag)
            .await?;

        let end_time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;

        // Build DAG execution data for frontend
        let dag_execution = build_dag_execution_data(&dag, &report, start_time, end_time);

        let mut delivery = String::new();
        if report.all_succeeded {
            let inputs = dag
                .nodes()
                .filter_map(|node| report.results.get(&node.id))
                .filter_map(|result| result.output.as_ref()?.revision.clone())
                .collect::<Vec<_>>();
            if !inputs.is_empty() {
                let db = self.runner.db.clone();
                let root = self.runner.root.clone();
                let origin = self.runner.parent_run_id.clone();
                let base = self.runner.worktree_base();
                let queue = Arc::new(crate::git_integration::GitIntegrationQueue::new(
                    db, root, base,
                ));
                let enqueue_queue = queue.clone();
                let outcome = tokio::task::spawn_blocking(move || {
                    enqueue_queue.enqueue_for_baseline(
                        &origin,
                        &inputs,
                        target
                            .as_ref()
                            .ok_or_else(|| CoreError::invalid("delivery baseline missing"))?,
                    )
                })
                .await
                .map_err(|e| CoreError::other(format!("integration queue worker: {e}")))?;
                delivery = match outcome {
                    Ok(entry) => {
                        let outputs = report.results.values().filter_map(|result| result.output.clone()).collect();
                        let verification = self.verify_delivery(queue, &entry, outputs).await;
                        format!("\n\nTask delivery {}: {verification}", entry.id)
                    },
                    Err(error) => format!("\n\nDelivery queue failed: {error}. Source worktrees and published revisions are retained; the main workspace was not changed."),
                };
            }
        }

        Ok(deepagent_builtins::PlanExecutionResult {
            report: format!("{}{delivery}", format_report(&dag, &report)),
            dag_execution: Some(dag_execution),
        })
    }
}

/// Render a [`ScheduleReport`](deepagent_subagents::ScheduleReport) as a compact
/// human-readable summary for the calling agent.
fn format_report(dag: &PlanDag, report: &deepagent_subagents::ScheduleReport) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "Plan executed: {} node(s), {}.\n",
        dag.len(),
        if report.all_succeeded {
            "all succeeded"
        } else {
            "some nodes failed or were skipped"
        }
    ));
    for node in dag.nodes() {
        if let Some(result) = report.results.get(&node.id) {
            out.push_str(&format!(
                "\n- [{}] {}: {}",
                if result.ok { "ok" } else { "failed" },
                node.id,
                result.delivery_summary()
            ));
        } else if report.skipped.contains(&node.id) {
            out.push_str(&format!(
                "\n- [skipped] {}: an upstream dependency did not succeed",
                node.id
            ));
        }
    }
    out
}

/// Build DAG execution data for frontend visualization.
fn build_dag_execution_data(
    dag: &PlanDag,
    report: &deepagent_subagents::ScheduleReport,
    start_time: u64,
    end_time: u64,
) -> deepagent_builtins::DagExecutionData {
    use deepagent_builtins::{DagExecutionData, DagNodeData};

    let execution_id = format!("exec_{start_time}");

    // Extract title from first node or use generic
    let title = dag
        .nodes()
        .next()
        .map(|n| {
            // Try to extract a meaningful title from the first goal
            let goal = &n.goal;
            if goal.len() > 50 {
                format!("{}...", &goal[..47])
            } else {
                goal.clone()
            }
        })
        .unwrap_or_else(|| "DAG Execution".to_string());

    let nodes = dag
        .nodes()
        .map(|node| {
            let (status, duration, summary, error) =
                if let Some(result) = report.results.get(&node.id) {
                    // Node executed
                    let status = if result.ok { "done" } else { "failed" };
                    let summary = Some(result.delivery_summary());
                    let error = if !result.ok {
                        Some(result.summary.clone())
                    } else {
                        None
                    };
                    (status, None, summary, error)
                } else if report.skipped.contains(&node.id) {
                    // Node skipped
                    (
                        "failed",
                        None,
                        Some("Skipped due to upstream failure".to_string()),
                        None,
                    )
                } else {
                    // Node pending (shouldn't happen after execution)
                    ("pending", None, None, None)
                };

            DagNodeData {
                id: node.id.clone(),
                goal: node.goal.clone(),
                phase: node.phase.clone(),
                role: node.role.clone(),
                status: status.to_string(),
                depends_on: node.depends_on.clone(),
                duration,
                summary,
                error,
            }
        })
        .collect();

    DagExecutionData {
        execution_id,
        title,
        nodes,
        created_at: start_time,
        updated_at: end_time,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_and_ui_share_retained_output_location() {
        use deepagent_subagents::{ScheduleReport, SubAgentResult, Worktree, WorktreeOutput};
        let dag = PlanDag::new([PlanNode::new("node", "Deliver files")]).unwrap();
        let mut result = SubAgentResult::success("node", "done");
        result.output = Some(WorktreeOutput {
            worktree: Worktree {
                name: "sub_fixture".into(),
                path: "/fixture/output".into(),
            },
            revision: Some("fixture_revision".into()),
        });
        let report = ScheduleReport {
            results: [("node".to_string(), result)].into_iter().collect(),
            skipped: Vec::new(),
            all_succeeded: true,
        };
        let text = format_report(&dag, &report);
        let ui = build_dag_execution_data(&dag, &report, 1, 2);
        for expected in [
            "/fixture/output",
            "sub_fixture",
            "fixture_revision",
            "Not integrated",
        ] {
            assert!(text.contains(expected));
            assert!(ui.nodes[0].summary.as_ref().unwrap().contains(expected));
        }
    }

    #[test]
    fn parses_plain_json_array() {
        let text = r#"[{"id":"a","goal":"do a","depends_on":[]},
                       {"id":"b","goal":"do b","role":"review","depends_on":["a"]}]"#;
        let nodes = parse_planned_nodes(text).unwrap();
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[1].depends_on, vec!["a".to_string()]);
        assert_eq!(nodes[1].role.as_deref(), Some("review"));
    }

    #[test]
    fn tolerates_prose_and_code_fences_around_array() {
        let text = "Here is the plan:\n```json\n[{\"id\":\"x\",\"goal\":\"g\"}]\n```\nDone.";
        let nodes = parse_planned_nodes(text).unwrap();
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].id, "x");
    }

    #[test]
    fn rejects_output_without_array() {
        assert!(parse_planned_nodes("I cannot plan this.").is_err());
    }

    #[test]
    fn parsed_nodes_build_a_valid_dag() {
        let text = r#"[{"id":"a","goal":"do a"},{"id":"b","goal":"do b","depends_on":["a"]}]"#;
        let planned = parse_planned_nodes(text).unwrap();
        let nodes = planned
            .into_iter()
            .map(|planned| PlanNode::new(planned.id, planned.goal).depends_on(planned.depends_on));
        let dag = PlanDag::new(nodes).unwrap();
        assert_eq!(dag.len(), 2);
        // b depends on a → two topological layers.
        assert_eq!(dag.topological_layers().unwrap().len(), 2);
    }
}
