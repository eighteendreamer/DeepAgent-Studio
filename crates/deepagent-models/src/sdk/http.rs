use std::sync::{Arc, Mutex};

use anthropic_sdk::HttpMiddleware;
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

#[derive(Default)]
pub(super) struct Attempt {
    pub status: Option<u16>,
    pub request_id: Option<String>,
    pub retry_after_ms: Option<u64>,
    pub too_large: bool,
    pub request_too_large: bool,
    pub timed_out: bool,
    pub transport_failed: bool,
    pub secret: String,
}

pub(super) type Context = Arc<Mutex<Attempt>>;

/// Shared SDK connection pool and existing runtime budgets; SDKs own encoding and SSE.
#[derive(Clone)]
pub struct SdkRuntime {
    client: reqwest_sdk::Client,
    pub(super) timeouts: TransportTimeouts,
    stream_limit: usize,
    executor: Option<Arc<dyn async_openai::middleware::HttpExecutor>>,
}

impl std::fmt::Debug for SdkRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SdkRuntime")
            .field("timeouts", &self.timeouts)
            .finish_non_exhaustive()
    }
}

impl SdkRuntime {
    /// System proxy and TLS defaults, using the same guarded SDK connection pool.
    pub fn system(timeouts: TransportTimeouts) -> Result<Self> {
        Self::new(reqwest_sdk::Client::builder(), timeouts)
    }

    /// SDK-native non-streaming Chat. The caller owns retries and dropping this
    /// future cancels the request; the finite deadline includes body decoding.
    pub async fn complete_chat(
        &self,
        config: &ModelConfig,
        request: async_openai::types::chat::CreateChatCompletionRequest,
        timeout: std::time::Duration,
    ) -> Result<async_openai::types::chat::CreateChatCompletionResponse> {
        validate_config(config)?;
        let context = Arc::new(Mutex::new(Attempt {
            secret: config.api_key.clone(),
            ..Default::default()
        }));
        let client = self.openai(config, context.clone());
        tokio::time::timeout(
            timeout.min(self.timeouts.total),
            client.chat().create(request),
        )
        .await
        .map_err(|_| errors::local(&context, "sdk_timeout", "SDK completion deadline exceeded"))?
        .map_err(|error| errors::openai(error, &context))
    }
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
        let _ = rustls::crypto::ring::default_provider().install_default();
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
    pub(crate) fn fixture(events: Vec<String>) -> Result<Self> {
        struct Fixture(Vec<String>);
        impl async_openai::middleware::HttpExecutor for Fixture {
            fn execute(
                &self,
                _: async_openai::middleware::HttpRequestFactory,
            ) -> futures::future::BoxFuture<
                'static,
                std::result::Result<reqwest_sdk::Response, async_openai::error::OpenAIError>,
            > {
                let body = self
                    .0
                    .iter()
                    .map(|data| format!("data: {data}\n\n"))
                    .collect::<String>();
                Box::pin(async move {
                    Ok(http::Response::builder()
                        .status(200)
                        .header("content-type", "text/event-stream")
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
        runtime.executor = Some(Arc::new(Fixture(events)));
        Ok(runtime)
    }

    pub(super) async fn start(
        &self,
        config: &ModelConfig,
        request: SdkRequest,
        context: Context,
    ) -> Result<EventStream> {
        validate_config(config)?;
        match request {
            SdkRequest::Responses(request) => {
                let client = self.openai(config, context.clone());
                let stream = client
                    .responses()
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
            SdkRequest::Messages(request) => {
                let client = anthropic_sdk::Anthropic::new(anthropic_sdk::ClientOptions {
                    api_key: anthropic_sdk::Nullable::Set(config.api_key.clone()),
                    auth_token: anthropic_sdk::Nullable::Null,
                    base_url: Some(config.base_url.trim_end_matches('/').into()),
                    timeout: Some(self.timeouts.total.as_millis().min(u64::MAX as u128) as u64),
                    max_retries: Some(0),
                    http_client: Some(self.client.clone()),
                    middlewares: vec![Arc::new(Guard {
                        context: context.clone(),
                        stream_limit: self.stream_limit,
                        idle: self.timeouts.idle,
                    })],
                    log_level: Some(anthropic_sdk::LogLevel::Off),
                    ..Default::default()
                })
                .map_err(|e| errors::anthropic(e, &context))?;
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

    fn openai(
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
                    if !request_within_budget(
                        &request,
                        crate::client::request_body::MAX_REQUEST_BYTES,
                    ) {
                        context.lock().unwrap().request_too_large = true;
                        return Err(async_openai::error::OpenAIError::InvalidArgument(
                            "request byte budget exceeded".into(),
                        ));
                    }
                    let response = match executor {
                        Some(executor) => {
                            let protected = Arc::new(request);
                            let factory = async_openai::middleware::HttpRequestFactory::new(
                                move || {
                                    let request = protected.try_clone();
                                    async move {
                                        request.ok_or_else(||async_openai::error::OpenAIError::InvalidArgument("SDK inference middleware requires a replayable JSON body".into()))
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

fn validate_config(config: &ModelConfig) -> Result<()> {
    validate_endpoint(&config.base_url)?;
    if config.api_key.trim().is_empty()
        || reqwest_sdk::header::HeaderValue::from_str(&format!("Bearer {}", config.api_key))
            .is_err()
    {
        return Err(CoreError::invalid("invalid SDK credential header"));
    }
    Ok(())
}

fn validate_endpoint(value: &str) -> Result<()> {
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

struct Guard {
    context: Context,
    stream_limit: usize,
    idle: std::time::Duration,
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
        if !request_within_budget(request, crate::client::request_body::MAX_REQUEST_BYTES) {
            self.context.lock().unwrap().request_too_large = true;
            return Box::pin(async {
                Err(anthropic_sdk::ApiError::Sdk(
                    "request byte budget exceeded".into(),
                ))
            });
        }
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

fn request_within_budget(request: &reqwest_sdk::Request, limit: usize) -> bool {
    request
        .body()
        .and_then(reqwest_sdk::Body::as_bytes)
        .is_some_and(|bytes| bytes.len() <= limit)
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
    let declared_overflow = response
        .content_length()
        .is_some_and(|length| length > limit as u64);
    let response: http::Response<reqwest_sdk::Body> = response.into();
    let (parts, body) = response.into_parts();
    if declared_overflow {
        context.lock().unwrap().too_large = true;
        drop(body);
        let failure = futures::stream::once(async {
            Err::<Vec<u8>, _>(std::io::Error::other("SDK response byte budget exceeded"))
        });
        return Response::from(http::Response::from_parts(
            parts,
            reqwest_sdk::Body::wrap_stream(failure),
        ));
    }
    let stream = futures::stream::try_unfold(
        (
            Response::from(http::Response::new(body)).bytes_stream(),
            0usize,
        ),
        move |(mut stream, used)| {
            let context = context.clone();
            async move {
                let next = match tokio::time::timeout(idle, stream.try_next()).await {
                    Ok(result) => result,
                    Err(_) => {
                        context.lock().unwrap().timed_out = true;
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::TimedOut,
                            "SDK stream idle timeout",
                        ));
                    }
                };
                match next {
                    Ok(Some(bytes)) => {
                        let next = used.saturating_add(bytes.len());
                        if next > limit {
                            context.lock().unwrap().too_large = true;
                            return Err(std::io::Error::other("SDK response byte budget exceeded"));
                        }
                        Ok(Some((bytes, (stream, next))))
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
