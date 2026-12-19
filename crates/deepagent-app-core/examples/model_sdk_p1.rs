//! Opt-in synthetic SDK check using the existing database model selection and SecretStore.
//! The live DB is opened read-only and copied before Database::open runs recovery.
//! --harness-case=text checks one request, --harness-case=tool checks two.
//! Both are dry runs without --execute. Each request is capped at 512 output tokens.
use std::sync::{atomic::AtomicBool, Arc};
use std::time::{Duration, Instant};

use deepagent_app_core::secret_store::SecretStore;
use deepagent_app_core::{
    build_chat_model_client, data_root, KeychainStore, SettingsService, SqliteSecretStore,
    KEYCHAIN_SERVICE,
};
use deepagent_core::error::{CoreError, Result};
use deepagent_models::{
    sdk::{SdkEvent, SdkRequest},
    ReqwestTransport, WireMode,
};
use deepagent_persistence::Database;
use serde_json::json;

struct ReadOnlyKeychain(KeychainStore);
impl SecretStore for ReadOnlyKeychain {
    fn get(&self, name: &str) -> Result<Option<String>> {
        self.0.get(name)
    }
    fn set(&self, _: &str, _: &str) -> Result<()> {
        Err(CoreError::other("live SDK check cannot write keychain"))
    }
    fn delete(&self, _: &str) -> Result<()> {
        Err(CoreError::other(
            "live SDK check cannot delete keychain entries",
        ))
    }
}

#[tokio::main]
async fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let execute = std::env::args().any(|arg| arg == "--execute");
    let responses_production = std::env::args().any(|arg| arg == "--responses-production");
    let mut cases = std::env::args().filter(|arg| arg.starts_with("--harness-case"));
    let case = cases.next();
    let harness_case = case
        .as_deref()
        .and_then(|arg| arg.strip_prefix("--harness-case="));
    if case.is_some()
        && (!matches!(harness_case, Some("text" | "tool"))
            || cases.next().is_some()
            || responses_production
            || std::env::args().any(|arg| arg.starts_with("--matrix-")))
    {
        return Err("use --harness-case=text or --harness-case=tool without other modes".into());
    }
    let result = run(execute, responses_production, harness_case).await;
    // Database, route and credential errors can include local identifiers.
    if harness_case.is_some() && result.is_err() {
        return Err("Harness check failed. Verify route, credentials and synthetic request settings or inspect the sanitized receipt.".into());
    }
    result
}

async fn run(
    execute: bool,
    responses_production: bool,
    harness_case: Option<&str>,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let snapshot = tempfile::tempdir()?;
    let path = snapshot.path().join("sdk-p1.db");
    let live = rusqlite::Connection::open_with_flags(
        data_root::resolve_database_path()?,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    live.execute("VACUUM INTO ?1", [path.to_string_lossy().as_ref()])?;
    drop(live);
    let db = Arc::new(Database::open(&path)?);
    let argument =
        |prefix: &str| std::env::args().find_map(|arg| arg.strip_prefix(prefix).map(str::to_owned));
    match (argument("--provider="), argument("--model=")) {
        (Some(provider), Some(model)) => {
            deepagent_app_core::harness_model_resolver::resolve_active_model(
                &db, &provider, &model,
            )?;
            db.set_harness_chat_model_selection(&provider, &model, None)?;
        }
        (None, None) => {}
        _ => return Err("provider and model must be specified together".into()),
    }
    let selection = db
        .harness_chat_model_selection()?
        .ok_or("no selected database model")?;
    let route = deepagent_app_core::harness_model_resolver::resolve_active_model(
        &db,
        &selection.provider_id,
        &selection.model_name,
    )?;
    if responses_production && route.wire_mode != deepagent_models::WireMode::Responses {
        return Err("production Responses check requires an explicitly configured Responses model; no protocol override is performed".into());
    }
    if harness_case.is_some() {
        let url = reqwest::Url::parse(&route.base_url)?;
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(
                "production check requires an HTTPS registry endpoint without credentials or query"
                    .into(),
            );
        }
        if harness_case == Some("tool") && !route.capability.supports_tools {
            return Err("selected route does not allow tools".into());
        }
    }
    if !execute {
        if let Some(case) = harness_case {
            println!(
                "{}",
                json!({"protocol":route.wire_mode,"case":case,"sent":false})
            );
            return Ok(());
        }
        println!(
            "{}",
            json!({"provider":route.provider_id,"model":route.model_name,"protocol":route.protocol,"sent":false})
        );
        return Ok(());
    }
    let transport = Arc::new(ReqwestTransport::new());
    let secrets = Arc::new(SqliteSecretStore::new(
        db.clone(),
        Arc::new(ReadOnlyKeychain(KeychainStore::new(KEYCHAIN_SERVICE))),
    ));
    // Opt-in acceptance runner: the credential stays in process/child environment,
    // never stdout, arguments or a plaintext file. The live registry is untouched.
    if let Some(executable) = argument("--matrix-executable=") {
        let executable = std::path::PathBuf::from(executable).canonicalize()?;
        let target_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(std::path::Path::parent)
            .ok_or("workspace root missing")?
            .join("target")
            .canonicalize()?;
        if !executable.starts_with(target_root)
            || !executable.is_file()
            || !executable.file_stem().is_some_and(|name| {
                name.to_string_lossy()
                    .starts_with("live_protocol_acceptance")
            })
        {
            return Err(
                "matrix executable must be a workspace-built live_protocol_acceptance target"
                    .into(),
            );
        }
        let protocol = argument("--matrix-protocol=").ok_or("matrix protocol required")?;
        if !["Responses", "ChatCompletions", "Messages"].contains(&protocol.as_str()) {
            return Err("unsupported matrix protocol".into());
        }
        let provider = db
            .list_harness_providers()?
            .into_iter()
            .find(|provider| provider.id == route.provider_id)
            .ok_or("provider missing")?;
        let key = secrets
            .get(&provider.api_key_ref)?
            .filter(|key| !key.is_empty())
            .ok_or("selected provider has no stored credential")?;
        let status = std::process::Command::new(executable)
            .args([
                "live_three_protocol_behavior_matrix",
                "--ignored",
                "--nocapture",
            ])
            .env("DEEPAGENT_ACCEPTANCE_API_KEY", key)
            .env("DEEPAGENT_ACCEPTANCE_BASE_URL", &route.base_url)
            .env("DEEPAGENT_ACCEPTANCE_MODEL", &route.model_name)
            .env("DEEPAGENT_ACCEPTANCE_PROTOCOL", protocol)
            .status()?;
        if !status.success() {
            return Err("live matrix failed; inspect sanitized report".into());
        }
        return Ok(());
    }
    let settings = SettingsService::new(db, transport.clone(), secrets);
    let (client, model, _) = build_chat_model_client(&settings, transport)?;
    if let Some(case) = harness_case {
        return harness_check(&client, &model, route.wire_mode, case)
            .await
            .map_err(Into::into);
    }
    const PROMPT: &str = "Synthetic SDK connectivity test. Reply with SDK_P1_OK. Do not use tools.";
    if responses_production {
        let start = Instant::now();
        let response = tokio::time::timeout(
            Duration::from_secs(90),
            client.stream_response(
                deepagent_models::ResponseRequest::new(
                    &model,
                    vec![deepagent_core::message::Message::user(PROMPT)],
                )
                .with_max_output_tokens(256),
            ),
        )
        .await
        .map_err(|_| "production Responses deadline exceeded")??;
        if response.finish_reason != Some(deepagent_models::FinishReason::Stop)
            || !response.output_text_projection().contains("SDK_P1_OK")
        {
            return Err("production Responses marker/terminal mismatch".into());
        }
        println!(
            "{}",
            json!({"provider":route.provider_id,"model":model,"protocol":"responses","productionPath":true,"markerMatched":true,"terminal":"completed","usageReported":response.usage.is_some(),"elapsedMs":start.elapsed().as_millis()})
        );
        return Ok(());
    }
    let request = match route.wire_mode {
        deepagent_models::WireMode::Responses => {
            SdkRequest::Responses(async_openai::types::responses::CreateResponse {
                model: Some(model),
                input: PROMPT.into(),
                max_output_tokens: Some(256),
                ..Default::default()
            })
        }
        deepagent_models::WireMode::ChatCompletions => {
            SdkRequest::Chat(async_openai::types::chat::CreateChatCompletionRequest {
                model,
                messages: vec![
                    async_openai::types::chat::ChatCompletionRequestUserMessage::from(PROMPT)
                        .into(),
                ],
                max_completion_tokens: Some(256),
                ..Default::default()
            })
        }
        deepagent_models::WireMode::Messages => {
            SdkRequest::Messages(anthropic_sdk::MessageCreateParams {
                model,
                max_tokens: 256,
                messages: vec![anthropic_sdk::MessageParam {
                    role: "user".into(),
                    content: anthropic_sdk::MessageContent::Text(PROMPT.into()),
                }],
                ..Default::default()
            })
        }
    };
    let start = Instant::now();
    let result = tokio::time::timeout(Duration::from_secs(90), async {
        let mut stream = client.stream_sdk(request, Arc::new(AtomicBool::new(false))).await?;
        let mut events = 0usize;
        let mut first_ms = None;
        let mut terminal = "missing";
        let mut text = String::new();
        while let Some(event) = stream.next().await? {
            events += 1;
            first_ms.get_or_insert(start.elapsed().as_millis());
            match event {
                SdkEvent::Responses(event) => match *event {
                    async_openai::types::responses::ResponseStreamEvent::ResponseOutputTextDelta(event) => text.push_str(&event.delta),
                    async_openai::types::responses::ResponseStreamEvent::ResponseCompleted(_) => { terminal = "completed"; break; }
                    async_openai::types::responses::ResponseStreamEvent::ResponseIncomplete(_) => { terminal = "incomplete"; break; }
                    async_openai::types::responses::ResponseStreamEvent::ResponseFailed(_) => { terminal = "failed"; break; }
                    _ => {},
                },
                SdkEvent::Chat(chunk) => {
                    for choice in chunk.choices {
                        if let Some(part) = choice.delta.content { text.push_str(&part); }
                        if choice.finish_reason.is_some() { terminal = "finished"; }
                    }
                },
                SdkEvent::Messages(anthropic_sdk::MessageStreamEvent::ContentBlockDelta {
                    delta: anthropic_sdk::ContentBlockDelta::TextDelta { text: part }, ..
                }) => text.push_str(&part),
                SdkEvent::Messages(anthropic_sdk::MessageStreamEvent::MessageStop) => { terminal = "completed"; break; }
                _ => {},
            }
        }
        if !matches!(terminal, "completed" | "finished") { return Err(CoreError::other("SDK stream did not complete successfully")); }
        if !text.contains("SDK_P1_OK") { return Err(CoreError::other("SDK connectivity response marker missing")); }
        Ok(json!({"provider":route.provider_id,"model":route.model_name,"protocol":route.protocol,
            "events":events,"firstEventMs":first_ms,"elapsedMs":start.elapsed().as_millis(),"terminal":terminal,"markerMatched":true}))
    }).await;
    match result {
        Ok(Ok(summary)) => println!("{summary}"),
        Ok(Err(error)) => return Err(error.into()),
        Err(_) => return Err("SDK live check deadline exceeded".into()),
    }
    Ok(())
}

// Exercise the production codecs with synthetic data only. No agent, workspace tools,
// message archive, retries or provider-supplied tool names are executed here.
async fn harness_check(
    client: &deepagent_models::ModelClient,
    model: &str,
    mode: WireMode,
    case: &str,
) -> Result<()> {
    use deepagent_models::{FinishReason, ResponseItem, ResponseRequest, ToolSchema};
    let tool = ToolSchema::function(
        "acceptance_echo",
        "Return the synthetic test code.",
        json!({"type":"object","properties":{"value":{"type":"string"}},"required":["value"],"additionalProperties":false}),
    );
    let prompt = match case {
        "text" => "Reply with exactly HARNESS_TEXT_OK.",
        "tool" => "Call acceptance_echo once with value TEST. Then reply with only the code returned by the tool.",
        _ => return Err(CoreError::invalid("unknown harness case")),
    };
    let mut history = vec![ResponseItem::Message {
        role: "user".into(),
        content: prompt.into(),
    }];
    let steps = if case == "tool" { 2 } else { 1 };
    for step in 1..=steps {
        let mut request = ResponseRequest::from_response_items(model, None, history.clone())
            .with_max_output_tokens(512);
        if case == "tool" {
            request = request.with_tools(vec![tool.clone()]);
        }
        let prepared = client.prepare_response_request(request.clone());
        if !matches!(prepared.max_output_tokens, Some(1..=512))
            || prepared.user.is_some()
            || prepared.text.is_some()
            || prepared.tool_choice.is_some()
        {
            return Err(CoreError::invalid(
                "unsupported request defaults for synthetic check",
            ));
        }
        let start = Instant::now();
        let result = tokio::time::timeout(Duration::from_secs(75), client.stream_response(request))
            .await
            .map_err(|_| CoreError::other("synthetic check timed out"))?;
        let receipt = client.take_sdk_attempt_receipt();
        let limit = receipt.as_ref().and_then(|r| r.wire.as_ref()?.max_tokens);
        let status = receipt.as_ref().and_then(|r| r.http_status);
        let wire = receipt.as_ref().and_then(|r| r.protocol);
        let mut report = json!({
            "protocol":mode,"wire":wire,"case":case,"step":step,"http":status,"maxTokens":limit,
            "elapsedMs":start.elapsed().as_millis(),"capacitySource":client.capability(model).capability_source
        });
        let response = result
            .and_then(|r| r.into_generation_result())
            .map_err(|error| {
                report["failure"] = json!(format!(
                    "{:?}",
                    deepagent_models::classify_model_error(&error)
                ));
                println!("{report}");
                CoreError::other("synthetic model request failed")
            })?;
        let calls = response.tool_invocations_from_items();
        let matched = if step < steps {
            matches!(
                response.finish_reason,
                Some(FinishReason::Stop | FinishReason::ToolCalls)
            ) && calls.len() == 1
                && !calls[0].0.trim().is_empty()
                && calls[0].1 == "acceptance_echo"
                && calls[0].2 == json!({"value":"TEST"})
        } else {
            let marker = if case == "tool" {
                "HARNESS_TOOL_OK"
            } else {
                "HARNESS_TEXT_OK"
            };
            response.finish_reason == Some(FinishReason::Stop)
                && calls.is_empty()
                && response.output_text_projection().trim() == marker
        };
        let passed = matched
            && wire == Some(mode)
            && matches!(status, Some(200..=299))
            && limit == prepared.max_output_tokens.map(u64::from)
            && response.usage.is_some();
        report["passed"] = json!(passed);
        report["matched"] = json!(matched);
        report["usage"] = json!(response.usage);
        // The normalized Usage can project an omitted counter as zero.
        report["providerCounters"] = json!(response
            .raw_usage
            .as_ref()
            .map(deepagent_models::usage::sanitized_provider_usage));
        report["terminal"] = json!(format!("{:?}", response.finish_reason));
        println!("{report}");
        if !passed {
            return Err(CoreError::other(
                "synthetic acceptance did not meet the wire, terminal or usage contract",
            ));
        }
        if step < steps {
            let stored = serde_json::to_vec(&response.output_items)?;
            let restored: Vec<ResponseItem> = serde_json::from_slice(&stored)?;
            if restored != response.output_items {
                return Err(CoreError::other(
                    "synthetic history roundtrip changed an item",
                ));
            }
            history.extend(restored);
            history.push(ResponseItem::FunctionCallOutput {
                call_id: calls[0].0.clone(),
                output: "HARNESS_TOOL_OK".into(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(dead_code)]
#[path = "../../../tests/sdk-protocol-p0/tests/support/http_fixture.rs"]
mod fixture;
#[cfg(test)]
#[path = "../../deepagent-models/tests/support/sse_protocol_fixture.rs"]
mod wire;

#[cfg(test)]
mod tests {
    use super::*;
    use deepagent_models::{sdk::SdkRuntime, MockTransport, ModelClient, ModelConfig};

    fn local_client(config: ModelConfig) -> ModelClient {
        ModelClient::new(Arc::new(MockTransport::default()), config).with_sdk_runtime(
            SdkRuntime::new(
                reqwest_sdk::Client::builder().no_proxy(),
                Default::default(),
            )
            .unwrap(),
        )
    }

    #[tokio::test]
    async fn synthetic_text_checks_each_sdk_wire_and_requires_usage() {
        for mode in wire::MODES {
            let marker = "HARNESS_TEXT_OK";
            let events = wire::start(mode)
                .into_iter()
                .chain([wire::delta(mode, marker, 0)])
                .chain(wire::finish(mode, marker, 1));
            let server = fixture::Fixture::start(fixture::Reply::sse(wire::encode(events))).await;
            let client = local_client(ModelConfig::new(&server.url, "test", mode));
            harness_check(&client, "fixture", mode, "text")
                .await
                .unwrap();
            assert_eq!(server.requests().len(), 1);
        }
        let mode = WireMode::ChatCompletions;
        let marker = "HARNESS_TEXT_OK";
        let events = [
            wire::delta(mode, marker, 0),
            wire::finish(mode, marker, 1).remove(0),
            "[DONE]".into(),
        ];
        let server = fixture::Fixture::start(fixture::Reply::sse(wire::encode(events))).await;
        let client = local_client(ModelConfig::new(&server.url, "test", mode));
        assert!(harness_check(&client, "fixture", mode, "text")
            .await
            .is_err());
        assert_eq!(server.requests().len(), 1);
    }

    #[tokio::test]
    async fn synthetic_tool_replays_the_call_id_and_result_once() {
        let mode = WireMode::ChatCompletions;
        let server = fixture::Fixture::start_routed(move |request| {
            let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
            let last = body["messages"].as_array().unwrap().last().unwrap();
            let marker = "HARNESS_TOOL_OK";
            let mut events = wire::finish(mode, marker, 1);
            if last["role"] == "tool" {
                assert_eq!(last["tool_call_id"], "fixture-call");
                assert_eq!(last["content"], marker);
                events.insert(0, wire::delta(mode, marker, 0));
            } else {
                events[0] = json!({"id":"h30-chat","model":"fixture","created":1,
                    "object":"chat.completion.chunk","choices":[{"index":0,
                    "delta":{"tool_calls":[{"index":0,"id":"fixture-call","type":"function",
                    "function":{"name":"acceptance_echo","arguments":json!({"value":"TEST"}).to_string()}}]},
                    "finish_reason":"tool_calls"}]}).to_string();
            }
            fixture::Reply::sse(wire::encode(events))
        }).await;
        let client = local_client(ModelConfig::new(&server.url, "test", mode));
        harness_check(&client, "fixture", mode, "tool")
            .await
            .unwrap();
        assert_eq!(server.requests().len(), 2);
    }

    #[tokio::test]
    async fn synthetic_check_rejects_user_defaults_before_dispatch() {
        let server = fixture::Fixture::start(fixture::Reply::sse(Vec::new())).await;
        let mode = WireMode::Responses;
        let mut config = ModelConfig::new(&server.url, "test", mode);
        config.defaults.user = Some("fixture-user".into());
        let client = local_client(config);
        assert!(harness_check(&client, "fixture", mode, "tool")
            .await
            .is_err());
        assert!(server.requests().is_empty());
    }
}
