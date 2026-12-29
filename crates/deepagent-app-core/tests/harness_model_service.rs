//! Harness model service: provider + model management for the main settings
//! "模型" page (plan §3, §8). Canvas providers are not involved.

use std::sync::Arc;

use deepagent_app_core::harness_model_service::{
    HarnessModelInput, HarnessModelService, HarnessModelView, HarnessProviderInput,
};
use deepagent_app_core::{MemorySecretStore, SecretStore};
use deepagent_models::transport::{HttpTransport, MockTransport};
use deepagent_models::WireMode;
use deepagent_persistence::harness_registry::HarnessProvider;
use deepagent_persistence::Database;

#[path = "../../deepagent-models/tests/support/sdk_capture.rs"]
mod sdk_fixture;

#[path = "../../deepagent-models/tests/support/sse_protocol_fixture.rs"]
mod wire_fixture;

#[allow(dead_code)]
#[path = "../../../tests/sdk-protocol-p0/tests/support/http_fixture.rs"]
mod http_fixture;

struct LoopbackTransport;
#[async_trait::async_trait]
impl HttpTransport for LoopbackTransport {
    fn sdk_runtime(&self) -> deepagent_core::Result<deepagent_models::sdk::SdkRuntime> {
        deepagent_models::sdk::SdkRuntime::new(
            reqwest_sdk::Client::builder().no_proxy(),
            Default::default(),
        )
    }

    async fn stream(
        &self,
        _: deepagent_models::TransportRequest,
        _: &mut dyn deepagent_models::transport::EventSink,
    ) -> deepagent_core::Result<()> {
        panic!("catalog must execute through SDK HTTP")
    }
}

fn json_response(status: u16, body: String) -> reqwest_sdk::Response {
    http::Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .body(body)
        .unwrap()
        .into()
}

fn service_with_models_response(body: &str) -> (HarnessModelService, Arc<MemorySecretStore>) {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let secrets = Arc::new(MemorySecretStore::new());
    let transport: Arc<dyn HttpTransport> = Arc::new(MockTransport::with_get_json(body));
    let service = HarnessModelService::new(db, secrets.clone(), transport);
    (service, secrets)
}

#[tokio::test]
async fn onboarding_authenticates_both_builtin_routes_without_configuring_chat() {
    struct ProviderProbe;
    #[async_trait::async_trait]
    impl HttpTransport for ProviderProbe {
        async fn stream(
            &self,
            _: deepagent_models::TransportRequest,
            _: &mut dyn deepagent_models::transport::EventSink,
        ) -> deepagent_core::Result<()> {
            panic!("onboarding must not send inference");
        }

        fn sdk_runtime(&self) -> deepagent_core::Result<deepagent_models::sdk::SdkRuntime> {
            sdk_fixture::routed_response(
                |request| {
                    assert_eq!(request.method(), "GET");
                    let key = request.headers()["authorization"].to_str().unwrap();
                    if key == "Bearer fixture-rejected-key" {
                        return json_response(401, r#"{"error":{"message":"rejected fixture-rejected-key","type":"authentication_error","code":"invalid_api_key"}}"#.into());
                    }
                    let body = match (request.url().as_str(), key) {
                        ("https://api.layso.ai/v1/models", "Bearer fixture-layso-key") => {
                            r#"{"data":[{"id":"fixture-model"}]}"#
                        }
                        ("https://api.deepseek.com/models", "Bearer fixture-deepseek-key") => {
                            r#"{"data":[]}"#
                        }
                        _ => panic!("unexpected provider or credential"),
                    };
                    json_response(200, body.into())
                },
                |_| {},
                Default::default(),
            )
        }
    }

    let db = Arc::new(Database::open_in_memory().unwrap());
    let secrets = Arc::new(MemorySecretStore::new());
    let service = HarnessModelService::new(db.clone(), secrets.clone(), Arc::new(ProviderProbe));
    let original = db.list_harness_providers().unwrap();
    assert_eq!(original.len(), 2);
    for (id, key) in [
        ("layso", "fixture-layso-key"),
        ("deepseek", "fixture-deepseek-key"),
    ] {
        let reference = format!("harness_provider:{id}");
        assert!(secrets.get(&reference).unwrap().is_none());
        let failure = service
            .connect_provider(id, "fixture-rejected-key")
            .await
            .unwrap_err();
        assert!(failure.to_string().contains("401"));
        assert!(!failure.to_string().contains("fixture-rejected-key"));
        assert!(secrets.get(&reference).unwrap().is_none());

        service
            .connect_provider(id, &format!(" {key} "))
            .await
            .unwrap();
        assert_eq!(secrets.get(&reference).unwrap().as_deref(), Some(key));
        assert!(service
            .connect_provider(id, "fixture-rejected-key")
            .await
            .is_err());
        assert_eq!(secrets.get(&reference).unwrap().as_deref(), Some(key));
        assert!(service.list_models(id).unwrap().is_empty());
    }
    assert_eq!(db.list_harness_providers().unwrap(), original);
    assert!(db.harness_chat_model_selection().unwrap().is_none());
}

#[tokio::test]
async fn onboarding_rejects_a_success_body_without_a_model_listing() {
    let (service, secrets) =
        service_with_models_response(r#"{"error":{"message":"gateway error"}}"#);
    assert!(service
        .connect_provider("layso", "fixture-key")
        .await
        .is_err());
    assert!(!service
        .list_providers()
        .unwrap()
        .iter()
        .any(|provider| provider.has_api_key));
    assert!(secrets.get("harness_provider:layso").unwrap().is_none());
}

#[tokio::test]
async fn messages_discovery_preserves_deployment_prefix_and_sdk_authentication() {
    for (base, expected) in [
        ("/anthropic", "/anthropic/v1/models"),
        ("/anthropic/v1/", "/anthropic/v1/models"),
        ("", "/v1/models"),
        ("/v1/", "/v1/models"),
    ] {
        let server = http_fixture::Fixture::start(http_fixture::Reply::json(200, serde_json::json!({
            "data":[{"id":"fixture","type":"model","display_name":"Fixture","created_at":"2026-01-01T00:00:00Z"}],
            "has_more":false,"first_id":"fixture","last_id":"fixture"
        }))).await;
        let base = format!("{}{base}", server.url);
        let service = HarnessModelService::new(
            Arc::new(Database::open_in_memory().unwrap()),
            Arc::new(MemorySecretStore::new()),
            Arc::new(LoopbackTransport),
        );
        let mut provider = input("messages", Some("synthetic"));
        provider.protocol = "messages".into();
        provider.model_url = base.clone();
        service.save_provider(provider).unwrap();
        let models = service.fetch_models("messages").await.unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].model_name, "fixture");
        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].line, format!("GET {expected} HTTP/1.1"));
        assert_eq!(requests[0].headers["x-api-key"], "synthetic");
        assert_eq!(requests[0].headers["anthropic-version"], "2023-06-01");
        assert_eq!(
            service
                .list_providers()
                .unwrap()
                .into_iter()
                .find(|provider| provider.id == "messages")
                .unwrap()
                .model_url,
            base
        );
    }
}

fn input(id: &str, api_key: Option<&str>) -> HarnessProviderInput {
    HarnessProviderInput {
        id: Some(id.into()),
        channel: format!("{id} channel"),
        logo: String::new(),
        website_url: None,
        model_url: "https://provider.test/v1".into(),
        protocol: "chat_completions".into(),
        balance_kind: "auto".into(),
        enabled: true,
        api_key: api_key.map(str::to_string),
    }
}

#[test]
fn website_and_uploaded_logo_round_trip_without_exposing_credentials() {
    let (service, _) = service_with_models_response("{}");
    let mut provider = input("custom", Some("synthetic-provider-key"));
    provider.website_url = Some("https://provider.test/".into());
    provider.logo = "data:image/png;base64,iVBORw0KGgo=".into();
    let saved = service.save_provider(provider).unwrap();
    assert_eq!(saved.website_url, "https://provider.test/");
    assert!(saved.logo.starts_with("data:image/png;base64,"));
    assert!(saved.has_api_key);
    assert!(!serde_json::to_string(&saved)
        .unwrap()
        .contains("synthetic-provider-key"));
    let saved = service.save_provider(input("custom", None)).unwrap();
    assert_eq!(
        saved.website_url, "https://provider.test/",
        "older clients preserve the website"
    );
}

#[test]
fn invalid_branding_is_rejected_before_writing_a_secret() {
    let (service, secrets) = service_with_models_response("{}");
    for website in [
        "javascript:alert(1)",
        "file:///test",
        "https://user:secret@provider.test/",
    ] {
        let mut provider = input("bad", Some("synthetic"));
        provider.website_url = Some(website.into());
        assert!(service.save_provider(provider).is_err());
    }
    for logo in [
        "https://remote.test/logo.svg".to_string(),
        "data:image/svg+xml;base64,PHN2Zy8+".into(),
        format!("data:image/png;base64,{}", "A".repeat(1_398_108)),
    ] {
        let mut provider = input("bad", Some("synthetic"));
        provider.logo = logo;
        assert!(service.save_provider(provider).is_err());
    }
    assert!(secrets.get("harness_provider:bad").unwrap().is_none());
}

#[tokio::test]
async fn balance_none_is_a_real_noop_and_does_not_require_a_secret() {
    let (service, secrets, db) = legacy_provider_service();
    db.save_harness_provider(&HarnessProvider {
        id: "no-balance".into(),
        channel: "No Balance".into(),
        logo: String::new(),
        website_url: String::new(),
        model_url: "https://provider.example/v1".into(),
        protocol: "responses".into(),
        api_key_ref: "harness_provider:no-balance".into(),
        balance_kind: "none".into(),
        enabled: true,
        revision: 0,
    })
    .unwrap();
    let result = service.fetch_balance("no-balance").await.unwrap();
    assert_eq!(result.provider_id, "no-balance");
    assert_eq!(result.balance_kind, "none");
    assert_eq!(result.amount.amount, None);
    assert!(!result.amount.unlimited);
    assert!(secrets
        .get("harness_provider:no-balance")
        .unwrap()
        .is_none());
}

// V24 imports the existing key by reference rather than copying its plaintext.
fn legacy_provider_service() -> (HarnessModelService, Arc<MemorySecretStore>, Arc<Database>) {
    let db = Arc::new(Database::open_in_memory().unwrap());
    db.save_harness_provider(&HarnessProvider {
        id: "deepseek".into(),
        channel: "DeepSeek".into(),
        logo: String::new(),
        website_url: String::new(),
        model_url: "https://api.deepseek.com".into(),
        protocol: "responses".into(),
        api_key_ref: "deepseek_api_key".into(),
        balance_kind: "official".into(),
        enabled: true,
        revision: 0,
    })
    .unwrap();
    let secrets = Arc::new(MemorySecretStore::new());
    secrets.set("deepseek_api_key", "test-legacy-key").unwrap();
    let transport = Arc::new(MockTransport::with_get_json(
        "{\"data\":[{\"id\":\"deepseek-flash\"}]}",
    ));
    (
        HarnessModelService::new(db.clone(), secrets.clone(), transport),
        secrets,
        db,
    )
}

#[test]
fn legacy_provider_metadata_edits_keep_the_imported_key_reference() {
    let (service, secrets, db) = legacy_provider_service();
    assert!(service.list_providers().unwrap()[0].has_api_key);

    for key in [None, Some("   ")] {
        let saved = service.save_provider(input("deepseek", key)).unwrap();
        assert!(
            saved.has_api_key,
            "metadata edits must retain the imported key"
        );
        assert_eq!(
            db.list_harness_providers()
                .unwrap()
                .into_iter()
                .find(|provider| provider.id == "deepseek")
                .unwrap()
                .api_key_ref,
            "deepseek_api_key"
        );
        assert_eq!(
            futures_block_on(service.fetch_models("deepseek"))
                .unwrap()
                .len(),
            1
        );
    }
    assert_eq!(
        secrets.get("deepseek_api_key").unwrap().as_deref(),
        Some("test-legacy-key")
    );
    assert!(secrets.get("harness_provider:deepseek").unwrap().is_none());
}

#[test]
fn legacy_provider_key_rotation_updates_the_referenced_secret_without_copying_it() {
    let (service, secrets, db) = legacy_provider_service();

    let saved = service
        .save_provider(input("deepseek", Some("test-rotated-key")))
        .unwrap();

    assert!(saved.has_api_key);
    assert_eq!(
        db.list_harness_providers()
            .unwrap()
            .into_iter()
            .find(|provider| provider.id == "deepseek")
            .unwrap()
            .api_key_ref,
        "deepseek_api_key"
    );
    assert_eq!(
        secrets.get("deepseek_api_key").unwrap().as_deref(),
        Some("test-rotated-key")
    );
    assert!(secrets.get("harness_provider:deepseek").unwrap().is_none());
}

#[test]
fn legacy_provider_removal_deletes_its_referenced_secret() {
    let (service, secrets, _db) = legacy_provider_service();
    secrets
        .set("another-provider-key", "test-unrelated-key")
        .unwrap();

    assert!(service.remove_provider("deepseek").unwrap());

    assert!(secrets.get("deepseek_api_key").unwrap().is_none());
    assert_eq!(
        secrets.get("another-provider-key").unwrap().as_deref(),
        Some("test-unrelated-key")
    );
    assert!(service
        .list_providers()
        .unwrap()
        .iter()
        .all(|provider| provider.id != "deepseek"));
}

#[test]
fn saving_a_key_stores_it_as_a_secret_and_never_returns_it() {
    let (service, secrets) = service_with_models_response("{\"data\":[]}");

    let view = service
        .save_provider(input("alpha", Some("sk-secret-123")))
        .unwrap();

    assert!(view.has_api_key);
    assert_eq!(
        secrets.get("harness_provider:alpha").unwrap().as_deref(),
        Some("sk-secret-123")
    );
    let json = serde_json::to_string(&view).unwrap();
    assert!(!json.contains("sk-secret"), "view leaked the key: {json}");
}

#[test]
fn saving_without_a_key_keeps_the_existing_key() {
    let (service, secrets) = service_with_models_response("{\"data\":[]}");
    service
        .save_provider(input("alpha", Some("sk-first")))
        .unwrap();

    let view = service.save_provider(input("alpha", None)).unwrap();

    assert!(view.has_api_key);
    assert_eq!(
        secrets.get("harness_provider:alpha").unwrap().as_deref(),
        Some("sk-first")
    );
    assert_eq!(view.revision, 2);
}

#[test]
fn fetched_models_are_stored_inactive_under_their_provider() {
    let (service, _secrets) = service_with_models_response(
        "{\"object\":\"list\",\"data\":[{\"id\":\"m-a\"},{\"id\":\"m-b\"}]}",
    );
    service
        .save_provider(input("alpha", Some("sk-test")))
        .unwrap();

    let fetched = futures_block_on(service.fetch_models("alpha")).unwrap();

    let names: Vec<(String, bool)> = fetched
        .iter()
        .map(|model| (model.model_name.clone(), model.active))
        .collect();
    assert_eq!(
        names,
        vec![("m-a".to_string(), false), ("m-b".to_string(), false)]
    );
    assert_eq!(service.list_models("alpha").unwrap().len(), 2);
    assert!(service.active_models().unwrap().is_empty());
}

#[tokio::test]
async fn messages_discovery_uses_the_product_default_when_the_provider_omits_the_ceiling() {
    let body = r#"{"data":[{"id":"claude-opus-5-5","type":"model","display_name":"Claude","created_at":"2026-01-01T00:00:00Z"},{"id":"declared","type":"model","display_name":"Declared","created_at":"2026-01-01T00:00:00Z","max_output_tokens":131072}],"has_more":false,"first_id":"claude-opus-5-5","last_id":"declared"}"#;
    let server = http_fixture::Fixture::start(http_fixture::Reply::json(
        200,
        serde_json::from_str(body).unwrap(),
    ))
    .await;
    let service = HarnessModelService::new(
        Arc::new(Database::open_in_memory().unwrap()),
        Arc::new(MemorySecretStore::new()),
        Arc::new(LoopbackTransport),
    );
    let mut provider = input("third-party", Some("synthetic"));
    provider.protocol = "messages".into();
    provider.model_url = server.url.clone();
    service.save_provider(provider).unwrap();

    let models = service.fetch_models("third-party").await.unwrap();
    let ceiling = |name| {
        models
            .iter()
            .find(|model| model.model_name == name)
            .unwrap()
            .output_limit
    };
    assert_eq!(ceiling("claude-opus-5-5"), 128_000);
    assert_eq!(ceiling("declared"), 131_072);
}

#[test]
fn fetching_models_preserves_saved_model_configuration() {
    let (service, _, db) = legacy_provider_service();
    let saved = deepagent_persistence::harness_registry::HarnessModel {
        provider_id: "deepseek".into(),
        model_name: "deepseek-flash".into(),
        display_name: "Configured model".into(),
        protocol: Some("messages".into()),
        context_window: 64_000,
        output_limit: 4_096,
        capabilities: serde_json::json!({"thinking_levels":["off","medium"],
            "thinking_disable":true})
        .to_string(),
        active: true,
    };
    db.save_harness_models("deepseek", std::slice::from_ref(&saved))
        .unwrap();
    futures_block_on(service.fetch_models("deepseek")).unwrap();
    let refreshed = db.list_harness_models("deepseek").unwrap().remove(0);
    assert_eq!(refreshed.context_window, saved.context_window);
    assert_eq!(refreshed.output_limit, saved.output_limit);
    let metadata: serde_json::Value = serde_json::from_str(&refreshed.capabilities).unwrap();
    assert_eq!(metadata["input_modalities_source"], "fallback");
    assert!(metadata.get("input_modalities").is_none());
    assert_eq!(
        service.active_models().unwrap()[0].thinking_levels,
        ["off", "medium"]
    );
}

#[test]
fn fetching_new_models_retains_declared_capacity_and_effort_without_name_guessing() {
    let (service, _) = service_with_models_response(
        r#"{"data":[{
        "id":"unknown-model","context_window":64000,"max_output_tokens":4096,
        "effort":{"supported_levels":["low","medium"],"default_level":"medium"}
    }]}"#,
    );
    service
        .save_provider(input("alpha", Some("test-key")))
        .unwrap();
    let fetched = futures_block_on(service.fetch_models("alpha")).unwrap();
    assert_eq!(fetched[0].context_window, 64_000);
    assert_eq!(fetched[0].output_limit, 4_096);
    assert!(!fetched[0].active);
    service
        .set_model_active("alpha", "unknown-model", true)
        .unwrap();
    let active = service.active_models().unwrap().remove(0);
    assert_eq!(active.thinking_levels, ["low", "medium"]);
}

#[test]
fn zero_catalog_capacity_does_not_abort_model_refresh() {
    let (service, _) =
        service_with_models_response(r#"{"data":[{"id":"grok-imagine-video","owned_by":"xai"}]}"#);
    service
        .save_provider(input("alpha", Some("test-key")))
        .unwrap();

    let fetched = futures_block_on(service.fetch_models("alpha")).unwrap();

    assert_eq!(fetched.len(), 1);
    assert_eq!(fetched[0].model_name, "grok-imagine-video");
    assert!(fetched[0].output_limit > 0);
    assert!(fetched[0].context_window > 0);
}

#[test]
fn invalid_discovery_metadata_cannot_partially_replace_saved_models() {
    for invalid in [
        serde_json::json!({"id":""}),
        serde_json::json!({"id":"valid"}),
        serde_json::json!({"id":"invalid","context_window":0}),
        serde_json::json!({"id":"invalid","max_output_tokens":u64::MAX}),
        serde_json::json!({"id":"invalid","effort":{"supported_levels":["future"]}}),
    ] {
        let body = serde_json::json!({"data":[{"id":"valid"},invalid]}).to_string();
        let (service, _) = service_with_models_response(&body);
        service
            .save_provider(input("alpha", Some("test-key")))
            .unwrap();
        assert!(futures_block_on(service.fetch_models("alpha")).is_err());
        assert!(service.list_models("alpha").unwrap().is_empty());
    }
}

#[test]
fn tool_protocol_does_not_follow_endpoint_or_protocol_changes() {
    let (service, _, db) = legacy_provider_service();
    futures_block_on(service.fetch_models("deepseek")).unwrap();
    service
        .set_model_active("deepseek", "deepseek-flash", true)
        .unwrap();
    let policy = deepagent_models::ToolProtocol {
        native_search: true,
        max_total_bytes: Some(128),
        ..Default::default()
    };
    service
        .set_tool_protocol("deepseek", "deepseek-flash", Some(policy))
        .unwrap();
    let resolve = || {
        deepagent_app_core::harness_model_resolver::resolve_active_model(
            &db,
            "deepseek",
            "deepseek-flash",
        )
        .unwrap()
        .capability
        .tool_protocol
    };
    let (mut provider, mut model) = db
        .harness_model_route("deepseek", "deepseek-flash")
        .unwrap()
        .unwrap();
    model.protocol = Some("messages".into());
    db.save_harness_models("deepseek", std::slice::from_ref(&model))
        .unwrap();
    assert_eq!(resolve(), None);
    model.protocol = None;
    db.save_harness_models("deepseek", &[model]).unwrap();
    assert_eq!(resolve(), Some(policy));
    provider.model_url = "https://gateway.test/v1".into();
    db.save_harness_provider(&provider).unwrap();
    assert_eq!(resolve(), None);
}

#[test]
fn p2_provider_catalog_scopes_same_model_and_retracts_stale_policy() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let secrets = Arc::new(MemorySecretStore::new());
    let catalog = |body: &str| {
        HarnessModelService::new(
            db.clone(),
            secrets.clone(),
            Arc::new(MockTransport::with_get_json(body)),
        )
    };
    let native = catalog(
        r#"{"data":[{"id":"shared","tool_protocol":{"native_search":true,"max_total_bytes":8192}}]}"#,
    );
    let plain = catalog(r#"{"data":[{"id":"shared"}]}"#);
    for (id, service) in [("alpha", &native), ("beta", &plain)] {
        service.save_provider(input(id, Some("fixture"))).unwrap();
        futures_block_on(service.fetch_models(id)).unwrap();
        service.set_model_active(id, "shared", true).unwrap();
    }
    let resolve = |id| {
        deepagent_app_core::harness_model_resolver::resolve_active_model(&db, id, "shared")
            .unwrap()
            .capability
            .tool_protocol
    };
    let policy = resolve("alpha").unwrap();
    assert!(policy.native_search);
    assert_eq!(policy.max_total_bytes, Some(8192));
    assert_eq!(resolve("beta"), None);
    futures_block_on(plain.fetch_models("alpha")).unwrap();
    assert_eq!(resolve("alpha"), None);
}

#[test]
fn p2_model_tool_override_survives_refresh_and_can_be_cleared() {
    let (service, _, db) = legacy_provider_service();
    futures_block_on(service.fetch_models("deepseek")).unwrap();
    service
        .set_model_active("deepseek", "deepseek-flash", true)
        .unwrap();
    let resolve = || {
        deepagent_app_core::harness_model_resolver::resolve_active_model(
            &db,
            "deepseek",
            "deepseek-flash",
        )
        .unwrap()
        .capability
        .tool_protocol
    };
    let policy = deepagent_models::ToolProtocol {
        native_search: true,
        namespaces: true,
        max_schema_bytes: Some(4096),
        ..Default::default()
    };
    assert_eq!(resolve(), None);
    service
        .set_tool_protocol("deepseek", "deepseek-flash", Some(policy))
        .unwrap();
    futures_block_on(service.fetch_models("deepseek")).unwrap();
    assert_eq!(resolve(), Some(policy));
    service
        .set_tool_protocol("deepseek", "deepseek-flash", None)
        .unwrap();
    assert_eq!(resolve(), None);
}

#[test]
fn model_editor_updates_registry_capabilities_and_preserves_activation_and_other_metadata() {
    let (service, _, db) = legacy_provider_service();
    futures_block_on(service.fetch_models("deepseek")).unwrap();
    service
        .set_model_active("deepseek", "deepseek-flash", true)
        .unwrap();
    let mut row = db.list_harness_models("deepseek").unwrap().remove(0);
    row.capabilities = r#"{"supports_tools":false}"#.into();
    db.save_harness_models("deepseek", &[row]).unwrap();
    let input = HarnessModelInput {
        provider_id: "deepseek".into(),
        model_name: "deepseek-flash".into(),
        display_name: "Edited model".into(),
        protocol: Some("messages".into()),
        context_window: 64_000,
        output_limit: 4_096,
        use_full_context: false,
        catalog_model_id: None,
        inline_thinking_tags: false,
        reasoning_efforts: Some(
            serde_json::from_value(serde_json::json!({"off":null,"medium":"medium"})).unwrap(),
        ),
        default_reasoning_effort: None,
        thinking_format: None,
    };
    let saved = service.save_model(input.clone()).unwrap();
    assert!(saved.active);
    assert_eq!(saved.display_name, "Edited model");
    assert_eq!(saved.protocol.as_deref(), Some("messages"));
    assert_eq!(saved.context_window, 64_000);
    assert_eq!(saved.output_limit, 4_096);
    assert_eq!(saved.thinking_levels, ["off", "medium"]);
    assert_eq!(saved.thinking_distinct, ["off", "medium"]);
    assert!(saved.thinking_disable);
    let stored: serde_json::Value =
        serde_json::from_str(&db.list_harness_models("deepseek").unwrap()[0].capabilities).unwrap();
    assert_eq!(stored["supports_tools"], false);
    let route = deepagent_app_core::harness_model_resolver::resolve_active_model(
        &db,
        "deepseek",
        "deepseek-flash",
    )
    .unwrap();
    assert!(route
        .capability
        .resolve_reasoning_effort(Some(deepagent_models::ReasoningEffort::High))
        .is_err());
    futures_block_on(service.fetch_models("deepseek")).unwrap();
    assert_eq!(service.list_models("deepseek").unwrap()[0], saved);

    for invalid in [
        HarnessModelInput {
            context_window: 0,
            ..input.clone()
        },
        HarnessModelInput {
            output_limit: 0,
            ..input.clone()
        },
        HarnessModelInput {
            output_limit: u32::MAX as i64 + 1,
            ..input.clone()
        },
        HarnessModelInput {
            protocol: Some("unknown".into()),
            ..input.clone()
        },
    ] {
        assert!(service.save_model(invalid).is_err());
        assert_eq!(service.list_models("deepseek").unwrap()[0], saved);
    }
    assert!(service
        .save_model(HarnessModelInput {
            model_name: "missing".into(),
            ..input
        })
        .is_err());
    assert_eq!(service.list_models("deepseek").unwrap().len(), 1);
}

#[test]
fn inline_thinking_tag_capability_persists_into_the_runtime_route() {
    let (service, _, db) = legacy_provider_service();
    futures_block_on(service.fetch_models("deepseek")).unwrap();
    service
        .set_model_active("deepseek", "deepseek-flash", true)
        .unwrap();
    let saved = service
        .save_model(HarnessModelInput {
            provider_id: "deepseek".into(),
            model_name: "deepseek-flash".into(),
            display_name: "DeepSeek Flash".into(),
            protocol: Some("chat_completions".into()),
            context_window: 1_000_000,
            output_limit: 32_000,
            use_full_context: false,
            catalog_model_id: None,
            inline_thinking_tags: true,
            reasoning_efforts: None,
            default_reasoning_effort: None,
            thinking_format: None,
        })
        .unwrap();

    assert!(saved.inline_thinking_tags);
    let route = deepagent_app_core::harness_model_resolver::resolve_active_model(
        &db,
        "deepseek",
        "deepseek-flash",
    )
    .unwrap();
    assert!(route.capability.inline_thinking_tags);
}

#[test]
fn model_views_expose_ui_fields_in_camel_case() {
    let (service, _secrets) = service_with_models_response("{\"data\":[{\"id\":\"m-a\"}]}");
    service
        .save_provider(input("alpha", Some("sk-test")))
        .unwrap();
    futures_block_on(service.fetch_models("alpha")).unwrap();
    service.set_model_active("alpha", "m-a", true).unwrap();

    let listed: Vec<HarnessModelView> = service.list_models("alpha").unwrap();

    assert_eq!(listed.len(), 1);
    let json = serde_json::to_value(&listed[0]).unwrap();
    assert_eq!(json["providerId"], "alpha");
    assert_eq!(json["modelName"], "m-a");
    assert_eq!(json["displayName"], "m-a");
    assert!(json["protocol"].is_null(), "null means inherit: {json}");
    assert_eq!(json["contextWindow"], 1_000_000);
    assert_eq!(json["outputLimit"], 131_072);
    assert_eq!(json["active"], true);
    assert_eq!(json["inlineThinkingTags"], false);
}

#[test]
fn fetching_without_a_saved_key_is_refused() {
    let (service, _secrets) = service_with_models_response("{\"data\":[]}");
    service.save_provider(input("alpha", None)).unwrap();

    let error =
        futures_block_on(service.fetch_models("alpha")).expect_err("no key means no request");

    assert!(error.to_string().contains("API key"), "{error}");
}

#[test]
fn activated_models_report_their_effective_protocol_and_endpoint() {
    let (service, _secrets) = service_with_models_response("{\"data\":[{\"id\":\"m-a\"}]}");
    service
        .save_provider(input("alpha", Some("sk-test")))
        .unwrap();
    futures_block_on(service.fetch_models("alpha")).unwrap();
    service.set_model_active("alpha", "m-a", true).unwrap();

    let active = service.active_models().unwrap();

    assert_eq!(active.len(), 1);
    assert_eq!(active[0].provider_id, "alpha");
    assert_eq!(active[0].model_name, "m-a");
    assert_eq!(
        active[0].protocol, "chat_completions",
        "inherits the provider protocol"
    );
    assert_eq!(active[0].model_url, "https://provider.test/v1");
}

#[test]
fn active_and_saved_model_report_only_their_own_connection_credentials() {
    let (service, _) = service_with_models_response(r#"{"data":[{"id":"m-a"}]}"#);
    for id in ["alpha", "beta"] {
        service
            .save_provider(input(id, Some("fixture-key")))
            .unwrap();
        futures_block_on(service.fetch_models(id)).unwrap();
        service.set_model_active(id, "m-a", true).unwrap();
    }
    assert!(service.select_model("alpha", "m-a").unwrap().has_api_key);
    service.clear_credentials().unwrap();
    assert!(!service.selected_model().unwrap().unwrap().has_api_key);
    service
        .save_provider(input("beta", Some("restored")))
        .unwrap();
    let models = service.active_models().unwrap();
    assert_eq!(models.len(), 2);
    for model in models {
        assert_eq!(model.has_api_key, model.provider_id == "beta");
        assert!(!serde_json::to_string(&model).unwrap().contains("restored"));
    }
    service
        .save_provider(input("alpha", Some("restored")))
        .unwrap();
    service.save_provider(input("alpha", Some("  "))).unwrap();
    assert!(service.selected_model().unwrap().unwrap().has_api_key);
}

#[test]
fn active_model_thinking_uses_the_registry_contract_before_legacy_effort() {
    let (service, _, db) = legacy_provider_service();
    let capability = serde_json::json!({
        "thinking_levels": ["off", "low", "medium", "high", "max"],
        "thinking_distinct": ["low", "high", "max"],
        "thinking_disable": true,
        "effort": {"supported_levels": ["high"]}
    });
    db.save_harness_models(
        "deepseek",
        &[deepagent_persistence::harness_registry::HarnessModel {
            provider_id: "deepseek".into(),
            model_name: "test-thinking".into(),
            display_name: "Test Thinking".into(),
            protocol: None,
            context_window: 100_000,
            output_limit: 8_192,
            capabilities: capability.to_string(),
            active: true,
        }],
    )
    .unwrap();
    for view in [
        service.active_models().unwrap().remove(0),
        service.select_model("deepseek", "test-thinking").unwrap(),
        service.selected_model().unwrap().unwrap(),
    ] {
        let json = serde_json::to_value(view).unwrap();
        assert_eq!(json["thinkingLevels"], capability["thinking_levels"]);
        assert_eq!(json["thinkingDistinct"], capability["thinking_levels"]);
        assert_eq!(json["thinkingDisable"], true);
    }
}

#[test]
fn unknown_models_receive_the_configured_capability_defaults() {
    let (service, _) = service_with_models_response("{\"data\":[{\"id\":\"unknown-model\"}]}");
    service
        .save_provider(input("alpha", Some("test-key")))
        .unwrap();
    futures_block_on(service.fetch_models("alpha")).unwrap();
    service
        .set_model_active("alpha", "unknown-model", true)
        .unwrap();
    let view = service.active_models().unwrap().remove(0);
    assert_eq!(view.thinking_levels, ["low", "medium", "high"]);
    assert_eq!(view.context_window, 1_000_000);
    assert_eq!(view.effective_context_window, 272_000);
    assert!(!view.thinking_disable);
    assert_eq!(view.reasoning_effort, None);
    assert_eq!(view.default_reasoning_effort, None);
    let listed = service.list_models("alpha").unwrap().remove(0);
    assert!(listed.input_modalities.is_empty());
    assert!(listed.reasoning_efforts.is_none());
    assert!(listed.thinking_format.is_none());
    assert_eq!(listed.effective_context_window, 272_000);
}

#[test]
fn claude_catalog_metadata_selects_adaptive_thinking_for_messages() {
    let (service, _, db) = legacy_provider_service();
    db.save_harness_models(
        "deepseek",
        &[deepagent_persistence::harness_registry::HarnessModel {
            provider_id: "deepseek".into(),
            model_name: "claude-opus-5-5".into(),
            display_name: "Claude".into(),
            protocol: Some("messages".into()),
            context_window: 1_000_000,
            output_limit: 8192,
            capabilities: r#"{"catalog_model_id":"anthropic/claude-opus-5-5"}"#.into(),
            active: true,
        }],
    )
    .unwrap();
    // An explicit catalog binding is independent of the URL and display name.
    let mut provider = input("deepseek", Some("synthetic"));
    provider.model_url = "https://gateway.test/v1".into();
    service.save_provider(provider).unwrap();
    let view = service.list_models("deepseek").unwrap().remove(0);
    assert_eq!(view.context_window, 1_000_000);
    assert_eq!(view.thinking_distinct, ["low", "medium", "high", "max"]);
    assert!(!view.thinking_disable);
    assert_eq!(
        view.effective_thinking_format,
        deepagent_models::thinking::ThinkingFormat::Adaptive
    );
    let selected = service
        .select_model_with_reasoning("deepseek", "claude-opus-5-5", Some("low"))
        .unwrap();
    assert_eq!(selected.reasoning_effort.as_deref(), Some("low"));
    let route = deepagent_app_core::harness_model_resolver::resolve_active_model(
        &db,
        "deepseek",
        "claude-opus-5-5",
    )
    .unwrap();
    assert_eq!(route.capability.context_window, 1_000_000);
    assert_eq!(
        route.capability.resolve_reasoning_effort(None).unwrap(),
        None
    );
    let thinking = route.capability.thinking.unwrap();
    assert_eq!(
        thinking.thinking_format,
        deepagent_models::thinking::ThinkingFormat::Adaptive
    );
    assert!(thinking.adaptive_on_omission);
}

#[test]
fn effort_only_messages_catalog_refreshes_stale_budget_but_respects_overrides() {
    use deepagent_app_core::harness_model_resolver::resolve_active_model;
    use deepagent_models::thinking::ThinkingFormat;
    let (service, _, db) = legacy_provider_service();
    service
        .save_provider(input("deepseek", Some("synthetic")))
        .unwrap();
    for (catalog_id, pinned) in [
        ("claude-fable-5", false),
        ("claude-fable-5-1", false),
        ("claude-fable-5-2", false),
        ("claude-fable-5", true),
    ] {
        let fields = serde_json::json!({
            "catalog_model_id":format!("anthropic/{catalog_id}"),
            "thinking_format":"budget","reasoning_default":"medium","reasoning_source":"catalog",
            "capability_overrides":if pinned { vec!["thinking_format"] } else { vec![] }
        });
        db.save_harness_models(
            "deepseek",
            &[deepagent_persistence::harness_registry::HarnessModel {
                provider_id: "deepseek".into(),
                model_name: "opaque".into(),
                display_name: "Fixture".into(),
                protocol: Some("messages".into()),
                context_window: 100_000,
                output_limit: 8192,
                capabilities: fields.to_string(),
                active: true,
            }],
        )
        .unwrap();
        let route = resolve_active_model(&db, "deepseek", "opaque").unwrap();
        let thinking = route.capability.thinking.unwrap();
        assert_eq!(
            thinking.thinking_format,
            if pinned {
                ThinkingFormat::Budget
            } else {
                ThinkingFormat::Adaptive
            }
        );
        assert_eq!(thinking.adaptive_on_omission, !pinned);
    }
}

#[test]
fn explicit_model_policy_survives_database_reopen_and_catalog_refresh() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("policy.sqlite");
    let secrets = Arc::new(MemorySecretStore::new());
    let transport = Arc::new(MockTransport::with_get_json(
        r#"{"data":[{"id":"deepseek-flash","context_window":64000,"max_output_tokens":4096,"effort":{"supported_levels":["low","high"],"default_level":"low"}}]}"#,
    ));
    let original = {
        let db = Arc::new(Database::open(&path).unwrap());
        let service = HarnessModelService::new(db.clone(), secrets.clone(), transport.clone());
        service
            .save_provider(input("alpha", Some("synthetic")))
            .unwrap();
        let fetched = futures_block_on(service.fetch_models("alpha")).unwrap();
        assert_eq!(fetched[0].thinking_levels, ["low", "high"]);
        assert_eq!(
            fetched[0].effective_default_reasoning_effort,
            Some(deepagent_models::thinking::ThinkingLevel::Low)
        );
        service
            .set_model_active("alpha", "deepseek-flash", true)
            .unwrap();
        // A user's explicit map takes precedence over the discovered catalog.
        service
            .save_model(HarnessModelInput {
                provider_id: "alpha".into(),
                model_name: "deepseek-flash".into(),
                display_name: "Saved".into(),
                protocol: None,
                context_window: 8192,
                output_limit: 2048,
                use_full_context: false,
                catalog_model_id: None,
                inline_thinking_tags: false,
                reasoning_efforts: Some(
                    serde_json::from_value(
                        serde_json::json!({"off":null,"low":"low","high":"high"}),
                    )
                    .unwrap(),
                ),
                default_reasoning_effort: Some(deepagent_models::thinking::ThinkingLevel::Low),
                thinking_format: Some(deepagent_models::thinking::ThinkingFormat::Enabled),
            })
            .unwrap();
        db.list_harness_models("alpha").unwrap().remove(0)
    };
    let db = Arc::new(Database::open(&path).unwrap());
    let service = HarnessModelService::new(db.clone(), secrets, transport);
    futures_block_on(service.fetch_models("alpha")).unwrap();
    assert_eq!(db.list_harness_models("alpha").unwrap(), [original]);
    let route = deepagent_app_core::harness_model_resolver::resolve_active_model(
        &db,
        "alpha",
        "deepseek-flash",
    )
    .unwrap();
    assert_eq!(route.capability.context_window, 8192);
    assert_eq!(route.capability.max_output_tokens, 2048);
    assert_eq!(
        route.capability.resolve_reasoning_effort(None).unwrap(),
        Some(deepagent_models::ReasoningEffort::Low)
    );
    let thinking = route.capability.thinking.unwrap();
    assert_eq!(
        thinking.thinking_format,
        deepagent_models::thinking::ThinkingFormat::Enabled
    );
    assert!(thinking.allows(deepagent_models::thinking::ThinkingLevel::Off));
}

#[test]
fn model_reasoning_input_rejects_invalid_declarations_before_any_write() {
    for efforts in [
        serde_json::json!({}),
        serde_json::Value::Null,
        serde_json::json!(true),
        serde_json::json!({"off":null}),
        serde_json::json!({"low":null}),
        serde_json::json!({"max":""}),
        serde_json::json!({"ultra":"ultra"}),
    ] {
        let input = serde_json::json!({"providerId":"alpha","modelName":"m-a","displayName":"M",
            "protocol":null,"contextWindow":64000,"outputLimit":4096,"reasoningEfforts":efforts});
        assert!(serde_json::from_value::<HarnessModelInput>(input).is_err());
    }
}

#[test]
fn declared_default_roundtrips_and_drives_the_runtime_without_an_explicit_selection() {
    let (service, _, db) = legacy_provider_service();
    futures_block_on(service.fetch_models("deepseek")).unwrap();
    service
        .set_model_active("deepseek", "deepseek-flash", true)
        .unwrap();
    let input = |default: serde_json::Value| {
        serde_json::from_value::<HarnessModelInput>(
            serde_json::json!({"providerId":"deepseek","modelName":"deepseek-flash",
            "displayName":"Declared","protocol":null,"contextWindow":64000,"outputLimit":4096,
            "reasoningEfforts":{"off":null,"minimal":"tiny","max":"ultra"},
            "defaultReasoningEffort":default}),
        )
        .unwrap()
    };
    for (default, expected) in [("max", "max"), ("off", "none")] {
        let saved = service.save_model(input(default.into())).unwrap();
        assert_eq!(
            serde_json::to_value(&saved).unwrap()["defaultReasoningEffort"],
            default
        );
        let reloaded = service.list_models("deepseek").unwrap().remove(0);
        assert_eq!(reloaded, saved);
        let active = service.select_model("deepseek", "deepseek-flash").unwrap();
        assert_eq!(active.reasoning_effort.as_deref(), Some("auto"));
        assert_eq!(active.default_reasoning_effort.as_deref(), Some(expected));
        let route = deepagent_app_core::harness_model_resolver::resolve_active_model(
            &db,
            "deepseek",
            "deepseek-flash",
        )
        .unwrap();
        let effort = route
            .capability
            .resolve_reasoning_effort(None)
            .unwrap()
            .unwrap();
        assert_eq!(effort.label(), expected);
        let persisted = db.list_harness_models("deepseek").unwrap().remove(0);
        let metadata: serde_json::Value = serde_json::from_str(&persisted.capabilities).unwrap();
        assert_eq!(metadata["reasoning_default"], default);
        assert!(service.save_model(input("high".into())).is_err());
        assert_eq!(service.list_models("deepseek").unwrap()[0], saved);
    }
}

#[test]
fn explicit_empty_thinking_levels_override_legacy_and_invalid_metadata_is_reported() {
    let (service, _, db) = legacy_provider_service();
    let mut model = deepagent_persistence::harness_registry::HarnessModel {
        provider_id: "deepseek".into(),
        model_name: "test-thinking".into(),
        display_name: "Test Thinking".into(),
        protocol: None,
        context_window: 100_000,
        output_limit: 8_192,
        capabilities: serde_json::json!({"thinking_levels": [],
            "effort": {"supported_levels": ["high"]}})
        .to_string(),
        active: true,
    };
    db.save_harness_models("deepseek", &[model.clone()])
        .unwrap();
    assert!(service.active_models().unwrap()[0]
        .thinking_levels
        .is_empty());
    for invalid in [
        "[]",
        "{\"thinking_levels\":true}",
        "{\"thinking_levels\":[\"unknown\"]}",
        "{\"thinking_levels\":[\"off\",\"off\"]}",
        "{\"thinking_levels\":[\"off\"],\"thinking_distinct\":[\"high\"]}",
    ] {
        model.capabilities = invalid.into();
        db.save_harness_models("deepseek", &[model.clone()])
            .unwrap();
        assert!(
            service.active_models().is_err(),
            "invalid metadata must not become an empty capability"
        );
        let before = db.harness_chat_selection().unwrap();
        assert!(service.select_model("deepseek", "test-thinking").is_err());
        assert_eq!(
            db.harness_chat_selection().unwrap(),
            before,
            "an invalid capability must not change the selected model"
        );
    }
}

#[test]
fn removing_a_provider_deletes_its_key_and_models() {
    let (service, secrets) = service_with_models_response("{\"data\":[{\"id\":\"m-a\"}]}");
    service
        .save_provider(input("alpha", Some("sk-test")))
        .unwrap();
    futures_block_on(service.fetch_models("alpha")).unwrap();

    assert!(service.remove_provider("alpha").unwrap());

    assert!(secrets.get("harness_provider:alpha").unwrap().is_none());
    assert!(service
        .list_providers()
        .unwrap()
        .iter()
        .all(|provider| provider.id != "alpha"));
    assert!(service.list_models("alpha").unwrap().is_empty());
}

#[test]
fn unknown_protocol_is_rejected() {
    let (service, _secrets) = service_with_models_response("{\"data\":[]}");
    let mut bad = input("alpha", Some("sk-test"));
    bad.protocol = "gemini".into();

    assert!(service.save_provider(bad).is_err());
}

fn futures_block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}

#[test]
fn p2_discovery_is_scoped_and_partial_refresh_retracts_stale_fields() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let secrets = Arc::new(MemorySecretStore::new());
    let service = |body: &str| {
        HarnessModelService::new(
            db.clone(),
            secrets.clone(),
            Arc::new(MockTransport::with_get_json(body)),
        )
    };
    let full = service(
        r#"{"data":[{"id":"fixture-opaque","context_window":8000,"max_output_tokens":4096,"input_modalities":["text"],"effort":{"supported_levels":["low"],"default_level":"low"}}]}"#,
    );
    let partial = service(r#"{"data":[{"id":"fixture-opaque","context_window":12000}]}"#);
    full.save_provider(input("alpha", Some("fixture"))).unwrap();
    futures_block_on(full.fetch_models("alpha")).unwrap();
    full.set_model_active("alpha", "fixture-opaque", true)
        .unwrap();
    let resolve = || {
        deepagent_app_core::harness_model_resolver::resolve_active_model(
            &db,
            "alpha",
            "fixture-opaque",
        )
        .unwrap()
        .capability
    };
    assert_eq!(
        resolve().capability_source,
        deepagent_models::CapabilitySource::ProviderMetadata
    );
    futures_block_on(partial.fetch_models("alpha")).unwrap();
    let cap = resolve();
    assert_eq!(cap.context_window, 12000);
    assert_ne!(cap.max_output_tokens, 4096);
    assert_eq!(
        cap.capability_source,
        deepagent_models::CapabilitySource::Mixed
    );
    assert!(cap.effort.is_none());
    assert!(cap.input_modalities.is_none());
    assert!(cap.resolve_reasoning_effort(None).unwrap().is_none());
    futures_block_on(full.fetch_models("alpha")).unwrap();
    let mut provider = input("alpha", Some("fixture"));
    provider.model_url = "https://changed.test/v1".into();
    full.save_provider(provider).unwrap();
    let changed = resolve();
    assert_eq!(
        changed.capability_source,
        deepagent_models::CapabilitySource::ConservativeFallback
    );
    assert_ne!(changed.context_window, 8000);
    assert!(changed.effort.is_none());
    assert!(changed.input_modalities.is_none());
    let listed = full.list_models("alpha").unwrap().remove(0);
    assert_eq!(listed.context_window as usize, changed.context_window);
    assert_eq!(listed.output_limit as usize, changed.max_output_tokens);
}

#[test]
fn p2_missing_model_loses_discovered_fields_but_keeps_selection_and_overrides() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let secrets = Arc::new(MemorySecretStore::new());
    let catalog = |body: &str| {
        HarnessModelService::new(
            db.clone(),
            secrets.clone(),
            Arc::new(MockTransport::with_get_json(body)),
        )
    };
    let full = catalog(
        r#"{"data":[{"id":"opaque","context_window":8192,"max_output_tokens":2048,"input_modalities":["image"],"effort":{"supported_levels":["low"]},"tool_protocol":{"native_search":true}}]}"#,
    );
    full.save_provider(input("alpha", Some("fixture"))).unwrap();
    futures_block_on(full.fetch_models("alpha")).unwrap();
    full.set_model_active("alpha", "opaque", true).unwrap();
    full.select_model("alpha", "opaque").unwrap();
    let resolve = || {
        deepagent_app_core::harness_model_resolver::resolve_active_model(&db, "alpha", "opaque")
            .unwrap()
            .capability
    };
    let original = resolve();
    assert!(original.tool_protocol.unwrap().native_search);
    assert!(original.effort.is_some());
    assert!(futures_block_on(catalog("invalid").fetch_models("alpha")).is_err());
    assert_eq!(resolve(), original);

    let manual = deepagent_models::ToolProtocol {
        max_schema_bytes: Some(4096),
        ..Default::default()
    };
    full.set_tool_protocol("alpha", "opaque", Some(manual))
        .unwrap();
    let empty = catalog(r#"{"data":[]}"#);
    let rows = futures_block_on(empty.fetch_models("alpha")).unwrap();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].active);
    let selected = empty.selected_model().unwrap().unwrap();
    assert_eq!(selected.model_name, "opaque");
    assert_eq!(selected.context_window, 1_000_000);
    assert_eq!(selected.output_limit, 131_072);
    assert_eq!(resolve().tool_protocol, Some(manual));
    empty.set_tool_protocol("alpha", "opaque", None).unwrap();
    let cleared = resolve();
    assert!(cleared.tool_protocol.is_none());
    assert!(cleared.input_modalities.is_none());
    assert!(cleared.effort.is_none());
    futures_block_on(full.fetch_models("alpha")).unwrap();
    assert_eq!(resolve(), original);
}

#[tokio::test]
async fn p2_reconfigured_route_dispatches_without_rediscovery_or_stale_limits() {
    use deepagent_app_core::{model_runtime::build_chat_model_client, SettingsService};
    use deepagent_core::message::Message;
    use deepagent_models::ResponseRequest;

    let settings = SettingsService::new(
        Arc::new(Database::open_in_memory().unwrap()),
        Arc::new(MockTransport::with_get_json(
            r#"{"data":[{"id":"opaque","max_output_tokens":2048,"tool_protocol":{"native_search":true}}]}"#,
        )),
        Arc::new(MemorySecretStore::new()),
    );
    let service = settings.harness_models();
    service.save_provider(input("alpha", Some("old"))).unwrap();
    service.fetch_models("alpha").await.unwrap();
    service.set_model_active("alpha", "opaque", true).unwrap();
    service.select_model("alpha", "opaque").unwrap();

    for mode in wire_fixture::MODES {
        let (protocol, limit) = match mode {
            WireMode::Responses => ("responses", "max_output_tokens"),
            WireMode::ChatCompletions => ("chat_completions", "max_completion_tokens"),
            WireMode::Messages => ("messages", "max_tokens"),
        };
        let events = wire_fixture::start(mode)
            .into_iter()
            .chain([wire_fixture::delta(mode, "complete", 0)])
            .chain(wire_fixture::finish(mode, "complete", 1));
        let server =
            http_fixture::Fixture::start(http_fixture::Reply::sse(wire_fixture::encode(events)))
                .await;
        let mut provider = input("alpha", Some("synthetic"));
        provider.model_url = server.url.clone();
        provider.protocol = protocol.into();
        service.save_provider(provider).unwrap();

        let (client, model, _) =
            build_chat_model_client(&settings, Arc::new(LoopbackTransport)).unwrap();
        assert!(client.capability(&model).tool_protocol.is_none());
        let result = client
            .stream_response(ResponseRequest::new(model, vec![Message::user("fixture")]))
            .await
            .unwrap();
        assert_eq!(result.output_text_projection(), "complete");
        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        let request = &requests[0];
        assert_eq!(
            request.line,
            format!("POST {} HTTP/1.1", wire_fixture::endpoint(mode))
        );
        if mode == WireMode::Messages {
            assert_eq!(request.headers["x-api-key"], "synthetic");
        } else {
            assert_eq!(request.headers["authorization"], "Bearer synthetic");
        }
        let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
        assert_eq!(body["model"], "opaque");
        assert_eq!(body[limit], 32_000);
    }
}

#[tokio::test]
async fn p2_listing_from_a_replaced_connection_cannot_update_the_registry() {
    struct SwitchingTransport(Arc<Database>);
    #[async_trait::async_trait]
    impl HttpTransport for SwitchingTransport {
        fn sdk_runtime(&self) -> deepagent_core::Result<deepagent_models::sdk::SdkRuntime> {
            let db = self.0.clone();
            sdk_fixture::routed_response(
                move |_| {
                    let mut provider = db
                        .list_harness_providers()
                        .unwrap()
                        .into_iter()
                        .find(|provider| provider.id == "alpha")
                        .unwrap();
                    provider.model_url = "https://replacement.test/v1".into();
                    db.save_harness_provider(&provider).unwrap();
                    json_response(200, r#"{"data":[{"id":"stale"}]}"#.into())
                },
                |_| {},
                Default::default(),
            )
        }

        async fn stream(
            &self,
            _: deepagent_models::TransportRequest,
            _: &mut dyn deepagent_models::transport::EventSink,
        ) -> deepagent_core::Result<()> {
            panic!("discovery must use SDK HTTP")
        }
    }

    let db = Arc::new(Database::open_in_memory().unwrap());
    let service = HarnessModelService::new(
        db.clone(),
        Arc::new(MemorySecretStore::new()),
        Arc::new(SwitchingTransport(db.clone())),
    );
    service
        .save_provider(input("alpha", Some("fixture")))
        .unwrap();
    let error = service.fetch_models("alpha").await.unwrap_err();
    assert!(error.to_string().contains("provider changed"));
    assert!(db.list_harness_models("alpha").unwrap().is_empty());
}

#[test]
fn p3_metering_follows_the_current_route_and_can_be_withdrawn() {
    use deepagent_app_core::harness_model_resolver::resolve_active_model;
    use deepagent_models::tokenizer::PromptTemplate;

    let db = Arc::new(Database::open_in_memory().unwrap());
    let secrets = Arc::new(MemorySecretStore::new());
    let service = |body: &str| {
        HarnessModelService::new(
            db.clone(),
            secrets.clone(),
            Arc::new(MockTransport::with_get_json(body)),
        )
    };
    let declared = service(
        r#"{"data":[{"id":"deepseek-flash","owned_by":"deepseek","deepagent_metering":{"template":"deepseek_v4","image_tokens":1664}}]}"#,
    );
    let plain = service(r#"{"data":[{"id":"deepseek-flash"}]}"#);
    let owner = service(r#"{"data":[{"id":"deepseek-flash","owned_by":"deepseek"}]}"#);
    let metering = |id| {
        resolve_active_model(&db, id, "deepseek-flash")
            .unwrap()
            .capability
            .metering
    };
    for (id, url) in [
        ("alpha", "https://api.deepseek.com"),
        ("beta", "https://fixture.test/v1"),
    ] {
        let mut provider = input(id, Some("fixture"));
        provider.model_url = url.into();
        declared.save_provider(provider).unwrap();
        futures_block_on(plain.fetch_models(id)).unwrap();
        plain.set_model_active(id, "deepseek-flash", true).unwrap();
        assert!(metering(id).is_empty());
        futures_block_on(owner.fetch_models(id)).unwrap();
        assert_eq!(metering(id).template, Some(PromptTemplate::DeepSeekV41));
        futures_block_on(declared.fetch_models(id)).unwrap();
        assert_eq!(metering(id).template, Some(PromptTemplate::DeepSeekV4));
        assert_eq!(metering(id).image_reserve(), 1664);
    }
    futures_block_on(plain.fetch_models("alpha")).unwrap();
    assert!(metering("alpha").is_empty());
    assert_eq!(metering("beta").image_reserve(), 1664);
    let mut changed = input("beta", None);
    changed.protocol = "messages".into();
    changed.model_url = "https://fixture.test/v1".into();
    declared.save_provider(changed).unwrap();
    assert!(metering("beta").is_empty());
    futures_block_on(declared.fetch_models("alpha")).unwrap();
    let mut changed = input("alpha", None);
    changed.model_url = "https://new.test".into();
    declared.save_provider(changed).unwrap();
    assert!(metering("alpha").is_empty());
}

#[test]
fn p2_catalog_needs_unambiguous_identity_and_does_not_depend_on_channel_or_host() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let secrets = Arc::new(MemorySecretStore::new());
    let service = |body: &str| {
        HarnessModelService::new(
            db.clone(),
            secrets.clone(),
            Arc::new(MockTransport::with_get_json(body)),
        )
    };
    let plain = service(r#"{"data":[{"id":"deepseek-flash"}]}"#);
    let declared = service(
        r#"{"data":[{"id":"deepseek-flash","owned_by":"deepseek","max_output_tokens":2048}]}"#,
    );
    for (id, url) in [
        ("deepseek", "https://api.deepseek.com"),
        ("neutral", "https://fixture.test/v1"),
    ] {
        let mut provider = input(id, Some("fixture"));
        provider.model_url = url.into();
        plain.save_provider(provider).unwrap();
        let view = futures_block_on(plain.fetch_models(id)).unwrap().remove(0);
        assert!(view.catalog_model_id.is_none());
        let view = futures_block_on(declared.fetch_models(id))
            .unwrap()
            .remove(0);
        assert!(
            view.catalog_model_id.is_none(),
            "automatic match must stay editable as Auto"
        );
        let row = db.list_harness_models(id).unwrap().remove(0);
        let fields: serde_json::Value = serde_json::from_str(&row.capabilities).unwrap();
        assert_eq!(fields["catalog_model_id"], "deepseek/deepseek-flash");
        assert_eq!(fields["catalog_source"], "auto");
        assert_eq!(view.context_window, 1_048_576);
        assert_eq!(view.output_limit, 2048);
        let refreshed = futures_block_on(plain.fetch_models(id)).unwrap().remove(0);
        assert!(refreshed.catalog_model_id.is_none());
        assert_ne!(refreshed.output_limit, 2048);
    }
}

#[test]
fn p2_protocol_switch_preserves_explicit_limits_without_reusing_old_metadata() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let service = HarnessModelService::new(
        db.clone(),
        Arc::new(MemorySecretStore::new()),
        Arc::new(MockTransport::with_get_json(
            r#"{"data":[{"id":"fixture","max_output_tokens":4096,"input_modalities":["image"],"tool_protocol":{"native_search":true}}]}"#,
        )),
    );
    service
        .save_provider(input("alpha", Some("fixture")))
        .unwrap();
    futures_block_on(service.fetch_models("alpha")).unwrap();
    service.set_model_active("alpha", "fixture", true).unwrap();
    let saved = service
        .save_model(HarnessModelInput {
            provider_id: "alpha".into(),
            model_name: "fixture".into(),
            display_name: "renamed".into(),
            protocol: Some("messages".into()),
            context_window: 512000,
            output_limit: 4096,
            use_full_context: true,
            catalog_model_id: None,
            inline_thinking_tags: false,
            reasoning_efforts: None,
            default_reasoning_effort: None,
            thinking_format: None,
        })
        .unwrap();
    assert_eq!(saved.effective_context_window, 512000);
    assert_eq!(saved.output_limit, 128000);
    assert!(saved.input_modalities.is_empty());
    assert_eq!(
        futures_block_on(service.fetch_models("alpha")).unwrap()[0],
        saved
    );
    let route =
        deepagent_app_core::harness_model_resolver::resolve_active_model(&db, "alpha", "fixture")
            .unwrap();
    assert_eq!(route.context_window, 512000);
    assert_eq!(route.capability.effective_context_window, None);
    assert_eq!(route.output_limit, saved.output_limit);
    assert!(route.capability.tool_protocol.is_none());
    assert!(route.capability.input_modalities.is_none());
}

#[test]
fn p2_qualified_model_and_manual_catalog_pin_can_return_to_auto() {
    let (service, _) = service_with_models_response(
        r#"{"data":[{"id":"deepseek/deepseek-flash"},{"id":"unknown/deepseek-flash"}]}"#,
    );
    service
        .save_provider(input("alpha", Some("fixture")))
        .unwrap();
    let views = futures_block_on(service.fetch_models("alpha")).unwrap();
    let get = |name: &str| views.iter().find(|v| v.model_name == name).unwrap();
    let matched = get("deepseek/deepseek-flash");
    assert_eq!(matched.context_window, 1_048_576);
    assert_eq!(matched.output_limit, 393_216);
    let unmatched = get("unknown/deepseek-flash");
    assert_eq!(unmatched.context_window, 1_000_000);
    let save = |view: &HarnessModelView, binding| {
        service
            .save_model(HarnessModelInput {
                provider_id: view.provider_id.clone(),
                model_name: view.model_name.clone(),
                display_name: "fixture".into(),
                protocol: None,
                context_window: view.context_window,
                output_limit: view.output_limit,
                catalog_model_id: binding,
                use_full_context: false,
                inline_thinking_tags: false,
                reasoning_efforts: None,
                default_reasoning_effort: None,
                thinking_format: None,
            })
            .unwrap()
    };
    let pinned = save(unmatched, Some("deepseek/deepseek-flash".into()));
    assert_eq!(pinned.output_limit, 393_216);
    assert!(pinned.catalog_model_id.is_some());
    let reset = save(&pinned, None);
    assert_eq!(reset.output_limit, unmatched.output_limit);
    assert!(reset.catalog_model_id.is_none());
    assert!(reset.effective_default_reasoning_effort.is_none());
}

#[test]
fn p35_remote_count_is_scoped_to_the_current_listing() {
    use deepagent_app_core::harness_model_resolver::resolve_active_model;
    let db = Arc::new(Database::open_in_memory().unwrap());
    let secrets = Arc::new(MemorySecretStore::new());
    let service = |body: &str| {
        HarnessModelService::new(
            db.clone(),
            secrets.clone(),
            Arc::new(MockTransport::with_get_json(body)),
        )
    };
    let declared =
        service(r#"{"data":[{"id":"same","deepagent_metering":{"remote_input_count":true}}]}"#);
    let plain = service(r#"{"data":[{"id":"same"}]}"#);
    let enabled = |id| {
        resolve_active_model(&db, id, "same")
            .unwrap()
            .capability
            .metering
            .remote_input_count
    };
    for id in ["counter-a", "counter-b"] {
        let mut provider = input(id, Some("synthetic"));
        provider.protocol = "responses".into();
        declared.save_provider(provider).unwrap();
        futures_block_on(declared.fetch_models(id)).unwrap();
        declared.set_model_active(id, "same", true).unwrap();
        assert!(enabled(id));
    }
    futures_block_on(plain.fetch_models("counter-a")).unwrap();
    assert!(!enabled("counter-a"));
    assert!(enabled("counter-b"));
    let mut provider = input("counter-b", None);
    provider.protocol = "messages".into();
    declared.save_provider(provider).unwrap();
    assert!(!enabled("counter-b"));
}

#[test]
fn p5_tool_denial_is_scoped_and_override_cannot_reenable_it() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let secrets = Arc::new(MemorySecretStore::new());
    let catalog = |body: &str| {
        HarnessModelService::new(
            db.clone(),
            secrets.clone(),
            Arc::new(MockTransport::with_get_json(body)),
        )
    };
    let denied = catalog(r#"{"data":[{"id":"shared","supports_tools":false}]}"#);
    let plain = catalog(r#"{"data":[{"id":"shared"}]}"#);
    for (id, service) in [("alpha", &denied), ("beta", &plain)] {
        service.save_provider(input(id, Some("fixture"))).unwrap();
        futures_block_on(service.fetch_models(id)).unwrap();
        service.set_model_active(id, "shared", true).unwrap();
    }
    let resolve = |id| {
        deepagent_app_core::harness_model_resolver::resolve_active_model(&db, id, "shared")
            .unwrap()
            .capability
    };
    denied
        .set_tool_protocol(
            "alpha",
            "shared",
            Some(deepagent_models::ToolProtocol {
                native_search: true,
                ..Default::default()
            }),
        )
        .unwrap();
    assert!(!resolve("alpha").supports_tools);
    assert!(resolve("beta").supports_tools);
    futures_block_on(plain.fetch_models("alpha")).unwrap();
    assert!(resolve("alpha").supports_tools);
    assert!(resolve("alpha").tool_protocol.unwrap().native_search);
    futures_block_on(denied.fetch_models("alpha")).unwrap();
    assert!(!resolve("alpha").supports_tools);
    let mut moved = input("alpha", None);
    moved.protocol = "messages".into();
    denied.save_provider(moved).unwrap();
    assert!(resolve("alpha").supports_tools);
    assert!(resolve("alpha").tool_protocol.is_none());
}
