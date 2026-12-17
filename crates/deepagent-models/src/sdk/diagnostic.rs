//! Inspect SDK encoding without retaining headers, URLs or message bodies.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireRequest {
    pub endpoint: String,
    pub provider: String,
    pub fields: Vec<String>,
    pub tools: Vec<String>,
    pub items: Vec<WireItem>,
    pub stream: bool,
    pub max_tokens: Option<u64>,
    pub temperature: Option<String>,
    pub top_p: Option<String>,
    pub tool_choice: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireItem {
    pub role: Option<String>,
    pub kind: Option<String>,
    pub parts: Vec<String>,
    pub tool_calls: usize,
}

/// Restrict names to short identifiers, excluding paths and credential-like strings.
pub fn identifier(value: &str) -> &str {
    let lower = value.to_ascii_lowercase();
    if value.is_empty()
        || value.len() > 96
        || value.contains("..")
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
        || [
            "sk-",
            "sk_",
            "ghp_",
            "github_pat_",
            "eyj",
            "xox",
            "akia",
            "bearer",
            "password",
            "secret",
            "api_key",
            "authorization",
        ]
        .iter()
        .any(|s| lower.contains(s))
    {
        "redacted"
    } else {
        value
    }
}

impl WireRequest {
    pub(super) fn inspect(request: &reqwest_sdk::Request) -> Option<Self> {
        let body: Value = serde_json::from_slice(request.body()?.as_bytes()?).ok()?;
        let obj = body.as_object()?;
        let provider = match request.url().host_str()? {
            "api.deepseek.com" => "deepseek",
            "api.openai.com" => "openai",
            "api.anthropic.com" => "anthropic",
            "localhost" | "127.0.0.1" => "local",
            _ => "custom",
        };
        let endpoint = ["chat/completions", "messages", "responses"]
            .into_iter()
            .find(|p| request.url().path().ends_with(p))
            .unwrap_or("custom");
        let name = |v: &Value| v.as_str().map(|s| identifier(s).to_owned());
        let items = body["messages"]
            .as_array()
            .or_else(|| body["input"].as_array())
            .into_iter()
            .flatten()
            .map(|v| WireItem {
                role: name(&v["role"]),
                kind: name(&v["type"]),
                parts: match &v["content"] {
                    Value::String(_) => vec!["text".into()],
                    Value::Array(parts) => parts
                        .iter()
                        .map(|p| name(&p["type"]).unwrap_or_else(|| "unknown".into()))
                        .collect(),
                    _ => vec![],
                },
                tool_calls: v["tool_calls"].as_array().map_or(0, Vec::len),
            })
            .collect();
        Some(Self {
            provider: provider.into(),
            endpoint: endpoint.into(),
            fields: obj.keys().map(|key| identifier(key).to_owned()).collect(),
            tools: body["tools"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|t| {
                    name(&t["name"])
                        .or_else(|| name(&t["function"]["name"]))
                        .or_else(|| name(&t["type"]))
                        .unwrap_or_else(|| "unknown".into())
                })
                .collect(),
            items,
            stream: body["stream"] == true,
            max_tokens: ["max_output_tokens", "max_tokens", "max_completion_tokens"]
                .iter()
                .find_map(|k| body[*k].as_u64()),
            temperature: body["temperature"].as_number().map(ToString::to_string),
            top_p: body["top_p"].as_number().map(ToString::to_string),
            tool_choice: name(&body["tool_choice"]).or_else(|| name(&body["tool_choice"]["type"])),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wire_projection_excludes_messages_headers_and_custom_hosts() {
        for route in ["responses", "chat/completions", "messages"] {
            let mut request = reqwest_sdk::Request::new(
                reqwest_sdk::Method::POST,
                format!("https://private.example/v1/{route}")
                    .parse()
                    .unwrap(),
            );
            request
                .headers_mut()
                .insert("authorization", "private".parse().unwrap());
            *request.body_mut()=Some(r#"{"stream":true,"messages":[{"role":"user","content":[{"type":"image","data":"private"}]}],"tools":[{"function":{"name":"read_file","description":"private"}}],"temperature":0.25}"#.into());
            let wire = WireRequest::inspect(&request).unwrap();
            assert_eq!(wire.endpoint, route);
            assert_eq!(wire.items[0].parts, ["image"]);
            assert_eq!(wire.tools, ["read_file"]);
            assert!(!serde_json::to_string(&wire).unwrap().contains("private"));
        }
    }
}
