//! Resource protocol methods use the same initialized client, SDK transport,
//! request cancellation and physical generation as tool calls.
use super::*;
use rmcp::model::{
    ListResourceTemplatesResult, ListResourcesResult, ReadResourceResult, Resource,
    ResourceTemplate,
};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

const MAX_PAGES: usize = 100;
const MAX_ITEMS: usize = 2048;
const MAX_CURSOR_BYTES: usize = 65536;
pub(crate) const MAX_RESOURCE_BYTES: usize = 1024 * 1024;

impl McpClient {
    /// Resource capability must be explicitly advertised during initialization.
    pub fn supports_resources(&self) -> bool {
        self.capabilities
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .is_some_and(|caps| caps.resources.is_some())
    }

    pub async fn list_resources_with_context(
        &self,
        context: ToolExecutionContext,
    ) -> Result<Vec<Resource>> {
        self.resource_pages("resources/list", context, |raw| {
            let page: ListResourcesResult = serde_json::from_value(raw)?;
            Ok((page.resources, page.next_cursor))
        })
        .await
    }

    pub async fn list_resource_templates_with_context(
        &self,
        context: ToolExecutionContext,
    ) -> Result<Vec<ResourceTemplate>> {
        self.resource_pages("resources/templates/list", context, |raw| {
            let page: ListResourceTemplatesResult = serde_json::from_value(raw)?;
            Ok((page.resource_templates, page.next_cursor))
        })
        .await
    }

    async fn resource_pages<T: serde::Serialize>(
        &self,
        method: &str,
        context: ToolExecutionContext,
        decode: impl Fn(Value) -> Result<(Vec<T>, Option<String>)>,
    ) -> Result<Vec<T>> {
        let deadline = tokio::time::Instant::now() + context.timeout();
        let generation = self.transport.connection_generation();
        let mut cursor = None;
        let mut seen = HashSet::new();
        let mut items = Vec::new();
        let mut bytes = 0;
        for _ in 0..MAX_PAGES {
            let params = cursor.as_ref().map(|cursor| json!({"cursor":cursor}));
            let raw = self
                .resource_request(method, params, context.clone(), deadline)
                .await?;
            bytes += serde_json::to_vec(&raw)?.len();
            crate::response_budget::check_size(bytes, MAX_RESOURCE_BYTES)?;
            if self.transport.connection_generation() != generation {
                return Err(CoreError::invalid(
                    "MCP resources crossed a physical connection generation; result discarded",
                ));
            }
            let (page, next) = decode(raw)?;
            if page.len() > MAX_ITEMS.saturating_sub(items.len()) {
                return Err(CoreError::invalid(
                    "MCP resources exceeded 2048 catalog entries",
                ));
            }
            items.extend(page);
            let Some(next) = next else {
                return Ok(items);
            };
            if next.len() > MAX_CURSOR_BYTES || !seen.insert(next.clone()) {
                return Err(CoreError::invalid(
                    "MCP resources returned an oversized or repeated pagination cursor",
                ));
            }
            cursor = Some(next);
        }
        Err(CoreError::invalid("MCP resources exceeded 100 pages"))
    }

    pub async fn read_resource_with_context(
        &self,
        uri: &str,
        context: ToolExecutionContext,
    ) -> Result<ReadResourceResult> {
        if uri.is_empty() || uri.len() > MAX_CURSOR_BYTES || uri.chars().any(char::is_control) {
            return Err(CoreError::invalid(
                "resource URI is empty, too large, or contains control characters",
            ));
        }
        let generation = self.transport.connection_generation();
        let deadline = tokio::time::Instant::now() + context.timeout();
        let raw = self
            .resource_request(
                "resources/read",
                Some(json!({"uri":uri})),
                context,
                deadline,
            )
            .await?;
        if self.transport.connection_generation() != generation {
            return Err(CoreError::invalid(
                "MCP resource connection changed; result discarded",
            ));
        }
        decode_bounded(raw)
    }

    async fn resource_request(
        &self,
        method: &str,
        params: Option<Value>,
        context: ToolExecutionContext,
        deadline: tokio::time::Instant,
    ) -> Result<Value> {
        if !self.supports_resources() {
            return Err(CoreError::invalid(
                "MCP server does not advertise resources",
            ));
        }
        if context.is_cancelled() {
            return Err(CoreError::other("MCP resource cancelled before dispatch"));
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(CoreError::other("MCP resource deadline exceeded"));
        }
        tokio::select! {
            biased;
            _=context.cancelled()=>Err(CoreError::other("MCP resource request cancelled")),
            _=tokio::time::sleep_until(deadline)=>Err(CoreError::other("MCP resource deadline exceeded")),
            result=self.call_inner(method,params,Some(context.clone()))=>result,
        }
    }
}

fn decode_bounded<T: DeserializeOwned>(raw: Value) -> Result<T> {
    crate::response_budget::check_size(serde_json::to_vec(&raw)?.len(), MAX_RESOURCE_BYTES)?;
    Ok(serde_json::from_value(raw)?)
}
