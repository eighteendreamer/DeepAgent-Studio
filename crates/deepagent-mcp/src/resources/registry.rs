use super::*;
use rmcp::model::{ReadResourceResult, Resource, ResourceTemplate};

impl McpRegistry {
    /// A ready snapshot is enough for tool preparation; no discovery I/O here.
    pub fn resource_server_names(&self) -> Vec<String> {
        self.servers
            .iter()
            .filter(|(_, s)| {
                s.discovery_status().is_discoverable() && s.client.supports_resources()
            })
            .map(|(name, _)| name.clone())
            .collect()
    }

    fn resource_client(&self, name: &str) -> Result<&McpClient> {
        let server = self
            .servers
            .get(name)
            .ok_or_else(|| CoreError::not_found("MCP resource server"))?;
        if !server.client.connection_status().is_discoverable() {
            return Err(CoreError::other(
                "MCP resource server is unavailable; explicit lifecycle retry required",
            ));
        }
        Ok(&server.client)
    }

    pub async fn list_resources_with_context(
        &self,
        server: &str,
        context: ToolExecutionContext,
    ) -> Result<Vec<Resource>> {
        self.resource_client(server)?
            .list_resources_with_context(context)
            .await
    }
    pub async fn list_resource_templates_with_context(
        &self,
        server: &str,
        context: ToolExecutionContext,
    ) -> Result<Vec<ResourceTemplate>> {
        self.resource_client(server)?
            .list_resource_templates_with_context(context)
            .await
    }
    pub async fn read_resource_with_context(
        &self,
        server: &str,
        uri: &str,
        context: ToolExecutionContext,
    ) -> Result<ReadResourceResult> {
        self.resource_client(server)?
            .read_resource_with_context(uri, context)
            .await
    }
}
