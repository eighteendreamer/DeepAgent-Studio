//! Provider-facing context measurement over the canonical response-item Surface.

use deepagent_core::response_item::ResponseInputItem;
use deepagent_models::ToolSchema;

use crate::{ByteTokenCounter, CacheScope, ContextBlockKind, ContextBlockUsage, TokenCounter};
use std::hash::{Hash, Hasher};

/// Shared assembly boundary; the separator itself remains model-visible.
pub const DYNAMIC_INSTRUCTIONS_BOUNDARY: &str =
    deepagent_core::runtime_snapshot::DYNAMIC_INSTRUCTIONS_BOUNDARY;

/// Token categories used by the context panel and compaction decisions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SurfaceTokenBreakdown {
    /// Pricing provenance, also bound into provider-anchor fingerprints.
    pub source: &'static str,
    pub image_source: &'static str,
    pub instructions: usize,
    pub dynamic_runtime: usize,
    pub messages: usize,
    pub reasoning: usize,
    pub tool_calls: usize,
    pub tool_outputs: usize,
    pub tools: usize,
    /// Subtotals of dynamic_runtime, never added to total() a second time.
    pub skill_catalog: usize,
    pub mcp_instructions: usize,
    pub tool_catalog: usize,
    /// Subtotals of tools, tool_calls and tool_outputs.
    pub mcp_schemas: usize,
    pub skill_schemas: usize,
    pub mcp_interactions: usize,
    pub skill_interactions: usize,
    pub attachments: usize,
}

impl SurfaceTokenBreakdown {
    /// Total estimated tokens in the provider-facing request surface.
    pub const fn total(self) -> usize {
        let text = self.instructions
            + self.dynamic_runtime
            + self.messages
            + self.reasoning
            + self.tool_calls
            + self.tool_outputs
            + self.tools;
        text.saturating_add(self.attachments)
    }
}

/// Measure the same native items that the Responses request serializer sees.
///
/// This deliberately counts tool schemas and provider-native call/output items;
/// a chat-only rendering is not a valid pressure estimate for a stateless model.
pub fn measure_response_surface(
    instructions: Option<&str>,
    items: &[ResponseInputItem],
    tools: &[ToolSchema],
) -> SurfaceTokenBreakdown {
    measure_response_surface_with(&ByteTokenCounter, instructions, items, tools)
}

/// Prepared request with a byte fallback for diagnostics. When an encoder
/// matches, UTF-8 block weights are apportioned to its full-prompt estimate.
pub fn measure_response_request(
    client: &deepagent_models::ModelClient,
    request: &deepagent_models::ResponseRequest,
    image_price: impl FnMut(&deepagent_core::message::MessageAttachment) -> usize,
) -> SurfaceTokenBreakdown {
    measure_routed_request(client, request, image_price, false)
}

/// Shared by dispatch pressure checks and native compaction. When no exact
/// template or remote count is available, both use the same provider-neutral
/// mixed-script estimate.
pub fn measure_budgeted_response_request(
    client: &deepagent_models::ModelClient,
    request: &deepagent_models::ResponseRequest,
    image_price: impl FnMut(&deepagent_core::message::MessageAttachment) -> usize,
) -> SurfaceTokenBreakdown {
    measure_routed_request(client, request, image_price, true)
}

fn measure_routed_request(
    client: &deepagent_models::ModelClient,
    request: &deepagent_models::ResponseRequest,
    image_price: impl FnMut(&deepagent_core::message::MessageAttachment) -> usize,
    use_generic_estimate: bool,
) -> SurfaceTokenBreakdown {
    measure_routed_request_with_count(
        client,
        request,
        image_price,
        use_generic_estimate,
        client.measure_prompt(request),
    )
}

/// Keep exact prompt tokenization off the async executor.
pub async fn measure_response_request_async(
    client: &std::sync::Arc<deepagent_models::ModelClient>,
    request: &deepagent_models::ResponseRequest,
    image_price: impl FnMut(&deepagent_core::message::MessageAttachment) -> usize,
) -> SurfaceTokenBreakdown {
    let count = client.measure_prompt_async(request).await;
    measure_routed_request_with_count(client, request, image_price, false, count)
}

/// Async pricing with the same budget fallback as the synchronous route.
pub async fn measure_budgeted_response_request_async(
    client: &std::sync::Arc<deepagent_models::ModelClient>,
    request: &deepagent_models::ResponseRequest,
    image_price: impl FnMut(&deepagent_core::message::MessageAttachment) -> usize,
) -> SurfaceTokenBreakdown {
    let count = client.measure_prompt_async(request).await;
    measure_routed_request_with_count(client, request, image_price, true, count)
}

fn measure_routed_request_with_count(
    client: &deepagent_models::ModelClient,
    request: &deepagent_models::ResponseRequest,
    mut image_price: impl FnMut(&deepagent_core::message::MessageAttachment) -> usize,
    use_generic_estimate: bool,
    exact: deepagent_core::error::Result<Option<deepagent_models::tokenizer::PromptMeasurement>>,
) -> SurfaceTokenBreakdown {
    let original_request = request;
    let request = client.prepare_response_request(request.clone());
    let counter: &dyn TokenCounter = if use_generic_estimate && matches!(exact, Ok(None)) {
        &crate::tokenizer::GenericTokenEstimate
    } else {
        &ByteTokenCounter
    };
    let mut measured = measure_response_surface_with(
        counter,
        request.instructions.as_deref(),
        &request.input,
        &request.top_level_tools(),
    );
    measured.image_source = client.token_metering(&request.model).image_source();
    measured.attachments = request
        .input
        .iter()
        .flat_map(ResponseInputItem::image_attachments)
        .map(&mut image_price)
        .fold(0usize, usize::saturating_add);
    match exact {
        Ok(Some(count)) => {
            measured.apportion_text_tokens(count.tokens);
            measured.source = count.source;
        }
        Ok(None) => {
            if !use_generic_estimate {
                measured.include_request_byte_estimate(client, original_request);
            }
        }
        Err(_) => {
            // Do not log a converter's input-dependent diagnostic (it may
            // quote prompt/tool data). The fallible model API retains it; this
            // infallible projection visibly reports uncertain fallback.
            measured.source = "utf8_bytes_estimate:offline_prompt_failed";
            measured.include_request_byte_estimate(client, original_request);
            tracing::warn!("offline prompt projection failed; using UTF-8 byte estimate");
        }
    }
    measured
}

/// Measure the routed representation of attachments using the same pricing
/// supplied by request serialization. Non-image file text is already in items.
pub fn measure_response_surface_for_route(
    instructions: Option<&str>,
    items: &[ResponseInputItem],
    tools: &[ToolSchema],
    mut image_price: impl FnMut(&deepagent_core::message::MessageAttachment) -> usize,
) -> SurfaceTokenBreakdown {
    let mut measured = measure_response_surface(instructions, items, tools);
    measured.attachments = items
        .iter()
        .flat_map(ResponseInputItem::image_attachments)
        .map(&mut image_price)
        .fold(0usize, usize::saturating_add);
    measured
}

/// Generic form used by tests and future model-specific token counters.
pub fn measure_response_surface_with<C: TokenCounter + ?Sized>(
    counter: &C,
    instructions: Option<&str>,
    items: &[ResponseInputItem],
    tools: &[ToolSchema],
) -> SurfaceTokenBreakdown {
    let (stable, dynamic) = instructions
        .unwrap_or("")
        .split_once(DYNAMIC_INSTRUCTIONS_BOUNDARY)
        .unwrap_or((instructions.unwrap_or(""), ""));
    let mut out = SurfaceTokenBreakdown {
        source: counter.source(),
        instructions: counter.count(stable) + if stable.is_empty() { 0 } else { 4 },
        dynamic_runtime: counter.count(dynamic)
            + if dynamic.is_empty() {
                0
            } else {
                counter.count(DYNAMIC_INSTRUCTIONS_BOUNDARY)
            },
        tools: if tools.is_empty() {
            0
        } else {
            serde_json::to_string(tools)
                .ok()
                .map_or(0, |text| counter.count(&text))
        },
        ..SurfaceTokenBreakdown::default()
    };

    let mut calls = std::collections::HashMap::new();
    for tool in tools {
        let field = match tool.function.name.as_str() {
            "skill" | "skill_search" | "skill_resource" => &mut out.skill_schemas,
            name if name.starts_with("mcp__") => &mut out.mcp_schemas,
            _ => continue,
        };
        *field += counter.count(&serde_json::to_string(tool).unwrap_or_default());
    }
    for item in items {
        let before = out.tool_calls + out.tool_outputs;
        match item {
            ResponseInputItem::Message { content, .. } => {
                if let Some(snapshot) =
                    deepagent_core::runtime_snapshot::RuntimeSnapshot::from_item(item)
                {
                    out.dynamic_runtime += counter.count(content) + 8;
                    for (key, value) in snapshot.section_contents() {
                        match key.as_str() {
                            "deepagent.mcp_instructions" => {
                                out.mcp_instructions += counter.count(&value)
                            }
                            "deepagent.deferred_tool_catalog" => {
                                out.tool_catalog += counter.count(&value)
                            }
                            key if key.starts_with("deepagent.skill_catalog.") => {
                                out.skill_catalog += counter.count(&value)
                            }
                            _ => {}
                        }
                    }
                    continue;
                }
                out.messages += counter.count(content) + 8;
            }
            ResponseInputItem::InputMessage {
                content,
                attachments,
                ..
            } => {
                out.messages += counter.count(content) + 8;
                // Attachment references are not wire text. Their routed cost is
                // supplied by the request projector instead of counting paths.
                let _ = attachments;
            }
            ResponseInputItem::Reasoning {
                content,
                responses_replay,
                ..
            } => {
                // Price the replay surface actually sent by Responses, not its
                // derived display text. Opaque bytes are only a local budget
                // estimate; provider usage remains the calibration authority.
                let replay = responses_replay
                    .as_ref()
                    .and_then(|replay| serde_json::to_string(replay).ok());
                out.reasoning += counter.count(replay.as_deref().unwrap_or(content)) + 4;
            }
            ResponseInputItem::FunctionCall {
                name, arguments, ..
            } => {
                out.tool_calls += counter.count(name) + counter.count(arguments) + 4;
            }
            ResponseInputItem::CustomToolCall { name, input, .. } => {
                out.tool_calls += counter.count(name) + counter.count(input) + 4;
            }
            ResponseInputItem::FunctionCallOutput { output, .. }
            | ResponseInputItem::CustomToolCallOutput { output, .. } => {
                out.tool_outputs += counter.count(&output.text()) + 4;
            }
            ResponseInputItem::WebSearchCall { action, status, .. } => {
                out.tool_calls += 4
                    + counter.count(status)
                    + action
                        .as_ref()
                        .and_then(|value| serde_json::to_string(value).ok())
                        .map_or(0, |text| counter.count(&text));
            }
            ResponseInputItem::ToolSearchCall { .. } => {
                out.tool_calls +=
                    4 + counter.count(&serde_json::to_string(item).unwrap_or_default());
            }
            ResponseInputItem::ToolSearchOutput { .. } => {
                out.tool_outputs +=
                    4 + counter.count(&serde_json::to_string(item).unwrap_or_default());
            }
        }
        let name = match item {
            ResponseInputItem::FunctionCall { call_id, name, .. }
            | ResponseInputItem::CustomToolCall { call_id, name, .. } => {
                calls.insert(call_id, name.as_str());
                Some(name.as_str())
            }
            ResponseInputItem::FunctionCallOutput { call_id, .. }
            | ResponseInputItem::CustomToolCallOutput { call_id, .. } => calls.remove(call_id),
            _ => None,
        };
        let cost = out.tool_calls + out.tool_outputs - before;
        match name {
            Some("skill" | "skill_search" | "skill_resource") => out.skill_interactions += cost,
            Some(name) if name.starts_with("mcp__") => out.mcp_interactions += cost,
            _ => {}
        }
    }
    out
}

/// Provider prompt usage calibrated against exactly the surface sent with it.
/// A header/tool change invalidates calibration, while appends and replacements
/// use a signed surface delta. No independent history or persistence lives here.
#[derive(Debug, Default)]
pub struct ContextMeter {
    anchor: Option<(u64, usize, usize)>, // header fingerprint, local cost, provider cost
}

impl ContextMeter {
    pub fn request_fingerprint(
        model: &str,
        instructions: Option<&str>,
        tools: &[ToolSchema],
    ) -> u64 {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        model.hash(&mut hash);
        instructions.hash(&mut hash);
        serde_json::to_string(tools)
            .unwrap_or_default()
            .hash(&mut hash);
        hash.finish()
    }

    pub fn anchor(&mut self, fingerprint: u64, surface_tokens: usize, prompt_tokens: usize) {
        self.anchor = Some((fingerprint, surface_tokens, prompt_tokens));
    }

    pub fn invalidate(&mut self) {
        self.anchor = None;
    }

    pub fn projected_tokens(&self, fingerprint: u64, surface: SurfaceTokenBreakdown) -> usize {
        self.projection(fingerprint, surface).0
    }

    pub fn projection(
        &self,
        fingerprint: u64,
        surface: SurfaceTokenBreakdown,
    ) -> (usize, crate::pack::ProjectionSource) {
        use crate::pack::ProjectionSource;
        let current = surface.total();
        match self.anchor {
            Some((key, local, measured)) if key == fingerprint => (
                (measured as i128 + current as i128 - local as i128).max(0) as usize,
                ProjectionSource::ProviderCalibrated,
            ),
            _ => (current, ProjectionSource::LocalEstimate),
        }
    }
}

impl SurfaceTokenBreakdown {
    fn include_request_byte_estimate(
        &mut self,
        client: &deepagent_models::ModelClient,
        request: &deepagent_models::ResponseRequest,
    ) {
        if let Ok(bytes) = client.response_prompt_byte_estimate(request) {
            self.apportion_text_tokens(bytes.max(self.total().saturating_sub(self.attachments)));
        }
    }

    fn apportion_text_tokens(&mut self, tokens: usize) {
        let total = self.total().saturating_sub(self.attachments);
        for field in [
            &mut self.skill_catalog,
            &mut self.mcp_instructions,
            &mut self.tool_catalog,
            &mut self.mcp_schemas,
            &mut self.skill_schemas,
            &mut self.mcp_interactions,
            &mut self.skill_interactions,
        ] {
            *field = ((*field as u128 * tokens as u128) / total.max(1) as u128) as usize;
        }
        let fields = [
            &mut self.instructions,
            &mut self.dynamic_runtime,
            &mut self.messages,
            &mut self.reasoning,
            &mut self.tool_calls,
            &mut self.tool_outputs,
            &mut self.tools,
        ];
        let mut apportioned = 0;
        for field in fields {
            *field = if total == 0 {
                0
            } else {
                ((*field as u128 * tokens as u128) / total as u128) as usize
            };
            apportioned += *field;
        }
        // Includes BOS/assistant prefix even when the instructions are empty.
        self.instructions += tokens.saturating_sub(apportioned);
    }

    fn pricing_source(self) -> &'static str {
        if self.source.is_empty() {
            "surface_meter"
        } else {
            self.source
        }
    }

    /// Partition the calibrated total using the same measurement as pressure
    /// management. Integer remainder is assigned to the final nonempty block.
    pub fn blocks(self, projected: usize) -> Vec<ContextBlockUsage> {
        let groups = [
            (ContextBlockKind::StablePrefix, self.instructions),
            (ContextBlockKind::DynamicRuntime, self.dynamic_runtime),
            (ContextBlockKind::ToolSchemas, self.tools),
            (
                ContextBlockKind::RecentConversation,
                self.messages + self.reasoning + self.tool_calls,
            ),
            (ContextBlockKind::ToolResultRefs, self.tool_outputs),
            (ContextBlockKind::Attachments, self.attachments),
        ];
        let total = self.total();
        if total == 0 {
            return if projected == 0 {
                Vec::new()
            } else {
                vec![ContextBlockUsage {
                    name: ContextBlockKind::Other.label().into(),
                    kind: ContextBlockKind::Other,
                    tokens: projected,
                    cache_scope: CacheScope::Dynamic,
                    source: self.pricing_source().into(),
                }]
            };
        }
        let mut blocks: Vec<_> = groups
            .into_iter()
            .filter(|(_, tokens)| *tokens > 0)
            .map(|(kind, tokens)| ContextBlockUsage {
                name: kind.label().into(),
                kind,
                tokens: ((tokens as u128 * projected as u128) / total as u128) as usize,
                cache_scope: if matches!(
                    kind,
                    ContextBlockKind::StablePrefix | ContextBlockKind::ToolSchemas
                ) {
                    CacheScope::StablePrefix
                } else {
                    CacheScope::Dynamic
                },
                source: if kind == ContextBlockKind::Attachments && !self.image_source.is_empty() {
                    self.image_source.into()
                } else {
                    self.pricing_source().into()
                },
            })
            .collect();
        let remainder = projected.saturating_sub(blocks.iter().map(|block| block.tokens).sum());
        if let Some(last) = blocks.last_mut() {
            last.tokens += remainder;
        }
        blocks
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deepagent_core::response_item::ResponseInputItem;

    #[test]
    fn catalog_subtotals_track_only_host_sections_without_double_counting() {
        let snapshot = deepagent_core::runtime_snapshot::RuntimeSnapshot {
            version: 2,
            series: 1,
            revision: 1,
            stable_rules_sha256: "a".repeat(64),
            context: String::new(),
        }
        .with_sections(
            true,
            std::collections::BTreeMap::from([
                ("deepagent.skill_catalog.0".into(), Some("skill".into())),
                ("deepagent.mcp_instructions".into(), Some("server".into())),
                (
                    "deepagent.deferred_tool_catalog".into(),
                    Some("tools".into()),
                ),
            ]),
        );
        let surface = measure_response_surface(None, &[snapshot.to_item()], &[]);
        assert!(
            surface.skill_catalog > 0 && surface.mcp_instructions > 0 && surface.tool_catalog > 0
        );
        assert_eq!(surface.total(), surface.dynamic_runtime);
        let mut items = Vec::new();
        let mut tools = Vec::new();
        for name in ["skill", "skill_resource", "mcp__test__lookup"] {
            tools.push(ToolSchema::function(
                name,
                "test",
                serde_json::json!({"type":"object"}),
            ));
            items.push(ResponseInputItem::FunctionCall {
                call_id: name.into(),
                name: name.into(),
                arguments: "{}".into(),
            });
        }
        for name in ["mcp__test__lookup", "skill_resource", "skill"] {
            items.push(ResponseInputItem::FunctionCallOutput {
                call_id: name.into(),
                output: "test".into(),
            });
        }
        let costs = measure_response_surface(None, &items, &tools);
        assert!(costs.skill_schemas > 0 && costs.mcp_schemas > 0);
        assert_eq!(
            costs.skill_interactions + costs.mcp_interactions,
            costs.tool_calls + costs.tool_outputs
        );
    }

    #[test]
    fn provider_anchor_tracks_appends_replacements_and_header_changes() {
        let mut meter = ContextMeter::default();
        let initial = SurfaceTokenBreakdown {
            messages: 100,
            tools: 50,
            ..Default::default()
        };
        meter.anchor(1, initial.total(), 200);
        let grown = SurfaceTokenBreakdown {
            messages: 140,
            tools: 50,
            tool_outputs: 80,
            ..Default::default()
        };
        assert_eq!(meter.projected_tokens(1, grown), 320);
        let pruned = SurfaceTokenBreakdown {
            tool_outputs: 10,
            ..grown
        };
        assert_eq!(meter.projected_tokens(1, pruned), 250);
        assert_eq!(
            meter.projected_tokens(2, pruned),
            pruned.total(),
            "changed tools/header invalidate the anchor"
        );
        assert_eq!(
            pruned
                .blocks(250)
                .iter()
                .map(|block| block.tokens)
                .sum::<usize>(),
            250
        );
        assert_eq!(
            pruned
                .blocks(3)
                .iter()
                .map(|block| block.tokens)
                .sum::<usize>(),
            3
        );
    }

    #[test]
    fn native_arguments_alone_can_exceed_a_pressure_threshold() {
        let items = vec![ResponseInputItem::FunctionCall {
            call_id: "c1".into(),
            name: "execute".into(),
            arguments: "x".repeat(20_000),
        }];
        assert!(measure_response_surface(None, &items, &[]).total() > 4_000);
    }

    #[test]
    fn h168_snapshot_envelope_and_body_are_metered_as_dynamic_not_history() {
        let item = deepagent_core::runtime_snapshot::RuntimeSnapshot {
            version: 1,
            series: 1,
            revision: 1,
            stable_rules_sha256: "a".repeat(64),
            context: "environment".repeat(20),
        }
        .to_item();
        let ResponseInputItem::Message { content, .. } = &item else {
            unreachable!()
        };
        let expected = ByteTokenCounter.count(content) + 8;
        let measured = measure_response_surface(Some("stable"), &[item], &[]);
        assert_eq!(measured.dynamic_runtime, expected);
        assert_eq!(measured.messages, 0);
        assert!(measured.instructions > 0);
    }

    #[test]
    fn routed_attachment_costs_replace_reference_metadata() {
        let items = vec![ResponseInputItem::InputMessage {
            role: "user".into(),
            content: "look".into(),
            attachments: vec![deepagent_core::message::MessageAttachment {
                sha256: None,
                id: "image-1".into(),
                kind: "image".into(),
                media_type: Some("image/png".into()),
                path: Some("ignored-path".repeat(100)),
            }],
        }];
        let measured = measure_response_surface_for_route(None, &items, &[], |_| 1024);
        assert_eq!(measured.attachments, 1024);
        let text_only = measure_response_surface_for_route(None, &items, &[], |_| 0);
        assert_eq!(measured.total() - text_only.total(), 1024);
    }

    #[test]
    fn native_calls_outputs_and_tools_are_counted() {
        let items = vec![
            ResponseInputItem::Message {
                role: "user".into(),
                content: "goal".into(),
            },
            ResponseInputItem::FunctionCall {
                call_id: "c1".into(),
                name: "read_file".into(),
                arguments: "{\"path\":\"large\"}".into(),
            },
            ResponseInputItem::FunctionCallOutput {
                call_id: "c1".into(),
                output: "tool output".into(),
            },
        ];
        let tools = vec![ToolSchema::function(
            "read_file",
            "Read a file",
            serde_json::json!({"type":"object"}),
        )];
        let breakdown = measure_response_surface(Some("rules"), &items, &tools);
        assert!(breakdown.instructions > 0);
        assert!(breakdown.messages > 0);
        assert!(breakdown.tool_calls > 0);
        assert!(breakdown.tool_outputs > 0);
        assert!(breakdown.tools > 0);
        assert_eq!(
            breakdown.total(),
            breakdown.instructions
                + breakdown.dynamic_runtime
                + breakdown.messages
                + breakdown.reasoning
                + breakdown.tool_calls
                + breakdown.tool_outputs
                + breakdown.tools
                + breakdown.attachments
        );
    }

    #[test]
    fn h127_tool_image_occurrences_share_the_user_image_price_boundary() {
        use deepagent_core::message::MessageAttachment;
        use deepagent_core::tool_content::{ToolResultBody, ToolResultPart};
        let image = MessageAttachment {
            id: "shared".into(),
            kind: "image".into(),
            media_type: Some("image/png".into()),
            path: Some("metadata-not-wire".repeat(200)),
            sha256: Some("a".repeat(64)),
        };
        let body = ToolResultBody::Parts(vec![
            ToolResultPart::Text {
                text: "tool text".into(),
            },
            ToolResultPart::Image {
                attachment: image.clone(),
            },
            ToolResultPart::Image { attachment: image },
        ]);
        let input = vec![
            ResponseInputItem::FunctionCallOutput {
                call_id: "function".into(),
                output: body.clone(),
            },
            ResponseInputItem::CustomToolCallOutput {
                call_id: "custom".into(),
                output: body,
            },
        ];
        let mut occurrences = 0;
        let priced = measure_response_surface_for_route(None, &input, &[], |_| {
            occurrences += 1;
            1024
        });
        assert_eq!(
            occurrences, 4,
            "every occurrence costs input tokens, even if it shares bytes"
        );
        assert_eq!(priced.attachments, 4096);
        assert_eq!(
            priced.tool_outputs,
            measure_response_surface(
                None,
                &[
                    ResponseInputItem::FunctionCallOutput {
                        call_id: "one".into(),
                        output: "tool text".into()
                    },
                    ResponseInputItem::FunctionCallOutput {
                        call_id: "two".into(),
                        output: "tool text".into()
                    }
                ],
                &[]
            )
            .tool_outputs
        );
    }
}
