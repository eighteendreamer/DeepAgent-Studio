//! Stable classification of provider and transport failures.

use deepagent_core::error::CoreError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelFailureKind {
    Cancelled,
    /// A provider-reported interruption without a local cancellation request.
    Aborted,
    Authentication,
    Permission,
    RateLimited,
    Overloaded,
    /// The configured provider does not expose the requested model route.
    ModelNotFound,
    Server,
    ContextOverflow,
    RequestTooLarge,
    FirstByteTimeout,
    StreamIdleTimeout,
    TotalTimeout,
    Timeout,
    Transport,
    InvalidRequest,
    Unknown,
}

impl ModelFailureKind {
    pub const fn retryable(self) -> bool {
        matches!(
            self,
            Self::RateLimited
                | Self::Server
                | Self::StreamIdleTimeout
                | Self::TotalTimeout
                | Self::Timeout
                | Self::Transport
        )
    }
}

pub fn classify_model_error(error: &CoreError) -> ModelFailureKind {
    match error {
        CoreError::Provider {
            status,
            code,
            message,
            ..
        } => classify_provider(*status, code.as_deref(), message),
        CoreError::Serialization(_) | CoreError::Invalid(_) => ModelFailureKind::InvalidRequest,
        other => classify_unstructured(&other.to_string()),
    }
}

fn classify_provider(status: Option<u16>, code: Option<&str>, message: &str) -> ModelFailureKind {
    match code {
        Some(
            "sdk_decode_error"
            | "malformed_chat_stream"
            | "invalid_response_sequence"
            | "response_item_identity_conflict"
            | "incomplete_reason_unknown"
            | "malformed_response_terminal",
        ) => return ModelFailureKind::InvalidRequest,
        Some("response_stream_incomplete") => return ModelFailureKind::Transport,
        Some("first_byte_timeout") => return ModelFailureKind::FirstByteTimeout,
        Some("stream_idle_timeout") => return ModelFailureKind::StreamIdleTimeout,
        Some("total_timeout") => return ModelFailureKind::TotalTimeout,
        Some("transport_error") => return ModelFailureKind::Transport,
        Some("server_error") => return ModelFailureKind::Server,
        Some("rate_limit_exceeded") => return ModelFailureKind::RateLimited,
        // Some gateways report unavailable model routes as 503. The provider
        // code is more specific than the HTTP class, and retrying the same
        // request cannot make that route available.
        Some("model_not_found") => return ModelFailureKind::ModelNotFound,
        Some("vector_store_timeout") => return ModelFailureKind::Timeout,
        _ => {}
    }
    if code == Some("sdk_response_too_large") {
        return ModelFailureKind::InvalidRequest;
    }
    if code == Some("sdk_request_too_large") {
        return ModelFailureKind::RequestTooLarge;
    }
    // In-band Chat generation outcomes carry no HTTP error status. Respect
    // their exact code, not words in provider text or a fabricated local stop.
    if status.is_none() {
        match code {
            Some("aborted") => return ModelFailureKind::Aborted,
            Some("insufficient_system_resource") => return ModelFailureKind::Overloaded,
            _ => {}
        }
    }
    let detail = format!("{} {}", code.unwrap_or_default(), message).to_ascii_lowercase();
    if is_context_overflow(&detail) || status == Some(413) && detail.contains("token") {
        return ModelFailureKind::ContextOverflow;
    }
    if status == Some(413) {
        return ModelFailureKind::RequestTooLarge;
    }
    if status == Some(401) {
        return ModelFailureKind::Authentication;
    }
    if status == Some(403) {
        return ModelFailureKind::Permission;
    }
    if status == Some(429) {
        return if detail.contains("overload") || detail.contains("high demand") {
            ModelFailureKind::Overloaded
        } else {
            ModelFailureKind::RateLimited
        };
    }
    if status == Some(529) || detail.contains("overload") || detail.contains("high demand") {
        return ModelFailureKind::Overloaded;
    }
    if status.is_some_and(|status| (500..=599).contains(&status)) {
        return ModelFailureKind::Server;
    }
    if status.is_some_and(|status| (400..=499).contains(&status)) {
        return ModelFailureKind::InvalidRequest;
    }
    classify_unstructured(&detail)
}

fn classify_unstructured(message: &str) -> ModelFailureKind {
    let message = message.to_ascii_lowercase();
    if message.contains("cancelled") || message.contains("canceled") {
        ModelFailureKind::Cancelled
    } else if message.contains("overloaded") || message.contains("high demand") {
        ModelFailureKind::Overloaded
    } else if message.contains("http 401") || message.contains("returned 401") {
        ModelFailureKind::Authentication
    } else if message.contains("http 403") || message.contains("returned 403") {
        ModelFailureKind::Permission
    } else if message.contains("http 429")
        || message.contains("returned 429")
        || message.contains("too many requests")
    {
        ModelFailureKind::RateLimited
    } else if [
        "http 500",
        "http 502",
        "http 503",
        "http 504",
        "returned 500",
        "returned 502",
        "returned 503",
        "returned 504",
    ]
    .iter()
    .any(|status| message.contains(status))
    {
        ModelFailureKind::Server
    } else if is_context_overflow(&message) {
        ModelFailureKind::ContextOverflow
    } else if message.contains("first_byte_timeout")
        || message.contains("response headers deadline")
    {
        ModelFailureKind::FirstByteTimeout
    } else if message.contains("stream_idle_timeout") || message.contains("stream idle timeout") {
        ModelFailureKind::StreamIdleTimeout
    } else if message.contains("total_timeout") || message.contains("total request deadline") {
        ModelFailureKind::TotalTimeout
    } else if message.contains("timed out")
        || message.contains("timeout")
        || message.contains("deadline exceeded")
    {
        ModelFailureKind::Timeout
    } else if message.contains("connection")
        || message.contains("unexpected eof")
        || message.contains("incomplete message")
        || message.contains("empty stream")
        || message.contains("empty model stream")
        || message.contains("without a terminal response event")
    {
        ModelFailureKind::Transport
    } else {
        ModelFailureKind::Unknown
    }
}

fn is_context_overflow(message: &str) -> bool {
    [
        "context_length_exceeded",
        "context length",
        "context window",
        "prompt is too long",
        "prompt too long",
        "maximum context",
        "too many tokens",
    ]
    .iter()
    .any(|needle| message.contains(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_structured_provider_failures() {
        assert_eq!(
            classify_model_error(&CoreError::provider(
                Some(413),
                Some("context_length_exceeded".into()),
                "maximum context window exceeded",
            )),
            ModelFailureKind::ContextOverflow
        );
        assert_eq!(
            classify_model_error(&CoreError::provider(
                Some(529),
                Some("overloaded_error".into()),
                "high demand",
            )),
            ModelFailureKind::Overloaded
        );
        assert_eq!(
            classify_model_error(&CoreError::provider(Some(401), None, "invalid key")),
            ModelFailureKind::Authentication
        );
    }

    #[test]
    fn model_not_found_is_terminal_even_when_provider_returns_503() {
        for status in [None, Some(404), Some(503)] {
            let error = CoreError::provider(
                status,
                Some("model_not_found".into()),
                "model provider rejected the request",
            );
            let kind = classify_model_error(&error);
            assert_eq!(kind, ModelFailureKind::ModelNotFound, "{error}");
            assert!(
                !kind.retryable(),
                "model route failures are terminal: {error}"
            );
        }
    }

    #[test]
    fn only_transient_failures_retry() {
        assert!(ModelFailureKind::RateLimited.retryable());
        assert!(ModelFailureKind::Transport.retryable());
        assert!(!ModelFailureKind::ContextOverflow.retryable());
        assert!(!ModelFailureKind::Authentication.retryable());
        assert!(!ModelFailureKind::Overloaded.retryable());
        assert_eq!(
            classify_model_error(&CoreError::other("model API returned HTTP 429")),
            ModelFailureKind::RateLimited
        );
        assert_eq!(
            classify_model_error(&CoreError::other("model API returned HTTP 503")),
            ModelFailureKind::Server
        );
    }

    #[test]
    fn classifies_sdk_attempt_transport_codes_without_changing_retry_policy() {
        for (code, expected) in [
            ("first_byte_timeout", ModelFailureKind::FirstByteTimeout),
            ("stream_idle_timeout", ModelFailureKind::StreamIdleTimeout),
            ("total_timeout", ModelFailureKind::TotalTimeout),
            ("transport_error", ModelFailureKind::Transport),
        ] {
            let kind = classify_model_error(&CoreError::provider(
                None,
                Some(code.into()),
                "safe failure",
            ));
            assert_eq!(kind, expected);
            assert_eq!(kind.retryable(), code != "first_byte_timeout");
        }
    }

    #[test]
    fn reported_overload_is_terminal_across_http_and_in_band_errors() {
        for (status, code, message) in [
            (Some(529), Some("overloaded_error"), "provider failure"),
            (Some(503), None, "Server Overloaded"),
            (Some(503), Some("server_overloaded"), "provider failure"),
            (Some(429), None, "high demand"),
            (None, Some("overloaded_error"), "provider failure"),
            (
                None,
                Some("insufficient_system_resource"),
                "provider failure",
            ),
        ] {
            let error = CoreError::provider(status, code.map(str::to_owned), message);
            let kind = classify_model_error(&error);
            assert_eq!(kind, ModelFailureKind::Overloaded, "{error}");
            assert!(
                !kind.retryable(),
                "overload must surface immediately: {error}"
            );
        }
    }
}
#[test]
fn sdk_in_band_errors_and_transport_closure_keep_retry_ownership() {
    for (code, expected) in [
        ("server_error", ModelFailureKind::Server),
        ("rate_limit_exceeded", ModelFailureKind::RateLimited),
        ("vector_store_timeout", ModelFailureKind::Timeout),
        ("response_stream_incomplete", ModelFailureKind::Transport),
        ("sdk_decode_error", ModelFailureKind::InvalidRequest),
        ("malformed_chat_stream", ModelFailureKind::InvalidRequest),
    ] {
        for status in [None, Some(200)] {
            assert_eq!(
                classify_model_error(&CoreError::provider(
                    status,
                    Some(code.into()),
                    "safe failure"
                )),
                expected
            );
        }
    }
}
