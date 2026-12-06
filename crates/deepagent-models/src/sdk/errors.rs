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
        Some(local(
            context,
            "sdk_request_too_large",
            "model request byte budget exceeded",
        ))
    } else if too_large {
        Some(local(
            context,
            "sdk_response_too_large",
            "provider response too large",
        ))
    } else if timed_out {
        Some(local(context, "sdk_timeout", "SDK request timed out"))
    } else if transport_failed {
        Some(local(
            context,
            "sdk_connection_error",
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
            local(context, "sdk_timeout", "SDK request timed out")
        }
        OpenAIError::Reqwest(_) => local(context, "sdk_connection_error", "SDK connection failed"),
        OpenAIError::JSONDeserialize(..) | OpenAIError::StreamError(_) => {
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
            ("sdk_timeout", "SDK request timed out")
        }
        anthropic_sdk::ApiError::Connection { .. } => {
            ("sdk_connection_error", "SDK connection failed")
        }
        anthropic_sdk::ApiError::UserAbort { .. } => ("sdk_cancelled", "request cancelled"),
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
