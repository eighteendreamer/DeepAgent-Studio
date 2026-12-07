//! Installation seeds official USD prices; login and discovery never overwrite them.

use super::*;
use deepagent_app_core::CostSummary;
use deepagent_persistence::cost_store::{CostStore, HistoricalCost};

const MODEL: &str = "deepseek-flash";

#[derive(Debug, Clone, Copy)]
enum Activation {
    ConfiguredStartup,
    FirstLogin,
    ModelRefreshAfterLogin,
    FailedLoginRetry,
    LoginAgain,
    LegacyEmptyStartup,
}

const DISCOVERY: &str =
    r#"{"data":[{"id":"deepseek-flash","object":"model","owned_by":"deepseek"}]}"#;

struct DiscoveryTransport(Arc<AtomicBool>);

#[async_trait]
impl HttpTransport for DiscoveryTransport {
    fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
        let fail = self.0.clone();
        sdk_fixture::routed_response(
            move |request| {
                assert_eq!(request.method(), "GET");
                let (status, body) = if fail.swap(false, Ordering::SeqCst) {
                    (
                        400,
                        r#"{"error":{"code":"synthetic_discovery_failure","message":"synthetic discovery failure"}}"#,
                    )
                } else {
                    (200, DISCOVERY)
                };
                http::Response::builder()
                    .status(status)
                    .header("content-type", "application/json")
                    .body(body)
                    .unwrap()
                    .into()
            },
            |_| {},
            Default::default(),
        )
    }
    async fn stream(&self, _: TransportRequest, _: &mut dyn EventSink) -> Result<()> {
        Err(CoreError::other("discovery fixture cannot stream"))
    }

    async fn get_json(&self, _: &str, _: &str) -> Result<String> {
        panic!("pricing discovery must use SDK HTTP")
    }
}

#[derive(Debug, Default)]
struct UsageModel(Arc<Mutex<Vec<String>>>);

#[async_trait]
impl HttpTransport for UsageModel {
    fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
        let requests = self.0.clone();
        sdk_fixture::routed(
            move |request| {
                let body = sdk_fixture::body(request);
                requests
                    .lock()
                    .unwrap()
                    .push(body["model"].as_str().unwrap().to_string());
                sequence_fixture::numbered([
                serde_json::json!({
                    "type": "response.output_text.delta",
                    "delta": "AUDIT_FIRST_LOGIN_PRICING_COMPLETE"
                })
                .to_string(),
                serde_json::json!({
                    "type": "response.completed",
                    "response": {"id":"fixture-response","object":"response","created_at":1,"model":"deepseek-flash","output":[],
                        "status": "completed",
                        "usage": {
                            "input_tokens": 1000,
                            "input_tokens_details": {"cached_tokens": 800},
                            "output_tokens": 100,
                            "total_tokens": 1100
                        }
                    }
                })
                .to_string(),
            ])
            },
            |_| {},
        )
    }

    async fn stream(&self, _: TransportRequest, _: &mut dyn EventSink) -> Result<()> {
        panic!("pricing activation fixture must use SDK HTTP")
    }
}

#[derive(Debug)]
struct PricingObservation {
    first_summary: CostSummary,
    first_rows: Vec<HistoricalCost>,
    second_error: Option<String>,
    wire_models: Vec<String>,
    cost_events: Vec<Option<f64>>,
}

async fn observe_activation(activation: Activation) -> PricingObservation {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("state.sqlite");
    let secrets = Arc::new(MemorySecretStore::new());
    // Real close/reopen, not a copied in-memory catalog pretending to be startup.
    if matches!(
        activation,
        Activation::ConfiguredStartup | Activation::LegacyEmptyStartup
    ) {
        let db = Arc::new(Database::open(&path).unwrap());
        let seed = SettingsService::new(
            db.clone(),
            Arc::new(MockTransport::with_get_json(DISCOVERY)),
            secrets.clone(),
        );
        crate::registry_fixture::configure(&seed, "offline-audit-placeholder")
            .await
            .unwrap();
        if matches!(activation, Activation::LegacyEmptyStartup) {
            let mut legacy = serde_json::to_value(seed.load().unwrap().unwrap()).unwrap();
            legacy.as_object_mut().unwrap().remove("pricing_catalog");
            deepagent_persistence::document_store::DocumentStore::new(&db)
                .put(
                    "settings",
                    "app",
                    &legacy.to_string(),
                    None,
                    deepagent_core::clock::Timestamp::from_millis(1),
                )
                .unwrap();
        }
    }
    let db = Arc::new(Database::open(&path).unwrap());
    let discovery = Arc::new(DiscoveryTransport(Arc::new(AtomicBool::new(false))));
    let settings = Arc::new(SettingsService::new(db.clone(), discovery.clone(), secrets));

    // The production binding is shared by desktop startup and this regression.
    // Never manually deliver a catalog to CostService in this fixture.
    let cost = Arc::new(CostService::new(db.clone()));

    if matches!(activation, Activation::FailedLoginRetry) {
        discovery.0.store(true, Ordering::SeqCst);
        assert!(
            crate::registry_fixture::configure(&settings, "offline-audit-placeholder")
                .await
                .unwrap_err()
                .to_string()
                .contains("synthetic_discovery_failure")
        );
        assert!(!settings.view().unwrap().unwrap().configured);
    }
    if !matches!(
        activation,
        Activation::ConfiguredStartup | Activation::LegacyEmptyStartup
    ) {
        crate::registry_fixture::configure(&settings, "offline-audit-placeholder")
            .await
            .unwrap();
    }
    let persisted = settings.load().unwrap().unwrap();
    assert_eq!(
        settings
            .harness_models()
            .selected_model()
            .unwrap()
            .unwrap()
            .model_name,
        MODEL
    );
    assert!(serde_json::to_value(&persisted)
        .unwrap()
        .get("pricing_catalog")
        .is_none());
    if matches!(activation, Activation::ModelRefreshAfterLogin) {
        settings
            .harness_models()
            .fetch_models("deepseek")
            .await
            .unwrap();
    }
    if matches!(activation, Activation::LoginAgain) {
        settings.harness_models().clear_credentials().unwrap();
        crate::registry_fixture::configure(&settings, "offline-relogin-placeholder")
            .await
            .unwrap();
    }
    let model = Arc::new(UsageModel::default());
    let chat =
        ChatService::new(db.clone(), settings, model.clone(), root.path()).with_cost(cost.clone());
    let cost_events = Arc::new(Mutex::new(Vec::new()));
    let session = chat.create_session(None).unwrap();
    let mut second_error = None;
    let mut first_summary = None;
    let mut first_rows = None;
    for turn in 1..=2 {
        let captured = cost_events.clone();
        let run_id = format!("audit-pricing-activation-{turn}");
        let result = chat
            .run_in_session(
                "Reply with a short acknowledgement.",
                Some(&session),
                None,
                None,
                Vec::new(),
                None,
                false,
                Some(&run_id),
                move |event| {
                    if let deepagent_runtime::events::RuntimeEvent::CostRecorded {
                        cost_usd, ..
                    } = event
                    {
                        captured.lock().unwrap().push(cost_usd);
                    }
                },
                |_| {},
            )
            .await;
        if turn == 1 {
            result.unwrap();
            first_summary = Some(cost.summary(&session).unwrap());
            first_rows = Some(
                CostStore::new(&db)
                    .session_costs_detailed(&session)
                    .unwrap(),
            );
        } else {
            second_error = result.err().map(|error| error.to_string());
        }
        if turn == 1 || second_error.is_none() {
            let terminals: Vec<_> = chat
                .run_events(&run_id, None)
                .unwrap()
                .into_iter()
                .filter(|event| event.event_type == "run_terminal")
                .collect();
            assert_eq!(terminals.len(), 1);
            assert_eq!(terminals[0].data["kind"], "succeeded");
        }
    }
    let observed = PricingObservation {
        first_summary: first_summary.unwrap(),
        first_rows: first_rows.unwrap(),
        second_error,
        wire_models: model.0.lock().unwrap().clone(),
        cost_events: cost_events.lock().unwrap().clone(),
    };
    assert_eq!(observed.first_summary.input_tokens, 1000);
    assert_eq!(observed.first_summary.output_tokens, 100);
    assert_eq!(observed.first_summary.cache_hit_tokens, 800);
    assert_eq!(observed.first_summary.cache_miss_tokens, 200);
    assert_eq!(observed.first_rows.len(), 1);
    let row = &observed.first_rows[0];
    assert_eq!(row.input_cache_hit_price, Some(0.006));
    assert_eq!(row.input_cache_miss_price, Some(0.3));
    assert_eq!(row.output_price, Some(1.2));
    assert_eq!(
        row.pricing_source.as_deref(),
        Some("https://api-docs.deepseek.com/quick_start/pricing")
    );
    assert!(observed.wire_models.iter().all(|model| model == MODEL));
    let estimates = cost.session_usage_totals(&session).unwrap();
    assert_eq!(estimates.input, 2000);
    assert_eq!(estimates.unpriced_requests, 0);
    assert!(
        estimates.cost_usd.is_some_and(|amount| amount > 0.0),
        "statistics use the same persisted USD snapshots"
    );
    eprintln!("pricing activation audit: activation={activation:?} observed={observed:?}");
    observed
}

fn assert_official_usd_is_booked(observed: &PricingObservation) {
    assert_eq!(observed.first_summary.currency, "USD");
    assert!((observed.first_summary.session_cost - 0.0001848).abs() < 1e-12);
    assert!((observed.first_rows[0].cost_usd.unwrap() - 0.0001848).abs() < 1e-12);
    assert_eq!(observed.cost_events.len(), 2);
    assert!(observed
        .cost_events
        .iter()
        .all(|amount| amount.is_some_and(|value| (value - 0.0001848).abs() < 1e-12)));
    assert_eq!(observed.wire_models, [MODEL, MODEL]);
    assert!(observed.second_error.is_none());
}

#[tokio::test]
async fn configured_startup_and_model_refresh_use_installed_usd_prices() {
    for activation in [
        Activation::ConfiguredStartup,
        Activation::ModelRefreshAfterLogin,
    ] {
        assert_official_usd_is_booked(&observe_activation(activation).await);
    }
}

#[tokio::test]
async fn first_login_uses_official_usd_catalog() {
    assert_official_usd_is_booked(&observe_activation(Activation::FirstLogin).await);
}

#[tokio::test]
async fn retry_relogin_and_legacy_startup_do_not_recreate_prices() {
    for activation in [
        Activation::FailedLoginRetry,
        Activation::LoginAgain,
        Activation::LegacyEmptyStartup,
    ] {
        assert_official_usd_is_booked(&observe_activation(activation).await);
    }
}

#[tokio::test]
async fn database_edits_survive_model_refresh_and_preference_changes() {
    let root = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(root.path().join("state.sqlite")).unwrap());
    let settings = SettingsService::new(
        db.clone(),
        Arc::new(MockTransport::with_get_json(DISCOVERY)),
        Arc::new(MemorySecretStore::new()),
    );
    crate::registry_fixture::configure(&settings, "offline-audit-placeholder")
        .await
        .unwrap();
    crate::usd_pricing_fixture::install(&db);
    let before = crate::usd_pricing_fixture::prices(&db);
    settings
        .harness_models()
        .fetch_models("deepseek")
        .await
        .unwrap();
    settings
        .set_welcome_name("normal preference change")
        .unwrap();
    assert_eq!(crate::usd_pricing_fixture::prices(&db), before);
}
