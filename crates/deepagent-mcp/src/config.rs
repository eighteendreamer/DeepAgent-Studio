//! MCP server configuration — the `.mcp.json` schema used by Claude Code.
//!
//! A config maps a server name to a [`McpServerConfig`]. Servers are one of four
//! transport types (开发计划.md Phase 12; claude_code_ui_Agent MCP skill):
//! - **stdio** — a local child process (`command` + `args` + `env`),
//! - **sse** — hosted Server-Sent-Events endpoint (`url` + `headers`),
//! - **http** — REST endpoint (`url` + `headers`),
//! - **ws** — WebSocket endpoint (`url` + `headers`).
//!
//! All string fields support `${VAR}` environment-variable expansion (and
//! `${CLAUDE_PLUGIN_ROOT}` / `${CLAUDE_PROJECT_DIR}` style placeholders supplied
//! by the caller), matching Claude Code's behaviour.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use deepagent_core::error::{CoreError, Result};

/// Host-owned cache boundary; never points at the user's shared npm cache.
pub const NPX_CACHE_ROOT_ENV: &str = "DEEPAGENT_MCP_NPX_CACHE_ROOT";

/// The top-level `.mcp.json` document: `{ "mcpServers": { name: config } }`.
///
/// Claude Code also accepts a bare `{ name: config }` map; [`McpConfig::parse`]
/// handles both shapes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpConfig {
    /// Servers keyed by name.
    #[serde(rename = "mcpServers", default)]
    pub servers: BTreeMap<String, McpServerConfig>,
}

impl McpConfig {
    /// Parse from JSON, accepting either `{ "mcpServers": {...} }` or a bare
    /// `{ name: config }` map.
    pub fn parse(json: &str) -> Result<Self> {
        let raw: BTreeMap<String, serde_json::Value> = serde_json::from_str(json)?;
        // Once the explicit wrapper is present, a malformed budget (or other
        // field) is not a bare map. Preserve the decode failure instead of
        // dropping `mcpServers` and silently installing an empty configuration.
        if raw.contains_key("mcpServers") {
            return serde_json::from_str(json).map_err(CoreError::from);
        }
        // Bare map of name -> config, ignoring `_comment` keys.
        let mut servers = BTreeMap::new();
        for (name, value) in raw {
            if name.starts_with('_') || name == "mcpServers" {
                continue;
            }
            let cfg: McpServerConfig = serde_json::from_value(value)
                .map_err(|e| CoreError::invalid(format!("server '{name}': {e}")))?;
            servers.insert(name, cfg);
        }
        Ok(McpConfig { servers })
    }

    /// Expand `${VAR}` placeholders in every server config using `lookup`.
    pub fn expand_with<F>(&mut self, lookup: &F)
    where
        F: Fn(&str) -> Option<String>,
    {
        for cfg in self.servers.values_mut() {
            cfg.expand_with(lookup);
        }
    }
}

/// A single MCP server's configuration. The transport type is inferred from the
/// `type` field; stdio is the default when `command` is present and `type` is
/// absent (matching Claude Code).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServerConfig {
    /// DeepAgent extension: finite raw response envelope/body byte budget.
    /// Omitted means 16 MiB; overrides must be 1 byte through 64 MiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_limit_bytes: Option<usize>,
    /// Explicit transport type. Optional for stdio (inferred from `command`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub transport: Option<TransportType>,

    // --- stdio fields ---
    /// Program to execute (stdio).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Process arguments (stdio).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// Explicit environment for stdio, overlaid on a small OS runtime base.
    /// Other host variables are NOT inherited, including proxy/CA settings.
    /// Use existing `${VAR}` expansion to deliberately forward a host value.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// Working directory for the process (stdio).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<PathBuf>,

    // --- network fields (sse / http / ws) ---
    /// Endpoint URL (sse/http/ws).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Request headers (sse/http/ws).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
}

/// MCP transport type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransportType {
    /// Local child process over stdin/stdout.
    Stdio,
    /// Server-Sent Events (hosted, OAuth).
    Sse,
    /// REST/HTTP (token auth).
    Http,
    /// WebSocket (real-time).
    Ws,
}

impl McpServerConfig {
    /// Host startup policy; npx can install dependencies before starting stdio.
    pub fn startup_timeout(&self) -> Result<std::time::Duration> {
        let seconds = match self.env.get("DEEPAGENT_MCP_STARTUP_TIMEOUT_SECS") {
            Some(value) => value
                .parse::<u64>()
                .ok()
                .filter(|value| (1..=3600).contains(value))
                .ok_or_else(|| {
                    CoreError::invalid("DEEPAGENT_MCP_STARTUP_TIMEOUT_SECS must be 1..3600")
                })?,
            None if self.launches_npx() => 180,
            None => 30,
        };
        Ok(std::time::Duration::from_secs(seconds))
    }

    /// Recognize executable argv, without interpreting arbitrary shell strings.
    pub fn launches_npx(&self) -> bool {
        fn executable(value: &str) -> &str {
            value.rsplit(['/', '\\']).next().unwrap_or(value)
        }
        fn npx(value: &str) -> bool {
            matches!(
                executable(value).to_ascii_lowercase().as_str(),
                "npx" | "npx.cmd" | "npx.exe"
            )
        }
        let command = self.command.as_deref().unwrap_or_default();
        if npx(command) {
            return true;
        }
        if !matches!(
            executable(command).to_ascii_lowercase().as_str(),
            "cmd" | "cmd.exe"
        ) {
            return false;
        }
        let mut args = self.args.iter();
        while let Some(arg) = args.next() {
            match arg.to_ascii_lowercase().as_str() {
                "/d" | "/s" => {}
                "/c" => return args.next().is_some_and(|arg| npx(arg)),
                _ => return false,
            }
        }
        false
    }

    /// Resolve the one transport-level budget before opening a connection.
    pub fn response_limit(&self) -> Result<usize> {
        crate::response_budget::validate_limit(
            self.response_limit_bytes
                .unwrap_or(crate::DEFAULT_MCP_RESPONSE_LIMIT_BYTES),
        )
    }
    /// The effective transport type (inferred when `type` is omitted).
    pub fn effective_type(&self) -> Result<TransportType> {
        if let Some(t) = self.transport {
            return Ok(t);
        }
        if self.command.is_some() {
            Ok(TransportType::Stdio)
        } else if self.url.is_some() {
            // A url without a type is ambiguous; default to http.
            Ok(TransportType::Http)
        } else {
            Err(CoreError::invalid(
                "MCP server config has neither 'command' (stdio) nor 'url' (network)".to_string(),
            ))
        }
    }

    /// Validate that required fields for the (effective) type are present, and
    /// that network URLs use secure schemes.
    pub fn validate(&self) -> Result<()> {
        self.startup_timeout()?;
        self.response_limit()?;
        match self.effective_type()? {
            TransportType::Stdio => {
                if self.command.as_deref().unwrap_or("").is_empty() {
                    return Err(CoreError::invalid("stdio MCP server requires 'command'"));
                }
            }
            TransportType::Sse | TransportType::Http => {
                let url = self
                    .url
                    .as_deref()
                    .ok_or_else(|| CoreError::invalid("network MCP server requires 'url'"))?;
                if !url.starts_with("https://") && !url.starts_with("http://localhost") {
                    return Err(CoreError::invalid(format!(
                        "insecure MCP url '{url}' — use https:// (http allowed only for localhost)"
                    )));
                }
            }
            TransportType::Ws => {
                let url = self
                    .url
                    .as_deref()
                    .ok_or_else(|| CoreError::invalid("ws MCP server requires 'url'"))?;
                if !url.starts_with("wss://") && !url.starts_with("ws://localhost") {
                    return Err(CoreError::invalid(format!(
                        "insecure MCP url '{url}' — use wss:// (ws allowed only for localhost)"
                    )));
                }
            }
        }
        Ok(())
    }

    /// Expand `${VAR}` placeholders in all string fields using `lookup`.
    pub fn expand_with<F>(&mut self, lookup: &F)
    where
        F: Fn(&str) -> Option<String>,
    {
        if let Some(c) = &mut self.command {
            *c = expand(c, lookup);
        }
        for a in &mut self.args {
            *a = expand(a, lookup);
        }
        for v in self.env.values_mut() {
            *v = expand(v, lookup);
        }
        if let Some(cwd) = &mut self.cwd {
            let expanded = expand(&cwd.to_string_lossy(), lookup);
            *cwd = PathBuf::from(expanded);
        }
        if let Some(u) = &mut self.url {
            *u = expand(u, lookup);
        }
        for v in self.headers.values_mut() {
            *v = expand(v, lookup);
        }
    }
}

/// Expand `${VAR}` occurrences in `input`. Unknown variables expand to empty
/// (matching shell-style expansion); `$${` is not specially handled.
pub fn expand<F>(input: &str, lookup: &F) -> String
where
    F: Fn(&str) -> Option<String>,
{
    let mut out = String::with_capacity(input.len());
    let mut remaining = input;
    while let Some(start) = remaining.find("${") {
        out.push_str(&remaining[..start]);
        let tail = &remaining[start + 2..];
        let Some(end) = tail.find('}') else {
            out.push_str(&remaining[start..]);
            return out;
        };
        out.push_str(&lookup(&tail[..end]).unwrap_or_default());
        remaining = &tail[end + 1..];
    }
    out.push_str(remaining);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_budget_recognizes_npx_argv_and_validates_explicit_override() {
        for (command, args, expected) in [
            ("npx", vec!["-y", "fixture"], 180),
            ("C:\\node\\npx.cmd", vec!["-y", "fixture"], 180),
            ("cmd.exe", vec!["/d", "/c", "npx", "-y", "fixture"], 180),
            ("cmd.exe", vec!["/s", "/c", "C:\\node\\npx.cmd"], 180),
            ("cmd.exe", vec!["/c", "echo", "npx"], 30),
            ("cmd.exe", vec!["/c", "npx -y fixture"], 30),
            ("node", vec!["server.js"], 30),
        ] {
            let mut config = McpConfig::parse(
                &serde_json::json!({
                    "mcpServers":{"fixture":{"command":command,"args":args}}
                })
                .to_string(),
            )
            .unwrap()
            .servers
            .remove("fixture")
            .unwrap();
            assert_eq!(config.startup_timeout().unwrap().as_secs(), expected);
            config
                .env
                .insert("DEEPAGENT_MCP_STARTUP_TIMEOUT_SECS".into(), "240".into());
            assert_eq!(config.startup_timeout().unwrap().as_secs(), 240);
            for bad in ["0", "3601", "-1", "1.5", "invalid"] {
                config
                    .env
                    .insert("DEEPAGENT_MCP_STARTUP_TIMEOUT_SECS".into(), bad.into());
                assert!(config.validate().is_err());
            }
        }
    }

    #[test]
    fn expansion_preserves_unicode_paths_and_values_on_repeated_passes() {
        let lookup = |name: &str| (name == "PLUGIN_DATA").then(|| "C:/REA 插件 验证".into());
        let path = expand("${PLUGIN_DATA}/运行 文件/工具🚀.mjs", &lookup);
        assert_eq!(path, "C:/REA 插件 验证/运行 文件/工具🚀.mjs");
        assert_eq!(expand(&path, &|_| None), path);
        assert_eq!(
            expand("前缀${UNKNOWN}后缀${未闭合", &lookup),
            "前缀后缀${未闭合"
        );
        let mut config = McpConfig::parse(
            r#"{"mcpServers":{"test":{
            "command":"node", "args":["${PLUGIN_DATA}/入口.js"],
            "cwd":"${PLUGIN_DATA}/运行", "env":{"LABEL":"分析🚀"}
        }}}"#,
        )
        .unwrap();
        config.expand_with(&lookup);
        config.expand_with(&|_| None);
        let server = &config.servers["test"];
        assert_eq!(server.args[0], "C:/REA 插件 验证/入口.js");
        assert_eq!(
            server.cwd.as_ref().unwrap(),
            &PathBuf::from("C:/REA 插件 验证/运行")
        );
        assert_eq!(server.env["LABEL"], "分析🚀");
    }

    #[test]
    fn parses_wrapped_form() {
        let json = r#"{"mcpServers":{"fs":{"command":"npx","args":["-y","server-filesystem"]}}}"#;
        let cfg = McpConfig::parse(json).unwrap();
        assert_eq!(cfg.servers.len(), 1);
        let fs = &cfg.servers["fs"];
        assert_eq!(fs.command.as_deref(), Some("npx"));
        assert_eq!(fs.effective_type().unwrap(), TransportType::Stdio);
    }

    #[test]
    fn parses_bare_map_ignoring_comments() {
        let json = r#"{"_comment":"hi","api":{"type":"http","url":"https://x.com/mcp"}}"#;
        let cfg = McpConfig::parse(json).unwrap();
        assert_eq!(cfg.servers.len(), 1);
        assert_eq!(
            cfg.servers["api"].effective_type().unwrap(),
            TransportType::Http
        );
    }

    #[test]
    fn infers_stdio_and_http() {
        let stdio = McpServerConfig {
            response_limit_bytes: None,
            transport: None,
            command: Some("node".into()),
            args: vec![],
            env: Default::default(),
            cwd: None,
            url: None,
            headers: Default::default(),
        };
        assert_eq!(stdio.effective_type().unwrap(), TransportType::Stdio);
    }

    #[test]
    fn validates_secure_urls() {
        let mut cfg = McpServerConfig {
            response_limit_bytes: None,
            transport: Some(TransportType::Sse),
            command: None,
            args: vec![],
            env: Default::default(),
            cwd: None,
            url: Some("http://evil.com/sse".into()),
            headers: Default::default(),
        };
        assert!(cfg.validate().is_err());
        cfg.url = Some("https://mcp.asana.com/sse".into());
        assert!(cfg.validate().is_ok());
        // localhost http is allowed.
        cfg.url = Some("http://localhost:8080/sse".into());
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn ws_requires_wss() {
        let cfg = McpServerConfig {
            response_limit_bytes: None,
            transport: Some(TransportType::Ws),
            command: None,
            args: vec![],
            env: Default::default(),
            cwd: None,
            url: Some("ws://example.com/ws".into()),
            headers: Default::default(),
        };
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn expands_env_vars() {
        let mut cfg = McpServerConfig {
            response_limit_bytes: None,
            transport: Some(TransportType::Http),
            command: None,
            args: vec![],
            env: Default::default(),
            cwd: Some(PathBuf::from("${API_URL}/work")),
            url: Some("${API_URL}/mcp".into()),
            headers: {
                let mut h = BTreeMap::new();
                h.insert("Authorization".into(), "Bearer ${API_TOKEN}".into());
                h
            },
        };
        let lookup = |v: &str| match v {
            "API_URL" => Some("https://api.example.com".into()),
            "API_TOKEN" => Some("secret123".into()),
            _ => None,
        };
        cfg.expand_with(&lookup);
        assert_eq!(cfg.url.as_deref(), Some("https://api.example.com/mcp"));
        assert_eq!(
            cfg.cwd.as_deref(),
            Some(std::path::Path::new("https://api.example.com/work"))
        );
        assert_eq!(cfg.headers["Authorization"], "Bearer secret123");
    }

    #[test]
    fn unknown_var_expands_empty() {
        let out = expand("prefix-${MISSING}-suffix", &|_| None);
        assert_eq!(out, "prefix--suffix");
    }

    #[test]
    fn plugin_root_placeholder_expands() {
        let out = expand("${CLAUDE_PLUGIN_ROOT}/servers/db", &|v| {
            if v == "CLAUDE_PLUGIN_ROOT" {
                Some("/plugins/db".into())
            } else {
                None
            }
        });
        assert_eq!(out, "/plugins/db/servers/db");
    }
}
