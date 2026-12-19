use async_openai::error::OpenAIError;
use deepagent_core::error::CoreError;

use super::http::Context;
use crate::{classify_model_error, ModelFailureKind};

pub(super) fn local(context: &Context, code: &str, message: &str) -> CoreError {
    let metadata = context.lock().unwrap();
    CoreError::provider_with_metadata(
        metadata.status,
        Some(code.into()),
        message,
        metadata.retry_after_ms,
        metadata.request_id.clone(),
    )
}

fn oversized(context: &Context) -> Option<CoreError> {
    let (too_large, request_too_large, timed_out, transport_failed) = {
        let state = context.lock().unwrap();
        (
            state.too_large,
            state.request_too_large,
            state.timed_out,
            state.transport_failed,
        )
    };
    if request_too_large {
        Some(CoreError::invalid(
            "request_body_too_large: model request exceeds 48 MiB; reduce input before retrying",
        ))
    } else if too_large {
        Some(local(
            context,
            "sdk_response_too_large",
            "provider response too large",
        ))
    } else if timed_out {
        let (code, message) = {
            let state = context.lock().unwrap();
            if state.first_byte_timed_out {
                (
                    "first_byte_timeout",
                    "SDK response headers deadline exceeded",
                )
            } else if state.stream_idle_timed_out {
                ("stream_idle_timeout", "SDK stream idle timeout")
            } else if state.total_timed_out {
                ("total_timeout", "SDK total request deadline exceeded")
            } else {
                ("sdk_timeout", "SDK request timed out")
            }
        };
        Some(local(context, code, message))
    } else if transport_failed {
        Some(local(
            context,
            "transport_error",
            "SDK connection failed while reading the stream",
        ))
    } else {
        None
    }
}

pub(super) fn openai(error: OpenAIError, context: &Context) -> CoreError {
    if let Some(error) = oversized(context) {
        return error;
    }
    match error {
        OpenAIError::ApiError(error) => {
            let metadata = context.lock().unwrap();
            normalized_http_error(
                Some(error.status_code.as_u16()),
                error
                    .api_error
                    .code
                    .as_deref()
                    .or(error.api_error.r#type.as_deref()),
                &error.api_error.message,
                &metadata,
            )
        }
        OpenAIError::Reqwest(error) if error.is_timeout() => {
            local(context, "total_timeout", "SDK request timed out")
        }
        OpenAIError::Reqwest(_) => local(context, "transport_error", "SDK connection failed"),
        OpenAIError::JSONDeserialize(error, _) => {
            // Only SDK-generated missing-field diagnostics are safe to expose.
            // Serde's invalid-value and unknown-variant messages may contain provider text.
            let text = error.to_string();
            let detail = text
                .strip_prefix("missing field `")
                .and_then(|s| s.split_once('`'))
                .map(|(field, _)| field)
                .filter(|field| {
                    !field.is_empty()
                        && field.len() <= 64
                        && field.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
                })
                .filter(|field| {
                    let state = context.lock().unwrap();
                    state.secret.is_empty() || !field.contains(state.secret.as_str())
                });
            let message = match detail {
                Some(field) => {
                    format!("SDK response decoding failed: missing required field {field}")
                }
                None => "SDK response decoding failed".into(),
            };
            local(context, "sdk_decode_error", &message)
        }
        OpenAIError::StreamError(error)
            if matches!(*error, async_openai::error::StreamError::InvalidUtf8 { .. }) =>
        {
            let async_openai::error::StreamError::InvalidUtf8 { incomplete } = *error else {
                unreachable!()
            };
            local(
                context,
                "sdk_decode_error",
                if incomplete {
                    "incomplete UTF-8 in SDK stream"
                } else {
                    "invalid UTF-8 in SDK stream"
                },
            )
        }
        OpenAIError::StreamError(error)
            if matches!(*error, async_openai::error::StreamError::UnexpectedEof) =>
        {
            local(
                context,
                "response_stream_incomplete",
                "Chat stream ended before [DONE]",
            )
        }
        OpenAIError::StreamError(error)
            if matches!(*error, async_openai::error::StreamError::EventStream(_)) =>
        {
            local(
                context,
                "transport_error",
                "SDK stream framing or UTF-8 decoding failed",
            )
        }
        OpenAIError::StreamError(_) => {
            local(context, "sdk_decode_error", "SDK response decoding failed")
        }
        _ => local(context, "sdk_request_error", "SDK request failed"),
    }
}

pub(super) fn anthropic(error: anthropic_sdk::ApiError, context: &Context) -> CoreError {
    if let Some(error) = oversized(context) {
        return error;
    }
    let metadata = context.lock().unwrap();
    if let anthropic_sdk::ApiError::Stream {
        error_type,
        message,
    } = &error
    {
        return normalized_http_error(
            metadata.status,
            error_type.as_deref(),
            message.as_deref().unwrap_or("streaming API error"),
            &metadata,
        );
    }
    let code = error
        .body()
        .and_then(|body| body.get("error"))
        .and_then(|error| error.get("code").or_else(|| error.get("type")))
        .and_then(serde_json::Value::as_str);
    if let Some(status) = error.status() {
        return normalized_http_error(Some(status), code, &error.to_string(), &metadata);
    }
    let (fallback_code, message) = match error {
        anthropic_sdk::ApiError::ConnectionTimeout { .. } => {
            ("total_timeout", "SDK request timed out")
        }
        anthropic_sdk::ApiError::Connection { .. } => ("transport_error", "SDK connection failed"),
        anthropic_sdk::ApiError::UserAbort { .. } => ("sdk_cancelled", "request cancelled"),
        anthropic_sdk::ApiError::InvalidUtf8 { incomplete } => (
            "sdk_decode_error",
            if incomplete {
                "incomplete UTF-8 in SDK stream"
            } else {
                "invalid UTF-8 in SDK stream"
            },
        ),
        anthropic_sdk::ApiError::Sdk(_) => ("sdk_decode_error", "SDK response decoding failed"),
        _ => ("sdk_provider_error", "model provider rejected the request"),
    };
    let code = safe_code(code, &metadata.secret)
        .or_else(|| error.status().is_none().then(|| fallback_code.into()));
    CoreError::provider_with_metadata(
        error.status().or(metadata.status),
        code,
        message,
        metadata.retry_after_ms,
        metadata.request_id.clone(),
    )
}

fn safe_code(code: Option<&str>, secret: &str) -> Option<String> {
    code.filter(|value| {
        !value.is_empty()
            && value.len() <= 128
            && (secret.is_empty() || !value.contains(secret))
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    })
    .map(str::to_owned)
}

fn normalized_http_error(
    status: Option<u16>,
    code: Option<&str>,
    raw_message: &str,
    metadata: &super::http::Attempt,
) -> CoreError {
    let code = safe_code(code, &metadata.secret);
    // Reuse the one kernel classifier before discarding untrusted provider text.
    // This retains compaction/overload semantics when the provider omits a code,
    // without persisting or logging a message that could echo the request/key.
    let temporary = CoreError::provider(status, code.clone(), raw_message);
    let message = match classify_model_error(&temporary) {
        ModelFailureKind::ContextOverflow => "model context length exceeded",
        ModelFailureKind::Overloaded => "model provider overloaded",
        ModelFailureKind::Authentication => "model provider authentication failed",
        ModelFailureKind::Permission => "model provider permission denied",
        ModelFailureKind::RateLimited => "model provider rate limit exceeded",
        ModelFailureKind::ModelNotFound => "model route not found",
        ModelFailureKind::InvalidRequest
            if matches!(status, Some(400 | 422)) && rejected_tool_extension(raw_message) =>
        {
            "unsupported tool protocol extension"
        }
        _ => "model provider rejected the request",
    };
    CoreError::provider_with_metadata(
        status,
        code,
        message,
        metadata.retry_after_ms,
        metadata.request_id.clone(),
    )
}

fn rejected_tool_extension(message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    [
        "unsupported",
        "not supported",
        "unknown parameter",
        "extra inputs are not permitted",
        "unrecognized",
        "not permitted",
        "does not support",
    ]
    .iter()
    .any(|s| message.contains(s))
        && message
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .any(|token| {
                matches!(
                    token,
                    "tool_search"
                        | "namespace"
                        | "defer_loading"
                        | "tool_reference"
                        | "tool_search_call"
                        | "tool_search_output"
                )
            })
}

#[test]
fn tool_route_rejection_must_name_an_unsupported_extension() {
    for text in [
        "unknown parameter defer_loading",
        "tool_reference not supported",
        "extra inputs are not permitted: tools.1.namespace",
    ] {
        assert!(rejected_tool_extension(text));
    }
    for text in [
        "invalid tool_search arguments",
        "unknown parameter other",
        "unsupported tool_search_query",
    ] {
        assert!(!rejected_tool_extension(text));
    }
}

#[test]
fn p6_explicit_route_failure_never_requests_a_tool_downgrade() {
    let metadata = super::http::Attempt::default();
    for status in [400, 422] {
        let error = normalized_http_error(
            Some(status),
            Some("model_not_found"),
            "selected model does not support tool_search on this deployment; private-prompt",
            &metadata,
        );
        assert_eq!(
            classify_model_error(&error),
            ModelFailureKind::ModelNotFound
        );
        assert!(!error.to_string().contains("private-prompt"));
        assert!(!error
            .to_string()
            .contains("unsupported tool protocol extension"));
    }
}
