//! Transport abstraction.
//!
//! The model client is decoupled from concrete HTTP through the SDK runtime.
//! [`HttpTransport`] remains for management requests and test/runtime injection.
//! Its raw stream methods are deprecated compatibility shims and are not part
//! of the production model request path.

use async_trait::async_trait;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use deepagent_core::error::{CoreError, Result};
use deepagent_tools::ToolExecutionContext;

/// Protocol-owned authentication, independent of the endpoint or model name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TransportAuth {
    #[default]
    Bearer,
    /// Native API key + version headers, retaining Bearer gateway compatibility.
    Messages,
}

/// An outbound model request at the transport level (already serialized).
#[derive(Clone)]
pub struct TransportRequest {
    /// Full endpoint URL.
    pub url: String,
    /// Provider API key. Never include this value in diagnostics.
    pub api_key: String,
    pub auth: TransportAuth,
    /// JSON request body.
    pub body: String,
}

impl std::fmt::Debug for TransportRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TransportRequest")
            .field("auth", &self.auth)
            .field("body_bytes", &self.body.len())
            .finish_non_exhaustive()
    }
}

/// Host connection for SDK injection and authenticated management requests.
#[async_trait]
pub trait HttpTransport: Send + Sync {
    /// Explicit SDK runtime seam. Legacy/custom transports cannot silently open a network client.
    fn sdk_runtime(&self) -> Result<crate::sdk::SdkRuntime> {
        Err(CoreError::invalid(
            "transport has no SDK runtime; inject one explicitly",
        ))
    }

    /// Legacy raw SSE entrypoint retained for test compatibility.
    ///
    /// Production model requests use the typed SDK runtime instead. Concrete
    /// transports should return an error here rather than perform model I/O.
    #[deprecated(note = "use the typed SDK runtime for model streaming")]
    async fn stream(&self, _request: TransportRequest, _sink: &mut dyn EventSink) -> Result<()> {
        Err(CoreError::invalid(
            "legacy model streaming transport is disabled; use the typed SDK runtime",
        ))
    }

    /// Legacy cancel-aware raw SSE entrypoint retained for test compatibility.
    /// Dropping the in-flight stream future is
    /// the common local boundary; transports may override it to also interrupt
    /// their socket read. This keeps test transports and embedders cooperative
    /// without requiring a second cancellation API.
    #[deprecated(note = "use the typed SDK runtime for model streaming")]
    #[allow(deprecated)]
    async fn stream_cancelled(
        &self,
        request: TransportRequest,
        sink: &mut dyn EventSink,
        cancel: Arc<AtomicBool>,
    ) -> Result<()> {
        if cancel.load(Ordering::Acquire) {
            return Err(CoreError::other("request cancelled"));
        }
        let execution = ToolExecutionContext::new(cancel);
        tokio::select! {
            result = self.stream(request, sink) => result,
            _ = execution.cancelled() => Err(CoreError::other("request cancelled")),
        }
    }

    /// Perform an authenticated `GET` and return the raw JSON body. Used for
    /// management endpoints such as account balance. Model discovery uses the SDK.
    ///
    /// The default implementation errors so transports that only stream are not
    /// forced to implement it; the real HTTP transport and the mock override it.
    async fn get_json(&self, _url: &str, _api_key: &str) -> Result<String> {
        Err(deepagent_core::error::CoreError::other(
            "this transport does not support GET requests",
        ))
    }

    /// Cancel-aware variant for management requests such as model discovery
    /// and balance lookup. Existing transports remain source-compatible: the
    /// default checks an already-cancelled request and otherwise delegates to
    /// [`Self::get_json`]. Real transports should override this method so an
    /// in-flight header or body read can be interrupted as well.
    async fn get_json_cancelled(
        &self,
        url: &str,
        api_key: &str,
        cancel: Arc<AtomicBool>,
    ) -> Result<String> {
        if cancel.load(Ordering::Relaxed) {
            return Err(CoreError::other("request cancelled"));
        }
        self.get_json(url, api_key).await
    }

    /// Protocol-aware management request. Legacy transports remain compatible
    /// with Bearer; native Messages support must be implemented explicitly.
    async fn get_json_authenticated(
        &self,
        url: &str,
        api_key: &str,
        auth: TransportAuth,
    ) -> Result<String> {
        match auth {
            TransportAuth::Bearer => self.get_json(url, api_key).await,
            TransportAuth::Messages => Err(CoreError::other(
                "this transport does not support Messages discovery authentication",
            )),
        }
    }
}

/// Receives decoded SSE payloads as they arrive.
pub trait EventSink: Send {
    /// Handle one `data:` payload. Returning `Ok(true)` requests early stop.
    fn on_event(&mut self, data: &str) -> Result<bool>;
}

impl<F> EventSink for F
where
    F: FnMut(&str) -> Result<bool> + Send,
{
    fn on_event(&mut self, data: &str) -> Result<bool> {
        self(data)
    }
}

/// A deterministic transport that replays canned SSE payloads. Used in tests
/// and for offline development of the streaming pipeline.
#[derive(Debug, Clone, Default)]
pub struct MockTransport {
    /// Raw SSE payload strings to emit, in order (each as one `data:` event).
    pub events: Vec<String>,
    /// Canned JSON body returned by [`HttpTransport::get_json`].
    pub get_response: Option<String>,
}

impl MockTransport {
    /// Build from a list of payload strings.
    pub fn new(events: impl IntoIterator<Item = String>) -> Self {
        Self {
            events: events.into_iter().collect(),
            get_response: None,
        }
    }

    /// Build a transport that answers `get_json` with `body` (for discovery
    /// tests). Streaming events default to empty.
    pub fn with_get_json(body: impl Into<String>) -> Self {
        Self {
            events: Vec::new(),
            get_response: Some(body.into()),
        }
    }
}

#[async_trait]
impl HttpTransport for MockTransport {
    fn sdk_runtime(&self) -> Result<crate::sdk::SdkRuntime> {
        crate::sdk::SdkRuntime::fixture(self.events.clone(), self.get_response.clone())
    }

    async fn get_json_authenticated(
        &self,
        url: &str,
        api_key: &str,
        _auth: TransportAuth,
    ) -> Result<String> {
        self.get_json(url, api_key).await
    }

    async fn stream(&self, _request: TransportRequest, sink: &mut dyn EventSink) -> Result<()> {
        for ev in &self.events {
            if sink.on_event(ev)? {
                break;
            }
        }
        Ok(())
    }

    async fn get_json(&self, _url: &str, _api_key: &str) -> Result<String> {
        self.get_response.clone().ok_or_else(|| {
            deepagent_core::error::CoreError::other("mock transport has no canned GET response")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;

    #[tokio::test]
    #[allow(deprecated)] // Exercise the public compatibility entrypoint.
    async fn mock_transport_replays_events() {
        let terminal =
            r#"{"type":"response.completed","response":{"status":"completed"}}"#.to_string();
        let transport = MockTransport::new(["a".to_string(), "b".to_string(), terminal.clone()]);
        let mut seen = Vec::new();
        let mut sink = |data: &str| {
            seen.push(data.to_string());
            Ok(data.contains(r#""type":"response.completed""#))
        };
        transport
            .stream(
                TransportRequest {
                    auth: crate::transport::TransportAuth::Bearer,
                    url: "x".into(),
                    api_key: "k".into(),
                    body: "{}".into(),
                },
                &mut sink,
            )
            .await
            .unwrap();
        assert_eq!(seen, vec!["a", "b", terminal.as_str()]);
    }

    struct NonCooperativeTransport {
        entered: tokio::sync::Notify,
        dropped: Arc<AtomicBool>,
    }

    struct StreamGuard(Arc<AtomicBool>);

    impl Drop for StreamGuard {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }

    #[async_trait]
    impl HttpTransport for NonCooperativeTransport {
        async fn stream(
            &self,
            _request: TransportRequest,
            _sink: &mut dyn EventSink,
        ) -> Result<()> {
            let _guard = StreamGuard(self.dropped.clone());
            self.entered.notify_one();
            std::future::pending::<()>().await;
            Ok(())
        }
    }

    #[tokio::test]
    #[allow(deprecated)] // Exercise the public compatibility entrypoint.
    async fn default_cancel_aware_transport_drops_a_pending_stream() {
        let transport = NonCooperativeTransport {
            entered: tokio::sync::Notify::new(),
            dropped: Arc::new(AtomicBool::new(false)),
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let request = TransportRequest {
            auth: crate::transport::TransportAuth::Bearer,
            url: "offline://test".into(),
            api_key: String::new(),
            body: "{}".into(),
        };
        let mut sink = |_data: &str| Ok(false);
        let stream = transport.stream_cancelled(request, &mut sink, cancel.clone());
        let stop = async {
            transport.entered.notified().await;
            cancel.store(true, Ordering::Release);
        };
        let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            tokio::join!(stream, stop)
        })
        .await
        .expect("cancel-aware stream must settle");
        assert!(result.unwrap_err().to_string().contains("cancelled"));
        assert!(transport.dropped.load(Ordering::Acquire));
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TransportTimeouts {
    pub connect: Duration,
    /// Time allowed for response headers, within the non-streaming total budget.
    pub first_byte: Duration,
    /// Maximum wait for the next response body chunk, reset by each chunk.
    pub idle: Duration,
    /// GET lifetime (also capped at 30s), or POST response headers/error body.
    /// Successful SSE bodies use `idle` and cancellation, not this stopwatch.
    pub total: Duration,
}

impl Default for TransportTimeouts {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(15),
            // Allow headers to use the existing finite preparation budget.
            // GET requests retain their separate 30s cap.
            first_byte: Duration::from_secs(300),
            // Reference agent's idle budget, not a successful stream lifetime.
            idle: Duration::from_secs(300),
            total: Duration::from_secs(300),
        }
    }
}

pub(crate) const MAX_PROVIDER_ERROR_BODY_BYTES: usize = 64 * 1024;
pub(crate) fn parse_retry_after_ms(value: &str) -> Option<u64> {
    let value = value.trim();
    if let Ok(seconds) = value.parse::<u64>() {
        return seconds.checked_mul(1_000).filter(|delay| *delay > 0);
    }

    let deadline = parse_http_date(value)?;
    let remaining = (deadline - time::OffsetDateTime::now_utc()).whole_milliseconds();
    u64::try_from(remaining).ok().filter(|delay| *delay > 0)
}

fn parse_http_date(value: &str) -> Option<time::OffsetDateTime> {
    let imf_fixdate = time::macros::format_description!(
        "[weekday repr:short], [day] [month repr:short] [year padding:none] [hour]:[minute]:[second] GMT"
    );
    let obsolete_rfc850 = time::macros::format_description!(
        "[weekday repr:long], [day]-[month repr:short]-[year repr:last_two] [hour]:[minute]:[second] GMT"
    );
    let obsolete_asctime = time::macros::format_description!(
        "[weekday repr:short] [month repr:short] [day padding:space] [hour]:[minute]:[second] [year padding:none]"
    );

    for format in [imf_fixdate, obsolete_rfc850, obsolete_asctime] {
        let mut parsed = time::parsing::Parsed::new();
        let Ok(remaining) = parsed.parse_items(value.as_bytes(), format) else {
            continue;
        };
        if !remaining.is_empty() {
            continue;
        }
        if let Some(year) = parsed
            .year()
            .or_else(|| parsed.year_last_two().map(i32::from))
        {
            let century = match year {
                0..=68 => 2_000,
                69..=99 => 1_900,
                _ => 0,
            };
            parsed.set_year(year + century);
        }
        if let Ok(deadline) = time::PrimitiveDateTime::try_from(parsed) {
            return Some(deadline.assume_utc());
        }
    }
    None
}
