//! Bounded synthetic loopback server. Never reads application config or user credentials.
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::FutureExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{JoinHandle, JoinSet};

#[derive(Clone)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub chunks: Vec<(Duration, Vec<u8>)>,
    pub hold_open: bool,
}

impl Reply {
    pub fn sse(data: impl Into<Vec<u8>>) -> Self {
        Self {
            status: 200,
            headers: vec![("content-type".into(), "text/event-stream".into())],
            chunks: vec![(Duration::ZERO, data.into())],
            hold_open: false,
        }
    }

    pub fn json(status: u16, value: serde_json::Value) -> Self {
        Self {
            status,
            headers: vec![("content-type".into(), "application/json".into())],
            chunks: vec![(Duration::ZERO, value.to_string().into_bytes())],
            hold_open: false,
        }
    }
}

pub struct Request {
    pub line: String,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

pub struct Fixture {
    pub url: String,
    requests: Arc<Mutex<Vec<Request>>>,
    closed: Arc<std::sync::atomic::AtomicUsize>,
    failed: Arc<std::sync::atomic::AtomicBool>,
    task: JoinHandle<()>,
}

impl Fixture {
    pub async fn start(reply: Reply) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let captured = requests.clone();
        let closed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let observed_closed = closed.clone();
        let failed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let connection_failed = failed.clone();
        let task = tokio::spawn(async move {
            let mut connections = JoinSet::new();
            loop {
                tokio::select! {
                    accepted = listener.accept() => {
                        let (socket, _) = accepted.unwrap();
                        let captured = captured.clone();
                        let closed = observed_closed.clone();
                        let reply = reply.clone();
                        let failed = connection_failed.clone();
                        connections.spawn(async move {
                            let outcome = tokio::time::timeout(Duration::from_secs(10),
                                std::panic::AssertUnwindSafe(serve(socket, reply, captured, closed)).catch_unwind()).await;
                            if !matches!(outcome, Ok(Ok(()))) {
                                failed.store(true, std::sync::atomic::Ordering::SeqCst);
                            }
                        });
                    }
                    Some(result) = connections.join_next(), if !connections.is_empty() => {
                        result.expect("fixture connection failed");
                    }
                }
            }
        });
        Self {
            url,
            requests,
            closed,
            failed,
            task,
        }
    }

    pub fn requests(&self) -> std::sync::MutexGuard<'_, Vec<Request>> {
        self.requests.lock().unwrap()
    }

    pub async fn wait_closed(&self) {
        tokio::time::timeout(Duration::from_secs(2), async {
            while self.closed.load(std::sync::atomic::Ordering::SeqCst) == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("dropping SDK stream did not close idle upstream connection");
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // Aborting the task also drops its JoinSet and all accepted connections.
        self.task.abort();
        if !std::thread::panicking() {
            assert!(
                !self.failed.load(std::sync::atomic::Ordering::SeqCst),
                "fixture failed: server errors must not count as expected SDK errors"
            );
        }
    }
}

async fn serve(
    mut socket: TcpStream,
    reply: Reply,
    requests: Arc<Mutex<Vec<Request>>>,
    closed: Arc<std::sync::atomic::AtomicUsize>,
) {
    let mut bytes = Vec::new();
    let mut buf = [0; 4096];
    loop {
        let n = socket.read(&mut buf).await.unwrap();
        assert!(n > 0, "incomplete HTTP request");
        bytes.extend_from_slice(&buf[..n]);
        assert!(bytes.len() <= 1024 * 1024, "fixture request too large");
        if let Some(end) = bytes.windows(4).position(|part| part == b"\r\n\r\n") {
            let head = std::str::from_utf8(&bytes[..end]).unwrap();
            let headers: BTreeMap<String, String> = head
                .lines()
                .skip(1)
                .map(|line| {
                    let (key, value) = line.split_once(':').unwrap();
                    (key.to_ascii_lowercase(), value.trim().to_owned())
                })
                .collect();
            assert!(
                !headers.contains_key("transfer-encoding"),
                "fixture expects fixed-length request"
            );
            let len = headers
                .get("content-length")
                .map(|s| s.parse::<usize>().unwrap())
                .unwrap_or(0);
            if bytes.len() >= end + 4 + len {
                requests.lock().unwrap().push(Request {
                    line: head.lines().next().unwrap().to_owned(),
                    headers,
                    body: bytes[end + 4..end + 4 + len].to_vec(),
                });
                break;
            }
        }
    }
    let headers: String = reply
        .headers
        .iter()
        .map(|(k, v)| format!("{k}: {v}\r\n"))
        .collect();
    let head = format!(
        "HTTP/1.1 {} Synthetic\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n{headers}\r\n",
        reply.status
    );
    if socket.write_all(head.as_bytes()).await.is_err() {
        return;
    }
    for (delay, chunk) in reply.chunks {
        tokio::time::sleep(delay).await;
        if chunk.is_empty() {
            continue;
        }
        let frame = format!("{:x}\r\n", chunk.len());
        if socket.write_all(frame.as_bytes()).await.is_err()
            || socket.write_all(&chunk).await.is_err()
            || socket.write_all(b"\r\n").await.is_err()
        {
            return;
        }
    }
    if reply.hold_open {
        // Read instead of writing heartbeats: verifies cancellation even with no new events.
        let _ = socket.read(&mut buf).await;
        closed.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    } else {
        let _ = socket.write_all(b"0\r\n\r\n").await;
    }
}

pub fn sse(event: &str, data: serde_json::Value) -> Vec<u8> {
    format!("event: {event}\ndata: {data}\n\n").into_bytes()
}

pub fn text_delta() -> Vec<u8> {
    sse(
        "response.output_text.delta",
        serde_json::json!({
            "type":"response.output_text.delta", "sequence_number":1,
            "item_id":"p0-item", "output_index":0, "content_index":0, "delta":"中文🙂"
        }),
    )
}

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
