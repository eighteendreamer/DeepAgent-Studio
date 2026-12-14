use super::*;
use deepagent_core::redaction::scrub_secrets_value;
use serde::Serialize;

const BRIDGE: &str = include_str!("workspace_browser_webmcp.js");

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Registration {
    #[serde(rename = "ref")]
    reference: String,
    name: String,
    description: String,
    schema: Value,
    #[serde(skip)]
    generation: u64,
    #[serde(skip)]
    url: String,
}

// Limit untrusted, page-provided schemas to local, non-recursive JSON constraints.
// In particular never resolve a reference or execute a page-supplied regex.
fn local_schema(value: &Value, depth: usize) -> bool {
    depth <= 5
        && value.as_object().is_some_and(|object| {
            object.iter().all(|(key, v)| match key.as_str() {
                "properties" => v.as_object().is_some_and(|properties| {
                    properties
                        .values()
                        .all(|item| local_schema(item, depth + 1))
                }),
                "items" => local_schema(v, depth + 1),
                "additionalProperties" => v.is_boolean(),
                "type" | "required" | "title" | "description" | "enum" | "const" | "default"
                | "minimum" | "maximum" | "minLength" | "maxLength" | "minItems" | "maxItems" => {
                    true
                }
                _ => false,
            })
        })
}

impl Registration {
    fn supported(&self) -> bool {
        self.schema["type"] == "object"
            && self.schema.to_string().len() <= 4096
            && deepagent_tools::validate_tool_name(&self.name).is_ok()
            && local_schema(&self.schema, 0)
            && deepagent_tools::validate_tool_schema(&self.name, &self.schema).is_ok()
    }
}

fn script(origin: &str, request: Value) -> String {
    let origin = json!(origin);
    format!(
        "location.origin === {origin} ? ({BRIDGE})({request}) : ({{error:'Browser page changed'}})"
    )
}

// Dropping execute() on timeout or turn cancellation must abort the page job too.
struct AbortJob<'a>(&'a Webview, Option<String>);
impl Drop for AbortJob<'_> {
    fn drop(&mut self) {
        if let Some(code) = self.1.take() {
            let _ = self.0.eval(code);
        }
    }
}

impl BrowserTool {
    pub(super) fn registered(
        &self,
        reference: &str,
        input: &Value,
        url: &Url,
        generation: u64,
    ) -> deepagent_core::Result<String> {
        let catalog = self.catalog.lock().map_err(core_error)?;
        let tool = catalog
            .get(reference)
            .filter(|tool| tool.url == url.as_str() && tool.generation == generation)
            .ok_or_else(|| CoreError::invalid("WebMCP registration expired; list tools again"))?;
        if !input.is_object()
            || input.to_string().len() > 8192
            || scrub_secrets_value(input.clone()) != *input
        {
            return Err(CoreError::invalid("Invalid or sensitive WebMCP input"));
        }
        deepagent_tools::validate_tool_arguments(&tool.name, &tool.schema, input)
            .map_err(|_| CoreError::invalid("Invalid WebMCP arguments"))?;
        Ok(tool.name.clone())
    }

    pub(super) async fn webmcp(
        &self,
        view: &Webview,
        url: &Url,
        action: Action,
        revoked: CancellationToken,
    ) -> deepagent_core::Result<ToolOutput> {
        let generation = self
            .browser
            .tabs
            .lock()
            .map_err(core_error)?
            .get(&self.tab_id)
            .ok_or_else(|| CoreError::invalid("Browser closed"))?
            .generation;
        let origin = url.origin().ascii_serialization();
        let id = EventId::new().to_string();
        let request = match action {
            Action::WebmcpListTools {} => {
                self.catalog.lock().map_err(core_error)?.clear();
                json!({"action":"webmcp_list_tools","id":id})
            }
            Action::WebmcpCallTool { reference, input } => {
                let name = self.registered(&reference, &input, url, generation)?;
                json!({"action":"webmcp_call_tool","id":id,"ref":reference,"name":name,"input":input})
            }
            _ => unreachable!(),
        };
        let _guard = self.guard_navigation(url)?;
        let mut job = AbortJob(
            view,
            Some(script(&origin, json!({"action":"cancel","id":id}))),
        );
        let poll = script(&origin, json!({"action":"poll","id":id}));
        let mut code = script(&origin, request.clone());
        loop {
            if revoked.is_cancelled()
                || !BrowserPolicy::webmcp_permitted()
                || self.view()?.url().map_err(core_error)? != *url
            {
                return Err(CoreError::invalid("WebMCP authorization revoked"));
            }
            let value = tokio::select! {
                biased;
                _ = revoked.cancelled() => return Err(CoreError::invalid("WebMCP authorization revoked")),
                result = eval(view, code) => result?,
            };
            if value["pending"] == true {
                tokio::time::sleep(Duration::from_millis(80)).await;
                code = poll.clone();
                continue;
            }
            if revoked.is_cancelled()
                || !BrowserPolicy::webmcp_permitted()
                || self.view()?.url().map_err(core_error)? != *url
            {
                return Err(CoreError::invalid("WebMCP page changed"));
            }
            job.1 = None;
            if let Some(error) = value.get("error") {
                self.catalog.lock().map_err(core_error)?.clear();
                return Ok(ToolOutput::failure(match error.as_str() {
                    Some("WebMCP unavailable on this page") => "WebMCP unavailable on this page",
                    Some("WebMCP cancelled") => "WebMCP cancelled",
                    Some("WebMCP request failed") => "WebMCP request failed",
                    Some("Unsupported WebMCP result") => "Unsupported WebMCP result",
                    _ => "WebMCP registration expired; list tools again",
                }));
            }
            if request["action"] == "webmcp_list_tools" {
                let mut catalog = self.catalog.lock().map_err(core_error)?;
                for (i, raw) in value["tools"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(16)
                    .enumerate()
                {
                    let Ok(mut tool) = serde_json::from_value::<Registration>(raw.clone()) else {
                        continue;
                    };
                    if tool.reference != format!("{id}-{i}")
                        || tool.description.len() > 1600
                        || !tool.supported()
                    {
                        continue;
                    }
                    tool.generation = generation;
                    tool.url = url.to_string();
                    catalog.insert(tool.reference.clone(), tool);
                }
                let tools = catalog.values().collect::<Vec<_>>();
                return Ok(ToolOutput::success(scrub_secrets_value(
                    json!({"action":request["action"],"origin":origin,"tools":tools}),
                )));
            }
            let text = value["result"]
                .as_str()
                .filter(|s| s.len() <= 65536)
                .ok_or_else(|| CoreError::invalid("Invalid WebMCP result"))?;
            let result = serde_json::from_str::<Value>(text).unwrap_or_else(|_| json!(text));
            return Ok(ToolOutput::success(scrub_secrets_value(
                json!({"action":request["action"],"origin":origin,"name":request["name"],"result":result}),
            )));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn page_schemas_are_bounded_and_local() {
        assert!(local_schema(
            &json!({"type":"object","properties":{"x":{"type":"number"}}}),
            0
        ));
        for bad in [
            json!({"$ref":"other"}),
            json!({"pattern":"x"}),
            json!({"$dynamicRef":"other"}),
        ] {
            assert!(!local_schema(
                &json!({"type":"object","properties":{"x":bad}}),
                0
            ));
        }
    }
}
