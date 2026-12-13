//! Content-free local cache evidence. These hashes describe the prepared
//! request, not a provider's private token-cache boundary or eviction policy.

use deepagent_core::error::Result;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{ModelClient, ResponseRequest, Usage};

const MAX_ITEM_HASHES: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachePrefixDiagnostics {
    pub version: u32,
    pub stable_prefix_fingerprint: String,
    pub dynamic_suffix_fingerprint: String,
    pub tool_schema_hash: String,
    pub context_fingerprint: String,
    pub request_config_fingerprint: String,
    pub cache_scope_fingerprint: String,
    /// Bounded evidence for the first changed semantic history item. Never text.
    pub input_item_fingerprints: Vec<String>,
    pub input_items: usize,
    pub item_hashes_truncated: bool,
    pub first_changed_item: Option<usize>,
    pub local_change_reason: String,
    /// Local explanation for a miss, or explicitly unknown upstream behavior.
    /// It never claims the provider disclosed an exact cache-miss position.
    pub first_cache_miss_reason: String,
    /// Distinguishes omitted cache counters from a measured zero-hit request.
    pub cache_usage_reported: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write_input_tokens: Option<u64>,
}

fn digest(value: &impl Serialize) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(value)?)))
}

impl ModelClient {
    /// Stable, content-free identity for comparing attempts from the same route.
    pub fn cache_scope_fingerprint(&self, request: &ResponseRequest) -> Result<String> {
        let route = (
            &self.config().base_url,
            crate::protocol::codec_for(self.config().wire_mode).name(),
            &request.model,
            request.cache_session,
        );
        match self.model_origin(&request.model) {
            Some(origin) => digest(&(route, origin.provider_id)),
            None => digest(&route),
        }
    }

    /// Measure the effective configuration and protocol-projected tool schemas
    /// through existing SDK adapters. No raw body, key, endpoint or text leaves
    /// this boundary. History ordering is preserved, including equal user text.
    pub fn cache_prefix_diagnostics(
        &self,
        request: &ResponseRequest,
        previous: Option<&CachePrefixDiagnostics>,
    ) -> Result<CachePrefixDiagnostics> {
        let request = self.prepare_response_request(request.clone());
        let instructions = request.instructions.as_deref().unwrap_or_default();
        // This is the existing ContextMeter assembly contract, used by legacy
        // split instructions. Production snapshots already live in input.
        let (stable, dynamic) = instructions
            .split_once(deepagent_core::runtime_snapshot::DYNAMIC_INSTRUCTIONS_BOUNDARY)
            .unwrap_or((instructions, ""));
        let stable_prefix_fingerprint = digest(&stable)?;
        let dynamic_suffix_fingerprint = digest(&(dynamic, &request.input))?;
        let tools = self.project_tool_schemas(&request.model, &request.tools)?;
        let tool_schema_hash = digest(&tools.tools)?;
        let cache_scope_fingerprint = self.cache_scope_fingerprint(&request)?;
        let effort = self.effective_reasoning_effort(&request.model, request.reasoning_effort)?;
        let request_config = (
            self.response_sampling(&request),
            request.temperature,
            request.top_p,
            request.max_output_tokens,
            effort,
            self.wire_reasoning_effort(&request.model, effort)?,
            self.capability(&request.model).thinking,
            &request.tool_choice,
            &request.text,
            request.top_logprobs,
            &request.user,
        );
        let request_config_fingerprint =
            if self.messages_cacheable_system_prefix(&request).is_some() {
                digest(&(&request_config, "messages_ephemeral_system"))?
            } else {
                digest(&request_config)?
            };
        let context_fingerprint = digest(&(
            &cache_scope_fingerprint,
            &request_config_fingerprint,
            &stable_prefix_fingerprint,
            &tool_schema_hash,
            &dynamic_suffix_fingerprint,
            &request.attachment_data_urls,
            &request.image_file_ids,
        ))?;
        let input_item_fingerprints = request
            .input
            .iter()
            .take(MAX_ITEM_HASHES)
            .map(digest)
            .collect::<Result<Vec<_>>>()?;
        let mut evidence = CachePrefixDiagnostics {
            version: 1,
            stable_prefix_fingerprint,
            dynamic_suffix_fingerprint,
            tool_schema_hash,
            context_fingerprint,
            request_config_fingerprint,
            cache_scope_fingerprint,
            input_item_fingerprints,
            input_items: request.input.len(),
            item_hashes_truncated: request.input.len() > MAX_ITEM_HASHES,
            first_changed_item: None,
            local_change_reason: "no_previous_request".into(),
            first_cache_miss_reason: "usage_unavailable".into(),
            cache_usage_reported: false,
            cache_write_input_tokens: None,
        };
        if let Some(old) = previous.filter(|old| old.version == 1) {
            evidence.first_changed_item = old
                .input_item_fingerprints
                .iter()
                .zip(&evidence.input_item_fingerprints)
                .position(|(a, b)| a != b)
                .or_else(|| {
                    (!old.item_hashes_truncated
                        && !evidence.item_hashes_truncated
                        && old.input_items != evidence.input_items)
                        .then_some(old.input_items.min(evidence.input_items))
                });
            evidence.local_change_reason =
                if old.cache_scope_fingerprint != evidence.cache_scope_fingerprint {
                    "cache_scope_changed"
                } else if old.stable_prefix_fingerprint != evidence.stable_prefix_fingerprint {
                    "stable_instructions_changed"
                } else if old.tool_schema_hash != evidence.tool_schema_hash {
                    "tool_schema_changed"
                } else if old.request_config_fingerprint != evidence.request_config_fingerprint {
                    "request_configuration_changed"
                } else if old.context_fingerprint == evidence.context_fingerprint {
                    "identical_request"
                } else if !old.item_hashes_truncated
                    && evidence.input_items > old.input_items
                    && old.input_item_fingerprints.iter().eq(evidence
                        .input_item_fingerprints
                        .iter()
                        .take(old.input_items))
                    && dynamic.is_empty()
                {
                    "history_appended"
                } else {
                    "history_or_dynamic_context_changed"
                }
                .into();
        }
        Ok(evidence)
    }
}

impl CachePrefixDiagnostics {
    pub fn record_usage(&mut self, usage: Option<Usage>, raw: Option<&serde_json::Value>) {
        self.cache_write_input_tokens = raw
            .and_then(|raw| raw.get("cache_creation_input_tokens"))
            .and_then(serde_json::Value::as_u64);
        self.cache_usage_reported = raw.is_some_and(|raw| {
            [
                "/prompt_cache_hit_tokens",
                "/prompt_tokens_details/cached_tokens",
                "/input_tokens_details/cached_tokens",
                "/cache_read_input_tokens",
            ]
            .iter()
            .any(|path| raw.pointer(path).is_some_and(serde_json::Value::is_u64))
        }) || usage
            .is_some_and(|usage| usage.prompt_cache_hit_tokens > 0);
        self.first_cache_miss_reason = match usage {
            None => "usage_unavailable",
            Some(_) if !self.cache_usage_reported => "cache_usage_unavailable",
            Some(usage)
                if usage.prompt_cache_hit_tokens >= usage.prompt_tokens
                    && usage.prompt_tokens > 0 =>
            {
                "no_reported_miss"
            }
            Some(_) => match self.local_change_reason.as_str() {
                "no_previous_request" => "no_previous_local_baseline",
                "identical_request" | "history_appended" => "provider_cache_state_unknown",
                _ => "local_request_changed_provider_boundary_unknown",
            },
        }
        .into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MockTransport, ModelConfig, ToolSchema};
    use deepagent_core::{id::SessionId, message::Message};
    use std::sync::Arc;

    fn client() -> ModelClient {
        ModelClient::new(
            Arc::new(MockTransport::new(vec![])),
            ModelConfig::deepseek("canary-key"),
        )
    }

    #[test]
    fn p4_repeated_text_is_an_append_and_hashes_are_private_and_replayable() {
        let client = client();
        let request = ResponseRequest::new(
            "synthetic",
            vec![Message::system("fixed"), Message::user("same")],
        )
        .with_cache_session(SessionId::nil());
        let first = client.cache_prefix_diagnostics(&request, None).unwrap();
        let saved = serde_json::to_string(&first).unwrap();
        assert!(!saved.contains("canary-key"));
        assert!(!saved.contains("fixed"));
        let restored = serde_json::from_str(&saved).unwrap();
        let mut next = request.clone();
        next.input.push(crate::ResponseInputItem::Message {
            role: "user".into(),
            content: "same".into(),
        });
        let second = client
            .cache_prefix_diagnostics(&next, Some(&restored))
            .unwrap();
        assert_eq!(second.local_change_reason, "history_appended");
        assert_eq!(second.first_changed_item, Some(1));
        assert_eq!(
            first.stable_prefix_fingerprint,
            second.stable_prefix_fingerprint
        );
        assert_ne!(first.context_fingerprint, second.context_fingerprint);
        assert_ne!(
            first.dynamic_suffix_fingerprint,
            second.dynamic_suffix_fingerprint
        );
    }

    #[test]
    fn p4_separates_tool_scope_and_history_changes_without_claiming_upstream_causes() {
        let client = client();
        let request = ResponseRequest::new(
            "synthetic",
            vec![Message::system("fixed"), Message::user("canary-body")],
        );
        let first = client.cache_prefix_diagnostics(&request, None).unwrap();
        let mut changed = request.clone();
        changed.tools.push(ToolSchema::function(
            "test",
            "description",
            serde_json::json!({"type":"object","properties":{}}),
        ));
        assert_eq!(
            client
                .cache_prefix_diagnostics(&changed, Some(&first))
                .unwrap()
                .local_change_reason,
            "tool_schema_changed"
        );
        changed = request.clone().with_cache_session(SessionId::nil());
        assert_eq!(
            client
                .cache_prefix_diagnostics(&changed, Some(&first))
                .unwrap()
                .local_change_reason,
            "cache_scope_changed"
        );
        changed = request.clone();
        changed.input[0] = crate::ResponseInputItem::Message {
            role: "user".into(),
            content: "edited".into(),
        };
        let evidence = client
            .cache_prefix_diagnostics(&changed, Some(&first))
            .unwrap();
        assert_eq!(evidence.first_changed_item, Some(0));
        assert_eq!(
            evidence.local_change_reason,
            "history_or_dynamic_context_changed"
        );
        let mut identical = client
            .cache_prefix_diagnostics(&request, Some(&first))
            .unwrap();
        identical.record_usage(
            Some(Usage {
                prompt_tokens: 100,
                prompt_cache_hit_tokens: 0,
                ..Default::default()
            }),
            Some(&serde_json::json!({"prompt_cache_hit_tokens":0})),
        );
        assert_eq!(
            identical.first_cache_miss_reason,
            "provider_cache_state_unknown"
        );
    }

    #[test]
    fn p4_distinguishes_missing_cache_usage_and_sampling_changes() {
        let client = client();
        let request = ResponseRequest::new("synthetic", vec![Message::user("test")]);
        let first = client.cache_prefix_diagnostics(&request, None).unwrap();
        let mut changed = request.clone();
        changed.temperature = Some(0.25);
        assert_eq!(
            client
                .cache_prefix_diagnostics(&changed, Some(&first))
                .unwrap()
                .local_change_reason,
            "request_configuration_changed"
        );
        let mut evidence = first;
        evidence.record_usage(
            Some(Usage {
                prompt_tokens: 100,
                ..Default::default()
            }),
            Some(&serde_json::json!({"input_tokens":100})),
        );
        assert!(!evidence.cache_usage_reported);
        assert_eq!(evidence.first_cache_miss_reason, "cache_usage_unavailable");
        evidence.record_usage(
            Some(Usage {
                prompt_tokens: 100,
                ..Default::default()
            }),
            Some(&serde_json::json!({"input_tokens_details":{"cached_tokens":0}})),
        );
        assert!(evidence.cache_usage_reported);
        assert_eq!(
            evidence.first_cache_miss_reason,
            "no_previous_local_baseline"
        );
    }

    #[test]
    fn cache_scope_is_stable_per_provider_and_distinct_across_providers() {
        let origin = |provider_id: &str| deepagent_core::event::ModelOrigin {
            provider_id: provider_id.into(),
            model_name: "synthetic".into(),
            protocol: "responses".into(),
        };
        let first = client().with_model_origin(origin("provider-a"));
        let same = client().with_model_origin(origin("provider-a"));
        let other = client().with_model_origin(origin("provider-b"));
        let request = ResponseRequest::new("synthetic", vec![Message::user("test")]);
        assert_eq!(
            first.cache_scope_fingerprint(&request).unwrap(),
            same.cache_scope_fingerprint(&request).unwrap()
        );
        assert_ne!(
            first.cache_scope_fingerprint(&request).unwrap(),
            other.cache_scope_fingerprint(&request).unwrap()
        );
    }
}
