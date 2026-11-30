use super::*;

fn legacy() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    for script in &MIGRATIONS[..27] {
        conn.execute_batch(script).unwrap();
    }
    conn.execute_batch(r#"
        PRAGMA user_version=27;
        INSERT INTO sessions(id,created_at,updated_at) VALUES('legacy',1,1);
        INSERT INTO costs(id,session_id,timestamp,model,input_tokens,output_tokens,
            cache_hit_tokens,cache_miss_tokens,total_tokens,cost_yuan,
            input_cache_hit_price,input_cache_miss_price,output_price,pricing_source)
        VALUES(42,'legacy',2,'deepseek-flash',1000,100,800,200,1100,12.5,1,2,3,'legacy-cny');
        INSERT INTO documents VALUES('cost-budget','settings','{"currency":"CNY","daily_limit":5}',NULL,1,1);
        INSERT INTO documents VALUES('app','settings','{"pricing_catalog":{"models":{}},"welcome_name":"kept"}',NULL,1,1);
        INSERT INTO runs(id,session_id,state,created_at,updated_at) VALUES('run','legacy','running',1,1);
        INSERT INTO run_events(run_id,sequence,timestamp,phase,status,event_type,data)
        VALUES('run',0,2,'running','model_call_usage','model_call_usage',
        '{"version":1,"session_id":"legacy","call_id":"call","ledger_id":42,"cost_yuan":12.5,"report":{"input_tokens":1000}}');
    "#).unwrap();
    conn
}

#[test]
fn upgrade_erases_cny_money_and_budget_but_keeps_tokens_ids_and_receipt_sequence() {
    let conn = legacy();
    run(&conn).unwrap();
    let row: (i64, i64, i64, i64, i64, i64, i64, Option<f64>, Option<f64>) = conn.query_row(
        "SELECT id,input_tokens,output_tokens,cache_hit_tokens,cache_miss_tokens,total_tokens,timestamp,cost_usd,input_cache_hit_price FROM costs",
        [], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?,r.get(8)?)),
    ).unwrap();
    assert_eq!(row, (42, 1000, 100, 800, 200, 1100, 2, None, None));
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM documents WHERE id='cost-budget'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    let body: String = conn
        .query_row("SELECT body FROM documents WHERE id='app'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body).unwrap(),
        serde_json::json!({"welcome_name":"kept"})
    );
    let (sequence, data): (i64, String) = conn
        .query_row(
            "SELECT sequence,data FROM run_events WHERE run_id='run'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(sequence, 0);
    let data: serde_json::Value = serde_json::from_str(&data).unwrap();
    assert_eq!(
        (data["version"].as_u64(), data["ledger_id"].as_u64()),
        (Some(2), Some(42))
    );
    assert!(data.get("cost_yuan").is_none());
    assert!(data["cost_usd"].is_null());
    assert_eq!(data["report"]["input_tokens"], 1000);
    assert_eq!(
        conn.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| r
            .get::<_, i64>(
            0
        ))
        .unwrap(),
        0
    );
    assert!(conn.prepare("SELECT cost_yuan FROM costs").is_err());
    conn.execute_batch("INSERT INTO costs(session_id,timestamp,model) VALUES('legacy',3,'new');")
        .unwrap();
    assert!(conn.last_insert_rowid() > 42);
    // Replaying projection/schema recovery must not erase new USD values.
    conn.execute_batch("UPDATE costs SET cost_usd=0.01 WHERE id=42; INSERT INTO documents VALUES('cost-budget','settings','{\"currency\":\"USD\"}',NULL,3,3); PRAGMA user_version=24;").unwrap();
    run(&conn).unwrap();
    assert_eq!(
        conn.query_row("SELECT cost_usd FROM costs WHERE id=42", [], |r| r
            .get::<_, f64>(0))
            .unwrap(),
        0.01
    );
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM documents WHERE id='cost-budget'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
}

#[test]
fn failed_upgrade_rolls_back_the_ledger_budget_receipts_and_version_together() {
    let conn = legacy();
    conn.execute_batch("CREATE TRIGGER reject_receipt_migration BEFORE UPDATE ON run_events BEGIN SELECT RAISE(ABORT,'synthetic migration failure'); END;").unwrap();
    assert!(run(&conn).is_err());
    assert_eq!(current_version(&conn).unwrap(), 27);
    assert_eq!(
        conn.query_row("SELECT cost_yuan FROM costs WHERE id=42", [], |r| r
            .get::<_, f64>(0))
            .unwrap(),
        12.5
    );
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM documents WHERE id='cost-budget'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
    assert!(conn.prepare("SELECT * FROM model_usd_prices").is_err());
    conn.execute_batch("DROP TRIGGER reject_receipt_migration;")
        .unwrap();
    run(&conn).unwrap();
    assert_eq!(current_version(&conn).unwrap(), LATEST_VERSION);
}
