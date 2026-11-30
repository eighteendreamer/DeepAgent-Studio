//! Custom HTTP IO seam: rmcp owns sessions/SSE lifecycle; the host bounds bytes
//! before parsing and retains extension evidence before SDK typed decoding.
use super::*;
use futures::{stream::BoxStream, StreamExt};
use reqwest::header::{HeaderName, HeaderValue};
use rmcp::{
    model::{
        ClientJsonRpcMessage, CustomResult, GetExtensions, InitializeResult, RequestId,
        ServerJsonRpcMessage, ServerResult,
    },
    transport::streamable_http_client::{
        SseError, StreamableHttpClient, StreamableHttpError, StreamableHttpPostResponse,
    },
};
use sse_stream::{Sse, SseStream};
type BackendResult<T> = std::result::Result<T, StreamableHttpError<CoreError>>;
#[derive(Clone)]
pub(super) struct BoundedClient {
    client: reqwest::Client,
    state: Arc<HttpState>,
    limit: usize,
    lifetime: tokio_util::sync::CancellationToken,
}
impl BoundedClient {
    pub fn new(state: Arc<HttpState>, limit: usize) -> Result<Self> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()
            .map_err(|_| CoreError::other("failed to build MCP HTTP client"))?;
        Ok(Self {
            client,
            state,
            limit,
            lifetime: tokio_util::sync::CancellationToken::new(),
        })
    }
    pub fn with_lifetime(&self, lifetime: tokio_util::sync::CancellationToken) -> Self {
        Self {
            lifetime,
            ..self.clone()
        }
    }
    async fn execute(&self, request: reqwest::RequestBuilder) -> Result<reqwest::Response> {
        tokio::select! { biased;
            _=self.lifetime.cancelled()=>Err(CoreError::other("MCP HTTP transport closed the connection")),
            response=request.send()=>response.map_err(|_|CoreError::other("MCP HTTP request failed; connection lost; URL and body omitted")),
        }
    }
    fn request(
        &self,
        method: reqwest::Method,
        uri: &str,
        session: Option<&str>,
        auth: Option<&str>,
        headers: HashMap<HeaderName, HeaderValue>,
    ) -> reqwest::RequestBuilder {
        let mut builder = self
            .client
            .request(method, uri)
            .header("accept", "application/json, text/event-stream");
        for (key, value) in headers {
            builder = builder.header(key, value);
        }
        if let Some(session) = session {
            builder = builder.header("mcp-session-id", session);
        }
        if let Some(auth) = auth {
            builder = builder.bearer_auth(auth);
        }
        builder
    }
    async fn read_body(&self, mut response: reqwest::Response) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        loop {
            let chunk = tokio::select! { biased;
                _=self.lifetime.cancelled()=>return Err(CoreError::other("MCP HTTP transport closed the connection")),
                chunk=response.chunk()=>chunk.map_err(|_|CoreError::other("reading MCP HTTP response failed; body omitted"))?,
            };
            let Some(chunk) = chunk else {
                break;
            };
            crate::response_budget::append(&mut bytes, &chunk, self.limit)?;
        }
        Ok(bytes)
    }
    fn evidence(&self, message: &ClientJsonRpcMessage) -> Arc<Evidence> {
        match message {
            ClientJsonRpcMessage::Request(r) => {
                r.request.extensions().get::<Arc<Evidence>>().cloned()
            }
            ClientJsonRpcMessage::Notification(n) => {
                n.notification.extensions().get::<Arc<Evidence>>().cloned()
            }
            _ => None,
        }
        .unwrap_or_else(|| Arc::new(Evidence::default()))
    }
    fn decode(
        &self,
        body: &[u8],
        initialize: bool,
        evidence: &Evidence,
    ) -> Result<ServerJsonRpcMessage> {
        let response: JsonRpcResponse = serde_json::from_slice(body)
            .map_err(|_| CoreError::other("invalid MCP HTTP JSON-RPC response; body omitted"))?;
        let id = RequestId::Number(
            i64::try_from(response.id)
                .map_err(|_| CoreError::other("invalid MCP HTTP response id"))?,
        );
        if let Some(error) = response.error {
            return Ok(ServerJsonRpcMessage::error(
                serde_json::from_value(serde_json::to_value(error)?)?,
                Some(id),
            ));
        }
        let raw = response
            .result
            .ok_or_else(|| CoreError::other("MCP HTTP response has no result"))?;
        let result = if initialize {
            evidence
                .raw
                .lock()
                .unwrap()
                .get_or_insert_with(|| raw.clone());
            serde_json::from_value::<InitializeResult>(raw.clone())
                .map(ServerResult::InitializeResult)
                .unwrap_or_else(|_| ServerResult::CustomResult(CustomResult(raw)))
        } else {
            ServerResult::CustomResult(CustomResult(raw))
        };
        Ok(ServerJsonRpcMessage::response(result, id))
    }
    fn sse(
        &self,
        response: reqwest::Response,
        evidence: Arc<Evidence>,
        expected: Option<RequestId>,
    ) -> BoxStream<'static, std::result::Result<Sse, SseError>> {
        let limit = self.limit;
        let errors = evidence.clone();
        let bytes = response
            .bytes_stream()
            .take_until(self.lifetime.clone().cancelled_owned())
            .scan((0usize, false), move |(seen, failed), item| {
                if *failed {
                    return std::future::ready(None);
                }
                let result = item
                    .map_err(|_| CoreError::other("MCP HTTP SSE read failed; body omitted"))
                    .and_then(|chunk| {
                        *seen = seen.saturating_add(chunk.len());
                        crate::response_budget::check_size(*seen, limit)?;
                        Ok(chunk)
                    });
                if let Err(error) = &result {
                    *failed = true;
                    let error = match error {
                        CoreError::McpResponseTooLarge {
                            limit_bytes,
                            observed_bytes,
                        } => CoreError::McpResponseTooLarge {
                            limit_bytes: *limit_bytes,
                            observed_bytes: *observed_bytes,
                        },
                        _ => CoreError::other("MCP HTTP SSE read failed; body omitted"),
                    };
                    errors.fail(error);
                }
                std::future::ready(Some(result))
            });
        let state = self.state.clone();
        SseStream::from_bytes_stream(bytes)
            .filter_map(move |event| {
                if let Ok(event) = &event {
                    if let Some(data) = &event.data {
                        if !data.trim().is_empty()
                            && serde_json::from_str::<ServerJsonRpcMessage>(data).is_err()
                        {
                            return std::future::ready(Some(Err(SseError::Body(Box::new(
                                evidence.fail(CoreError::other(
                                    "invalid MCP HTTP SSE message; body omitted",
                                )),
                            )))));
                        }
                        if let Ok(response) = serde_json::from_str::<JsonRpcResponse>(data) {
                            if let Ok(number) = i64::try_from(response.id) {
                                let id = RequestId::Number(number);
                                // rmcp closes a POST stream at its first response.
                                // Unrelated frames must not terminate this call.
                                if expected.as_ref().is_some_and(|expected| expected != &id)
                                    || state.evidence(&id).is_none()
                                {
                                    return std::future::ready(None);
                                }
                                if let (Some(evidence), Some(raw)) =
                                    (state.evidence(&RequestId::Number(number)), response.result)
                                {
                                    evidence.raw.lock().unwrap().get_or_insert(raw);
                                }
                            }
                        }
                    }
                }
                std::future::ready(Some(event))
            })
            .boxed()
    }
}
impl StreamableHttpClient for BoundedClient {
    type Error = CoreError;
    async fn post_message(
        &self,
        uri: Arc<str>,
        message: ClientJsonRpcMessage,
        session_id: Option<Arc<str>>,
        auth_header: Option<String>,
        custom_headers: HashMap<HeaderName, HeaderValue>,
    ) -> BackendResult<StreamableHttpPostResponse> {
        let evidence = self.evidence(&message);
        let request_id = match &message {
            ClientJsonRpcMessage::Request(r) => Some(r.id.clone()),
            _ => None,
        };
        let initialize = matches!(&message,ClientJsonRpcMessage::Request(r) if matches!(r.request,ClientRequest::InitializeRequest(_)));
        let cancellation = matches!(&message,ClientJsonRpcMessage::Notification(n) if matches!(n.notification,ClientNotification::CancelledNotification(_)));
        if cancellation && evidence.cancelled_before_dispatch() {
            return Ok(StreamableHttpPostResponse::Accepted);
        }
        let exchange = async {
            if request_id.is_some() {
                evidence.admit()?;
            }
            let request = self
                .request(
                    reqwest::Method::POST,
                    &uri,
                    session_id.as_deref(),
                    auth_header.as_deref(),
                    custom_headers,
                )
                .json(&message);
            let response = self.execute(request).await?;
            let status = response.status();
            let session = response
                .headers()
                .get("mcp-session-id")
                .and_then(|v| v.to_str().ok())
                .filter(|v| !v.is_empty())
                .map(str::to_owned);
            let sse = response
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| {
                    v.split(';')
                        .next()
                        .is_some_and(|v| v.trim().eq_ignore_ascii_case("text/event-stream"))
                });
            if status.is_success() && sse && request_id.is_some() {
                return Ok(StreamableHttpPostResponse::Sse(
                    self.sse(response, evidence.clone(), request_id.clone()),
                    session,
                ));
            }
            // Includes errors and accepted notifications; budget precedes status
            // handling so an infinite diagnostic/202 body cannot be drained.
            let body = self.read_body(response).await?;
            if !status.is_success() {
                return Err(CoreError::other(
                    if status.as_u16() == 404 && session_id.is_some() {
                        "MCP HTTP session expired; closed the connection; body omitted".into()
                    } else {
                        format!("MCP server returned {status}; response body omitted")
                    },
                ));
            }
            if status.as_u16() == 202 || request_id.is_none() {
                return Ok(StreamableHttpPostResponse::Accepted);
            }
            let message = self.decode(&body, initialize, &evidence)?;
            let actual = match &message {
                ServerJsonRpcMessage::Response(r) => Some(&r.id),
                ServerJsonRpcMessage::Error(e) => e.id.as_ref(),
                _ => None,
            };
            if actual != request_id.as_ref() {
                return Err(CoreError::other(
                    "MCP HTTP response id mismatch; body omitted",
                ));
            }
            Ok(StreamableHttpPostResponse::Json(message, session))
        }
        .await;
        exchange.map_err(|error| StreamableHttpError::Client(evidence.fail(error)))
    }
    async fn delete_session(
        &self,
        uri: Arc<str>,
        session_id: Arc<str>,
        auth_header: Option<String>,
        custom_headers: HashMap<HeaderName, HeaderValue>,
    ) -> BackendResult<()> {
        let response = self
            .request(
                reqwest::Method::DELETE,
                &uri,
                Some(&session_id),
                auth_header.as_deref(),
                custom_headers,
            )
            .timeout(CLEANUP_TIMEOUT)
            .send()
            .await
            .map_err(|_| {
                StreamableHttpError::Client(CoreError::other(
                    "MCP HTTP session cleanup failed; URL omitted",
                ))
            })?;
        let status = response.status();
        self.with_lifetime(tokio_util::sync::CancellationToken::new())
            .read_body(response)
            .await
            .map_err(StreamableHttpError::Client)?;
        if status.is_success() || matches!(status.as_u16(), 404 | 405) {
            Ok(())
        } else {
            Err(StreamableHttpError::Client(CoreError::other(
                "MCP HTTP session cleanup rejected; body omitted",
            )))
        }
    }
    async fn get_stream(
        &self,
        uri: Arc<str>,
        session_id: Option<Arc<str>>,
        last_event_id: Option<String>,
        auth_header: Option<String>,
        custom_headers: HashMap<HeaderName, HeaderValue>,
    ) -> BackendResult<BoxStream<'static, std::result::Result<Sse, SseError>>> {
        let mut request = self.request(
            reqwest::Method::GET,
            &uri,
            session_id.as_deref(),
            auth_header.as_deref(),
            custom_headers,
        );
        if let Some(id) = last_event_id {
            request = request.header("last-event-id", id);
        }
        let response = self
            .execute(request)
            .await
            .map_err(StreamableHttpError::Client)?;
        let status = response.status();
        if !status.is_success() {
            self.read_body(response)
                .await
                .map_err(StreamableHttpError::Client)?;
            return Err(if status.as_u16() == 404 {
                StreamableHttpError::SessionExpired
            } else {
                StreamableHttpError::ServerDoesNotSupportSse
            });
        }
        if !response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("text/event-stream"))
        {
            self.read_body(response)
                .await
                .map_err(StreamableHttpError::Client)?;
            return Err(StreamableHttpError::ServerDoesNotSupportSse);
        }
        Ok(self.sse(response, Arc::new(Evidence::default()), None))
    }
}
