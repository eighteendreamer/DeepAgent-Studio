mod http_fixture;

pub use http_fixture::*;

pub fn http_client() -> reqwest::Client {
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
}

pub fn openai(base: &str) -> async_openai::Client<async_openai::config::OpenAIConfig> {
    let http = http_client();
    let config = async_openai::config::OpenAIConfig::new()
        .with_api_key("p0-synthetic-key")
        .with_org_id("")
        .with_project_id("")
        .with_api_base(base);
    async_openai::Client::with_config(config)
        .with_http_service(async_openai::middleware::ReqwestService::new(http))
}

pub fn response_request() -> async_openai::types::responses::CreateResponse {
    async_openai::types::responses::CreateResponse {
        // Production enables byot, so create_stream leaves this to the caller.
        stream: Some(true),
        model: Some("p0-synthetic-model".into()),
        input: async_openai::types::responses::InputParam::Text("synthetic".into()),
        ..Default::default()
    }
}

pub fn chat_request() -> async_openai::types::chat::CreateChatCompletionRequest {
    async_openai::types::chat::CreateChatCompletionRequest {
        model: "p0-synthetic-model".into(),
        messages: vec![
            async_openai::types::chat::ChatCompletionRequestUserMessage::from("synthetic").into(),
        ],
        ..Default::default()
    }
}

pub fn anthropic(base: &str, retries: Option<u32>) -> anthropic_sdk::Anthropic {
    anthropic_sdk::Anthropic::new(anthropic_sdk::ClientOptions {
        api_key: anthropic_sdk::Nullable::Set("p0-synthetic-key".into()),
        auth_token: anthropic_sdk::Nullable::Null,
        base_url: Some(base.into()),
        max_retries: retries,
        http_client: Some(http_client()),
        log_level: Some(anthropic_sdk::LogLevel::Off),
        ..Default::default()
    })
    .unwrap()
}

pub fn message_request() -> anthropic_sdk::MessageCreateParams {
    anthropic_sdk::MessageCreateParams {
        model: "p0-synthetic-model".into(),
        max_tokens: 32,
        messages: vec![anthropic_sdk::MessageParam {
            role: "user".into(),
            content: anthropic_sdk::MessageContent::Text("synthetic".into()),
        }],
        ..Default::default()
    }
}
