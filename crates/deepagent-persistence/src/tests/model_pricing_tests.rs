use super::*;

#[test]
fn installation_seeds_sourced_usd_prices_with_exact_model_and_tier_matching() {
    let db = Database::open_in_memory().unwrap();
    let catalog = ModelPricingStore::new(&db).catalog().unwrap();
    let price = catalog.find("deepseek-flash", 1000).unwrap();
    assert_eq!(
        (price.input, price.output, price.cache_read),
        (0.3, 1.2, 0.006)
    );
    assert!(price
        .source_url
        .starts_with("https://api-docs.deepseek.com/"));
    assert_eq!(price.verified_at, "2026-11-30");
    assert!(catalog.find("private-model", 1000).is_none());
    assert!(catalog.find("deepseek-chat", 1000).is_none());
    assert_eq!(catalog.find("provider/DEEPSEEK-FLASH", 1000), Some(price));
    for (model, boundary) in [("gpt-6.2-sol", 272000), ("claude-haiku-5-5", 100000)] {
        let low = catalog.find(model, boundary).unwrap();
        let high = catalog.find(model, boundary + 1).unwrap();
        assert!(high.input > low.input, "{model}");
    }
    assert!(
        catalog.find("grok-4.3", 199999).unwrap().input
            < catalog.find("grok-4.3", 200000).unwrap().input
    );
}

#[test]
fn cache_buckets_are_disjoint_and_tiny_prices_are_not_rounded_to_zero() {
    let db = Database::open_in_memory().unwrap();
    let catalog = ModelPricingStore::new(&db).catalog().unwrap();
    let price = catalog.find("claude-sonnet-5", 1000).unwrap();
    assert!((price.calculate(1000, 100, 500, 200, 50).unwrap() - 0.002275).abs() < 1e-12);
    let price = catalog.find("deepseek-flash", 1).unwrap();
    assert_eq!(price.calculate(1, 0, 1, 0, 0), Some(0.006 / 1_000_000.0));
    assert_eq!(
        price.calculate(1, 0, 9, 9, 9),
        price.calculate(1, 0, 1, 0, 0)
    );
}

#[test]
fn explicit_database_changes_survive_reopen_and_invalid_replacements_are_atomic() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("prices.sqlite");
    {
        let db = Database::open(&path).unwrap();
        let store = ModelPricingStore::new(&db);
        let mut price = store
            .catalog()
            .unwrap()
            .find("deepseek-flash", 0)
            .unwrap()
            .clone();
        price.input = 0.0;
        store.replace_all(&[price.clone()]).unwrap();
        for invalid in [f64::NAN, -1.0, f64::INFINITY] {
            let mut bad = price.clone();
            bad.input = invalid;
            assert!(store.replace_all(&[bad]).is_err());
        }
        let mut bad = price.clone();
        bad.min_input_tokens = u64::MAX;
        assert!(store.replace_all(&[bad]).is_err());
        assert!(store.replace_all(&[price.clone(), price.clone()]).is_err());
        assert_eq!(
            store.catalog().unwrap().find("deepseek-flash", 0),
            Some(&price)
        );
        // A database failure after DELETE must roll back the whole replacement.
        db.with_conn(|conn| conn.execute_batch("CREATE TRIGGER reject_prices BEFORE INSERT ON model_usd_prices BEGIN SELECT RAISE(ABORT,'synthetic failure'); END;").map_err(map_sqlite)).unwrap();
        assert!(store.replace_all(&[price]).is_err());
        assert_eq!(
            store
                .catalog()
                .unwrap()
                .find("deepseek-flash", 0)
                .unwrap()
                .input,
            0.0
        );
    }
    let db = Database::open(&path).unwrap();
    let store = ModelPricingStore::new(&db);
    assert_eq!(
        store
            .catalog()
            .unwrap()
            .find("deepseek-flash", 0)
            .unwrap()
            .input,
        0.0
    );
    assert!(store
        .catalog()
        .unwrap()
        .find("deepseek-v4-pro", 0)
        .is_none());
    store.replace_all(&[]).unwrap();
    drop(db);
    assert!(ModelPricingStore::new(&Database::open(&path).unwrap())
        .catalog()
        .unwrap()
        .find("deepseek-flash", 0)
        .is_none());
}
