//! Exercise the shipped auxiliary consumers, not synthetic accounting reports.
use super::*;
use crate::responses_fixture;
use crate::stall_classifier::ModelStallClassifier;
use crate::verification_panel::{ModelSkepticSpawner, SkepticSpawner};
use async_trait::async_trait;
use deepagent_models::transport::{EventSink, HttpTransport, TransportRequest};
use deepagent_models::{ModelClient, ModelConfig};
use deepagent_runtime::stall_detector::StallClassifier;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reply {
    Completed,
    FailedMeasured,
    FailedTerminal,
    FailedUnmeasured,
    WaitMeasured,
}

struct Transport {
    reply: Reply,
    text: &'static str,
    calls: Arc<AtomicUsize>,
    observed: Arc<Notify>,
}

#[async_trait]
impl HttpTransport for Transport {
    fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
        use async_openai::middleware::{HttpExecutor, HttpRequestFactory};
        use futures::StreamExt;

        struct Executor {
            reply: Reply,
            text: &'static str,
            calls: Arc<AtomicUsize>,
            observed: Arc<Notify>,
        }
        impl HttpExecutor for Executor {
            fn execute(
                &self,
                factory: HttpRequestFactory,
            ) -> futures::future::BoxFuture<
                'static,
                std::result::Result<reqwest_sdk::Response, async_openai::error::OpenAIError>,
            > {
                let reply = self.reply;
                let text = self.text;
                let calls = self.calls.clone();
                let observed = self.observed.clone();
                Box::pin(async move {
                    let request = factory.build().await?;
                    assert_eq!(
                        crate::sdk_http_fixture::body(&request)["model"],
                        "side-model"
                    );
                    calls.fetch_add(1, Ordering::SeqCst);
                    let mut frames = responses_fixture::completed(
                        "side-response",
                        "side-model",
                        responses_fixture::text("side-text", text),
                        json!({"input_tokens":1000,"output_tokens":100,"total_tokens":1100,
                            "input_tokens_details":{"cached_tokens":800},
                            "output_tokens_details":{"reasoning_tokens":0},"secret":"secret-canary"}),
                    );
                    // Usage must arrive before a terminal when testing interruption.
                    if matches!(reply, Reply::WaitMeasured | Reply::FailedMeasured) {
                        let mut progress: serde_json::Value =
                            serde_json::from_str(frames.last().unwrap()).unwrap();
                        frames.pop();
                        progress["type"] = json!("response.in_progress");
                        progress["response"]["status"] = json!("in_progress");
                        frames.push(progress.to_string());
                        let mut repeated: serde_json::Value =
                            serde_json::from_str(frames.last().unwrap()).unwrap();
                        repeated["sequence_number"] = json!(frames.len());
                        frames.push(repeated.to_string());
                    } else if reply == Reply::FailedTerminal {
                        let terminal = frames.last_mut().unwrap();
                        let mut failed: serde_json::Value = serde_json::from_str(terminal).unwrap();
                        failed["type"] = json!("response.failed");
                        failed["response"]["status"] = json!("failed");
                        failed["response"]["error"] = json!({"code":"server_error","message":"controlled side provider failure"});
                        *terminal = failed.to_string();
                    } else if reply == Reply::FailedUnmeasured {
                        frames.clear();
                    }
                    let data = frames
                        .iter()
                        .map(|event| format!("data: {event}\n\n"))
                        .collect::<String>();
                    let first = futures::stream::once(async move { Ok::<_, std::io::Error>(data) });
                    let tail = futures::stream::once(async move {
                        // This is polled after the SDK consumed the preceding usage frame.
                        observed.notify_one();
                        if reply == Reply::WaitMeasured {
                            std::future::pending::<()>().await;
                        }
                        Err::<String, _>(std::io::Error::new(
                            std::io::ErrorKind::ConnectionReset,
                            "controlled side provider failure",
                        ))
                    });
                    let body = if reply == Reply::Completed || reply == Reply::FailedTerminal {
                        reqwest_sdk::Body::wrap_stream(first)
                    } else {
                        reqwest_sdk::Body::wrap_stream(first.chain(tail))
                    };
                    Ok(http::Response::builder()
                        .header("content-type", "text/event-stream")
                        .body(body)
                        .unwrap()
                        .into())
                })
            }
        }
        Ok(deepagent_models::sdk::SdkRuntime::new(
            reqwest_sdk::Client::builder().no_proxy(),
            Default::default(),
        )?
        .with_openai_executor(Arc::new(Executor {
            reply: self.reply,
            text: self.text,
            calls: self.calls.clone(),
            observed: self.observed.clone(),
        })))
    }

    async fn stream(&self, _: TransportRequest, _: &mut dyn EventSink) -> Result<()> {
        panic!("side-call fixture must use SDK HTTP, never legacy stream")
    }
}

fn client(reply: Reply, text: &'static str) -> (Arc<ModelClient>, Arc<Transport>) {
    let transport = Arc::new(Transport {
        reply,
        text,
        calls: Arc::new(AtomicUsize::new(0)),
        observed: Arc::new(Notify::new()),
    });
    (
        Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("offline-placeholder"),
        )),
        transport,
    )
}

fn assert_settled(owner: &RunCallUsageOwner, purpose: &str, outcome: &str, measured: bool) {
    let records = RunStore::new(&owner.db).events_after("run", None).unwrap();
    let first = records
        .iter()
        .find(|event| event.event_type == "model_side_call_started")
        .unwrap();
    let last = records.last().unwrap();
    assert_eq!(first.event_type, "model_side_call_started");
    assert_eq!(last.event_type, "model_side_call_finished");
    assert_eq!(last.data["outcome"], outcome);
    assert_eq!(first.data["invocation_id"], last.data["invocation_id"]);
    assert_eq!(first.data["purpose"], purpose);
    assert_eq!(first.data["model_id"], "side-model");
    assert!(records
        .windows(2)
        .all(|pair| pair[0].sequence < pair[1].sequence));
    assert!(!serde_json::to_string(&records)
        .unwrap()
        .contains("secret-canary"));
    let receipts = CostStore::new(&owner.db)
        .run_call_receipts(&owner.session_id, "run")
        .unwrap();
    assert_eq!(receipts.len(), usize::from(measured));
    if measured {
        assert_eq!(receipts[0].report["model_id"], "side-model");
        assert_eq!(receipts[0].report["origin"], "side_call");
        assert_eq!(receipts[0].report["usage"]["prompt_cache_hit_tokens"], 800);
        assert_eq!(
            receipts[0].report["invocation_id"],
            first.data["invocation_id"]
        );
    }
    let usage = CostStore::new(&owner.db)
        .session_usage(&owner.session_id)
        .unwrap();
    assert_eq!(usage.input_tokens, if measured { 1000 } else { 0 });
    assert_eq!(usage.output_tokens, if measured { 100 } else { 0 });
}

#[tokio::test]
async fn skeptic_success_refute_and_parse_failure_do_not_control_billing() {
    for text in ["VERDICT: PASS", "VERDICT: FAIL", "not a verdict"] {
        for cancelled_entry in [false, true] {
            let (owner, _events) = setup();
            let (client, _) = client(Reply::Completed, text);
            let spawner =
                ModelSkepticSpawner::new(client, "side-model").with_call_usage(owner.clone());
            let result = if cancelled_entry {
                spawner
                    .spawn_cancelled(0, "offline", CancellationToken::new())
                    .await
            } else {
                spawner.spawn(0, "offline").await
            };
            assert_eq!(result.unwrap(), text);
            assert_settled(&owner, "adversarial_verification", "completed", true);
        }
    }
}

#[tokio::test]
async fn classifier_valid_invalid_and_provider_errors_keep_measured_usage() {
    for (reply, text, valid, outcome, measured) in [
        (
            Reply::Completed,
            r#"{"category":"not_stalled_complete","confidence":0.9,"evidence":"offline"}"#,
            true,
            "completed",
            true,
        ),
        (Reply::Completed, "not JSON", false, "completed", true),
        (Reply::FailedMeasured, "not JSON", false, "failed", true),
        (Reply::FailedUnmeasured, "not JSON", false, "failed", false),
        (Reply::FailedTerminal, "not JSON", false, "failed", true),
    ] {
        let (owner, _events) = setup();
        let (client, _) = client(reply, text);
        let classifier =
            ModelStallClassifier::new(client, "side-model").with_call_usage(owner.clone());
        assert_eq!(classifier.classify("offline").await.is_some(), valid);
        assert_settled(&owner, "stall_classification", outcome, measured);
    }
}

#[tokio::test]
async fn dropping_a_measured_skeptic_books_before_its_cancelled_lifecycle_event() {
    let (owner, _events) = setup();
    let (client, transport) = client(Reply::WaitMeasured, "VERDICT: PASS");
    let spawner = ModelSkepticSpawner::new(client, "side-model").with_call_usage(owner.clone());
    let mut call = Box::pin(spawner.spawn(0, "offline"));
    tokio::select! {
        result = &mut call => panic!("request must still be waiting: {result:?}"),
        _ = transport.observed.notified() => {}
    }
    assert!(
        futures::poll!(&mut call).is_pending(),
        "drain queued usage before dropping the call"
    );
    drop(call);
    assert_settled(&owner, "adversarial_verification", "cancelled", true);
}

#[tokio::test]
async fn explicit_panel_cancellation_keeps_usage_without_another_terminal() {
    let (owner, _events) = setup();
    let (client, transport) = client(Reply::WaitMeasured, "VERDICT: PASS");
    let spawner = ModelSkepticSpawner::new(client, "side-model").with_call_usage(owner.clone());
    let token = CancellationToken::new();
    let mut call = Box::pin(spawner.spawn_cancelled(0, "offline", token.clone()));
    tokio::select! {
        result = &mut call => panic!("measured stream must still be pending: {result:?}"),
        _ = transport.observed.notified() => {}
    }
    // SDK SSE decoding runs on its own task. Drive its already-queued snapshots
    // through the application observer before cancelling, without a timed sleep.
    assert!(futures::poll!(&mut call).is_pending());
    token.cancel();
    let result = call.await;
    assert!(result.is_err());
    assert_settled(&owner, "adversarial_verification", "cancelled", true);
    assert!(RunStore::new(&owner.db)
        .get("run")
        .unwrap()
        .unwrap()
        .terminal_kind
        .is_none());
}

#[tokio::test]
async fn classifier_real_timeout_settles_snapshot_without_changing_advisory_contract() {
    let (owner, _events) = setup();
    let (client, _) = client(Reply::WaitMeasured, "not JSON");
    let classifier = ModelStallClassifier::new(client, "side-model").with_call_usage(owner.clone());
    assert!(classifier.classify("offline").await.is_none());
    assert_settled(&owner, "stall_classification", "timed_out", true);
}

#[tokio::test]
async fn missing_cost_service_keeps_auditable_usage_without_fabricating_a_ledger_row() {
    let (mut owner, events) = setup();
    owner.cost = None;
    let (client, _) = client(Reply::Completed, "VERDICT: PASS");
    let spawner = ModelSkepticSpawner::new(client, "side-model").with_call_usage(owner.clone());
    spawner.spawn(0, "offline").await.unwrap();
    let receipts = CostStore::new(&owner.db)
        .run_call_receipts(&owner.session_id, "run")
        .unwrap();
    assert_eq!(receipts.len(), 1);
    assert_eq!(receipts[0].report["usage"]["prompt_tokens"], 1000);
    assert_eq!(receipts[0].report["ledger_available"], false);
    assert!(receipts[0].ledger_id.is_none());
    assert!(CostStore::new(&owner.db)
        .session_costs_detailed(&owner.session_id)
        .unwrap()
        .is_empty());
    assert_only_verification_started(&events);
}

#[tokio::test]
async fn auxiliary_budget_rejection_precedes_dispatch_and_failed_writes_are_not_success() {
    for failed_write in [false, true] {
        let (owner, events) = setup();
        if failed_write {
            owner.db.with_conn(|conn| conn.execute_batch("CREATE TEMP TRIGGER fail_cost BEFORE INSERT ON costs BEGIN SELECT RAISE(FAIL,'controlled side cost failure'); END;").map_err(|e| CoreError::Persistence(e.to_string()))).unwrap();
        } else {
            owner
                .cost
                .as_ref()
                .unwrap()
                .set_budget(crate::cost_service::BudgetConfig {
                    daily_limit: Some(0.0),
                    monthly_limit: None,
                })
                .unwrap();
        }
        let (client, transport) = client(Reply::Completed, "VERDICT: PASS");
        let spawner = ModelSkepticSpawner::new(client, "side-model").with_call_usage(owner.clone());
        let result = spawner.spawn(0, "offline").await;
        if failed_write {
            assert!(result.is_err());
        } else {
            assert_eq!(
                crate::verification_panel::parse_verdict(&result.unwrap()),
                Some(crate::verification_panel::Verdict::Partial)
            );
        }
        assert_eq!(
            transport.calls.load(Ordering::SeqCst),
            usize::from(failed_write)
        );
        let records = RunStore::new(&owner.db).events_after("run", None).unwrap();
        assert_eq!(
            records.last().unwrap().data["outcome"],
            if failed_write {
                "accounting_failed"
            } else {
                "rejected"
            }
        );
        assert_only_verification_started(&events);
        assert!(CostStore::new(&owner.db)
            .session_costs_detailed(&owner.session_id)
            .unwrap()
            .is_empty());
        if failed_write {
            // A fresh invocation must see the durable failed receipt, not
            // treat its private sink's empty error slot as paid usage = zero.
            owner
                .db
                .with_conn(|conn| {
                    conn.execute_batch("DROP TRIGGER fail_cost")
                        .map_err(|e| CoreError::Persistence(e.to_string()))
                })
                .unwrap();
            owner
                .cost
                .as_ref()
                .unwrap()
                .set_budget(crate::cost_service::BudgetConfig {
                    daily_limit: Some(1.0),
                    monthly_limit: None,
                })
                .unwrap();
            assert_eq!(
                crate::verification_panel::parse_verdict(
                    &spawner.spawn(0, "offline").await.unwrap()
                ),
                Some(crate::verification_panel::Verdict::Partial)
            );
            assert_eq!(transport.calls.load(Ordering::SeqCst), 1);
        }
    }
}

fn assert_only_verification_started(events: &Events) {
    let events = events.0.lock().unwrap();
    assert_eq!(
        events.len(),
        1,
        "no success cost or run terminal may be emitted"
    );
    assert!(
        matches!(&events[0], RuntimeEvent::VerificationStarted { kind } if kind == "adversarial")
    );
}
