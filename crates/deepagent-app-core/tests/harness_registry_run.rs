//! Registry selections must reach the real admission -> bind -> model wire.

#[cfg(test)]
#[path = "support/model_registry.rs"]
mod registry_fixture;

use async_trait::async_trait;
use deepagent_app_core::{
    ChatService, HarnessRunOverrides, MemorySecretStore, SecretStore, SettingsService,
};
use deepagent_core::error::Result;
use deepagent_models::transport::{EventSink, HttpTransport, MockTransport, TransportRequest};
use deepagent_persistence::harness_registry::{HarnessModel, HarnessProvider};
use deepagent_persistence::Database;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

#[path = "../../deepagent-models/tests/support/sequence.rs"]
pub mod sequence;

#[allow(dead_code)]
#[path = "../../../tests/sdk-protocol-p0/tests/support/http_fixture.rs"]
mod http_fixture;

use deepagent_models::WireMode;
#[path = "../../deepagent-models/tests/support/sse_protocol_fixture.rs"]
mod sse_protocol_fixture;

#[path = "../../deepagent-models/tests/support/sdk_capture.rs"]
mod sdk_capture;

#[path = "harness_registry_run/first_input.rs"]
mod first_input;

/// The local HTTP fixture exercises both SDKs, including Messages.
struct Loopback;
#[async_trait]
impl HttpTransport for Loopback {
    fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
        deepagent_models::sdk::SdkRuntime::new(
            reqwest_sdk::Client::builder().no_proxy(),
            Default::default(),
        )
    }
    async fn stream(&self, _: TransportRequest, _: &mut dyn EventSink) -> Result<()> {
        panic!("registry fixture must use SDK HTTP")
    }
}

fn response_function_call(call_id: &str, name: &str, arguments: serde_json::Value) -> Vec<String> {
    let item = serde_json::json!({"type":"function_call","id":"registry-tool-item",
        "call_id":call_id,"name":name,"arguments":arguments.to_string()});
    vec![
        serde_json::json!({"type":"response.output_item.added","item":item}).to_string(),
        serde_json::json!({"type":"response.output_item.done","item":item}).to_string(),
        serde_json::json!({"type":"response.completed","response":{
            "id":"registry-response","object":"response","created_at":1,"model":MODEL,
            "output":[item],"status":"completed"}})
        .to_string(),
    ]
}

const INPUT: &str = "Read fixture.txt and acknowledge it.";
const MODEL: &str = "registry-model";

async fn slash(f: &Fixture, prompt: &str) -> Result<String> {
    let output = Arc::new(Mutex::new(String::new()));
    let captured = output.clone();
    f.chat
        .run_in_session(
            prompt,
            None,
            None,
            None,
            vec![],
            None,
            false,
            None,
            move |event| {
                if let deepagent_runtime::RuntimeEvent::RunCompleted { message, .. } = event {
                    *captured.lock().unwrap() = message;
                }
            },
            |_| {},
        )
        .await?;
    let message = output.lock().unwrap().clone();
    Ok(message)
}

#[tokio::test]
async fn slash_model_uses_activated_registry_and_routes_the_next_turn() {
    let f = Fixture::new("responses", None).await;
    let mut inactive = model(None);
    inactive.model_name = "inactive-model".into();
    inactive.active = false;
    f.db.save_harness_models("alpha", &[inactive]).unwrap();
    let listing = slash(&f, "/model").await.unwrap();
    assert!(listing.contains("Alpha"));
    assert!(listing.contains(MODEL));
    assert!(!listing.contains("inactive-model"));
    let receipt = slash(&f, &format!("/model {MODEL}")).await.unwrap();
    assert!(receipt.contains("Alpha"));
    assert_eq!(
        f.db.harness_chat_selection().unwrap(),
        Some(("alpha".into(), MODEL.into()))
    );
    assert!(
        f.wire.requests.lock().unwrap().is_empty(),
        "slash never calls inference"
    );
    f.run("after-slash-model", HarnessRunOverrides::default())
        .await
        .unwrap();
    let requests = f.wire.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_request(
        &requests[0],
        "https://alpha.test/v1/responses",
        "synthetic-alpha-key",
        MODEL,
    );
}

#[tokio::test]
async fn reasoning_selection_is_route_owned_and_user_choices_survive_admission() {
    let f = Fixture::new("responses", None).await;
    let mut declared = model(None);
    declared.capabilities = serde_json::json!({"reasoning_efforts":{
        "off":null,"minimal":"minimal","xhigh":"xhigh","max":"high"
    }})
    .to_string();
    f.db.save_harness_models("alpha", &[declared]).unwrap();
    let service = deepagent_app_core::harness_model_service::HarnessModelService::new(
        f.db.clone(),
        f.secrets.clone(),
        f.wire.clone(),
    );
    service
        .select_model_with_reasoning("alpha", MODEL, Some("max"))
        .unwrap();
    f.run("declared-max", HarnessRunOverrides::default())
        .await
        .unwrap();
    let wire: serde_json::Value =
        serde_json::from_str(&f.wire.requests.lock().unwrap().last().unwrap().body).unwrap();
    assert_eq!(wire["reasoning"]["effort"], "high");

    let before = f.db.harness_chat_model_selection().unwrap();
    assert!(service
        .select_model_with_reasoning("alpha", MODEL, Some("high"))
        .is_err());
    assert_eq!(f.db.harness_chat_model_selection().unwrap(), before);
    service
        .select_model_with_reasoning("alpha", MODEL, Some("none"))
        .unwrap();
    f.run("declared-off-omit", HarnessRunOverrides::default())
        .await
        .unwrap();
    let wire: serde_json::Value =
        serde_json::from_str(&f.wire.requests.lock().unwrap().last().unwrap().body).unwrap();
    assert!(
        wire.get("reasoning").is_none(),
        "off:null must omit effort through real admission"
    );

    // A model switch constructs a fresh selection instead of carrying the old effort.
    let mut unknown = model(None);
    unknown.model_name = "unknown-model".into();
    f.db.save_harness_models("alpha", &[unknown]).unwrap();
    let selected = service.select_model("alpha", "unknown-model").unwrap();
    // The registry offers generic opt-in levels, with no selected default.
    assert_eq!(selected.thinking_levels, ["low", "medium", "high"]);
    assert_eq!(selected.default_reasoning_effort, None);
    assert_eq!(selected.reasoning_effort.as_deref(), Some("auto"));
    f.run("unknown-capabilities", HarnessRunOverrides::default())
        .await
        .unwrap();
    let wire: serde_json::Value =
        serde_json::from_str(&f.wire.requests.lock().unwrap().last().unwrap().body).unwrap();
    assert_eq!(wire["model"], "unknown-model");
    assert!(wire.get("reasoning").is_none());
    f.chat
        .run_oneshot_streaming("fixture", "fixture", |_| {})
        .await
        .unwrap();
    let wire: serde_json::Value =
        serde_json::from_str(&f.wire.requests.lock().unwrap().last().unwrap().body).unwrap();
    assert!(
        wire.get("reasoning").is_none(),
        "one-shot calls must not inherit the old effort"
    );
    let parent = deepagent_persistence::run_store::RunStore::new(&f.db)
        .get("unknown-capabilities")
        .unwrap()
        .unwrap();
    assert!(f
        .chat
        .maybe_generate_session_title_for_run(&parent.session_id, "unknown-capabilities")
        .await
        .unwrap()
        .is_some());
    let wire: serde_json::Value =
        serde_json::from_str(&f.wire.requests.lock().unwrap().last().unwrap().body).unwrap();
    assert!(
        wire.get("reasoning").is_none(),
        "titles must not force an undeclared off effort"
    );
}

#[tokio::test]
async fn slash_model_rejects_inactive_and_ambiguous_names_without_changing_selection() {
    let f = Fixture::new("responses", None).await;
    let mut other = provider("responses");
    other.id = "beta".into();
    other.channel = "Beta".into();
    f.db.save_harness_provider(&other).unwrap();
    let mut duplicate = model(None);
    duplicate.provider_id = "beta".into();
    f.db.save_harness_models("beta", &[duplicate]).unwrap();
    let before = f.db.harness_chat_selection().unwrap();
    assert!(slash(&f, &format!("/model {MODEL}"))
        .await
        .unwrap_err()
        .to_string()
        .contains("multiple providers"));
    assert_eq!(f.db.harness_chat_selection().unwrap(), before);
    slash(&f, &format!("/model beta/{MODEL}")).await.unwrap();
    f.db.set_harness_model_active("alpha", MODEL, false)
        .unwrap();
    assert!(slash(&f, &format!("/model alpha/{MODEL}"))
        .await
        .unwrap_err()
        .to_string()
        .contains("not activated"));
    assert_eq!(
        f.db.harness_chat_selection().unwrap(),
        Some(("beta".into(), MODEL.into()))
    );
    assert!(f.wire.requests.lock().unwrap().is_empty());
}

fn selection(provider: &str, model: &str) -> HarnessRunOverrides {
    HarnessRunOverrides {
        provider: Some(provider.into()),
        model: Some(model.into()),
        permission_profile: Some("read_only".into()),
        sandbox_backend: Some("direct".into()),
        ..Default::default()
    }
}

fn provider(protocol: &str) -> HarnessProvider {
    HarnessProvider {
        id: "alpha".into(),
        channel: "Alpha".into(),
        logo: String::new(),
        website_url: String::new(),
        model_url: "https://alpha.test/v1".into(),
        protocol: protocol.into(),
        api_key_ref: "registry-alpha-key".into(),
        balance_kind: "none".into(),
        enabled: true,
        revision: 0,
    }
}

fn model(protocol: Option<&str>) -> HarnessModel {
    HarnessModel {
        provider_id: "alpha".into(),
        model_name: MODEL.into(),
        display_name: MODEL.into(),
        protocol: protocol.map(str::to_owned),
        context_window: 64000,
        output_limit: 4096,
        capabilities: r#"{"input_modalities":["text"],"supports_tools":true}"#.into(),
        active: true,
    }
}

#[derive(Clone, Default)]
struct Wire {
    requests: Arc<Mutex<Vec<TransportRequest>>>,
    pause: Arc<AtomicBool>,
    started: Arc<Notify>,
    release: Arc<Notify>,
}

#[async_trait]
impl HttpTransport for Wire {
    fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
        let wire = self.clone();
        sdk_capture::asynchronous(
            move |request| {
                let wire = wire.clone();
                Box::pin(async move {
                    let mut captured = sdk_capture::request(&request);
                    captured.api_key = request.headers()["authorization"]
                        .to_str()
                        .unwrap()
                        .strip_prefix("Bearer ")
                        .unwrap()
                        .into();
                    wire.requests.lock().unwrap().push(captured);
                    let events = if wire.pause.swap(false, Ordering::SeqCst) {
                        wire.started.notify_one();
                        tokio::time::timeout(
                            std::time::Duration::from_secs(15),
                            wire.release.notified(),
                        )
                        .await
                        .expect("registry fixture timed out");
                        sequence::numbered(response_function_call(
                            "registry-read",
                            "read_file",
                            serde_json::json!({"path":"fixture.txt"}),
                        ))
                    } else if request.url().path().ends_with("/chat/completions") {
                        sdk_capture::chat_complete()
                    } else {
                        sdk_capture::complete()
                    };
                    Ok(sdk_capture::sse(events))
                })
            },
            Default::default(),
        )
    }

    async fn stream(&self, _: TransportRequest, _: &mut dyn EventSink) -> Result<()> {
        panic!("registry fixture must use SDK HTTP")
    }
}

struct Fixture {
    root: tempfile::TempDir,
    db: Arc<Database>,
    secrets: Arc<MemorySecretStore>,
    settings: Arc<SettingsService>,
    wire: Arc<Wire>,
    chat: Arc<ChatService>,
    contexts: Arc<Mutex<Vec<(usize, usize)>>>,
}

impl Fixture {
    async fn new(protocol: &str, override_protocol: Option<&str>) -> Self {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("fixture.txt"), "registry fixture").unwrap();
        let db = Arc::new(Database::open(root.path().join("state.sqlite")).unwrap());
        let secrets = Arc::new(MemorySecretStore::new());
        let settings = Arc::new(SettingsService::new(
            db.clone(),
            Arc::new(MockTransport::with_get_json(
                r#"{"data":[{"id":"deepseek-flash"}]}"#,
            )),
            secrets.clone(),
        ));
        crate::registry_fixture::configure(&settings, "synthetic-legacy-key")
            .await
            .unwrap();
        secrets
            .set("registry-alpha-key", "synthetic-alpha-key")
            .unwrap();
        db.save_harness_provider(&provider(protocol)).unwrap();
        db.save_harness_models("alpha", &[model(override_protocol)])
            .unwrap();
        let wire = Arc::new(Wire::default());
        let chat = Arc::new(ChatService::new(
            db.clone(),
            settings.clone(),
            wire.clone(),
            root.path(),
        ));
        Self {
            root,
            db,
            secrets,
            settings,
            wire,
            chat,
            contexts: Arc::new(Mutex::new(Vec::new())),
        }
    }

    async fn run(&self, id: &str, selected: HarnessRunOverrides) -> Result<()> {
        let contexts = self.contexts.clone();
        self.chat
            .run_in_session_with_overrides(
                INPUT,
                None,
                None,
                None,
                Vec::new(),
                None,
                false,
                Some(id),
                selected,
                move |event| {
                    if let deepagent_runtime::RuntimeEvent::ContextUsage { snapshot } = event {
                        contexts
                            .lock()
                            .unwrap()
                            .push((snapshot.context_window, snapshot.reserved_output_tokens));
                    }
                },
                |_| {},
            )
            .await
            .map(|_| ())
    }
}

fn assert_origin(origin: &serde_json::Value, model_name: &str, protocol: &str) {
    let fingerprint = origin["deployment_fingerprint"].as_str().unwrap();
    assert_eq!(fingerprint.len(), 64);
    assert!(fingerprint.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(
        *origin,
        serde_json::json!({
            "provider_id":"alpha", "model_name":model_name, "protocol":protocol,
            "deployment_fingerprint":fingerprint,
        })
    );
}

fn assert_request(request: &TransportRequest, url: &str, expected_key: &str, expected_model: &str) {
    assert_eq!(request.url, url);
    assert!(
        request.api_key == expected_key,
        "wire must bind only the selected provider credential"
    );
    let body: serde_json::Value = serde_json::from_str(&request.body).unwrap();
    assert_eq!(body["model"], expected_model);
    let output = body
        .get("max_output_tokens")
        .or_else(|| body.get("max_completion_tokens"))
        .or_else(|| body.get("max_tokens"));
    assert_eq!(output, Some(&serde_json::json!(4096)));
}

#[tokio::test]
async fn registry_route_drives_provider_protocol_override_capacities_and_key() {
    for (protocol, override_protocol, suffix) in [
        ("responses", None, "responses"),
        ("responses", Some("chat_completions"), "chat/completions"),
        ("chat_completions", None, "chat/completions"),
    ] {
        let f = Fixture::new(protocol, override_protocol).await;
        let config = f
            .chat
            .read_execution_config(&selection("alpha", MODEL))
            .unwrap();
        assert_eq!(config["provider"], "alpha");
        assert_eq!(config["model"], MODEL);
        f.run("registry-route", selection("alpha", MODEL))
            .await
            .unwrap();
        let requests = f.wire.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_request(
            &requests[0],
            &format!("https://alpha.test/v1/{suffix}"),
            "synthetic-alpha-key",
            MODEL,
        );
        let events = f.chat.run_events("registry-route", None).unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|e| e.event_type == "run_terminal")
                .count(),
            1
        );
        let public = serde_json::to_string(&events).unwrap();
        assert!(!public.contains("synthetic-alpha-key"));
        assert!(!public.contains("registry-alpha-key"));
        let run = deepagent_persistence::run_store::RunStore::new(&f.db)
            .get("registry-route")
            .unwrap()
            .unwrap();
        let history = deepagent_persistence::event_store::EventStore::new(&f.db)
            .load_session(run.session_id.parse().unwrap())
            .unwrap();
        let answer = history
            .iter()
            .find(|event| {
                let payload = serde_json::to_value(&event.payload).unwrap();
                payload["item"]["role"] == "assistant"
                    && payload["type"] == "response_item_appended"
            })
            .expect("real model answer must be persisted");
        assert_origin(
            &serde_json::to_value(&answer.payload).unwrap()["origin"],
            MODEL,
            override_protocol.unwrap_or(protocol),
        );
        assert_eq!(f.contexts.lock().unwrap().last(), Some(&(64000, 4096)));
    }
}

#[tokio::test]
async fn registry_auxiliary_consumers_share_the_selected_provider_route() {
    let f = Fixture::new("chat_completions", None).await;
    f.settings
        .harness_models()
        .select_model("alpha", MODEL)
        .unwrap();
    let session = f.chat.create_session(None).unwrap();
    let prepared = f
        .chat
        .admit_prepared_input(
            "registry-auxiliary",
            &session,
            INPUT,
            HarnessRunOverrides::default(),
        )
        .unwrap();
    f.chat
        .run_prepared(prepared, INPUT, |_| {}, |_| {})
        .await
        .unwrap();
    // Explicit unsupported effort fails locally. The supported call still
    // has to use the same frozen registry route as the main request.
    let error = f
        .chat
        .run_review_streaming(
            "Classify briefly.",
            "Review this synthetic example.",
            deepagent_models::ReasoningEffort::None,
            64,
            |_| {},
        )
        .await
        .unwrap_err();
    assert!(error
        .to_string()
        .contains("does not support reasoning effort"));
    assert_eq!(f.wire.requests.lock().unwrap().len(), 1);
    f.chat
        .run_review_streaming(
            "Classify briefly.",
            "Review this synthetic example.",
            deepagent_models::ReasoningEffort::Low,
            64,
            |_| {},
        )
        .await
        .unwrap();
    assert!(f
        .chat
        .maybe_generate_session_title_for_run(&session, "registry-auxiliary")
        .await
        .unwrap()
        .is_some());
    let requests = f.wire.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    for request in requests.iter() {
        assert_eq!(request.url, "https://alpha.test/v1/chat/completions");
        assert!(
            request.api_key == "synthetic-alpha-key",
            "auxiliary calls must use the selected credential"
        );
        let body: serde_json::Value = serde_json::from_str(&request.body).unwrap();
        assert_eq!(body["model"], MODEL);
    }
}

#[tokio::test]
async fn registry_inactive_legacy_model_and_disabled_provider_fail_without_wire_calls() {
    for disabled_provider in [false, true] {
        let f = Fixture::new("responses", None).await;
        if disabled_provider {
            let mut row = provider("responses");
            row.enabled = false;
            f.db.save_harness_provider(&row).unwrap();
        } else {
            f.db.set_harness_model_active("deepseek", "deepseek-flash", false)
                .unwrap();
        }
        let selected = if disabled_provider {
            selection("alpha", MODEL)
        } else {
            HarnessRunOverrides::default()
        };
        let error = f.run("registry-disabled", selected).await.unwrap_err();
        assert!(
            error.to_string().contains(if disabled_provider {
                "is disabled"
            } else {
                "not activated"
            }),
            "{error}"
        );
        assert!(f.wire.requests.lock().unwrap().is_empty());
    }
}

#[tokio::test]
async fn registry_missing_key_cannot_use_the_onboarding_key() {
    let f = Fixture::new("responses", None).await;
    f.secrets.delete("registry-alpha-key").unwrap();
    let error = f
        .run("registry-missing-key", selection("alpha", MODEL))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("has no API key"), "{error}");
    assert!(f.wire.requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn registry_cleared_credentials_fail_before_inference() {
    let f = Fixture::new("responses", None).await;
    f.settings.harness_models().clear_credentials().unwrap();
    let error = f
        .run("registry-credential", selection("alpha", MODEL))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("has no API key"), "{error}");
    assert!(f.wire.requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn registry_admission_freezes_route_and_binds_its_original_key_reference() {
    let f = Fixture::new("responses", None).await;
    let session = f.chat.create_session(None).unwrap();
    let prepared = f
        .chat
        .admit_prepared_input(
            "registry-frozen",
            &session,
            INPUT,
            selection("alpha", MODEL),
        )
        .unwrap();
    let snapshot = prepared.capability_snapshot().clone();
    assert_eq!(snapshot["context"]["executionConfig"]["provider"], "alpha");
    let mut changed = provider("chat_completions");
    changed.model_url = "https://changed.test/v2".into();
    changed.api_key_ref = "changed-alpha-key".into();
    f.secrets
        .set("changed-alpha-key", "synthetic-changed-key")
        .unwrap();
    f.db.save_harness_provider(&changed).unwrap();
    f.chat
        .run_prepared(prepared, INPUT, |_| {}, |_| {})
        .await
        .unwrap();
    assert_request(
        &f.wire.requests.lock().unwrap()[0],
        "https://alpha.test/v1/responses",
        "synthetic-alpha-key",
        MODEL,
    );
    assert_eq!(
        f.chat
            .run_events("registry-frozen", None)
            .unwrap()
            .into_iter()
            .find(|event| event.event_type == "capability.snapshot")
            .unwrap()
            .data,
        snapshot
    );
}

#[tokio::test]
async fn registry_changes_during_tool_round_trip_apply_only_to_next_user_turn() {
    let f = Fixture::new("responses", None).await;
    f.wire.pause.store(true, Ordering::SeqCst);
    let session = f.chat.create_session(None).unwrap();
    let prepared = f
        .chat
        .admit_prepared_input("registry-tools", &session, INPUT, selection("alpha", MODEL))
        .unwrap();
    let chat = f.chat.clone();
    let pending =
        tokio::spawn(async move { chat.run_prepared(prepared, INPUT, |_| {}, |_| {}).await });
    tokio::time::timeout(
        std::time::Duration::from_secs(15),
        f.wire.started.notified(),
    )
    .await
    .unwrap();
    let mut changed = provider("chat_completions");
    changed.model_url = "https://changed.test/v2".into();
    f.db.save_harness_provider(&changed).unwrap();
    f.secrets
        .set("registry-alpha-key", "synthetic-rotated-key")
        .unwrap();
    let mut next_model = model(None);
    next_model.model_name = "registry-next-model".into();
    f.db.save_harness_models("alpha", &[next_model]).unwrap();
    f.wire.release.notify_one();
    pending.await.unwrap().unwrap();
    let next = f
        .chat
        .admit_prepared_input(
            "registry-next",
            &session,
            "Continue.",
            selection("alpha", "registry-next-model"),
        )
        .unwrap();
    f.chat
        .run_prepared(next, "Continue.", |_| {}, |_| {})
        .await
        .unwrap();
    let requests = f.wire.requests.lock().unwrap();
    assert_eq!(
        requests.len(),
        3,
        "one tool call, one continuation, one next user turn"
    );
    for request in &requests[..2] {
        assert_request(
            request,
            "https://alpha.test/v1/responses",
            "synthetic-alpha-key",
            MODEL,
        );
    }
    assert_request(
        &requests[2],
        "https://changed.test/v2/chat/completions",
        "synthetic-rotated-key",
        "registry-next-model",
    );
    let first: serde_json::Value = serde_json::from_str(&requests[0].body).unwrap();
    let second: serde_json::Value = serde_json::from_str(&requests[1].body).unwrap();
    let next: serde_json::Value = serde_json::from_str(&requests[2].body).unwrap();
    assert_eq!(first["prompt_cache_key"].as_str(), Some(session.as_str()));
    assert_eq!(second["prompt_cache_key"], first["prompt_cache_key"]);
    assert!(next.get("prompt_cache_key").is_none());
    assert!(second["input"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["type"] == "function_call_output" && item["call_id"] == "registry-read"));
    let cold = Database::open(f.root.path().join("state.sqlite")).unwrap();
    let history = deepagent_persistence::event_store::EventStore::new(&cold)
        .load_session(session.parse().unwrap())
        .unwrap();
    let produced: Vec<_> = history
        .iter()
        .filter_map(|event| {
            let payload = serde_json::to_value(&event.payload).unwrap();
            (payload["type"] == "response_item_appended" && !payload["origin"].is_null())
                .then(|| (payload["item"]["type"].clone(), payload["origin"].clone()))
        })
        .collect();
    assert_eq!(
        produced.len(),
        3,
        "one tool call and two answers retain their own origin"
    );
    assert_eq!(produced[0].0, "function_call");
    for (_, origin) in &produced[..2] {
        assert_origin(origin, MODEL, "responses");
    }
    assert_origin(&produced[2].1, "registry-next-model", "chat_completions");
    assert!(f.root.path().join("fixture.txt").exists());
}

fn text_events(mode: WireMode) -> Vec<String> {
    let mut events = sse_protocol_fixture::start(mode);
    events.push(sse_protocol_fixture::delta(mode, "Acknowledged.", 1));
    events.extend(sse_protocol_fixture::finish(mode, "Acknowledged.", 2));
    events
}

fn tool_events(mode: WireMode, id: &str, name: &str, args: serde_json::Value) -> Vec<String> {
    use serde_json::json;
    match mode {
        WireMode::Responses => sequence::numbered(response_function_call(id,name,args)),
        WireMode::ChatCompletions => vec![
            json!({"id":"registry-response","object":"chat.completion.chunk","model":MODEL,"created":1,
                "choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":id,"type":"function",
                    "function":{"name":name,"arguments":args.to_string()}}]},"finish_reason":"tool_calls"}]}).to_string(),
            "[DONE]".into(),
        ],
        WireMode::Messages => vec![
            sse_protocol_fixture::message_start(),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":id,"name":name,"input":{}}}).to_string(),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":args.to_string()}}).to_string(),
            json!({"type":"content_block_stop","index":0}).to_string(),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use","stop_sequence":null},"usage":{"output_tokens":2}}).to_string(),
            json!({"type":"message_stop"}).to_string(),
        ],
    }
}

async fn route_server(mode: WireMode) -> http_fixture::Fixture {
    http_fixture::Fixture::start(http_fixture::Reply::sse(sse_protocol_fixture::encode(
        text_events(mode),
    )))
    .await
}

#[tokio::test]
async fn p46_discovery_appends_across_model_switch_and_database_reopen() {
    for (protocol, mode) in [
        ("responses", WireMode::Responses),
        ("chat_completions", WireMode::ChatCompletions),
        ("messages", WireMode::Messages),
    ] {
        check_discovery_prefix(protocol, mode).await;
    }
}

async fn check_discovery_prefix(protocol: &str, mode: WireMode) {
    use deepagent_app_core::ProjectMapService;
    use deepagent_builtins::ToolSearchMode;
    use serde_json::{json, Value};
    use std::sync::atomic::AtomicUsize;

    let f = Fixture::new(protocol, None).await;
    let calls = AtomicUsize::new(0);
    let server = http_fixture::Fixture::start_routed(move |_| {
        let i = calls.fetch_add(1, Ordering::SeqCst);
        let query = match i {
            0 => Some("select:plan_execute,code_map_search"),
            2 => Some("select:plan_execute,code_map_overview"),
            _ => None,
        };
        let events = match query {
            Some(query) => tool_events(
                mode,
                &format!("find-{i}"),
                "tool_search",
                json!({"query":query}),
            ),
            None => text_events(mode),
        };
        http_fixture::Reply::sse(sse_protocol_fixture::encode(events))
    })
    .await;
    let mut route = provider(protocol);
    route.model_url = format!("{}/v1", server.url);
    f.db.save_harness_provider(&route).unwrap();
    let mut other = model(None);
    other.model_name = "next-model".into();
    f.db.save_harness_models("alpha", &[other]).unwrap();
    f.settings
        .set_tool_search_mode(ToolSearchMode::Enabled)
        .unwrap();
    let build = |db, settings| {
        ChatService::new(db, settings, Arc::new(Loopback), f.root.path())
            .with_project_map(Arc::new(ProjectMapService::new()))
    };
    drop(f.chat);
    let mut chat = build(f.db, f.settings);
    let session = chat.create_session(None).unwrap();
    for (turn, model) in [MODEL, "next-model", MODEL].into_iter().enumerate() {
        if turn == 2 {
            drop(chat);
            let db = Arc::new(Database::open(f.root.path().join("state.sqlite")).unwrap());
            let settings = Arc::new(SettingsService::new(
                db.clone(),
                f.wire.clone(),
                f.secrets.clone(),
            ));
            chat = build(db, settings);
        }
        let mut options = selection("alpha", model);
        options.permission_profile = Some("developer".into());
        let prompt = format!("Discovery fixture {turn}");
        let run = chat
            .admit_prepared_input(&format!("prefix-{turn}"), &session, &prompt, options)
            .unwrap();
        chat.run_prepared(run, &prompt, |_| {}, |_| panic!("unexpected approval"))
            .await
            .unwrap();
        assert_eq!(server.requests().len(), [2, 4, 5][turn]);
    }
    let requests = server.requests();
    let bodies: Vec<Value> = requests
        .iter()
        .map(|r| serde_json::from_slice(&r.body).unwrap())
        .collect();
    assert_eq!(bodies[2]["model"], "next-model");
    assert_eq!(bodies[4]["model"], MODEL);
    for (i, transition) in bodies.windows(2).enumerate() {
        let before = transition[0]["tools"].as_array().unwrap();
        let after = transition[1]["tools"].as_array().unwrap();
        assert!(
            after.starts_with(before),
            "changed tool prefix at transition {i}"
        );
        let added: Vec<_> = after[before.len()..]
            .iter()
            .map(|t| t.get("function").unwrap_or(t)["name"].as_str().unwrap())
            .collect();
        let expected: &[&str] = match i {
            0 => &["plan_execute", "code_map_search"],
            2 => &["code_map_overview"],
            _ => &[],
        };
        assert_eq!(added, expected);
    }
}

#[tokio::test]
async fn switches_keep_the_original_wire_prefix_when_returning_to_a_route() {
    let responses = route_server(WireMode::Responses).await;
    let completions = route_server(WireMode::ChatCompletions).await;
    let messages = route_server(WireMode::Messages).await;
    let f = Fixture::new("responses", None).await;
    let mut second = model(None);
    second.model_name = "registry-next-model".into();
    f.db.save_harness_models("alpha", &[second]).unwrap();
    let mut other = provider("responses");
    other.id = "beta".into();
    other.api_key_ref = "registry-beta-key".into();
    other.model_url = format!("{}/v1", responses.url);
    f.secrets
        .set(&other.api_key_ref, "synthetic-beta-key")
        .unwrap();
    f.db.save_harness_provider(&other).unwrap();
    let mut duplicate = model(None);
    duplicate.provider_id = other.id;
    f.db.save_harness_models("beta", &[duplicate]).unwrap();

    let chat = ChatService::new(
        f.db.clone(),
        f.settings.clone(),
        Arc::new(Loopback),
        f.root.path(),
    );
    let session = chat.create_session(None).unwrap();
    let stages = [
        ("alpha", MODEL, "responses", &responses, "responses"),
        ("alpha", MODEL, "responses", &responses, "responses"),
        (
            "alpha",
            "registry-next-model",
            "responses",
            &responses,
            "responses",
        ),
        ("alpha", MODEL, "responses", &responses, "responses"),
        (
            "alpha",
            MODEL,
            "chat_completions",
            &completions,
            "chat/completions",
        ),
        ("alpha", MODEL, "messages", &messages, "messages"),
        ("alpha", MODEL, "responses", &responses, "responses"),
        ("beta", MODEL, "responses", &responses, "responses"),
        ("alpha", MODEL, "responses", &responses, "responses"),
    ];
    let mut requests = Vec::new();
    let mut diagnostics = Vec::new();
    for (index, (provider_id, model_name, protocol, server, endpoint)) in
        stages.into_iter().enumerate()
    {
        if provider_id == "alpha" {
            let mut route = provider(protocol);
            route.model_url = format!("{}/v1", server.url);
            f.db.save_harness_provider(&route).unwrap();
        }
        let run_id = format!("switch-{index}");
        let prompt = format!("Cache route fixture turn {index}.");
        let prepared = chat
            .admit_prepared_input(
                &run_id,
                &session,
                &prompt,
                selection(provider_id, model_name),
            )
            .unwrap();
        let first_request = server.requests().len();
        let receipt = Arc::new(Mutex::new(None));
        let recorded = receipt.clone();
        chat.run_prepared(
            prepared,
            &prompt,
            move |event| {
                if let deepagent_runtime::RuntimeEvent::ModelAttemptReceipt { receipt: r, .. } =
                    event
                {
                    *recorded.lock().unwrap() = r.cache_diagnostics;
                }
            },
            |_| {},
        )
        .await
        .unwrap();
        diagnostics.push(receipt.lock().unwrap().take().unwrap());
        let captured = server.requests();
        let request = &captured[first_request];
        assert_eq!(request.line, format!("POST /v1/{endpoint} HTTP/1.1"));
        let key = format!("synthetic-{provider_id}-key");
        if protocol == "messages" {
            assert_eq!(request.headers["x-api-key"], key);
        } else {
            assert_eq!(request.headers["authorization"], format!("Bearer {key}"));
        }
        let body = std::str::from_utf8(&request.body).unwrap();
        let mut last = None;
        for earlier in 0..=index {
            let position = body
                .find(&format!("Cache route fixture turn {earlier}."))
                .expect("every route must preserve the user history");
            assert!(last.is_none_or(|last| last < position));
            last = Some(position);
        }
        let body: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(body["model"], model_name);
        requests.push(body);
    }

    let original = &requests[0];
    assert!(original["prompt_cache_key"].is_string());
    assert!(original["tools"]
        .as_array()
        .is_some_and(|tools| !tools.is_empty()));
    let mut previous = original;
    for index in [1, 3, 6, 8] {
        let returned = &requests[index];
        assert_eq!(returned["prompt_cache_key"], original["prompt_cache_key"]);
        assert_eq!(returned["instructions"], original["instructions"]);
        assert_eq!(returned["tools"], original["tools"]);
        assert!(returned["input"]
            .as_array()
            .unwrap()
            .starts_with(previous["input"].as_array().unwrap()));
        previous = returned;
    }
    assert!(requests[4].get("prompt_cache_key").is_none());
    assert!(requests[5].get("prompt_cache_key").is_none());
    assert_ne!(requests[4]["tools"], original["tools"]);
    assert_ne!(requests[5]["tools"], original["tools"]);
    assert_eq!(
        diagnostics
            .iter()
            .map(|evidence| evidence.local_change_reason.as_str())
            .collect::<Vec<_>>(),
        [
            "no_previous_request",
            "history_appended",
            "cache_scope_changed",
            "history_appended",
            "cache_scope_changed",
            "cache_scope_changed",
            "history_appended",
            "cache_scope_changed",
            "history_appended",
        ],
    );
}

#[tokio::test]
async fn three_protocols_keep_skill_and_knowledge_once_on_wire_through_replay() {
    use deepagent_app_core::knowledge_service::{KnowledgeDraftDto, KnowledgeService};
    use deepagent_app_core::skills_service::SkillsService;
    use deepagent_skills::{frontmatter, Skill, SkillManager, SkillOrigin};

    const QUERY: &str = "How do we verify the quartz calibration procedure?";
    const KNOWLEDGE: &str = "QUARTZ-CALIBRATION-RESULT";
    const SKILL: &str = "SYNTHETIC-SKILL-BODY";
    for (protocol, mode) in [
        ("responses", WireMode::Responses),
        ("messages", WireMode::Messages),
        ("chat_completions", WireMode::ChatCompletions),
    ] {
        let f = Fixture::new(protocol, None).await;
        let invoke = AtomicBool::new(true);
        let server = http_fixture::Fixture::start_routed(move |request| {
            let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
            let events = if body["tools"]
                .as_array()
                .is_some_and(|tools| !tools.is_empty())
                && invoke.swap(false, Ordering::SeqCst)
            {
                tool_events(
                    mode,
                    "fixture-skill-call",
                    "skill",
                    serde_json::json!({"id":"wire-fixture"}),
                )
            } else {
                text_events(mode)
            };
            http_fixture::Reply::sse(sse_protocol_fixture::encode(events))
        })
        .await;
        let mut route = provider(protocol);
        route.model_url = format!("{}/v1", server.url);
        f.db.save_harness_provider(&route).unwrap();
        let build_chat = |db: Arc<Database>, settings: Arc<SettingsService>| {
            let mut manager = SkillManager::new(None, f.root.path().join("installed"));
            let fm = frontmatter::parse(&format!(
                "---\nname: Wire Fixture\ndescription: Synthetic fixture skill\n---\n{SKILL}\nSecond line with a \"quote\"."
            ));
            manager
                .register(Skill::from_frontmatter("wire-fixture", &fm, SkillOrigin::User).unwrap());
            let skills = Arc::new(Mutex::new(SkillsService::from_manager(manager)));
            ChatService::new(db, settings, Arc::new(Loopback), f.root.path())
                .with_knowledge_roots(f.root.path(), &f.root.path().join("global"))
                .with_skills(skills)
        };
        let knowledge =
            KnowledgeService::open(f.root.path(), &f.root.path().join("global")).unwrap();
        knowledge
            .save(KnowledgeDraftDto {
                title: "Quartz calibration procedure".into(),
                body: format!("Verify the quartz calibration procedure. {KNOWLEDGE}"),
                kind: Some("note".into()),
                scope: Some("global".into()),
                tags: vec![],
                source_session: None,
                tier: None,
                importance: None,
            })
            .unwrap();
        drop(knowledge);
        let chat = build_chat(f.db.clone(), f.settings.clone());
        let session = chat.create_session(None).unwrap();
        let run = |chat: ChatService, run_id: &'static str, session: String| async move {
            let prepared = chat
                .admit_prepared_input(run_id, &session, QUERY, selection("alpha", MODEL))
                .unwrap();
            chat.run_prepared(prepared, QUERY, |_| {}, |_| {})
                .await
                .unwrap();
        };
        run(chat, "initial-context-wire", session.clone()).await;
        drop((f.chat, f.settings, f.db));

        let reopened = Arc::new(Database::open(f.root.path().join("state.sqlite")).unwrap());
        let settings = Arc::new(SettingsService::new(
            reopened.clone(),
            f.wire.clone(),
            f.secrets.clone(),
        ));
        run(
            build_chat(reopened.clone(), settings.clone()),
            "reopened-context-wire",
            session.clone(),
        )
        .await;

        // Use the production replay boundary without outsourcing the fixture's
        // summary to a model. The compacted view no longer has either body.
        {
            let clock = deepagent_core::clock::SystemClock;
            let sid: deepagent_core::id::SessionId = session.parse().unwrap();
            let mut log = deepagent_session::Session::recover(&reopened, &clock, sid).unwrap();
            log.append(deepagent_core::event::EventPayload::ContextCompacted {
                tokens_before: 5_000,
                tokens_after: 400,
                strategy: "model".into(),
                summary: Some("Continue the synthetic calibration task.".into()),
                first_kept_sequence: None,
            })
            .unwrap();
        }
        run(
            build_chat(reopened, settings),
            "compacted-context-wire",
            session,
        )
        .await;

        let captured = server.requests();
        let endpoint = match mode {
            WireMode::Messages => "/v1/messages",
            WireMode::Responses => "/v1/responses",
            WireMode::ChatCompletions => "/v1/chat/completions",
        };
        // Session notes and knowledge capture also use this transport. Only
        // the main conversation advertises the active tool schema.
        let requests: Vec<_> = captured
            .iter()
            .filter(|request| {
                let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
                body["tools"]
                    .as_array()
                    .is_some_and(|tools| !tools.is_empty())
            })
            .collect();
        assert_eq!(requests.len(), 4, "{protocol}");
        for (index, request) in requests.iter().enumerate() {
            assert_eq!(
                request.line,
                format!("POST {endpoint} HTTP/1.1"),
                "{protocol}"
            );
            assert_eq!(
                std::str::from_utf8(&request.body)
                    .unwrap()
                    .matches(KNOWLEDGE)
                    .count(),
                1,
                "{protocol} request {index}: knowledge must be visible once including after reopen"
            );
            assert_eq!(
                std::str::from_utf8(&request.body).unwrap().matches(SKILL).count(),
                usize::from(index > 0),
                "{protocol} request {index}: the skill should survive through exactly one result or recovery block"
            );
            assert_eq!(
                std::str::from_utf8(&request.body)
                    .unwrap()
                    .matches(QUERY)
                    .count(),
                if index == 2 { 2 } else { 1 },
                "{protocol}: retain original user messages"
            );
        }
        let bodies: Vec<serde_json::Value> = requests
            .iter()
            .map(|r| serde_json::from_slice(&r.body).unwrap())
            .collect();
        let instructions = |body: &serde_json::Value| match protocol {
            "responses" => body["instructions"].clone(),
            "messages" => body["system"].clone(),
            _ => body["messages"][0].clone(),
        };
        let prefix = instructions(&bodies[0]);
        assert!(!prefix.is_null(), "{protocol}");
        assert!(
            !prefix.to_string().contains(KNOWLEDGE),
            "{protocol}: knowledge must remain user context"
        );
        assert!(
            !prefix.to_string().contains(SKILL),
            "{protocol}: recovery must stay outside the static prefix"
        );
        assert!(
            std::str::from_utf8(&requests[3].body)
                .unwrap()
                .contains("invoked-skills"),
            "{protocol}: replay must recover the skill after compaction"
        );
        assert!(
            bodies.iter().all(|body| instructions(body) == prefix),
            "{protocol}: stable instructions changed"
        );
        eprintln!(
            "{protocol} synthetic request bytes: {:?}",
            requests.iter().map(|r| r.body.len()).collect::<Vec<_>>()
        );
    }
}

#[tokio::test]
async fn personalization_is_restored_and_applies_to_real_requests() {
    use deepagent_app_core::knowledge_service::{KnowledgeDraftDto, KnowledgeService};
    use deepagent_app_core::settings::PersonalizationPatch;

    const QUERY: &str = "Explain the quartz calibration procedure";
    const CUSTOM: &str = "PERSONALIZATION-INSTRUCTION-FIXTURE";
    const MEMORY: &str = "PERSONALIZATION-MEMORY-FIXTURE";
    let f = Fixture::new("responses", None).await;
    let global = f.root.path().join("global");
    let knowledge = Arc::new(KnowledgeService::open(f.root.path(), &global).unwrap());
    knowledge
        .save(KnowledgeDraftDto {
            title: "Quartz calibration procedure".into(),
            body: format!("Quartz calibration procedure. {MEMORY}"),
            scope: Some("global".into()),
            source_session: Some("synthetic-previous-session".into()),
            kind: Some("note".into()),
            tags: vec![],
            tier: None,
            importance: None,
        })
        .unwrap();
    knowledge.set_auto_capture(false);
    f.settings
        .update_personalization(PersonalizationPatch {
            custom_instructions: Some(format!("  {CUSTOM}  ")),
            skip_tool_memory: Some(true),
            ..Default::default()
        })
        .unwrap();
    let settings = Arc::new(SettingsService::new(
        Arc::new(Database::open(f.root.path().join("state.sqlite")).unwrap()),
        f.wire.clone(),
        f.secrets.clone(),
    ));
    let restored = settings.personalization().unwrap();
    assert_eq!(restored.custom_instructions, CUSTOM);
    assert!(restored.memory_enabled && restored.skip_tool_memory);
    let chat = ChatService::new(
        f.db.clone(),
        settings.clone(),
        f.wire.clone(),
        f.root.path(),
    )
    .with_knowledge(knowledge.clone());
    let session = chat.create_session(None).unwrap();
    let send = |id| {
        let prepared = chat
            .admit_prepared_input(id, &session, QUERY, selection("alpha", MODEL))
            .unwrap();
        chat.run_prepared(prepared, QUERY, |_| {}, |_| {})
    };
    let last_main = || {
        f.wire
            .requests
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|r| {
                serde_json::from_str::<serde_json::Value>(&r.body).unwrap()["tools"]
                    .as_array()
                    .is_some_and(|t| !t.is_empty())
            })
            .unwrap()
            .body
            .clone()
    };
    send("personalization-on").await.unwrap();
    let first = last_main();
    assert_eq!(first.matches(CUSTOM).count(), 1);
    assert_eq!(first.matches(MEMORY).count(), 1);

    settings
        .update_personalization(PersonalizationPatch {
            memory_enabled: Some(false),
            ..Default::default()
        })
        .unwrap();
    send("personalization-off").await.unwrap();
    assert!(
        !last_main().contains(MEMORY),
        "disabled memory must not replay from this session"
    );

    assert_eq!(knowledge.reset_conversation_memories().unwrap(), 1);
    settings
        .update_personalization(PersonalizationPatch {
            custom_instructions: Some(String::new()),
            memory_enabled: Some(true),
            ..Default::default()
        })
        .unwrap();
    assert!(settings
        .personalization()
        .unwrap()
        .custom_instructions
        .is_empty());
    send("personalization-reset").await.unwrap();
    let last = last_main();
    assert!(
        !last.contains(MEMORY),
        "reset memory must not return after re-enabling"
    );
    assert!(
        !last.contains(CUSTOM),
        "cleared instructions must not replay"
    );
    assert!(last.contains(QUERY), "original chat is preserved");
}

#[tokio::test]
async fn p6_only_the_original_route_recovers_private_reasoning_and_tool_history_stays_portable() {
    use deepagent_core::{clock::SystemClock, event::EventPayload, response_item::ResponseItem};
    use deepagent_persistence::event_store::EventStore;
    use deepagent_session::Session;
    use serde_json::json;

    let responses = route_server(WireMode::Responses).await;
    let messages = route_server(WireMode::Messages).await;
    let chat_server = route_server(WireMode::ChatCompletions).await;
    let server = |protocol: &str| match protocol {
        "responses" => &responses,
        "messages" => &messages,
        _ => &chat_server,
    };
    for source in ["responses", "messages", "chat_completions"] {
        let f = Fixture::new(source, None).await;
        let mut other = provider(source);
        other.model_url = format!("{}/v1", server(source).url);
        f.db.save_harness_provider(&other).unwrap();
        other.id = "beta".into();
        f.db.save_harness_provider(&other).unwrap();
        let mut duplicate = model(None);
        duplicate.provider_id = other.id;
        f.db.save_harness_models("beta", &[duplicate]).unwrap();
        let mut second = model(None);
        second.model_name = "second".into();
        f.db.save_harness_models("alpha", &[second]).unwrap();
        let transport = Arc::new(Loopback);
        let initial = ChatService::new(
            f.db.clone(),
            f.settings.clone(),
            transport.clone(),
            f.root.path(),
        );
        let session = initial.create_session(None).unwrap();
        let id = session.parse().unwrap();
        let seed = initial
            .admit_prepared_input("seed", &session, INPUT, selection("alpha", MODEL))
            .unwrap();
        initial
            .run_prepared(seed, INPUT, |_| {}, |_| {})
            .await
            .unwrap();
        let events = EventStore::new(&f.db).load_session(id).unwrap();
        let origin = events
            .iter()
            .find_map(|event| match &event.payload {
                EventPayload::ResponseItemAppended { origin, .. } => origin.clone(),
                _ => None,
            })
            .unwrap();
        assert_origin(&serde_json::to_value(&origin).unwrap(), MODEL, source);
        let mut reasoning = json!({"type":"reasoning","content":"private-trace"});
        let marker = match source {
            "responses" => {
                reasoning["id"] = json!("rs_fixture");
                reasoning["responses_replay"] =
                    json!({"summary":[],"encrypted_content":"private-opaque"});
                "private-opaque"
            }
            "messages" => {
                reasoning["signature"] = json!("private-signature");
                "private-signature"
            }
            _ => "private-trace",
        };
        {
            let mut log = Session::recover(&f.db, &SystemClock, id).unwrap();
            log.append_response_item(ResponseItem::Message {
                role: "user".into(),
                content: "portable-user".into(),
            })
            .unwrap();
            for item in [
                reasoning,
                json!({"type":"function_call","call_id":"portable-call","name":"read_file","arguments":"{}"}),
            ] {
                log.append_model_response_item(
                    serde_json::from_value(item).unwrap(),
                    Some(origin.clone()),
                )
                .unwrap();
            }
            log.append_response_item(ResponseItem::FunctionCallOutput {
                call_id: "portable-call".into(),
                output: "portable-result".into(),
            })
            .unwrap();
            log.append_model_response_item(
                ResponseItem::Message {
                    role: "assistant".into(),
                    content: "portable-answer".into(),
                },
                Some(origin),
            )
            .unwrap();
        }
        drop(initial);
        drop((f.chat, f.settings, f.db));
        let cold = Arc::new(Database::open(f.root.path().join("state.sqlite")).unwrap());
        let settings = Arc::new(SettingsService::new(
            cold.clone(),
            transport.clone(),
            f.secrets.clone(),
        ));
        let chat = ChatService::new(cold.clone(), settings, transport, f.root.path());
        f.secrets
            .set("alternate-slot", "synthetic-alternate-key")
            .unwrap();
        for (i, (selected, name, target, deployment)) in [
            ("beta", MODEL, source, "original"),
            ("alpha", "second", source, "original"),
            ("alpha", MODEL, source, "moved"),
            ("alpha", MODEL, source, "new-slot"),
            ("alpha", MODEL, "chat_completions", "original"),
            ("alpha", MODEL, "messages", "original"),
            ("alpha", MODEL, "responses", "original"),
            ("alpha", MODEL, source, "original"),
        ]
        .into_iter()
        .enumerate()
        {
            let mut route = provider(target);
            route.model_url = format!(
                "{}/{}v1",
                server(target).url,
                if deployment == "moved" { "moved/" } else { "" }
            );
            if deployment == "new-slot" {
                route.api_key_ref = "alternate-slot".into();
            }
            cold.save_harness_provider(&route).unwrap();
            let run = format!("resume-{i}");
            let prepared = chat
                .admit_prepared_input(&run, &session, INPUT, selection(selected, name))
                .unwrap();
            let index = server(target).requests().len();
            chat.run_prepared(prepared, INPUT, |_| {}, |_| {})
                .await
                .unwrap();
            let requests = server(target).requests();
            let wire = std::str::from_utf8(&requests[index].body).unwrap();
            if selected == "alpha" && name == MODEL && source == target && deployment == "original"
            {
                assert!(
                    wire.contains(marker),
                    "{source} must recover original state"
                );
            } else {
                for token in [
                    "private-signature",
                    "private-opaque",
                    "private-trace",
                    "rs_fixture",
                ] {
                    assert!(
                        !wire.contains(token),
                        "{source} -> {selected}/{name}/{target} deployment={deployment} leaked {token}"
                    );
                }
            }
            assert_eq!(wire.matches("portable-call").count(), 2);
            for token in ["portable-user", "portable-result", "portable-answer"] {
                assert!(wire.contains(token), "{target} lost {token}");
            }
        }
    }
}
