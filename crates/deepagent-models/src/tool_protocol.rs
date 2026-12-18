//! Route-local projection. Persistent calls and permission checks use host names.
use crate::{ModelClient, ResponseInputItem, ResponseRequest, ToolProtocol, ToolSchema, WireMode};
use deepagent_core::error::{CoreError, Result};
use deepagent_core::response_item::ToolSearchExecution;
use serde_json::Value;
use std::collections::BTreeSet;

pub(crate) fn split_name(name: &str) -> Option<(&str, &str)> {
    let rest = name.strip_prefix("mcp__")?;
    let (server, local) = rest.split_once("__")?;
    let ambiguous = |part: &str| {
        part.is_empty() || part.starts_with('_') || part.ends_with('_') || part.contains("__")
    };
    if server == "alias_v1" || ambiguous(server) || ambiguous(local) {
        return None;
    }
    Some((&name[..5 + server.len()], local))
}

impl ToolProtocol {
    /// Exact first-party deployments only. Never infer a contract from a
    /// model prefix, a provider display name, or a compatible gateway.
    pub fn official_route(base_url: &str, mode: WireMode, model: &str) -> Option<Self> {
        match (base_url.trim_end_matches('/'), mode, model) {
            // https://developers.openai.com/api/docs/guides/tools-tool-search
            (
                "https://api.openai.com/v1",
                WireMode::Responses,
                "gpt-5.4" | "gpt-5.5" | "gpt-6.3-astra",
            ) => Some(Self {
                native_search: true,
                namespaces: true,
                tool_update: Some(crate::ToolUpdate::AdditionOnly),
                ..Self::default()
            }),
            // https://platform.claude.com/docs/en/agents-and-tools/tool-use/tool-search-tool
            (
                "https://api.anthropic.com" | "https://api.anthropic.com/v1",
                WireMode::Messages,
                "claude-opus-4-6" | "claude-opus-4-7" | "claude-opus-4-8" | "claude-sonnet-4-6"
                | "claude-sonnet-5" | "claude-sonnet-5-5" | "claude-haiku-5-5" | "claude-opus-5-5",
            ) => Some(Self {
                messages_tool_reference: true,
                tool_update: Some(crate::ToolUpdate::AdditionOnly),
                ..Self::default()
            }),
            _ => None,
        }
    }

    pub(crate) fn has_budget(&self) -> bool {
        self.max_schema_bytes.is_some() || self.max_total_bytes.is_some()
    }

    pub(crate) fn adapt(&self, tools: &mut [ToolSchema]) {
        if let Some(limit) = self.max_description_chars {
            for tool in tools {
                let text = &mut tool.function.description;
                if let Some((end, _)) = text.char_indices().nth(limit) {
                    text.truncate(end);
                }
            }
        }
    }

    pub(crate) fn check_budget(&self, groups: &[&[Value]]) -> Result<()> {
        if !self.has_budget() {
            return Ok(());
        }
        let mut total = 0usize;
        for group in groups.iter().filter(|g| !g.is_empty()) {
            if self.max_total_bytes.is_some() {
                total = total.saturating_add(serde_json::to_vec(group)?.len());
            }
            if let Some(max) = self.max_schema_bytes {
                for tool in group.iter() {
                    let members = tool
                        .get("tools")
                        .and_then(Value::as_array)
                        .filter(|_| tool["type"] == "namespace")
                        .map_or(std::slice::from_ref(tool), Vec::as_slice);
                    for member in members {
                        if serde_json::to_vec(member)?.len() > max {
                            return Err(CoreError::invalid(
                                "provider tool schema exceeds max_schema_bytes",
                            ));
                        }
                    }
                }
            }
        }
        if self.max_total_bytes.is_some_and(|max| total > max) {
            return Err(CoreError::invalid(
                "provider tool catalog exceeds max_total_bytes",
            ));
        }
        Ok(())
    }
}

impl ModelClient {
    fn request_policy(&self, request: &ResponseRequest) -> ToolProtocol {
        let mut policy = self.tool_policy(&request.model, request.tool_choice.as_ref());
        if request.compatible_tools {
            policy.native_search = false;
            policy.namespaces = false;
            policy.messages_tool_reference = false;
            policy.tool_update = Some(crate::ToolUpdate::LeadingOnly);
        }
        policy
    }

    /// The runtime still owns cancellation, attempt admission, usage and retry limits.
    pub fn retry_with_compatible_tools(
        &self,
        request: &mut ResponseRequest,
        error: &CoreError,
    ) -> bool {
        if request.compatible_tools
            || !matches!(error, CoreError::Provider {
            status:Some(400 | 422),message,..} if message == "unsupported tool protocol extension")
        {
            return false;
        }
        let policy = self.request_policy(request);
        let supported = (policy.native_search
            && request
                .tools
                .iter()
                .any(|t| t.kind == "function" && t.function.name == "tool_search"))
            || (policy.namespaces
                && request
                    .tools
                    .iter()
                    .any(|t| split_name(&t.function.name).is_some()))
            || (policy.messages_tool_reference
                && crate::protocol::has_messages_references(request));
        if !supported || request.tools.iter().any(|t| t.kind == "tool_search") {
            return false;
        }
        request.compatible_tools = true;
        tracing::warn!(wire_mode=?self.config().wire_mode, "provider rejected tool extension; retrying with function tools");
        true
    }

    pub(crate) fn tool_policy(&self, model: &str, choice: Option<&Value>) -> ToolProtocol {
        let capability = self.capability(model);
        let config = self.config();
        let declared = capability
            .tool_protocol
            .or_else(|| ToolProtocol::official_route(&config.base_url, config.wire_mode, model));
        let mut policy = crate::protocol::codec_for(config.wire_mode)
            .tool_contract(declared.unwrap_or_default());
        if !capability.supports_tools
            || choice
                .or(self.config().defaults.tool_choice.as_ref())
                .is_some_and(Value::is_object)
        {
            policy.native_search = false;
            policy.namespaces = false;
            policy.messages_tool_reference = false;
            policy.tool_update = Some(crate::ToolUpdate::LeadingOnly);
        }
        policy
    }

    /// Build an attempt-local view. Never edit the stored conversation or tool registry.
    pub(crate) fn prepare_tools(&self, request: &mut ResponseRequest) {
        let policy = self.request_policy(request);
        request.tool_protocol = policy;
        policy.adapt(&mut request.tools);
        let capability = self.capability(&request.model);
        if !capability.supports_tools {
            request.tools.clear();
        }
        if self.config().wire_mode != WireMode::Responses || request.compatible_tools {
            // Hosted discovery has no host call id. Replaying it as a local
            // invocation would invent an action and export a foreign catalog.
            request.input.retain(|item| {
                !matches!(
                    item,
                    ResponseInputItem::ToolSearchCall {
                        execution: ToolSearchExecution::Server,
                        ..
                    } | ResponseInputItem::ToolSearchOutput {
                        execution: ToolSearchExecution::Server,
                        ..
                    } | ResponseInputItem::WebSearchCall { .. }
                )
            });
        }
        if !policy.native_search {
            // Keep legacy native Responses history when there is no route
            // declaration. Explicit native tools own their original protocol.
            let explicit = request.tools.iter().any(|t| t.kind == "tool_search");
            if self.config().wire_mode != WireMode::Responses
                || !capability.supports_tools
                || (capability.tool_protocol.is_some() && !explicit)
                || request
                    .tools
                    .iter()
                    .any(|t| t.kind == "function" && t.function.name == "tool_search")
            {
                for item in &mut request.input {
                    *item = match item {
                        ResponseInputItem::ToolSearchCall {
                            execution: ToolSearchExecution::Client,
                            call_id: Some(id),
                            arguments,
                            ..
                        } => ResponseInputItem::FunctionCall {
                            call_id: id.clone(),
                            name: "tool_search".into(),
                            arguments: arguments.to_string(),
                        },
                        ResponseInputItem::ToolSearchOutput {
                            execution: ToolSearchExecution::Client,
                            call_id: Some(id),
                            status,
                            tools,
                            ..
                        } => {
                            let loaded = tools
                                .iter()
                                .filter_map(|tool| tool["name"].as_str())
                                .filter(|name| {
                                    request.tools.iter().any(|t| t.function.name == *name)
                                })
                                .collect::<Vec<_>>();
                            ResponseInputItem::FunctionCallOutput {
                                call_id: id.clone(),
                                output: serde_json::json!({"status":status,"loaded":loaded})
                                    .to_string()
                                    .into(),
                            }
                        }
                        _ => continue,
                    };
                }
            }
            return;
        }
        // Retain definitions only while currently granted and unchanged. The first
        // surviving search owns the definition so later searches do not churn the prefix.
        let mut loaded = BTreeSet::new();
        for item in &mut request.input {
            if let ResponseInputItem::ToolSearchOutput {
                execution: ToolSearchExecution::Client,
                tools,
                status,
                ..
            } = item
            {
                tools.retain_mut(|value| {
                    let Some(name) = value["name"].as_str() else {return false};
                    let Some(current) = request.tools.iter().find(|tool|
                        tool.kind == "function" && tool.function.name == name) else {return false};
                    if name == "tool_search" || status != "completed" || value["type"] != "function"
                        || current.function.parameters != value["parameters"] || !loaded.insert(name.to_owned()) {
                        return false;
                    }
                    *value = serde_json::json!({"type":"function","name":current.function.name,
                        "description":current.function.description,"parameters":current.function.parameters});
                    true
                });
            }
        }
    }

    /// Match wire schemas to their original registry definitions, even after
    /// description limits and native search move definitions into input items.
    pub fn project_request_tools<'a>(
        &self,
        request: &'a ResponseRequest,
    ) -> Result<(
        std::borrow::Cow<'a, [ToolSchema]>,
        crate::ProviderToolSchemas,
    )> {
        let policy = self.request_policy(request);
        if !self.capability(&request.model).supports_tools {
            return Ok((
                std::borrow::Cow::Borrowed(&[]),
                self.project_with_policy(&request.model, &[], policy)?,
            ));
        }
        if (!policy.native_search && !policy.messages_tool_reference && !policy.has_budget())
            || !request
                .input
                .iter()
                .any(|v| matches!(v, ResponseInputItem::ToolSearchOutput { .. }) ||
                    (policy.messages_tool_reference && matches!(v, ResponseInputItem::FunctionCall {name,..} if name=="tool_search")))
        {
            return Ok((
                std::borrow::Cow::Borrowed(&request.tools),
                self.project_with_policy(&request.model, &request.tools, policy)?,
            ));
        }
        // Do not copy message bodies, attachment payloads or the Chat snapshot.
        let mut prepared = ResponseRequest::from_response_items(&request.model, None, vec![]);
        prepared.tools = request.tools.clone();
        prepared.tool_choice = request.tool_choice.clone();
        prepared.compatible_tools = request.compatible_tools;
        let mut searches = BTreeSet::new();
        prepared.input = request
            .input
            .iter()
            .filter(|item| match item {
                ResponseInputItem::ToolSearchOutput { .. }
                | ResponseInputItem::ToolSearchCall { .. } => true,
                ResponseInputItem::FunctionCall { name, call_id, .. }
                    if policy.messages_tool_reference && name == "tool_search" =>
                {
                    searches.insert(call_id);
                    true
                }
                ResponseInputItem::FunctionCallOutput { call_id, .. } => searches.contains(call_id),
                _ => false,
            })
            .cloned()
            .collect();
        self.prepare_tools(&mut prepared);
        let top = prepared.top_level_tools();
        let wire = self.project_prepared_tools(&prepared, &top)?;
        let names = top
            .iter()
            .map(|t| &t.function.name)
            .collect::<BTreeSet<_>>();
        let source = request
            .tools
            .iter()
            .filter(|t| names.contains(&t.function.name))
            .cloned()
            .collect();
        Ok((std::borrow::Cow::Owned(source), wire))
    }

    pub(crate) fn project_prepared_tools(
        &self,
        request: &ResponseRequest,
        top: &[ToolSchema],
    ) -> Result<crate::ProviderToolSchemas> {
        let policy = request.tool_protocol;
        let mut wire = self.project_with_policy(&request.model, top, policy)?;
        if policy.messages_tool_reference {
            crate::protocol::project_messages_references(request, &mut wire.tools);
            policy.check_budget(&[&wire.tools])?;
        }
        if policy.has_budget() && self.config().wire_mode == WireMode::Responses {
            crate::protocol::check_search_budget(policy, &wire.tools, &request.input)?;
        }
        Ok(wire)
    }
}

impl ResponseRequest {
    /// Definitions sent at the top level after the routed request is prepared.
    pub fn top_level_tools(&self) -> std::borrow::Cow<'_, [ToolSchema]> {
        if !self.tool_protocol.native_search {
            return std::borrow::Cow::Borrowed(&self.tools);
        }
        let loaded = self
            .input
            .iter()
            .filter_map(|item| match item {
                ResponseInputItem::ToolSearchOutput {
                    execution: ToolSearchExecution::Client,
                    tools,
                    ..
                } => Some(tools),
                _ => None,
            })
            .flatten()
            .filter_map(|t| t["name"].as_str())
            .collect::<BTreeSet<_>>();
        if loaded.is_empty() {
            return std::borrow::Cow::Borrowed(&self.tools);
        }
        std::borrow::Cow::Owned(
            self.tools
                .iter()
                .filter(|t| !loaded.contains(t.function.name.as_str()))
                .cloned()
                .collect(),
        )
    }
}
