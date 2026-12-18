//! Restrictions specific to a deployment. Do not infer these from model aliases.
use crate::{ResponseRequest, WireMode};
use deepagent_core::error::{CoreError, Result};

#[derive(Clone, Copy)]
pub(crate) enum ProviderValidation {
    Standard,
    DeepSeek,
}

impl ProviderValidation {
    pub(crate) fn for_endpoint(base: &str) -> Self {
        match base.trim_end_matches('/') {
            crate::discovery::DEEPSEEK_BASE_URL | "https://api.deepseek.com/v1" => Self::DeepSeek,
            _ => Self::Standard,
        }
    }

    pub(crate) fn images(self, mode: WireMode, count: usize) -> Result<()> {
        if matches!(self, Self::DeepSeek)
            && matches!(mode, WireMode::Responses | WireMode::ChatCompletions)
            && count > 600
        {
            return Err(CoreError::invalid(
                "image_input_count_exceeded: DeepSeek accepts at most 600 image occurrences per request",
            ));
        }
        Ok(())
    }

    pub(crate) fn responses(self, request: &ResponseRequest) -> Result<()> {
        if matches!(self, Self::DeepSeek) {
            if let Some(user) = request.user.as_deref() {
                validate_responses_user_identifier(user)?;
            }
            if request
                .text
                .as_ref()
                .and_then(|text| text.get("verbosity"))
                .is_some()
            {
                return Err(CoreError::invalid(
                    "DeepSeek Responses text only supports `format`",
                ));
            }
        }
        Ok(())
    }
}

/// DeepSeek Responses user identifier. Retained at `chat::validate_responses_user_identifier`.
pub fn validate_responses_user_identifier(value: &str) -> Result<()> {
    if !(1..=512).contains(&value.len())
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(CoreError::invalid(
            "Responses user must be 1-512 ASCII letters, digits, hyphens, or underscores",
        ));
    }
    Ok(())
}
