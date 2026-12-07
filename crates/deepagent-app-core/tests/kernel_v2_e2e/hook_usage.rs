//! Model-backed lifecycle work must reach the existing session cost owner.
//! All usage is synthetic; model parsing, hooks, tools, ledger and admission are real.

use super::responses_fixture::{call, completed, text};
use super::*;
use deepagent_app_core::{BudgetConfig, CostSummary};
use deepagent_core::event::EventPayload;
use deepagent_core::id::SessionId;
use deepagent_persistence::cost_store::CostStore;
use deepagent_persistence::event_store::EventStore;
use deepagent_runtime::events::RuntimeEvent;
use serde_json::{json, Value};
use std::str::FromStr;
use std::time::Duration;

const MODEL: &str = "deepseek-flash";
const MARKER: &str = "AUDIT_MODEL_HOOK_USAGE";
const RUN: &str = "audit-hook-usage-first";

#[path = "hook_usage/early_gate.rs"]
mod early_gate;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HookKind {
    None,
    UnmatchedAgent,
    Prompt,
    Agent,
    PromptDeny,
    AgentDeny,
}

impl HookKind {
    fn is_agent(self) -> bool {
        matches!(self, Self::Agent | Self::AgentDeny | Self::UnmatchedAgent)
    }

    fn denies(self) -> bool {
        matches!(self, Self::PromptDeny | Self::AgentDeny)
    }

    fn expected_calls(self) -> usize {
        match self {
            Self::Prompt | Self::PromptDeny => 1,
            Self::Agent | Self::AgentDeny => 2,
            _ => 0,
        }
    }
}

struct UsageModel {
    kind: HookKind,
    parent: Arc<Mutex<Vec<Value>>>,
    hooks: Arc<Mutex<Vec<Value>>>,
}

#[async_trait]
impl HttpTransport for UsageModel {
    fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
        let kind = self.kind;
        let parent = self.parent.clone();
        let hooks = self.hooks.clone();
        sdk_fixture::routed(
            move |request| {
                let body = sdk_fixture::body(request);
                assert_eq!(body["model"], MODEL); // No fallback or distinct-model pricing ambiguity.
                let hook = body["input"].to_string().contains(MARKER);
                let index = {
                    let mut requests = if hook {
                        hooks.lock().unwrap()
                    } else {
                        parent.lock().unwrap()
                    };
                    requests.push(body);
                    requests.len() - 1
                };
                let item = if hook {
                    assert!(index < if kind.is_agent() { 2 } else { 1 });
                    match index {
                        0 if kind.is_agent() => call("hook-usage-list", "task_list", json!({})),
                        0 | 1 => text(
                            "hook-decision",
                            if kind.denies() {
                                r#"{"ok":false,"reason":"controlled audit denial"}"#
                            } else {
                                r#"{"ok":true}"#
                            },
                        ),
                        _ => panic!("unexpected hook request: {kind:?}/{index}"),
                    }
                } else if index == 0 {
                    call(
                        "parent-usage-read",
                        "read_file",
                        json!({"path":"fixture.txt"}),
                    )
                } else {
                    assert!(
                        index < 3,
                        "one continuation and at most one follow-up request"
                    );
                    text(
                        &format!("parent-answer-{index}"),
                        "Offline hook usage audit complete.",
                    )
                };
                sequence_fixture::numbered(completed(
                    &format!("usage-response-{hook}-{index}"),
                    MODEL,
                    item,
                    json!({"input_tokens":1000,"output_tokens":100,"total_tokens":1100,
                "input_tokens_details":{"cached_tokens":800},
                "output_tokens_details":{"reasoning_tokens":0}}),
                ))
            },
            |_| {},
        )
    }

    async fn stream(&self, _: TransportRequest, _: &mut dyn EventSink) -> Result<()> {
        panic!("hook accounting fixture must use SDK HTTP")
    }
}

#[derive(Debug)]
struct Observation {
    answered: usize,
    hook_calls: usize,
    summary: CostSummary,
    ledger_cost: f64,
    event_cost: f64,
    live_input: u64,
    durable_input: u64,
    raw_calls: usize,
    expected_cost: f64,
    limit: f64,
    followup_error: Option<String>,
    followup_dispatches: usize,
}

async fn hook_settings(db: Arc<Database>, kind: HookKind) -> Arc<SettingsService> {
    let settings = Arc::new(SettingsService::new(
        db.clone(),
        Arc::new(MockTransport::with_get_json(
            r#"{"data":[{"id":"deepseek-flash","object":"model","owned_by":"deepseek"}]}"#,
        )),
        Arc::new(MemorySecretStore::new()),
    ));
    crate::registry_fixture::configure(&settings, "offline-audit-placeholder")
        .await
        .unwrap();
    crate::usd_pricing_fixture::install(&db);
    settings
        .harness_models()
        .select_model("deepseek", MODEL)
        .unwrap();
    if kind != HookKind::None {
        settings
            .set_hooks_json(
                &json!({"hooks":{"PreToolUse":[{
                    "matcher":if kind == HookKind::UnmatchedAgent {"write_file"} else {"read_file"},
                    "hooks":[{"type":if kind.is_agent() {"agent"} else {"prompt"},
                        "prompt":MARKER,"timeout":5}]
                }]}})
                .to_string(),
            )
            .unwrap();
    }
    settings
}

fn tool_output(request: &Value, call_id: &str) -> Value {
    let outputs: Vec<_> = request["input"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["type"] == "function_call_output" && item["call_id"] == call_id)
        .collect();
    assert_eq!(outputs.len(), 1);
    serde_json::from_str(outputs[0]["output"].as_str().unwrap()).unwrap()
}

fn verify_first_run(
    chat: &ChatService,
    model: &UsageModel,
    events: &[RuntimeEvent],
    stopped: bool,
    durable_result: (bool, Value),
) -> usize {
    let kind = model.kind;
    let hook_calls = model.hooks.lock().unwrap().len();
    assert_eq!(hook_calls, kind.expected_calls());
    assert_eq!(
        model.parent.lock().unwrap().len(),
        if stopped { 1 } else { 2 }
    );
    if matches!(kind, HookKind::Agent | HookKind::AgentDeny) {
        let hooks = model.hooks.lock().unwrap();
        assert_eq!(tool_output(&hooks[1], "hook-usage-list")["status"], "ok");
    }
    let run_events = chat.run_events(RUN, None).unwrap();
    let terminals: Vec<_> = run_events
        .iter()
        .filter(|event| event.event_type == "run_terminal")
        .collect();
    assert_eq!(terminals.len(), 1);
    assert_eq!(
        terminals[0].data["kind"],
        if stopped {
            "budget_exceeded"
        } else {
            "succeeded"
        }
    );
    if !stopped {
        let requests = model.parent.lock().unwrap();
        assert_eq!(
            tool_output(&requests[1], "parent-usage-read")["status"],
            if kind.denies() { "error" } else { "ok" }
        );
    }
    // Even if no second paid request is admitted, the local tool/denial result
    // must already be durable, not dropped with the stopped model continuation.
    assert_eq!(durable_result.0, !kind.denies());
    let parent_result = durable_result.1;
    if kind.denies() {
        assert!(parent_result
            .to_string()
            .contains("controlled audit denial"));
        assert!(!parent_result.to_string().contains("AUDIT_HOOK_USAGE_FILE"));
    } else {
        assert!(parent_result.to_string().contains("AUDIT_HOOK_USAGE_FILE"));
    }
    assert_eq!(events.iter().filter(|event| matches!(event,
        RuntimeEvent::HookCompleted { event, outcome, .. }
            if event == "PreToolUse" && outcome == if kind.denies() {"blocked"} else {"continued"}
    )).count(), usize::from(hook_calls > 0));
    hook_calls
}

fn live_totals(events: &[RuntimeEvent]) -> (f64, u64) {
    let event_cost = events
        .iter()
        .filter_map(|event| match event {
            RuntimeEvent::CostRecorded { cost_usd, .. } => {
                Some(cost_usd.expect("active official pricing"))
            }
            _ => None,
        })
        .sum();
    let live_input = events
        .iter()
        .filter_map(|event| match event {
            RuntimeEvent::Usage { prompt_tokens, .. } => Some(u64::from(*prompt_tokens)),
            _ => None,
        })
        .sum();
    (event_cost, live_input)
}

fn durable_totals(db: &Database, session: &str) -> (u64, usize) {
    let history = EventStore::new(db)
        .load_session(SessionId::from_str(session).unwrap())
        .unwrap();
    let durable_input = history
        .iter()
        .filter_map(|event| match &event.payload {
            EventPayload::UsageRecorded { prompt_tokens, .. } => Some(u64::from(*prompt_tokens)),
            _ => None,
        })
        .sum();
    let raw_calls = history
        .iter()
        .filter_map(|event| match &event.payload {
            EventPayload::UsageRecorded {
                raw_responses_usage: Some(raw),
                ..
            } => Some(raw.as_array().unwrap().len()),
            _ => None,
        })
        .sum();
    (durable_input, raw_calls)
}

async fn observe_run(kind: HookKind, budget_calls: f64, budget_stopped: bool) -> Observation {
    let temporary = tempfile::tempdir().unwrap();
    let workspace = temporary.path().join("workspace");
    std::fs::create_dir(&workspace).unwrap();
    std::fs::write(workspace.join("fixture.txt"), "AUDIT_HOOK_USAGE_FILE").unwrap();
    let db = Arc::new(Database::open(temporary.path().join("state.sqlite")).unwrap());
    let settings = hook_settings(db.clone(), kind).await;
    let pricing = crate::usd_pricing_fixture::prices(&db);
    let unit_cost = pricing[MODEL].calculate(1000, 100, 800, 200);
    assert!(unit_cost > 0.0);
    let limit = unit_cost * budget_calls;
    let cost = Arc::new(CostService::new(db.clone()));
    cost.set_budget(BudgetConfig {
        daily_limit: Some(limit),
        monthly_limit: None,
    })
    .unwrap();
    let model = Arc::new(UsageModel {
        kind,
        parent: Arc::new(Mutex::new(Vec::new())),
        hooks: Arc::new(Mutex::new(Vec::new())),
    });
    let chat =
        ChatService::new(db.clone(), settings, model.clone(), &workspace).with_cost(cost.clone());
    let events = Arc::new(Mutex::new(Vec::new()));
    let captured = events.clone();
    let session = chat.create_session(None).unwrap();
    let stopped = (1 + kind.expected_calls()) as f64 >= budget_calls;
    assert_eq!(stopped, budget_stopped);
    let parent_calls = if stopped { 1 } else { 2 };
    let result = tokio::time::timeout(
        Duration::from_secs(8),
        chat.run_in_session(
            "Read fixture.txt and reply briefly.",
            Some(&session),
            None,
            None,
            Vec::new(),
            None,
            false,
            Some(RUN),
            move |event| captured.lock().unwrap().push(event),
            |_| {},
        ),
    )
    .await
    .expect("formal hook workflow must finish");
    if stopped {
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("daily budget exhausted"));
    } else {
        result.unwrap();
    }
    let durable_results: Vec<_> = EventStore::new(&db)
        .load_session(session.parse().unwrap())
        .unwrap()
        .into_iter()
        .filter_map(|event| match event.payload {
            EventPayload::ToolCallCompleted {
                call_id,
                ok,
                output,
                ..
            } if call_id == "parent-usage-read" => Some((ok, output)),
            _ => None,
        })
        .collect();
    assert_eq!(durable_results.len(), 1);
    let (hook_calls, event_cost, live_input) = {
        let events = events.lock().unwrap();
        let hook_calls =
            verify_first_run(&chat, &model, &events, stopped, durable_results[0].clone());
        let (event_cost, live_input) = live_totals(&events);
        (hook_calls, event_cost, live_input)
    };
    let (durable_input, raw_calls) = durable_totals(&db, &session);
    let receipts: Vec<_> = chat
        .run_events(RUN, None)
        .unwrap()
        .into_iter()
        .filter(|event| event.event_type == "model_call_usage")
        .collect();
    assert_eq!(receipts.len(), parent_calls + hook_calls);
    assert_eq!(
        receipts
            .iter()
            .filter(|receipt| receipt.data["report"]["origin"] == "side_call")
            .count(),
        hook_calls
    );
    assert_eq!(
        receipts
            .iter()
            .map(|event| event.data["call_id"].as_str().unwrap())
            .collect::<std::collections::HashSet<_>>()
            .len(),
        parent_calls + hook_calls
    );
    for receipt in &receipts {
        assert_eq!(receipt.data["session_id"], session);
        assert_eq!(receipt.data["report"]["model_id"], MODEL);
        assert!(receipt.data["report"]["provider_id"].is_null());
        assert_eq!(receipt.data["report"]["usage"]["prompt_tokens"], 1000);
        assert_eq!(
            receipt.data["report"]["raw_usage"]["input_tokens_details"]["cached_tokens"],
            800
        );
    }
    let summary = cost.summary(&session).unwrap();
    let rows = CostStore::new(&db)
        .session_costs_detailed(&session)
        .unwrap();
    let ledger_cost = rows
        .iter()
        .map(|row| row.cost_usd.expect("active pricing in historical ledger"))
        .sum();
    let answered = parent_calls + hook_calls;
    let followup = tokio::time::timeout(
        Duration::from_secs(8),
        chat.run_in_session(
            "Reply briefly without reading any files.",
            Some(&session),
            None,
            None,
            Vec::new(),
            None,
            false,
            Some("audit-hook-usage-next"),
            |_| {},
            |_| {},
        ),
    )
    .await
    .expect("follow-up budget admission must finish");
    let observed = Observation {
        answered,
        hook_calls,
        summary,
        ledger_cost,
        event_cost,
        live_input,
        durable_input,
        raw_calls,
        expected_cost: unit_cost * answered as f64,
        limit,
        followup_error: followup.err().map(|error| error.to_string()),
        followup_dispatches: model.parent.lock().unwrap().len() - parent_calls,
    };
    eprintln!("hook usage audit: kind={kind:?}, observed={observed:?}");
    observed
}

async fn observe(kind: HookKind, budget_calls: f64) -> Observation {
    observe_run(kind, budget_calls, false).await
}

fn assert_all_answered_usage(observed: Observation) {
    let expected_input = observed.answered as u64 * 1000;
    let blocked = observed
        .followup_error
        .as_deref()
        .is_some_and(|error| error.contains("daily budget exhausted"));
    let expected_blocked = observed.expected_cost >= observed.limit;
    assert!(
        observed.summary.input_tokens == expected_input
            && observed.summary.output_tokens == observed.answered as u64 * 100
            && observed.summary.cache_hit_tokens == observed.answered as u64 * 800
            && observed.summary.cache_miss_tokens == observed.answered as u64 * 200
            && (observed.summary.session_cost - observed.expected_cost).abs() < 1e-12
            && (observed.ledger_cost - observed.expected_cost).abs() < 1e-12
            && (observed.event_cost - observed.expected_cost).abs() < 1e-12
            && blocked == expected_blocked
            && observed.followup_dispatches == usize::from(!expected_blocked),
        "all answered hook requests must own ledger usage and next admission: {observed:?}"
    );
    // Capture observability separately; a correct side-call design need not fold
    // child usage into the parent's context-size gauge or main-only raw history.
    assert_eq!(
        (
            observed.live_input,
            observed.durable_input,
            observed.raw_calls
        ),
        (
            ((observed.answered - observed.hook_calls) * 1000) as u64,
            1000,
            observed.answered - observed.hook_calls
        )
    );
    assert!(observed.hook_calls <= observed.answered);
}

#[tokio::test]
async fn no_model_hook_records_answered_usage() {
    assert_all_answered_usage(observe(HookKind::None, 2.5).await);
}

#[tokio::test]
async fn unmatched_model_hook_does_not_create_usage() {
    assert_all_answered_usage(observe(HookKind::UnmatchedAgent, 2.5).await);
}

#[tokio::test]
async fn counted_main_usage_blocks_the_next_admission() {
    assert_all_answered_usage(observe(HookKind::None, 1.5).await);
}

#[tokio::test]
async fn audit_prompt_hook_usage_reaches_ledger_and_budget() {
    assert_all_answered_usage(observe(HookKind::Prompt, 2.5).await);
}

#[tokio::test]
async fn audit_agent_hook_usage_reaches_ledger_and_budget() {
    // One main call and two paid hook calls precede the final continuation.
    assert_all_answered_usage(observe(HookKind::Agent, 3.5).await);
}

#[tokio::test]
async fn audit_prompt_hook_denial_still_accounts_usage() {
    assert_all_answered_usage(observe(HookKind::PromptDeny, 2.5).await);
}

#[tokio::test]
async fn audit_agent_hook_denial_still_accounts_usage() {
    assert_all_answered_usage(observe(HookKind::AgentDeny, 3.5).await);
}

#[tokio::test]
async fn paid_hooks_exhaust_budget_before_parent_continuation() {
    for (kind, limit) in [
        (HookKind::Prompt, 1.5),
        (HookKind::PromptDeny, 1.5),
        (HookKind::Agent, 2.5),
        (HookKind::AgentDeny, 2.5),
    ] {
        assert_all_answered_usage(observe_run(kind, limit, true).await);
    }
}

#[tokio::test]
async fn exact_hook_budget_boundary_stops_without_double_booking() {
    for (kind, limit) in [
        (HookKind::Prompt, 2.0),
        (HookKind::PromptDeny, 2.0),
        (HookKind::Agent, 3.0),
        (HookKind::AgentDeny, 3.0),
    ] {
        assert_all_answered_usage(observe_run(kind, limit, true).await);
    }
}

#[tokio::test]
async fn sufficient_budget_keeps_the_complete_two_step_agent_hook_and_parent_answer() {
    for kind in [HookKind::Agent, HookKind::AgentDeny] {
        assert_all_answered_usage(observe(kind, 3.5).await);
    }
}

#[tokio::test]
async fn measured_prompt_hook_spend_stops_the_next_parent_request() {
    assert_all_answered_usage(observe_run(HookKind::Prompt, 1.5, true).await);
}
