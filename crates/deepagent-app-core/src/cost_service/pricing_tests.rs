use super::*;
use deepagent_core::id::SessionId;
use deepagent_persistence::{
    cost_store::RunCallUsage, event_store::EventStore, run_store::RunStore,
};

fn setup(db: &Database) -> String {
    let session = SessionId::new();
    EventStore::new(db)
        .create_session(session, None, SystemClock.now())
        .unwrap();
    let session = session.to_string();
    RunStore::new(db)
        .create("pricing-run", &session, None, 1)
        .unwrap();
    session
}

fn request(session: &str, model: &str) -> CostRecordRequest {
    CostRecordRequest {
        session_id: session.into(),
        model: model.into(),
        input_tokens: 1000,
        output_tokens: 100,
        cache_hit_tokens: 800,
        cache_miss_tokens: 200,
        total_tokens: 1100,
    }
}

#[test]
fn database_edit_prices_new_calls_without_repricing_history_or_replayed_receipts() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("costs.sqlite");
    let db = Arc::new(Database::open(&path).unwrap());
    let session = setup(&db);
    let service = CostService::new(db.clone());
    let report = serde_json::json!({"usage":{"input_tokens":1000}});
    let call = RunCallUsage {
        session_id: &session,
        run_id: "pricing-run",
        call_id: "first",
        timestamp: 2,
        report: &report,
    };
    let original = service
        .record_run_call(&call, Some(request(&session, "deepseek-flash")))
        .unwrap();
    assert!((original.cost_usd.unwrap() - 0.0001848).abs() < 1e-12);
    let store = ModelPricingStore::new(&db);
    let mut edited = store
        .catalog()
        .unwrap()
        .find("deepseek-flash", 0)
        .unwrap()
        .clone();
    edited.input = 1.0;
    edited.output = 2.0;
    edited.cache_read = 0.1;
    store.replace_all(&[edited]).unwrap();
    let peer = CostService::new(Arc::new(Database::open(&path).unwrap()));
    assert_eq!(
        peer.record(request(&session, "deepseek-flash")).unwrap(),
        Some(0.00048)
    );
    let replayed = service
        .record_run_call(&call, Some(request(&session, "deepseek-flash")))
        .unwrap();
    assert!(!replayed.inserted);
    assert_eq!(replayed.cost_usd, original.cost_usd);
    assert_eq!(
        SessionUsageCosts::load(&db, &session)
            .unwrap()
            .turn(&[original.ledger_id.unwrap()]),
        original.cost_usd
    );
    let totals = service.session_usage_totals(&session).unwrap();
    assert_eq!(totals.input, 2000);
    assert_eq!(totals.unpriced_requests, 0);
    assert!((totals.cost_usd.unwrap() - (0.0001848 + 0.00048)).abs() < 1e-12);
    assert_eq!(
        service.summary(&session).unwrap().session_cost,
        totals.cost_usd.unwrap()
    );
}

#[test]
fn token_only_rows_remain_unpriced_even_if_prices_are_added_later() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let session = setup(&db);
    let service = CostService::new(db.clone());
    assert_eq!(
        service.record(request(&session, "private-model")).unwrap(),
        None
    );
    let store = ModelPricingStore::new(&db);
    let mut price = store
        .catalog()
        .unwrap()
        .find("deepseek-flash", 0)
        .unwrap()
        .clone();
    price.model = "private-model".into();
    store.replace_all(&[price]).unwrap();
    let totals = service.session_usage_totals(&session).unwrap();
    assert_eq!(
        (totals.input, totals.output, totals.unpriced_requests),
        (1000, 100, 1)
    );
    assert_eq!(totals.cost_usd, None);
    assert_eq!(
        CostStore::new(&db)
            .session_costs_detailed(&session)
            .unwrap()[0]
            .cost_usd,
        None
    );
}

#[test]
fn owned_call_uses_cache_write_snapshot_once_for_stats_and_receipt() {
    for report in [
        serde_json::json!({"raw_usage":{"cache_creation_input_tokens":200,"cache_creation":{"ephemeral_1h_input_tokens":50}}}),
        serde_json::json!({"raw_usage":{"cache_creation":{"ephemeral_1h_input_tokens":50,"ephemeral_5m_input_tokens":150}}}),
        serde_json::json!({"raw_usage":{"cache_creation_input_tokens":200,"cache_creation":{"ephemeral_1h_input_tokens":50,"ephemeral_5m_input_tokens":150}}}),
    ] {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let session = setup(&db);
        let service = CostService::new(db.clone());
        let call = RunCallUsage {
            session_id: &session,
            run_id: "pricing-run",
            call_id: "cached",
            timestamp: 2,
            report: &report,
        };
        let mut req = request(&session, "claude-sonnet-5");
        req.cache_hit_tokens = 500;
        req.cache_miss_tokens = 500;
        let receipt = service.record_run_call(&call, Some(req)).unwrap();
        assert!((receipt.cost_usd.unwrap() - 0.002275).abs() < 1e-12);
        let totals = service.session_usage_totals(&session).unwrap();
        assert_eq!(totals.cache_write, 200);
        assert_eq!(totals.cost_usd, receipt.cost_usd);
        assert_eq!(
            CostStore::new(&db)
                .run_call_receipts(&session, "pricing-run")
                .unwrap()[0]
                .cost_usd,
            receipt.cost_usd
        );
    }
}
