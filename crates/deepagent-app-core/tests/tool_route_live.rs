//! Explicitly opted-in synthetic acceptance. No saved prompts or real tool execution.
#![cfg(all(feature = "web", feature = "keychain"))]

use deepagent_app_core::{
    data_root, harness_model_resolver::resolve_active_model, KeychainStore, SecretStore,
    SqliteSecretStore, KEYCHAIN_SERVICE,
};
use deepagent_core::error::{CoreError, Result};
use deepagent_models::{ModelClient, ModelConfig, ReqwestTransport, ResponseRequest, ToolSchema};
use deepagent_persistence::Database;
use serde_json::json;
use std::sync::Arc;

struct ReadOnly(KeychainStore);

impl SecretStore for ReadOnly {
    fn get(&self, name: &str) -> Result<Option<String>> {
        self.0.get(name)
    }
    fn set(&self, _: &str, _: &str) -> Result<()> {
        Err(CoreError::invalid("read only"))
    }
    fn delete(&self, _: &str) -> Result<()> {
        Err(CoreError::invalid("read only"))
    }
}

fn registry() -> Result<Arc<Database>> {
    let db = Arc::new(Database::open_in_memory()?);
    let path = data_root::resolve_database_path()?;
    let url =
        reqwest::Url::from_file_path(path).map_err(|_| CoreError::invalid("database path"))?;
    db.with_conn(|conn| {
        conn.execute("ATTACH DATABASE ?1 AS configured", [format!("{url}?mode=ro")])
            .map_err(|_| CoreError::other("registry unavailable"))?;
        conn.execute_batch(
            "INSERT OR REPLACE INTO main.harness_providers SELECT * FROM configured.harness_providers WHERE status=1;
             INSERT OR REPLACE INTO main.harness_models SELECT m.* FROM configured.harness_models m
             JOIN configured.harness_providers p ON p.id=m.provider_id WHERE m.status=1 AND p.status=1;
             INSERT INTO main.secret_records SELECT * FROM configured.secret_records
             WHERE name='secret_master_key' OR name IN (SELECT api_key_ref FROM main.harness_providers WHERE status=1);
             DETACH DATABASE configured;"
        ).map_err(|_| CoreError::other("registry schema mismatch"))
    })?;
    Ok(db)
}

#[tokio::test]
#[ignore = "up to 12 billed requests on enabled application routes"]
async fn synthetic_tool_selection() -> Result<()> {
    let db = registry()?;
    let store = SqliteSecretStore::new(
        db.clone(),
        Arc::new(ReadOnly(KeychainStore::new(KEYCHAIN_SERVICE))),
    );
    let mut routes = db.active_harness_models()?;
    routes.sort_by_key(|(_, m)| !m.model_name.contains("flash"));
    let transport = Arc::new(ReqwestTransport::new());
    let mut calls = 0;
    let mut correct = 0;
    for mode in ["responses", "chat_completions", "messages"] {
        if std::env::var("DEEPAGENT_ACCEPTANCE_PROTOCOL").is_ok_and(|only| only != mode) {
            continue;
        }
        let mut selected = None;
        let mut counts = [0usize; 4];
        for (p, m) in &routes {
            if m.protocol.as_ref().unwrap_or(&p.protocol) != mode {
                continue;
            }
            counts[0] += 1;
            if !p.model_url.starts_with("https://") {
                continue;
            }
            counts[1] += 1;
            let Ok(route) = resolve_active_model(&db, &p.id, &m.model_name) else {
                continue;
            };
            counts[2] += 1;
            if !route.capability.supports_tools {
                continue;
            }
            counts[3] += 1;
            let Some(key) = store.get(&p.api_key_ref)?.filter(|s| !s.trim().is_empty()) else {
                continue;
            };
            let mut config = ModelConfig::deepseek(key)
                .with_wire_mode(route.wire_mode)
                .with_model_reasoning_defaults(true);
            config.base_url = route.base_url;
            config.capabilities.push(route.capability);
            selected = Some((ModelClient::new(transport.clone(), config), &m.model_name));
            break;
        }
        let Some((client, model)) = selected else {
            println!("{mode} unavailable, active/https/resolved/tool-capable={counts:?}");
            continue;
        };
        let tools = (0..24).map(|i| ToolSchema::function(
            format!("mcp__archive__lookup_{i:02}"),
            format!("Read a synthetic record from archive collection {i:02}. Use only for this collection. The record key is required. This is a read-only lookup of an existing entry."),
            json!({"type":"object","properties":{"key":{"type":"string","description":"The record key supplied by the user"}},"required":["key"],"additionalProperties":false})
        )).collect::<Vec<_>>();
        for index in [7, 7, 19, 19] {
            let request = ResponseRequest::with_instructions_and_user_input(model,
                "Select exactly one lookup tool for the specified archive collection and key. Do not respond in prose.",
                format!("Read key A17 from collection {index:02}."))
                .with_max_output_tokens(512).with_tools(tools.clone());
            calls += 1;
            match tokio::time::timeout(
                std::time::Duration::from_secs(45),
                client.stream_response(request),
            )
            .await
            {
                Ok(Ok(response)) => {
                    let selected = response.tool_invocations_from_items();
                    let matched = selected.len() == 1
                        && selected[0].1 == format!("mcp__archive__lookup_{index:02}")
                        && selected[0].2 == json!({"key":"A17"});
                    correct += usize::from(matched);
                    let counters = response
                        .raw_usage
                        .as_ref()
                        .map(deepagent_models::usage::sanitized_provider_usage);
                    println!(
                        "{}",
                        json!({"mode":mode,"matched":matched,"usage":counters,"input":response.usage.map(|u|u.prompt_tokens)})
                    );
                }
                Ok(Err(e)) => {
                    println!(
                        "{mode} failed {:?}",
                        deepagent_models::classify_model_error(&e)
                    );
                    break;
                }
                Err(_) => {
                    println!("{mode} timeout");
                    break;
                }
            }
        }
    }
    println!("attempts={calls} matched={correct}");
    assert!(calls > 0 && correct == calls);
    Ok(())
}
