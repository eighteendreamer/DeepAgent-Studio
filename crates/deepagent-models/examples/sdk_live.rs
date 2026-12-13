//! Opt-in SDK acceptance with synthetic content. Credential is read once from stdin,
//! never command-line arguments, disk, database, diagnostics or source.
use deepagent_core::{
    error::{CoreError, Result},
    message::Message,
};
use deepagent_models::{
    sdk::{SdkEvent, SdkRequest, SdkRuntime},
    DeltaObserver, FinishReason, MockTransport, ModelClient, ModelConfig, ModelStreamEvent,
    ResponseRequest, WireMode,
};
use serde_json::json;
use std::{
    io,
    sync::{atomic::AtomicBool, Arc},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Seen {
    events: usize,
    first_ms: Option<u128>,
    start: Option<Instant>,
}
impl DeltaObserver for Seen {
    fn on_event(&mut self, _: ModelStreamEvent) {
        self.events += 1;
        self.first_ms
            .get_or_insert_with(|| self.start.unwrap().elapsed().as_millis());
    }
}
fn argument(prefix: &str) -> Option<String> {
    std::env::args().find_map(|arg| arg.strip_prefix(prefix).map(str::to_owned))
}
const PROMPT: &str =
    "Synthetic SDK acceptance test. Reply with exactly SDK_LIVE_OK. Do not use tools.";

async fn run(client: &ModelClient, mode: WireMode, model: &str) -> Result<serde_json::Value> {
    let start = Instant::now();
    if matches!(mode, WireMode::Responses | WireMode::ChatCompletions) {
        let mut seen = Seen {
            start: Some(start),
            ..Default::default()
        };
        let response = client
            .stream_response_observed(
                ResponseRequest::new(model, vec![Message::user(PROMPT)])
                    .with_max_output_tokens(1024),
                &mut seen,
            )
            .await?;
        if response.finish_reason != Some(FinishReason::Stop)
            || response.output_text_projection().trim() != "SDK_LIVE_OK"
            || response.usage.is_none()
        {
            return Err(CoreError::other(
                "SDK production response marker/terminal mismatch",
            ));
        }
        return Ok(
            json!({"protocol":if mode==WireMode::Responses{"responses"}else{"chat_completions"},"productionPath":true,"model":model,"events":seen.events,"firstEventMs":seen.first_ms,"elapsedMs":start.elapsed().as_millis(),"markerMatched":true,"usageReported":response.usage.is_some(),"terminal":"completed"}),
        );
    }
    let request = match mode {
        WireMode::ChatCompletions => {
            SdkRequest::Chat(async_openai::types::chat::CreateChatCompletionRequest {
                model: model.into(),
                messages: vec![
                    async_openai::types::chat::ChatCompletionRequestUserMessage::from(PROMPT)
                        .into(),
                ],
                max_completion_tokens: Some(1024),
                ..Default::default()
            })
        }
        WireMode::Messages => SdkRequest::Messages(anthropic_sdk::MessageCreateParams {
            model: model.into(),
            max_tokens: 1024,
            messages: vec![anthropic_sdk::MessageParam {
                role: "user".into(),
                content: anthropic_sdk::MessageContent::Text(PROMPT.into()),
            }],
            ..Default::default()
        }),
        _ => unreachable!(),
    };
    let mut stream = client
        .stream_sdk(request, Arc::new(AtomicBool::new(false)))
        .await?;
    let mut text = String::new();
    let mut terminal = false;
    let mut messages_end_turn = false;
    let mut usage = false;
    let mut events = 0;
    let mut first_ms = None;
    while let Some(event) = stream.next().await? {
        events += 1;
        first_ms.get_or_insert(start.elapsed().as_millis());
        match event {
            SdkEvent::Chat(chunk) => {
                usage |= chunk.usage.is_some();
                for choice in chunk.choices {
                    if let Some(part) = choice.delta.content {
                        text.push_str(&part);
                    }
                    if let Some(reason) = choice.finish_reason {
                        terminal = reason == async_openai::types::chat::FinishReason::Stop;
                    }
                }
            }
            SdkEvent::ChatUsageTail(_) => usage = true,
            SdkEvent::Messages(anthropic_sdk::MessageStreamEvent::ContentBlockDelta {
                delta: anthropic_sdk::ContentBlockDelta::TextDelta { text: part },
                ..
            }) => text.push_str(&part),
            SdkEvent::Messages(anthropic_sdk::MessageStreamEvent::MessageStart { .. }) => {
                usage = true
            }
            SdkEvent::Messages(anthropic_sdk::MessageStreamEvent::MessageDelta {
                delta, ..
            }) => {
                messages_end_turn = delta.stop_reason == Some(anthropic_sdk::StopReason::EndTurn);
            }
            SdkEvent::Messages(anthropic_sdk::MessageStreamEvent::MessageStop) => {
                terminal = messages_end_turn;
                break;
            }
            _ => {}
        }
    }
    if !terminal || !usage || text.trim() != "SDK_LIVE_OK" {
        return Err(CoreError::other("SDK response marker/terminal mismatch"));
    }
    Ok(
        json!({"protocol":if mode==WireMode::Messages{"messages"}else{"chat_completions"},"productionPath":false,"model":model,"events":events,"firstEventMs":first_ms,"elapsedMs":start.elapsed().as_millis(),"markerMatched":true,"usageReported":usage,"terminal":"completed"}),
    )
}

#[tokio::main]
async fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let base = argument("--base-url=").ok_or("explicit base URL required")?;
    let model = argument("--model=").ok_or("explicit model required")?;
    let protocol = argument("--protocol=").ok_or("explicit protocol required")?;
    let mode = match protocol.as_str() {
        "responses" => WireMode::Responses,
        "chat_completions" => WireMode::ChatCompletions,
        "messages" => WireMode::Messages,
        _ => return Err("unsupported protocol".into()),
    };
    if !std::env::args().any(|arg| arg == "--execute") {
        println!(
            "{}",
            json!({"model":model,"protocol":protocol,"sent":false})
        );
        return Ok(());
    }
    let mut key = String::new();
    io::stdin().read_line(&mut key)?;
    let mut config = ModelConfig::deepseek(key.trim());
    key.clear();
    config.base_url = base;
    config.wire_mode = mode;
    let client = ModelClient::new(Arc::new(MockTransport::default()), config).with_sdk_runtime(
        SdkRuntime::new(reqwest_sdk::Client::builder(), Default::default())?,
    );
    let result = tokio::time::timeout(Duration::from_secs(90), run(&client, mode, &model))
        .await
        .map_err(|_| "SDK live deadline exceeded")?;
    match result {
        Ok(summary) => println!("{summary}"),
        Err(error) => return Err(error.into()),
    }
    Ok(())
}
