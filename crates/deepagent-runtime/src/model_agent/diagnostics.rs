//! Bounded projections of the logical model request and assembled response.
//! Enum fields also constrain re-export from historical diagnostic rows.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exchange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wire: Option<deepagent_models::sdk::WireRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_code: Option<String>,
    pub http_status: Option<u16>,
    pub retry_after_ms: Option<u64>,
    pub duration_ms: u64,
    pub failure: Option<ModelFailureKind>,
    pub stage: Stage,
    pub request: RequestShape,
    pub response: ResponseShape,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    BeforeHeaders,
    Http,
    BeforeOutput,
    Streaming,
    Terminal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestShape {
    pub protocol: Option<deepagent_models::WireMode>,
    pub stream: bool,
    pub instructions_bytes: usize,
    pub max_output_tokens: Option<u32>,
    /// Absent on receipts recorded before fallback tracking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compatible_tools: Option<bool>,
    pub tool_count: usize,
    pub input_count: usize,
    pub input: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResponseShape {
    pub received: bool,
    pub finish_reason: Option<FinishReason>,
    pub output_count: usize,
    pub output: Vec<Item>,
    pub usage: Option<deepagent_models::Usage>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Item {
    Message {
        role: ItemRole,
        bytes: usize,
        attachments: usize,
    },
    Reasoning {
        bytes: usize,
    },
    FunctionCall {
        argument_bytes: usize,
    },
    CustomToolCall {
        argument_bytes: usize,
    },
    FunctionCallOutput,
    CustomToolCallOutput,
    WebSearchCall,
    ToolSearchCall,
    ToolSearchOutput,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemRole {
    User,
    Assistant,
    Developer,
    System,
    Tool,
    Other,
}

fn items(all: &[ResponseInputItem]) -> Vec<Item> {
    use deepagent_core::response_item::ResponseItem::*;
    all.iter()
        .map(|item| match item {
            Message { role, content } | InputMessage { role, content, .. } => Item::Message {
                role: match role.as_str() {
                    "user" => ItemRole::User,
                    "assistant" => ItemRole::Assistant,
                    "developer" => ItemRole::Developer,
                    "system" => ItemRole::System,
                    "tool" => ItemRole::Tool,
                    _ => ItemRole::Other,
                },
                bytes: content.len(),
                attachments: match item {
                    InputMessage { attachments, .. } => attachments.len(),
                    _ => 0,
                },
            },
            Reasoning { content, .. } => Item::Reasoning {
                bytes: content.len(),
            },
            FunctionCall { arguments, .. } => Item::FunctionCall {
                argument_bytes: arguments.len(),
            },
            CustomToolCall { input, .. } => Item::CustomToolCall {
                argument_bytes: input.len(),
            },
            FunctionCallOutput { .. } => Item::FunctionCallOutput,
            CustomToolCallOutput { .. } => Item::CustomToolCallOutput,
            WebSearchCall { .. } => Item::WebSearchCall,
            ToolSearchCall { .. } => Item::ToolSearchCall,
            ToolSearchOutput { .. } => Item::ToolSearchOutput,
        })
        .collect()
}

impl Exchange {
    pub(super) fn capture(
        request: &ResponseRequest,
        sdk: &deepagent_models::sdk::SdkAttemptReceipt,
        result: &Result<Response>,
        elapsed: std::time::Duration,
        activity: bool,
    ) -> Self {
        let response = result.as_ref().ok();
        let output = response.map_or(&[][..], |r| r.output_items.as_slice());
        Self {
            wire: sdk.wire.clone(),
            provider_code: match result {
                Err(CoreError::Provider {
                    code: Some(code), ..
                }) => Some(deepagent_models::sdk::diagnostic_identifier(code).to_owned()),
                _ => None,
            },
            http_status: sdk.http_status,
            retry_after_ms: sdk.retry_after_ms,
            duration_ms: elapsed.as_millis() as u64,
            failure: result.as_ref().err().map(classify_model_error),
            stage: match sdk.http_status {
                _ if response.is_some() => Stage::Terminal,
                Some(400..) => Stage::Http,
                None => Stage::BeforeHeaders,
                _ if activity || sdk.response_bytes > 0 => Stage::Streaming,
                _ => Stage::BeforeOutput,
            },
            request: RequestShape {
                protocol: sdk.protocol,
                // stream_model_attempt always uses create_stream. Each codec enables
                // streaming on its own copy after the logical request was built.
                stream: true,
                instructions_bytes: request.instructions.as_ref().map_or(0, String::len),
                max_output_tokens: request.max_output_tokens,
                compatible_tools: Some(request.uses_compatible_tools()),
                tool_count: request.tools.len(),
                input_count: request.input.len(),
                input: items(&request.input),
            },
            response: ResponseShape {
                received: response.is_some(),
                finish_reason: response.and_then(|r| r.finish_reason),
                output_count: output.len(),
                output: items(output),
                usage: response.and_then(|r| r.usage),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shapes_keep_order_and_lengths_without_names_arguments_or_text() {
        let mut input = vec![
            ResponseInputItem::Message {
                role: "private".into(),
                content: "private".into()
            };
            12
        ];
        input.push(ResponseInputItem::FunctionCall {
            call_id: "private".into(),
            name: "private".into(),
            arguments: "private".into(),
        });
        let shape = serde_json::to_value(items(&input)).unwrap();
        assert_eq!(shape.as_array().unwrap().len(), 13);
        assert_eq!(shape[0]["role"], "other");
        assert_eq!(shape[12]["argument_bytes"], 7);
        assert!(!shape.to_string().contains("private"));
    }
}
