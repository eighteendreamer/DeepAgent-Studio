//! Resolve shared parameters once without changing requested values. Each codec
//! still validates its own ranges and SDK representation before dispatch.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SamplingReason {
    /// Numeric settings, without provider-specific rewrites.
    ExplicitParameters,
    // Older events must remain replayable.
    FlashThinkingFloor,
    FlashNonThinkingFixed,
    ProThinkingToolsFixed,
    ProThinkingNoToolsFixed,
    ProNonThinkingRequested,
    UnpublishedModel,
    UnvalidatedInput,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectiveSamplingConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<crate::WireMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_logprobs: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature_source: Option<ParameterSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_p_source: Option<ParameterSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_logprobs_source: Option<ParameterSource>,
    pub configured_top_p: Option<f32>,
    pub effective_top_p: Option<f32>,
    pub wire_top_p: Option<f32>,
    pub thinking_enabled: bool,
    pub tools_enabled: bool,
    pub reason: SamplingReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParameterSource {
    Request,
    ClientDefault,
}

fn source<T>(requested: Option<T>, effective: Option<T>) -> Option<ParameterSource> {
    effective.map(|_| {
        if requested.is_some() {
            ParameterSource::Request
        } else {
            ParameterSource::ClientDefault
        }
    })
}

impl crate::ModelClient {
    pub(crate) fn sampling_defaults(
        &self,
        temperature: &mut Option<f32>,
        top_p: &mut Option<f32>,
        top_logprobs: &mut Option<u8>,
    ) {
        let defaults = &self.config().defaults;
        *temperature = temperature.or(defaults.temperature);
        *top_p = top_p.or(defaults.top_p);
        *top_logprobs = top_logprobs.or(defaults.top_logprobs);
    }

    /// Read-only attempt evidence. Never feed it back into request preparation.
    pub fn response_sampling(
        &self,
        request: &crate::ResponseRequest,
    ) -> Option<EffectiveSamplingConfig> {
        let (mut temperature, mut top_p, mut top_logprobs) =
            (request.temperature, request.top_p, request.top_logprobs);
        self.sampling_defaults(&mut temperature, &mut top_p, &mut top_logprobs);
        if temperature.is_none() && top_p.is_none() && top_logprobs.is_none() {
            return None;
        }
        let mode = self.config().wire_mode;
        crate::protocol::validate_sampling(temperature, top_p, top_logprobs, mode).ok()?;
        let capability = self.capability(&request.model);
        let effort = self
            .effective_reasoning_effort(&request.model, request.reasoning_effort)
            .ok()?;
        let thinking_enabled = match effort {
            Some(value) => value != crate::ReasoningEffort::None,
            None => {
                mode == crate::WireMode::Messages
                    && capability.thinking.is_some_and(|t| t.adaptive_on_omission)
            }
        };
        Some(EffectiveSamplingConfig {
            protocol: Some(mode),
            temperature,
            top_logprobs,
            temperature_source: source(request.temperature, temperature),
            top_p_source: source(request.top_p, top_p),
            top_logprobs_source: source(request.top_logprobs, top_logprobs),
            configured_top_p: top_p,
            effective_top_p: top_p,
            wire_top_p: top_p,
            thinking_enabled,
            tools_enabled: capability.supports_tools && !request.tools.is_empty(),
            reason: SamplingReason::ExplicitParameters,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn p4_sampling_replays_old_events_without_fabricating_new_fields() {
        let old = serde_json::json!({"configured_top_p":0.2,"effective_top_p":0.2,"wire_top_p":0.2,
            "thinking_enabled":false,"tools_enabled":false,"reason":"unpublished_model"});
        let event: EffectiveSamplingConfig = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(event.wire_top_p, Some(0.2));
        let replay: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&event).unwrap()).unwrap();
        assert_eq!(replay, old);
    }
}
