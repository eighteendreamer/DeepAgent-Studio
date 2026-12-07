//! Opt-in synthetic SDK check using the existing database model selection and SecretStore.
//! The live DB is opened read-only and copied before Database::open runs recovery.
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
    ReqwestTransport,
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
    if !execute {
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
