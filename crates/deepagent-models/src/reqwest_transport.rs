//! Real HTTP transport backed by `reqwest` (only compiled with `--features http`).
//!
//! Model requests are owned by the typed SDK runtime. This transport remains
//! for management endpoints such as model discovery and balance lookup.

use async_trait::async_trait;
use futures::StreamExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use deepagent_core::error::{CoreError, Result};

use crate::transport::{EventSink, HttpTransport, TransportAuth, TransportRequest};

/// `reqwest`-backed transport with connection reuse.
#[derive(Debug, Clone)]
pub struct ReqwestTransport {
    client: reqwest::Client,
    timeouts: TransportTimeouts,
    sensitive_headers_guarded: bool,
    sdk_default_policy: bool,
    sdk_runtime: std::sync::OnceLock<std::result::Result<crate::sdk::SdkRuntime, String>>,
}

pub use crate::transport::TransportTimeouts;

pub(crate) use crate::transport::MAX_PROVIDER_ERROR_BODY_BYTES;
const MAX_GET_BODY_BYTES: usize = 16 * 1024 * 1024;
const GET_TOTAL_TIMEOUT_CAP: Duration = Duration::from_secs(30);
impl Default for ReqwestTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl ReqwestTransport {
    /// Build a transport with a fresh client.
    pub fn new() -> Self {
        let mut transport = Self::with_client_builder(reqwest::Client::builder())
            .expect("reqwest client with valid timeout configuration");
        transport.sdk_default_policy = true;
        transport
    }

    /// Preserve proxy/TLS/pool settings while enforcing same-origin redirects.
    /// reqwest 0.12 does not strip x-api-key on cross-origin redirects.
    pub fn with_client_builder(
        builder: reqwest::ClientBuilder,
    ) -> std::result::Result<Self, reqwest::Error> {
        let timeouts = TransportTimeouts::default();
        let client = builder
            .connect_timeout(timeouts.connect)
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() >= 10 {
                    attempt.error("too many provider redirects")
                } else if attempt
                    .previous()
                    .first()
                    .is_some_and(|origin| origin.origin() != attempt.url().origin())
                {
                    attempt.stop()
                } else {
                    attempt.follow()
                }
            }))
            .build()?;
        Ok(Self {
            client,
            timeouts,
            sensitive_headers_guarded: true,
            sdk_default_policy: false,
            sdk_runtime: std::sync::OnceLock::new(),
        })
    }

    /// Build from an existing client (to share pools / config). An explicit
    /// timeout configured on that client remains the caller's additional policy.
    /// Messages requires `with_client_builder`: a built client's redirect
    /// policy cannot be inspected or safely changed before sending x-api-key.
    pub fn with_client(client: reqwest::Client) -> Self {
        Self {
            client,
            timeouts: TransportTimeouts::default(),
            sensitive_headers_guarded: false,
            sdk_default_policy: false,
            sdk_runtime: std::sync::OnceLock::new(),
        }
    }

    pub fn with_timeouts(mut self, timeouts: TransportTimeouts) -> Self {
        self.timeouts = timeouts;
        self.sdk_runtime = std::sync::OnceLock::new();
        self
    }
}

#[async_trait]
impl HttpTransport for ReqwestTransport {
    fn sdk_runtime(&self) -> Result<crate::sdk::SdkRuntime> {
        if !self.sdk_default_policy {
            return Err(CoreError::invalid("legacy reqwest client policy cannot be transferred to the SDK; supply with_sdk_runtime"));
        }
        self.sdk_runtime
            .get_or_init(|| {
                crate::sdk::SdkRuntime::new(reqwest_sdk::Client::builder(), self.timeouts)
                    .map_err(|_| "SDK HTTP client configuration failed".into())
            })
            .as_ref()
            .cloned()
            .map_err(CoreError::invalid)
    }

    async fn get_json(&self, url: &str, api_key: &str) -> Result<String> {
        tokio::time::timeout(
            self.timeouts.total.min(GET_TOTAL_TIMEOUT_CAP),
            self.get_json_inner(url, api_key, TransportAuth::Bearer, None),
        )
        .await
        .map_err(|_| CoreError::other("GET total deadline exceeded"))?
    }

    async fn get_json_cancelled(
        &self,
        url: &str,
        api_key: &str,
        cancel: Arc<AtomicBool>,
    ) -> Result<String> {
        tokio::time::timeout(
            self.timeouts.total.min(GET_TOTAL_TIMEOUT_CAP),
            self.get_json_inner(url, api_key, TransportAuth::Bearer, Some(cancel)),
        )
        .await
        .map_err(|_| CoreError::other("GET total deadline exceeded"))?
    }

    async fn stream(&self, _request: TransportRequest, _sink: &mut dyn EventSink) -> Result<()> {
        Err(CoreError::invalid(
            "legacy model streaming transport is disabled; use the typed SDK runtime",
        ))
    }

    async fn get_json_authenticated(
        &self,
        url: &str,
        api_key: &str,
        auth: TransportAuth,
    ) -> Result<String> {
        tokio::time::timeout(
            self.timeouts.total.min(GET_TOTAL_TIMEOUT_CAP),
            self.get_json_inner(url, api_key, auth, None),
        )
        .await
        .map_err(|_| CoreError::other("GET total deadline exceeded"))?
    }

    async fn stream_cancelled(
        &self,
        _request: TransportRequest,
        _sink: &mut dyn EventSink,
        _cancel: Arc<AtomicBool>,
    ) -> Result<()> {
        Err(CoreError::invalid(
            "legacy model streaming transport is disabled; use the typed SDK runtime",
        ))
    }
}

impl ReqwestTransport {
    fn authenticate(
        &self,
        builder: reqwest::RequestBuilder,
        api_key: &str,
        auth: TransportAuth,
    ) -> Result<reqwest::RequestBuilder> {
        let builder = builder.bearer_auth(api_key);
        if auth == TransportAuth::Bearer {
            return Ok(builder);
        }
        if !self.sensitive_headers_guarded {
            return Err(CoreError::invalid("Messages authentication requires ReqwestTransport::with_client_builder to guard credential redirects"));
        }
        let mut key = reqwest::header::HeaderValue::from_str(api_key)
            .map_err(|_| CoreError::invalid("invalid provider API key header"))?;
        key.set_sensitive(true);
        // Local compatibility policy: both forms target only the configured
        // origin. Native Anthropic/DeepSeek use x-api-key; gateways retain Bearer.
        // Version matches the pinned anthropic-sdk DTOs and Harness adapter.
        Ok(builder
            .header("x-api-key", key)
            .header("anthropic-version", "2023-06-01"))
    }

    async fn get_json_inner(
        &self,
        url: &str,
        api_key: &str,
        auth: TransportAuth,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<String> {
        if is_cancelled(cancel.as_ref()) {
            return Err(CoreError::other("request cancelled"));
        }

        let send = self
            .authenticate(self.client.get(url), api_key, auth)?
            .header("accept", "application/json")
            .send();
        let response = self
            .await_cancelable_timeout(send, cancel.as_ref(), self.timeouts.first_byte, || {
                CoreError::other("GET first-byte timeout")
            })
            .await
            .map_err(|error| CoreError::other(format!("GET {url} failed: {error}")))?
            .map_err(|error| CoreError::other(format!("GET {url} failed: {error}")))?;

        if !response.status().is_success() {
            let status = response.status();
            let (retry_after_ms, request_id) = provider_response_metadata(&response);
            let detail = self
                .read_provider_error_body(response, cancel.as_ref())
                .await?;
            return Err(provider_error_with_metadata(
                status.as_u16(),
                &redact_credential(&detail, api_key),
                retry_after_ms,
                request_id,
            ));
        }

        self.read_get_body(response, cancel.as_ref()).await
    }

    async fn await_cancelable_timeout<F, T>(
        &self,
        future: F,
        cancel: Option<&Arc<AtomicBool>>,
        timeout: Duration,
        on_timeout: impl FnOnce() -> CoreError,
    ) -> Result<T, CoreError>
    where
        F: std::future::Future<Output = T>,
    {
        tokio::time::timeout(timeout, self.await_cancelable(future, cancel))
            .await
            .map_err(|_| on_timeout())?
    }

    async fn await_cancelable<F, T>(
        &self,
        future: F,
        cancel: Option<&Arc<AtomicBool>>,
    ) -> Result<T, CoreError>
    where
        F: std::future::Future<Output = T>,
    {
        match cancel {
            Some(cancel) => {
                let execution = deepagent_tools::ToolExecutionContext::new(cancel.clone());
                tokio::select! {
                    value = future => Ok(value),
                    _ = execution.cancelled() => Err(CoreError::other("request cancelled")),
                }
            }
            None => Ok(future.await),
        }
    }

    async fn read_provider_error_body(
        &self,
        response: reqwest::Response,
        cancel: Option<&Arc<AtomicBool>>,
    ) -> Result<String, CoreError> {
        let status = response.status().as_u16();
        let (retry_after_ms, request_id) = provider_response_metadata(&response);
        let mut body_stream = response.bytes_stream();
        let mut body = Vec::new();

        while let Some(chunk) = self
            .await_cancelable_timeout(body_stream.next(), cancel, self.timeouts.idle, || {
                management_timeout_error(
                    "response_body_idle_timeout",
                    self.timeouts.idle,
                    Some(status),
                    retry_after_ms,
                    request_id.clone(),
                )
            })
            .await?
        {
            let chunk = chunk.map_err(|error| {
                CoreError::other(format!("reading provider error body failed: {error}"))
            })?;
            let remaining = MAX_PROVIDER_ERROR_BODY_BYTES.saturating_sub(body.len());
            if remaining == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..chunk.len().min(remaining)]);
        }

        Ok(String::from_utf8_lossy(&body).into_owned())
    }

    async fn read_get_body(
        &self,
        response: reqwest::Response,
        cancel: Option<&Arc<AtomicBool>>,
    ) -> Result<String, CoreError> {
        let mut body_stream = response.bytes_stream();
        let mut body = Vec::new();

        while let Some(chunk) = self
            .await_cancelable_timeout(body_stream.next(), cancel, self.timeouts.idle, || {
                CoreError::other("GET body idle timeout")
            })
            .await?
        {
            let chunk = chunk
                .map_err(|error| CoreError::other(format!("reading GET body failed: {error}")))?;
            if body.len().saturating_add(chunk.len()) > MAX_GET_BODY_BYTES {
                return Err(CoreError::other(format!(
                    "GET response body exceeds {MAX_GET_BODY_BYTES} bytes"
                )));
            }
            body.extend_from_slice(&chunk);
        }

        String::from_utf8(body)
            .map_err(|error| CoreError::other(format!("GET response body is not UTF-8: {error}")))
    }
}

/// Timeout metadata for finite management responses. Model streaming timeouts
/// are owned by the typed SDK runtime and never enter this transport.
fn management_timeout_error(
    code: &str,
    budget: Duration,
    status: Option<u16>,
    retry_after_ms: Option<u64>,
    request_id: Option<String>,
) -> CoreError {
    let stage = match code {
        "response_body_idle_timeout" => "provider error body idle timeout",
        _ => "management response deadline exceeded",
    };
    CoreError::provider_with_metadata(
        status,
        Some(code.to_string()),
        format!("{stage} (budget {} ms)", budget.as_millis()),
        retry_after_ms,
        request_id,
    )
}

fn redact_credential(detail: &str, api_key: &str) -> String {
    if api_key.is_empty() {
        detail.to_owned()
    } else {
        detail.replace(api_key, "[redacted]")
    }
}

#[cfg(test)]
fn provider_error(status: u16, body: &str) -> CoreError {
    provider_error_with_metadata(status, body, None, None)
}

fn provider_error_with_metadata(
    status: u16,
    body: &str,
    retry_after_ms: Option<u64>,
    request_id: Option<String>,
) -> CoreError {
    let parsed = serde_json::from_str::<serde_json::Value>(body).ok();
    let error = parsed
        .as_ref()
        .and_then(|value| value.get("error"))
        .or(parsed.as_ref());
    crate::provider_error::from_json_error(
        Some(status),
        error,
        None,
        body,
        retry_after_ms,
        request_id,
    )
}

fn provider_response_metadata(response: &reqwest::Response) -> (Option<u64>, Option<String>) {
    let retry_after_ms = response
        .headers()
        .get("retry-after")
        .and_then(|value| value.to_str().ok())
        .and_then(parse_retry_after_ms);
    let request_id = ["request-id", "x-request-id", "x-deepseek-request-id"]
        .iter()
        .find_map(|name| response.headers().get(*name))
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim().chars().take(256).collect::<String>())
        .filter(|value| !value.is_empty());
    (retry_after_ms, request_id)
}

pub(crate) use crate::transport::parse_retry_after_ms;

fn is_cancelled(cancel: Option<&Arc<AtomicBool>>) -> bool {
    cancel
        .map(|flag| flag.load(Ordering::Relaxed))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn legacy_model_stream_entrypoint_is_disabled() {
        let transport = ReqwestTransport::new();
        let request = TransportRequest {
            url: "https://provider.invalid/responses".into(),
            api_key: "synthetic".into(),
            auth: TransportAuth::Bearer,
            body: "{}".into(),
        };
        let mut sink = |_data: &str| Ok(false);
        let error = transport.stream(request, &mut sink).await.unwrap_err();
        assert!(error.to_string().contains("typed SDK runtime"));
    }

    #[tokio::test]
    async fn audit_get_json_is_bounded_while_waiting_for_headers_and_body() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;
        use tokio::sync::oneshot;

        let mut unbounded = Vec::new();
        for mode in ["headers", "success_body", "error_body"] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let (request_received, received) = oneshot::channel();
            let (release, released) = oneshot::channel();
            let mode = mode.to_string();
            let server_mode = mode.clone();
            let server = tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                let mut chunk = [0; 1024];
                loop {
                    let count = socket.read(&mut chunk).await.unwrap();
                    assert!(count > 0);
                    request.extend_from_slice(&chunk[..count]);
                    assert!(request.len() < 16 * 1024);
                    if request.windows(4).any(|part| part == b"\r\n\r\n") {
                        break;
                    }
                }
                request_received.send(()).unwrap();

                let body = if server_mode == "error_body" {
                    r#"{"error":{"message":"audit failure"}}"#
                } else {
                    r#"{"ok":true}"#
                };
                if server_mode == "headers" {
                    released.await.unwrap();
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    socket.write_all(response.as_bytes()).await.unwrap();
                } else {
                    let status = if server_mode == "error_body" {
                        "503 Service Unavailable"
                    } else {
                        "200 OK"
                    };
                    let headers = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    socket.write_all(headers.as_bytes()).await.unwrap();
                    socket.write_all(&body.as_bytes()[..1]).await.unwrap();
                    released.await.unwrap();
                    let _ = socket.write_all(&body.as_bytes()[1..]).await;
                }
            });

            let client = reqwest::Client::builder()
                .no_proxy()
                .connect_timeout(Duration::from_secs(1))
                .build()
                .unwrap();
            let transport =
                ReqwestTransport::with_client(client).with_timeouts(TransportTimeouts {
                    connect: Duration::from_secs(1),
                    first_byte: Duration::from_millis(50),
                    idle: Duration::from_millis(50),
                    total: Duration::from_millis(50),
                });
            let mut operation = tokio::spawn(async move {
                transport
                    .get_json(&format!("http://{address}/models"), "audit-placeholder")
                    .await
            });
            tokio::time::timeout(Duration::from_secs(2), received)
                .await
                .unwrap()
                .unwrap();
            tokio::time::sleep(Duration::from_millis(150)).await;
            let returned_within_budget = operation.is_finished();
            release.send(()).unwrap();
            let result = tokio::time::timeout(Duration::from_secs(2), &mut operation)
                .await
                .unwrap()
                .unwrap();
            server.await.unwrap();

            eprintln!(
                "mode={mode}, returned_within_50ms_budget={returned_within_budget}, result={result:?}"
            );
            if !returned_within_budget {
                unbounded.push(mode);
            }
        }

        assert!(
            unbounded.is_empty(),
            "GET remained pending beyond the configured 50ms budget: {unbounded:?}"
        );
    }

    #[tokio::test]
    async fn get_json_cancelled_interrupts_stalled_body() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;
        use tokio::sync::oneshot;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (body_started, body_ready) = oneshot::channel();
        let (release, released) = oneshot::channel();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut chunk = [0; 1024];
            loop {
                let count = socket.read(&mut chunk).await.unwrap();
                assert!(count > 0);
                request.extend_from_slice(&chunk[..count]);
                if request.windows(4).any(|part| part == b"\r\n\r\n") {
                    break;
                }
            }
            let response = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{";
            socket.write_all(response).await.unwrap();
            body_started.send(()).unwrap();
            released.await.unwrap();
            let _ = socket.write_all(b"}").await;
        });

        let transport =
            ReqwestTransport::with_client(reqwest::Client::builder().no_proxy().build().unwrap())
                .with_timeouts(TransportTimeouts {
                    connect: Duration::from_secs(1),
                    first_byte: Duration::from_secs(1),
                    idle: Duration::from_secs(2),
                    total: Duration::from_secs(4),
                });
        let cancel = Arc::new(AtomicBool::new(false));
        let request_cancel = cancel.clone();
        let mut operation = tokio::spawn(async move {
            transport
                .get_json_cancelled(
                    &format!("http://{address}/models"),
                    "audit-placeholder",
                    request_cancel,
                )
                .await
        });
        tokio::time::timeout(Duration::from_secs(2), body_ready)
            .await
            .unwrap()
            .unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        cancel.store(true, Ordering::Release);

        let result = tokio::time::timeout(Duration::from_millis(500), &mut operation)
            .await
            .expect("cancel-aware GET did not finish within 500ms")
            .unwrap();
        let error = result.expect_err("cancelled GET unexpectedly succeeded");
        assert!(
            error.to_string().contains("request cancelled"),
            "unexpected cancellation error: {error:?}"
        );
        release.send(()).unwrap();
        server.await.unwrap();
    }

    #[tokio::test]
    async fn cross_origin_redirect_does_not_forward_bearer_authorization() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;
        use tokio::sync::oneshot;

        let redirect_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let redirect_address = redirect_listener.local_addr().unwrap();
        let target_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target_address = target_listener.local_addr().unwrap();
        let (first_hop_sent, first_hop_received) = oneshot::channel();
        let (second_hop_sent, second_hop_received) = oneshot::channel();

        let redirect_server = tokio::spawn(async move {
            let (mut socket, _) = redirect_listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut chunk = [0; 1024];
            loop {
                let count = socket.read(&mut chunk).await.unwrap();
                assert!(count > 0);
                request.extend_from_slice(&chunk[..count]);
                if request.windows(4).any(|part| part == b"\r\n\r\n") {
                    break;
                }
            }
            first_hop_sent.send(request).unwrap();
            let response = format!(
                "HTTP/1.1 302 Found\r\nLocation: http://{target_address}/capture\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            socket.write_all(response.as_bytes()).await.unwrap();
        });

        let target_server = tokio::spawn(async move {
            let (mut socket, _) = target_listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut chunk = [0; 1024];
            loop {
                let count = socket.read(&mut chunk).await.unwrap();
                assert!(count > 0);
                request.extend_from_slice(&chunk[..count]);
                if request.windows(4).any(|part| part == b"\r\n\r\n") {
                    break;
                }
            }
            second_hop_sent.send(request).unwrap();
            socket
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}",
                )
                .await
                .unwrap();
        });

        let client = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(1))
            .build()
            .unwrap();
        let transport = ReqwestTransport::with_client(client);
        let body = transport
            .get_json(
                &format!("http://{redirect_address}/models"),
                "audit-secret-placeholder",
            )
            .await
            .unwrap();
        let first_hop = String::from_utf8(first_hop_received.await.unwrap())
            .unwrap()
            .to_ascii_lowercase();
        let second_hop = String::from_utf8(second_hop_received.await.unwrap())
            .unwrap()
            .to_ascii_lowercase();
        redirect_server.await.unwrap();
        target_server.await.unwrap();

        assert_eq!(body, r#"{"ok":true}"#);
        assert!(first_hop.contains("authorization: bearer audit-secret-placeholder"));
        assert!(!second_hop.contains("authorization:"));
    }

    #[tokio::test]
    async fn audit_get_error_body_does_not_echo_bearer_credential() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut chunk = [0; 1024];
            loop {
                let count = socket.read(&mut chunk).await.unwrap();
                assert!(count > 0);
                request.extend_from_slice(&chunk[..count]);
                if request.windows(4).any(|part| part == b"\r\n\r\n") {
                    break;
                }
            }
            let headers = String::from_utf8(request).unwrap().to_ascii_lowercase();
            let authorization = headers
                .lines()
                .find_map(|line| line.strip_prefix("authorization: "))
                .unwrap();
            let body =
                format!(r#"{{"error":{{"message":"credential rejected: {authorization}"}}}}"#);
            let response = format!(
                "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(response.as_bytes()).await.unwrap();
        });

        let client = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(1))
            .build()
            .unwrap();
        let transport = ReqwestTransport::with_client(client);
        let error = transport
            .get_json(
                &format!("http://{address}/models"),
                "sk-audit-secret-placeholder",
            )
            .await
            .unwrap_err()
            .to_string();
        server.await.unwrap();

        assert!(
            !error.contains("sk-audit-secret-placeholder"),
            "GET error propagated the reflected bearer credential: {error}"
        );
    }

    #[tokio::test]
    async fn get_json_retains_provider_retry_metadata() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut chunk = [0; 1024];
            loop {
                let count = socket.read(&mut chunk).await.unwrap();
                assert!(count > 0);
                request.extend_from_slice(&chunk[..count]);
                if request.windows(4).any(|part| part == b"\r\n\r\n") {
                    break;
                }
            }
            let body = r#"{"error":{"code":"rate_limit_exceeded","message":"slow down"}}"#;
            let response = format!(
                "HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json\r\nRetry-After: 3\r\nX-Request-Id: audit-request-id\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(response.as_bytes()).await.unwrap();
        });

        let transport =
            ReqwestTransport::with_client(reqwest::Client::builder().no_proxy().build().unwrap());
        let error = transport
            .get_json(&format!("http://{address}/models"), "audit-placeholder")
            .await
            .unwrap_err();
        server.await.unwrap();

        assert!(matches!(
            error,
            CoreError::Provider {
                status: Some(429),
                retry_after_ms: Some(3_000),
                ref request_id,
                ..
            } if request_id.as_deref() == Some("audit-request-id")
        ));
    }

    #[test]
    fn parses_openai_compatible_provider_error() {
        let error = provider_error(
            413,
            r#"{"error":{"message":"maximum context window exceeded","type":"invalid_request_error","code":"context_length_exceeded"}}"#,
        );
        assert!(matches!(
            error,
            CoreError::Provider {
                status: Some(413),
                ref code,
                ref message,
                ..
            } if code.as_deref() == Some("context_length_exceeded")
                && message == "maximum context window exceeded"
        ));
    }

    #[test]
    fn provider_error_redacts_api_key_shaped_tokens() {
        let error = provider_error(401, "bad key sk-secret-value");
        assert!(!error.to_string().contains("secret-value"));
    }

    #[test]
    fn parses_bounded_retry_after_seconds_and_http_date() {
        assert_eq!(parse_retry_after_ms("3"), Some(3_000));
        assert_eq!(parse_retry_after_ms("0"), None);
        assert_eq!(parse_retry_after_ms("invalid"), None);

        let formats = [
            time::macros::format_description!(
                "[weekday repr:short], [day] [month repr:short] [year padding:none] [hour]:[minute]:[second] GMT"
            ),
            time::macros::format_description!(
                "[weekday repr:long], [day]-[month repr:short]-[year repr:last_two] [hour]:[minute]:[second] GMT"
            ),
            time::macros::format_description!(
                "[weekday repr:short] [month repr:short] [day padding:space] [hour]:[minute]:[second] [year padding:none]"
            ),
        ];
        let future = time::OffsetDateTime::now_utc() + time::Duration::seconds(60);
        for format in formats {
            let header = future.format(format).unwrap();
            let parsed = parse_retry_after_ms(&header).expect("future HTTP date should parse");
            assert!(parsed > 0 && parsed <= 60_000, "header={header}");
        }
    }

    #[test]
    fn audit_long_unicode_provider_error_remains_structured() {
        let message = "错".repeat(800);
        let json = serde_json::json!({
            "error": { "message": message, "code": "rate_limit_exceeded" }
        })
        .to_string();
        let mut panicked = Vec::new();
        for (format, body) in [("json", json), ("plain", message)] {
            let result = std::panic::catch_unwind(|| provider_error(429, &body));
            eprintln!("format={format}, parser_panicked={}", result.is_err());
            match result {
                Ok(error) => {
                    assert!(matches!(
                        error,
                        CoreError::Provider {
                            status: Some(429),
                            ..
                        }
                    ));
                }
                Err(_) => panicked.push(format),
            }
        }
        assert!(
            panicked.is_empty(),
            "provider error parsing must return a structured failure, panicked formats={panicked:?}"
        );
    }
}
