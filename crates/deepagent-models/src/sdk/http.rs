use std::sync::{Arc, Mutex};
use std::time::Instant;

use anthropic_sdk::HttpMiddleware;
use async_openai::traits::RequestOptionsBuilder;
use deepagent_core::error::{CoreError, Result};
use futures::{future::BoxFuture, StreamExt, TryStreamExt};
use reqwest_sdk::{header::HeaderMap, Response};

use super::{errors, EventStream, SdkEvent, SdkRequest};
use crate::{ModelConfig, TransportTimeouts};

#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;

use crate::transport::MAX_PROVIDER_ERROR_BODY_BYTES as ERROR_LIMIT;
const STREAM_LIMIT: usize = 64 * 1024 * 1024;

pub(super) struct Attempt {
    pub started_at: Instant,
    pub status: Option<u16>,
    pub request_id: Option<String>,
    pub retry_after_ms: Option<u64>,
    pub too_large: bool,
    pub request_too_large: bool,
    pub timed_out: bool,
    pub first_byte_timed_out: bool,
    pub stream_idle_timed_out: bool,
    pub total_timed_out: bool,
    pub transport_failed: bool,
    pub request_bytes: usize,
    pub protocol: Option<crate::WireMode>,
    pub wire: Option<super::WireRequest>,
    pub response_bytes: usize,
    pub first_byte_ms: Option<u64>,
    pub stream_gap_max_ms: Option<u64>,
    pub last_chunk_at: Option<Instant>,
    pub secret: String,
}

pub(super) type Context = Arc<Mutex<Attempt>>;

impl Default for Attempt {
    fn default() -> Self {
        Self {
            started_at: Instant::now(),
            status: None,
            request_id: None,
            retry_after_ms: None,
            too_large: false,
            request_too_large: false,
            timed_out: false,
            first_byte_timed_out: false,
            stream_idle_timed_out: false,
            total_timed_out: false,
            transport_failed: false,
            request_bytes: 0,
            protocol: None,
            wire: None,
            response_bytes: 0,
            first_byte_ms: None,
            stream_gap_max_ms: None,
            last_chunk_at: None,
            secret: String::new(),
        }
    }
}

impl Attempt {
    pub(super) fn receipt(&self) -> super::SdkAttemptReceipt {
        super::SdkAttemptReceipt {
            wire: self.wire.clone(),
            protocol: self.protocol,
            http_status: self.status,
            retry_after_ms: self.retry_after_ms,
            request_bytes: self.request_bytes,
            response_bytes: self.response_bytes,
            first_byte_ms: self.first_byte_ms,
            stream_gap_max_ms: self.stream_gap_max_ms,
            error_kind: if self.first_byte_timed_out {
                Some("first_byte_timeout".into())
            } else if self.stream_idle_timed_out {
                Some("stream_idle_timeout".into())
            } else if self.total_timed_out {
                Some("total_timeout".into())
            } else if self.transport_failed {
                Some("transport_error".into())
            } else if self.status.is_some_and(|status| status >= 400) {
                Some("provider_error".into())
            } else {
                None
            },
        }
    }
}

/// Shared SDK connection pool and existing runtime budgets; SDKs own encoding and SSE.
#[derive(Clone)]
pub struct SdkRuntime {
    pub(super) client: reqwest_sdk::Client,
    pub(super) timeouts: TransportTimeouts,
    pub(super) stream_limit: usize,
    pub(super) executor: Option<Arc<dyn async_openai::middleware::HttpExecutor>>,
}

impl std::fmt::Debug for SdkRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SdkRuntime")
            .field("timeouts", &self.timeouts)
            .finish_non_exhaustive()
    }
}

impl SdkRuntime {
    /// Replace only the SDK's HTTP executor (for host middleware or offline fixtures).
    /// Encoding, decoding, budgets and cancellation retain their existing owners.
    pub fn with_openai_executor(
        mut self,
        executor: Arc<dyn async_openai::middleware::HttpExecutor>,
    ) -> Self {
        self.executor = Some(executor);
        self
    }
    pub fn new(builder: reqwest_sdk::ClientBuilder, timeouts: TransportTimeouts) -> Result<Self> {
        let client = builder
            .connect_timeout(timeouts.connect)
            .redirect(reqwest_sdk::redirect::Policy::none())
            .retry(reqwest_sdk::retry::never())
            .build()
            .map_err(|_| CoreError::invalid("SDK HTTP client configuration failed"))?;
        Ok(Self {
            client,
            timeouts,
            stream_limit: STREAM_LIMIT,
            executor: None,
        })
    }

    /// In-memory HTTP fixture consumed by the real SDK SSE decoder. Never falls back to
    /// HttpTransport::stream and never performs network I/O or repairs wire schemas.
    pub(crate) fn fixture(events: Vec<String>, catalog: Option<String>) -> Result<Self> {
        struct Fixture(Vec<String>, Option<String>);
        impl async_openai::middleware::HttpExecutor for Fixture {
            fn execute(
                &self,
                request: async_openai::middleware::HttpRequestFactory,
            ) -> futures::future::BoxFuture<
                'static,
                std::result::Result<reqwest_sdk::Response, async_openai::error::OpenAIError>,
            > {
                let body = self
                    .0
                    .iter()
                    .map(|data| format!("data: {data}\n\n"))
                    .collect::<String>();
                let catalog = self.1.clone();
                Box::pin(async move {
                    let request = request.build().await?;
                    let (body, content_type) = if request.method() == reqwest_sdk::Method::GET {
                        (
                            catalog.ok_or_else(|| {
                                async_openai::error::OpenAIError::InvalidArgument(
                                    "mock has no catalog response".into(),
                                )
                            })?,
                            "application/json",
                        )
                    } else {
                        (body, "text/event-stream")
                    };
                    Ok(http::Response::builder()
                        .status(200)
                        .header("content-type", content_type)
                        .body(body)
                        .expect("valid fixture response")
                        .into())
                })
            }
        }
        let mut runtime = Self::new(
            reqwest_sdk::Client::builder().no_proxy(),
            Default::default(),
        )?;
        runtime.executor = Some(Arc::new(Fixture(events, catalog)));
        Ok(runtime)
    }

    pub(super) async fn start(
        &self,
        config: &ModelConfig,
        request: SdkRequest,
        context: Context,
    ) -> Result<EventStream> {
        validate_endpoint(&config.base_url)?;
        if config.api_key.trim().is_empty()
            || reqwest_sdk::header::HeaderValue::from_str(&format!("Bearer {}", config.api_key))
                .is_err()
        {
            return Err(CoreError::invalid("invalid SDK credential header"));
        }
        match request {
            SdkRequest::Responses(request) => {
                let client = self.openai(config, context.clone());
                let session_id = request.prompt_cache_key.clone();
                let responses = client.responses();
                let responses = match session_id {
                    Some(session_id) => responses
                        .header("session-id", session_id)
                        .map_err(|e| errors::openai(e, &context))?,
                    None => responses,
                };
                let stream = responses
                    .create_stream(request)
                    .await
                    .map_err(|e| errors::openai(e, &context))?;
                Ok(Box::pin(stream.map(move |event| {
                    event
                        .map(|event| SdkEvent::Responses(Box::new(event)))
                        .map_err(|e| errors::openai(e, &context))
                })))
            }
            SdkRequest::Chat(request) => {
                let client = self.openai(config, context.clone());
                let stream = client
                    .chat()
                    .create_stream(request)
                    .await
                    .map_err(|e| errors::openai(e, &context))?;
                Ok(Box::pin(stream.map(move |event| {
                    event
                        .map(SdkEvent::Chat)
                        .map_err(|e| errors::openai(e, &context))
                })))
            }
            SdkRequest::MessagesWithReferences(request) => {
                let client = self.anthropic(config, context.clone())?;
                let stream = client
                    .beta()
                    .messages()
                    .create_stream(&request)
                    .await
                    .map_err(|e| errors::anthropic(e, &context))?;
                Ok(Box::pin(stream.map(move |event| {
                    let event = event.map_err(|e| errors::anthropic(e, &context))?;
                    // Only the request uses beta tool references. Keep the
                    // existing accumulator and reject unknown server actions.
                    let event = serde_json::to_value(event)
                        .and_then(serde_json::from_value)
                        .map_err(|_| {
                            CoreError::invalid("unsupported Messages reference stream event")
                        })?;
                    Ok(SdkEvent::Messages(event))
                })))
            }
            SdkRequest::Messages(request) => {
                if self.executor.is_some() {
                    return Err(CoreError::invalid("OpenAI HTTP executor cannot send Messages; inject a Messages SDK HTTP runtime"));
                }
                let client = self.anthropic(config, context.clone())?;
                let stream = client
                    .messages()
                    .create_stream(&request)
                    .await
                    .map_err(|e| errors::anthropic(e, &context))?;
                Ok(Box::pin(stream.map(move |event| {
                    event
                        .map(SdkEvent::Messages)
                        .map_err(|e| errors::anthropic(e, &context))
                })))
            }
        }
    }

    pub(super) fn openai(
        &self,
        config: &ModelConfig,
        context: Context,
    ) -> async_openai::Client<async_openai::config::OpenAIConfig> {
        let sdk_config = async_openai::config::OpenAIConfig::new()
            .with_api_key(&config.api_key)
            .with_api_base(config.base_url.trim_end_matches('/'))
            .with_org_id("")
            .with_project_id("");
        let http = self.client.clone();
        let stream_limit = self.stream_limit;
        let idle = self.timeouts.idle;
        let executor = self.executor.clone();
        let service = tower::service_fn(
            move |factory: async_openai::middleware::HttpRequestFactory| {
                let http = http.clone();
                let context = context.clone();
                let executor = executor.clone();
                async move {
                    let mut request = factory.build().await?;
                    protect_auth_headers(&mut request);
                    context.lock().unwrap().request_bytes =
                        request_size(&request).unwrap_or_default();
                    if !request_within_budget(
                        &request,
                        crate::client::request_body::MAX_REQUEST_BYTES,
                    ) {
                        context.lock().unwrap().request_too_large = true;
                        return Err(async_openai::error::OpenAIError::InvalidArgument(
                            "request byte budget exceeded".into(),
                        ));
                    }
                    capture_wire(&context, &request);
                    let response = match executor {
                        Some(executor) => {
                            let protected = Arc::new(Mutex::new(Some(request)));
                            let factory = async_openai::middleware::HttpRequestFactory::new(
                                move || {
                                    let request = protected.lock().unwrap().take();
                                    async move {
                                        request.ok_or_else(||async_openai::error::OpenAIError::InvalidArgument("SDK HTTP request already consumed; retries belong to the caller".into()))
                                    }
                                },
                            );
                            executor.execute(factory).await?
                        }
                        None => http.execute(request).await?,
                    };
                    Ok::<_, async_openai::error::OpenAIError>(guard(
                        response,
                        context,
                        stream_limit,
                        idle,
                    ))
                }
            },
        );
        async_openai::Client::with_config(sdk_config).with_http_service(service)
    }
}

pub(super) fn validate_endpoint(value: &str) -> Result<()> {
    let url = url::Url::parse(value).map_err(|_| CoreError::invalid("invalid SDK API base URL"))?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(CoreError::invalid(
            "SDK API base must be HTTP(S), without credentials/query/fragment",
        ));
    }
    Ok(())
}

pub(super) struct Guard {
    pub(super) context: Context,
    pub(super) stream_limit: usize,
    pub(super) idle: std::time::Duration,
}

impl HttpMiddleware for Guard {
    fn before_request<'a>(
        &'a self,
        request: &'a mut reqwest_sdk::Request,
    ) -> BoxFuture<'a, std::result::Result<(), anthropic_sdk::ApiError>> {
        // SDK 0.74 sets a total request deadline even with an injected client.
        // Header budget is owned by stream_sdk; byte idle is applied after headers.
        *request.timeout_mut() = None;
        protect_auth_headers(request);
        self.context.lock().unwrap().request_bytes = request_size(request).unwrap_or_default();
        if !request_within_budget(request, crate::client::request_body::MAX_REQUEST_BYTES) {
            self.context.lock().unwrap().request_too_large = true;
            return Box::pin(async {
                Err(anthropic_sdk::ApiError::Sdk(
                    "request byte budget exceeded".into(),
                ))
            });
        }
        capture_wire(&self.context, request);
        Box::pin(async { Ok(()) })
    }

    fn map_response<'a>(
        &'a self,
        response: Response,
    ) -> BoxFuture<'a, std::result::Result<Response, anthropic_sdk::ApiError>> {
        Box::pin(async move {
            Ok(guard(
                response,
                self.context.clone(),
                self.stream_limit,
                self.idle,
            ))
        })
    }
}

fn capture_wire(context: &Context, request: &reqwest_sdk::Request) {
    if context.lock().unwrap().protocol.is_some() {
        let wire = super::WireRequest::inspect(request);
        context.lock().unwrap().wire = wire;
    }
}

fn request_within_budget(request: &reqwest_sdk::Request, limit: usize) -> bool {
    if request.body().is_none() {
        return matches!(
            *request.method(),
            reqwest_sdk::Method::GET | reqwest_sdk::Method::DELETE
        );
    }
    // SDK multipart bodies are streams with an SDK-computed length. JSON bodies
    // remain checked against their actual bytes, never a declared header.
    if request
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("multipart/form-data;"))
    {
        return request
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
            .is_some_and(|v| v <= limit as u64);
    }
    request
        .body()
        .and_then(reqwest_sdk::Body::as_bytes)
        .is_some_and(|bytes| bytes.len() <= limit)
}

fn request_size(request: &reqwest_sdk::Request) -> Option<usize> {
    if request.body().is_none() {
        return Some(0);
    }
    request
        .body()
        .and_then(reqwest_sdk::Body::as_bytes)
        .map(<[u8]>::len)
        .or_else(|| {
            request
                .headers()
                .get("content-length")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse::<usize>().ok())
        })
}

fn protect_auth_headers(request: &mut reqwest_sdk::Request) {
    for name in ["authorization", "x-api-key"] {
        if let Some(value) = request.headers_mut().get_mut(name) {
            value.set_sensitive(true);
        }
    }
}

fn guard(
    response: Response,
    context: Context,
    stream_limit: usize,
    idle: std::time::Duration,
) -> Response {
    let status = response.status();
    {
        let mut metadata = context.lock().unwrap();
        metadata.status = Some(status.as_u16());
        metadata.request_id = safe_request_id(response.headers(), &metadata.secret);
        metadata.retry_after_ms = retry_after(response.headers());
        tracing::debug!(
            status = metadata.status,
            request_id = metadata.request_id.as_deref(),
            "received SDK response headers"
        );
    }
    let limit = if status.is_success() {
        stream_limit
    } else {
        ERROR_LIMIT
    };
    let response: http::Response<reqwest_sdk::Body> = response.into();
    let (parts, body) = response.into_parts();
    let stream = futures::stream::try_unfold(
        (
            Response::from(http::Response::new(body)).bytes_stream(),
            0usize,
            None::<Instant>,
        ),
        move |(mut stream, used, last_chunk_at)| {
            let context = context.clone();
            async move {
                let next = match tokio::time::timeout(idle, stream.try_next()).await {
                    Ok(result) => result,
                    Err(_) => {
                        let mut metadata = context.lock().unwrap();
                        metadata.timed_out = true;
                        metadata.stream_idle_timed_out = true;
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::TimedOut,
                            "SDK stream idle timeout",
                        ));
                    }
                };
                match next {
                    Ok(Some(bytes)) => {
                        let next = used.saturating_add(bytes.len());
                        context.lock().unwrap().response_bytes = next;
                        if next > limit {
                            context.lock().unwrap().too_large = true;
                            return Err(std::io::Error::other("SDK response byte budget exceeded"));
                        }
                        let now = Instant::now();
                        let mut metadata = context.lock().unwrap();
                        if metadata.first_byte_ms.is_none() {
                            metadata.first_byte_ms =
                                Some(metadata.started_at.elapsed().as_millis() as u64);
                        }
                        if let Some(previous) = last_chunk_at {
                            let gap = now.duration_since(previous).as_millis() as u64;
                            metadata.stream_gap_max_ms =
                                Some(metadata.stream_gap_max_ms.unwrap_or_default().max(gap));
                        }
                        metadata.last_chunk_at = Some(now);
                        drop(metadata);
                        Ok(Some((bytes, (stream, next, Some(now)))))
                    }
                    Ok(None) => Ok(None),
                    Err(e) => {
                        let mut metadata = context.lock().unwrap();
                        metadata.timed_out = e.is_timeout();
                        metadata.transport_failed = !metadata.timed_out;
                        Err(std::io::Error::other(e))
                    }
                }
            }
        },
    );
    Response::from(http::Response::from_parts(
        parts,
        reqwest_sdk::Body::wrap_stream(stream),
    ))
}

fn safe_request_id(headers: &HeaderMap, secret: &str) -> Option<String> {
    ["request-id", "x-request-id", "x-deepseek-request-id"]
        .iter()
        .filter_map(|name| headers.get(*name))
        .filter_map(|value| value.to_str().ok())
        .find(|value| {
            !value.is_empty()
                && value.len() <= 256
                && (secret.is_empty() || !value.contains(secret))
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
        })
        .map(str::to_owned)
}

fn retry_after(headers: &HeaderMap) -> Option<u64> {
    if let Some(ms) = headers
        .get("retry-after-ms")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
    {
        return (ms > 0).then_some(ms);
    }
    let value = headers.get("retry-after")?.to_str().ok()?;
    crate::transport::parse_retry_after_ms(value)
}
