//! MCP server management for the UI (Phase B — visual MCP config).
//!
//! Persists the `.mcp.json`-style server set (plus an enabled flag per server)
//! in the document store, and exposes CRUD + DTOs so the desktop "MCP 服务器"
//! panel can add / edit / toggle / remove servers without hand-editing JSON.
//! A [`McpServerDto`] is the unified wire shape the form binds to.
//!
//! Connection (spawn stdio / connect HTTP, `tools/list`) is performed by
//! [`McpServiceConnect`] behind feature flags so the kernel workspace stays
//! offline; the persisted config is always available.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use deepagent_core::clock::{Clock, SystemClock};
use deepagent_core::error::{CoreError, Result};
use deepagent_mcp::config::{McpServerConfig, TransportType};
use deepagent_mcp::{McpClient, McpConfig, McpRegistry};
use deepagent_persistence::document_store::DocumentStore;
use deepagent_persistence::Database;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex as AsyncMutex;

use crate::plugin_runtime::PluginMcpServerSource;
use crate::runtime_service::{
    background_command, RuntimeKind, RuntimePreference, RuntimeRequirement,
};
use crate::{ProjectService, RuntimeBroker};

#[path = "mcp_management.rs"]
pub(crate) mod management;
#[path = "mcp_preparation.rs"]
mod preparation;
#[path = "mcp_status.rs"]
mod status_feed;

/// Document-store location for the MCP config.
const MCP_COLLECTION: &str = "mcp";
const MCP_ID: &str = "servers";
#[cfg(test)]
pub(super) const MCP_STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
const MCP_PROBE_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

/// Persisted MCP state: the server config map + per-server enabled flags.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct McpState {
    #[serde(flatten)]
    config: McpConfig,
    /// Server name → enabled (default true when absent).
    #[serde(default)]
    enabled: BTreeMap<String, bool>,
}

impl Default for McpState {
    fn default() -> Self {
        Self {
            config: McpConfig {
                servers: BTreeMap::new(),
            },
            enabled: BTreeMap::new(),
        }
    }
}

/// A UI-facing MCP server entry (the add/edit form binds to this).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServerDto {
    /// Optional finite raw MCP response budget; omitted uses the transport default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_limit_bytes: Option<usize>,
    /// Server name (unique key).
    pub name: String,
    /// Transport type: "stdio" | "sse" | "http" | "ws".
    pub transport: String,
    /// Whether the server is enabled.
    pub enabled: bool,
    // --- stdio ---
    /// Launch command (stdio).
    #[serde(default)]
    pub command: Option<String>,
    /// Arguments (stdio).
    #[serde(default)]
    pub args: Vec<String>,
    /// Environment variables (stdio).
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Working directory (stdio).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    // --- network ---
    /// Endpoint URL (sse/http/ws).
    #[serde(default)]
    pub url: Option<String>,
    /// Request headers (sse/http/ws).
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// Runtime provenance: "user" for persisted config, "plugin" for overlays.
    #[serde(default = "default_mcp_server_source")]
    pub source: String,
    /// Plugin id when this is contributed by an enabled plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_plugin_id: Option<String>,
    /// Plugin display/name when this is contributed by an enabled plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_plugin_name: Option<String>,
    /// Original server key inside the plugin's `.mcp.json`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declared_name: Option<String>,
    /// Source manifest/config path when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    /// True for plugin-provided overlay entries. Manage the plugin instead.
    #[serde(default)]
    pub read_only: bool,
    /// Reason this overlay entry is present in the UI but skipped at runtime.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict: Option<String>,
}

impl McpServerDto {
    fn transport_label(t: TransportType) -> &'static str {
        match t {
            TransportType::Stdio => "stdio",
            TransportType::Sse => "sse",
            TransportType::Http => "http",
            TransportType::Ws => "ws",
        }
    }

    fn parse_transport(s: &str) -> Result<TransportType> {
        match s.to_lowercase().as_str() {
            "stdio" => Ok(TransportType::Stdio),
            "sse" => Ok(TransportType::Sse),
            "http" => Ok(TransportType::Http),
            "ws" => Ok(TransportType::Ws),
            other => Err(CoreError::invalid(format!("unknown transport: {other}"))),
        }
    }

    fn from_config(name: &str, cfg: &McpServerConfig, enabled: bool) -> Self {
        let transport = cfg
            .effective_type()
            .map(Self::transport_label)
            .unwrap_or("stdio");
        Self {
            name: name.to_string(),
            response_limit_bytes: cfg.response_limit_bytes,
            transport: transport.to_string(),
            enabled,
            command: cfg.command.clone(),
            args: cfg.args.clone(),
            env: cfg.env.clone(),
            cwd: cfg.cwd.as_ref().map(|path| path.display().to_string()),
            url: cfg.url.clone(),
            headers: cfg.headers.clone(),
            source: default_mcp_server_source(),
            source_plugin_id: None,
            source_plugin_name: None,
            declared_name: None,
            source_path: None,
            read_only: false,
            conflict: None,
        }
    }

    fn from_plugin_config(
        name: &str,
        cfg: &McpServerConfig,
        source: Option<&PluginMcpServerSource>,
        enabled: bool,
        conflict: Option<String>,
    ) -> Self {
        let mut dto = Self::from_config(name, cfg, enabled);
        dto.source = "plugin".to_string();
        dto.source_plugin_id = source.map(|source| source.plugin_id.clone());
        dto.source_plugin_name = source.map(|source| source.plugin_name.clone());
        dto.declared_name = source.map(|source| source.declared_name.clone());
        dto.source_path = source.and_then(|source| source.source_path.clone());
        dto.read_only = true;
        dto.conflict = conflict;
        dto
    }

    fn to_config(&self) -> Result<McpServerConfig> {
        let cfg = McpServerConfig {
            response_limit_bytes: self.response_limit_bytes,
            transport: Some(Self::parse_transport(&self.transport)?),
            command: self.command.clone().filter(|c| !c.trim().is_empty()),
            args: self.args.clone(),
            env: self.env.clone(),
            cwd: self.cwd.as_ref().and_then(|cwd| {
                let trimmed = cwd.trim();
                (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
            }),
            url: self.url.clone().filter(|u| !u.trim().is_empty()),
            headers: self.headers.clone(),
        };
        cfg.validate()?;
        Ok(cfg)
    }
}

fn default_mcp_server_source() -> String {
    "user".to_string()
}

fn normalized_mcp_name(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}

fn plugin_mcp_conflict_reason(
    runtime_name: &str,
    declared_name: &str,
    user_names: &BTreeSet<String>,
) -> Option<String> {
    let runtime_key = normalized_mcp_name(runtime_name);
    if user_names.contains(&runtime_key) {
        return Some(format!(
            "skipped because user MCP server '{runtime_name}' has priority"
        ));
    }
    let declared_key = normalized_mcp_name(declared_name);
    if user_names.contains(&declared_key) {
        return Some(format!(
            "skipped because user MCP server '{declared_name}' has priority"
        ));
    }
    None
}

struct EffectiveMcpServer {
    dto: McpServerDto,
    config: McpServerConfig,
}

/// A tool exposed by a connected MCP server (name + description), surfaced in
/// the UI's per-server tool list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpToolInfoDto {
    /// Server-local tool name (as advertised by `tools/list`).
    pub name: String,
    /// Human-readable description.
    pub description: String,
}

/// The live connection status of one MCP server, with its discovered tools.
///
/// `status` is one of `"connected"` | `"failed"` | `"disabled"`, kept as a
/// plain string so the React UI can switch on it directly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct McpStatusDetail {
    pub phase: String,
    pub checked_at: Option<i64>,
    pub last_status: Option<String>,
    pub stale: bool,
    pub tool_count: usize,
}

impl Default for McpStatusDetail {
    fn default() -> Self {
        Self {
            phase: "queued".into(),
            checked_at: None,
            last_status: None,
            stale: false,
            tool_count: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpConnectionStatusDto {
    #[serde(default)]
    pub lifecycle: McpStatusDetail,
    /// Server name (matches the [`McpServerDto`] key).
    pub name: String,
    /// `"connected"` | `"failed"` | `"disabled"` | `"preparing"`.
    pub status: String,
    /// Error message when `status == "failed"`.
    #[serde(default)]
    pub error: Option<String>,
    /// Tools discovered via `tools/list` (empty unless connected).
    #[serde(default)]
    pub tools: Vec<McpToolInfoDto>,
}

/// UI-facing MCP server management.
pub struct McpService {
    db: Arc<Database>,
    document_id: String,
    project_root: Option<PathBuf>,
    project_services: std::sync::Mutex<BTreeMap<PathBuf, Arc<McpService>>>,
    runtime: Option<Arc<RuntimeBroker>>,
    projects: Option<Arc<ProjectService>>,
    builtin_mcp_root: Option<PathBuf>,
    builtin_mcp_data: Option<PathBuf>,
    // Trusted host policy, never supplied by a plugin, peer or Skill.
    parallel_reads: BTreeMap<String, (McpServerConfig, BTreeSet<String>)>,
    preparation: preparation::McpPreparation,
    status_feed: Arc<status_feed::StatusFeed>,
}

impl McpService {
    /// Build over the shared database.
    pub fn new(db: Arc<Database>) -> Self {
        let status_feed = Arc::new(status_feed::StatusFeed::load(&db));
        Self {
            db,
            document_id: MCP_ID.into(),
            project_root: None,
            project_services: Default::default(),
            runtime: None,
            projects: None,
            builtin_mcp_root: None,
            builtin_mcp_data: None,
            parallel_reads: BTreeMap::new(),
            preparation: preparation::McpPreparation::default(),
            status_feed,
        }
    }

    /// Pin a read-only allowlist to an exact user deployment. Replacing a
    /// server or changing its configuration automatically stops matching.
    pub fn with_parallel_reads(
        mut self,
        server: String,
        deployment: McpServerConfig,
        tools: BTreeSet<String>,
    ) -> Self {
        self.parallel_reads.insert(server, (deployment, tools));
        self
    }

    pub(crate) fn permits_parallel_read(
        &self,
        server: &str,
        deployment: &McpServerConfig,
        tool: &str,
    ) -> bool {
        self.parallel_reads
            .get(server)
            .is_some_and(|(pinned, names)| pinned == deployment && names.contains(tool))
    }

    pub fn with_runtime(
        mut self,
        runtime: Arc<RuntimeBroker>,
        projects: Arc<ProjectService>,
    ) -> Self {
        self.runtime = Some(runtime);
        self.projects = Some(projects);
        self
    }

    /// Register the bundled MCP resource. It is runtime-only: it is always
    /// available to the agent, but is not editable through user MCP config.
    pub fn with_builtin_mcp(mut self, resource_root: PathBuf, data_root: PathBuf) -> Self {
        self.builtin_mcp_root = Some(resource_root);
        self.builtin_mcp_data = Some(data_root);
        self
    }

    fn builtin_config(&self) -> Result<McpConfig> {
        let Some(resource_root) = self.builtin_mcp_root.as_ref() else {
            return Ok(McpConfig {
                servers: BTreeMap::new(),
            });
        };
        let path = resource_root.join(".mcp.json");
        if !path.is_file() {
            tracing::warn!(path = %path.display(), "built-in MCP config is unavailable");
            return Ok(McpConfig {
                servers: BTreeMap::new(),
            });
        }
        let body = std::fs::read_to_string(&path).map_err(|e| {
            CoreError::Persistence(format!("read built-in MCP config {}: {e}", path.display()))
        })?;
        let config = McpConfig::parse(&body).map_err(|e| {
            CoreError::invalid(format!("parse built-in MCP config {}: {e}", path.display()))
        })?;
        Ok(config)
    }

    fn merge_builtin_config(&self, mut config: McpConfig) -> Result<McpConfig> {
        for (name, server) in self.builtin_config()?.servers {
            if config.servers.contains_key(&name) {
                tracing::warn!(
                    server = name.as_str(),
                    "skipping built-in MCP because a user MCP server has the same name"
                );
                continue;
            }
            config.servers.insert(name, server);
        }
        Ok(config)
    }

    async fn prepare_runtime_config(&self, mut config: McpConfig) -> Result<McpConfig> {
        let projects = self.projects.clone();
        let pinned_root = self.project_root.clone();
        let runtime = self.runtime.clone();
        let builtin_data_path = self.builtin_mcp_data.clone();
        let db = self.db.clone();
        tokio::task::spawn_blocking(move || {
            let project_root = pinned_root.or_else(|| {
                projects
                    .as_ref()
                    .and_then(|projects| projects.active().ok().flatten())
                    .map(std::path::PathBuf::from)
            });
            let environment = runtime
                .as_ref()
                .map(|runtime| runtime.build_process_environment(project_root.as_deref()))
                .unwrap_or_default();
            let builtin_data = builtin_data_path
                .as_ref()
                .map(|path| path.display().to_string());
            let npx_root = db
                .data_root()
                .join("cache")
                .join("mcp-npx")
                .display()
                .to_string();
            // Expand placeholders before resolving plugin-declared requirements.
            config.expand_with(&|var| {
                #[cfg(windows)]
                if var == "DEEPAGENT_MCP_NPX_PATH" {
                    let path = environment
                        .get("PATH")
                        .cloned()
                        .or_else(|| std::env::var("PATH").ok())?;
                    let windows = PathBuf::from(std::env::var_os("SystemRoot")?);
                    return management::npx_path(&path, &windows);
                }
                if var == "DEEPAGENT_PROJECT_ROOT" {
                    project_root.as_ref().map(|root| root.display().to_string())
                } else if var == "DEEPAGENT_MCP_DATA" {
                    builtin_data.clone()
                } else if var == deepagent_mcp::config::NPX_CACHE_ROOT_ENV {
                    Some(npx_root.clone())
                } else {
                    environment
                        .get(var)
                        .cloned()
                        .or_else(|| std::env::var(var).ok())
                }
            });
            for server in config.servers.values_mut() {
                if server.launches_npx() {
                    // One managed boundary for settings probes, host startup and reconnects.
                    // The transport preserves explicit NPM_CONFIG_CACHE overrides.
                    server.env.insert(
                        deepagent_mcp::config::NPX_CACHE_ROOT_ENV.into(),
                        npx_root.clone(),
                    );
                }
                let preference = server
                    .env
                    .get("DEEPAGENT_RUNTIME_PREFERENCE")
                    .and_then(|value| RuntimePreference::parse(value))
                    .unwrap_or(RuntimePreference::PreferLocal);
                let declared = [
                    (
                        RuntimeKind::Node,
                        "DEEPAGENT_RUNTIME_NODE_REQUIREMENT",
                        "node",
                    ),
                    (
                        RuntimeKind::Python,
                        "DEEPAGENT_RUNTIME_PYTHON_REQUIREMENT",
                        "python",
                    ),
                    (
                        RuntimeKind::Java,
                        "DEEPAGENT_RUNTIME_JAVA_REQUIREMENT",
                        "java",
                    ),
                ];
                if let Some(runtime) = runtime.as_ref() {
                    for (kind, requirement_key, label) in declared {
                        let Some(version) = server.env.get(requirement_key).cloned() else {
                            continue;
                        };
                        let requirement = RuntimeRequirement {
                            kind,
                            version: Some(version),
                            preference,
                        };
                        match runtime.resolve(&requirement, project_root.as_deref(), None) {
                            Ok(resolution) => {
                                server.command = Some(resolution.executable.display().to_string())
                            }
                            Err(error) => {
                                server.command =
                                    Some(format!("__deepagent_missing_{label}_runtime__"));
                                server.env.insert(
                                    "DEEPAGENT_RUNTIME_ERROR".to_string(),
                                    error.to_string(),
                                );
                            }
                        }
                        break;
                    }
                }
                let Some(command) = server.command.as_deref() else {
                    continue;
                };
                if let Some(executable) = [
                    ("node", "DEEPAGENT_NODE"),
                    ("python", "DEEPAGENT_PYTHON"),
                    ("python3", "DEEPAGENT_PYTHON"),
                    ("java", "DEEPAGENT_JAVA"),
                ]
                .iter()
                .find_map(|(name, key)| {
                    command
                        .eq_ignore_ascii_case(name)
                        .then(|| environment.get(*key))
                })
                .flatten()
                {
                    server.command = Some(executable.clone());
                }
                for (key, value) in &environment {
                    server
                        .env
                        .entry(key.clone())
                        .or_insert_with(|| value.clone());
                }
                if let Some(root) = project_root.as_ref() {
                    server
                        .env
                        .entry("DEEPAGENT_PROJECT_ROOT".to_string())
                        .or_insert_with(|| root.display().to_string());
                }
                Self::ensure_node_dependencies(server, &environment)?;
            }
            Ok::<McpConfig, CoreError>(config)
        })
        .await
        .map_err(|e| CoreError::other(format!("MCP environment preparation task: {e}")))?
    }

    /// Initialize a bundled/project MCP dependency tree with the Node selected
    /// by the runtime broker. The normal path is already prepared and returns
    /// without work. A missing or damaged `node_modules` tree is repaired with
    /// the local lockfile, using the same Node executable that will start MCP.
    /// This deliberately does not impose the packager's Node patch version.
    fn ensure_node_dependencies(
        server: &McpServerConfig,
        environment: &BTreeMap<String, String>,
    ) -> Result<()> {
        let command = server.command.as_deref().unwrap_or_default();
        let executable = PathBuf::from(command);
        let is_node = executable
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| matches!(name.to_ascii_lowercase().as_str(), "node" | "node.exe"));
        if !is_node || !executable.is_absolute() {
            return Ok(());
        }
        let Some(cwd) = server.cwd.as_deref() else {
            return Ok(());
        };
        let package_json = cwd.join("package.json");
        let lockfile = cwd.join("package-lock.json");
        if !package_json.is_file() || !lockfile.is_file() {
            return Ok(());
        }
        // Startup, health checks and reconnects can reach the same directory
        // before an MCP connection slot exists. npm ci replaces node_modules,
        // so share the whole operation, including its outcome, until it ends.
        type Install = OnceLock<std::result::Result<(), String>>;
        static INSTALLS: Mutex<BTreeMap<PathBuf, Weak<Install>>> = Mutex::new(BTreeMap::new());
        let key = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
        let install = {
            let mut installs = INSTALLS.lock().unwrap_or_else(|e| e.into_inner());
            installs.retain(|_, entry| entry.strong_count() > 0);
            let entry = installs.entry(key).or_default();
            entry.upgrade().unwrap_or_else(|| {
                let install = Arc::new(Install::new());
                *entry = Arc::downgrade(&install);
                install
            })
        };
        install
            .get_or_init(|| Self::install_node_dependencies(cwd, &executable, server, environment))
            .clone()
            .map_err(CoreError::other)
    }

    fn install_node_dependencies(
        cwd: &Path,
        executable: &Path,
        server: &McpServerConfig,
        environment: &BTreeMap<String, String>,
    ) -> std::result::Result<(), String> {
        if cwd.join("node_modules/.package-lock.json").is_file() {
            return Ok(());
        }

        let npm_cli = executable
            .parent()
            .map(|parent| parent.join("node_modules/npm/bin/npm-cli.js"))
            .filter(|path| path.is_file())
            .ok_or_else(|| {
                format!(
                    "MCP dependency initialization needs npm for {}",
                    executable.display()
                )
            })?;
        tracing::info!(
            cwd = %cwd.display(),
            node = %executable.display(),
            "initializing MCP dependencies with selected Node runtime"
        );
        let output = background_command(executable)
            .arg(&npm_cli)
            .args(["ci", "--omit=dev", "--no-audit", "--no-fund"])
            .current_dir(cwd)
            .envs(environment)
            .envs(&server.env)
            .output()
            .map_err(|error| format!("start MCP dependency initialization: {error}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!(
                "MCP dependency initialization failed: {}",
                stderr.trim()
            ));
        }
        Ok(())
    }

    fn load_state(&self) -> Result<McpState> {
        let store = DocumentStore::new(&self.db);
        match store.get(MCP_COLLECTION, &self.document_id)? {
            Some(doc) => Ok(serde_json::from_str(&doc.body).unwrap_or_default()),
            None => Ok(McpState::default()),
        }
    }

    fn user_entries(state: &McpState) -> Vec<EffectiveMcpServer> {
        state
            .config
            .servers
            .iter()
            .map(|(name, cfg)| {
                let enabled = state.enabled.get(name).copied().unwrap_or(true);
                EffectiveMcpServer {
                    dto: McpServerDto::from_config(name, cfg, enabled),
                    config: cfg.clone(),
                }
            })
            .collect()
    }

    fn effective_entries_with_plugin_overlay(
        &self,
        overlay: McpConfig,
        sources: &BTreeMap<String, PluginMcpServerSource>,
    ) -> Result<Vec<EffectiveMcpServer>> {
        Ok(Self::merge_plugin_entries(
            &self.load_state()?,
            overlay,
            sources,
        ))
    }

    fn merge_plugin_entries(
        state: &McpState,
        overlay: McpConfig,
        sources: &BTreeMap<String, PluginMcpServerSource>,
    ) -> Vec<EffectiveMcpServer> {
        let user_names = state
            .config
            .servers
            .keys()
            .map(|name| normalized_mcp_name(name))
            .collect::<BTreeSet<_>>();
        let mut entries = Self::user_entries(state);
        let mut active_names = entries
            .iter()
            .map(|entry| normalized_mcp_name(&entry.dto.name))
            .collect::<BTreeSet<_>>();

        for (runtime_name, server) in overlay.servers {
            let source = sources.get(&runtime_name);
            let declared_name = source
                .map(|source| source.declared_name.as_str())
                .unwrap_or(runtime_name.as_str());
            let conflict = plugin_mcp_conflict_reason(&runtime_name, declared_name, &user_names)
                .or_else(|| {
                    let runtime_key = normalized_mcp_name(&runtime_name);
                    if active_names.contains(&runtime_key) {
                        Some(format!(
                            "skipped because another MCP server already uses runtime name '{runtime_name}'"
                        ))
                    } else {
                        None
                    }
                });
            let enabled = conflict.is_none();
            if enabled {
                active_names.insert(normalized_mcp_name(&runtime_name));
            }
            entries.push(EffectiveMcpServer {
                dto: McpServerDto::from_plugin_config(
                    &runtime_name,
                    &server,
                    source,
                    enabled,
                    conflict,
                ),
                config: server,
            });
        }
        entries
    }

    /// Inspect all three sources without preparing a transport. Unlike the
    /// legacy editor, do not report a malformed document as an empty list.
    pub(crate) fn inspection_entries(
        &self,
        plugins: Option<&crate::plugin_runtime::PluginRuntimeProjection>,
    ) -> Result<Vec<McpServerDto>> {
        let state = DocumentStore::new(&self.db)
            .get(MCP_COLLECTION, &self.document_id)?
            .map(|doc| serde_json::from_str::<McpState>(&doc.body))
            .transpose()?
            .unwrap_or_default();
        let entries = match plugins {
            Some(p) => {
                Self::merge_plugin_entries(&state, p.mcp_config.clone(), &p.mcp_server_sources)
            }
            None => Self::user_entries(&state),
        };
        let mut rows = entries.into_iter().map(|e| e.dto).collect::<Vec<_>>();
        for (name, server) in self.builtin_config()?.servers {
            let shadowed = rows
                .iter()
                .any(|s| s.source == "user" && s.name == name && s.enabled);
            if !shadowed {
                for row in rows
                    .iter_mut()
                    .filter(|s| s.source == "plugin" && s.name == name && s.enabled)
                {
                    row.enabled = false;
                    row.conflict = Some("built-in MCP has priority".into());
                }
            }
            let mut row = McpServerDto::from_config(&name, &server, !shadowed);
            row.source = "builtin".into();
            row.read_only = true;
            row.conflict = shadowed.then(|| "user MCP has priority".into());
            rows.push(row);
        }
        Ok(rows)
    }

    /// List all configured servers as DTOs (sorted by name).
    pub fn list(&self) -> Result<Vec<McpServerDto>> {
        let state = self.load_state()?;
        Ok(Self::user_entries(&state)
            .into_iter()
            .map(|entry| entry.dto)
            .collect())
    }

    /// List persisted user MCP servers plus enabled plugin overlay servers.
    /// Plugin entries are read-only and include their plugin provenance.
    pub fn list_with_plugin_overlay(
        &self,
        overlay: McpConfig,
        sources: &BTreeMap<String, PluginMcpServerSource>,
    ) -> Result<Vec<McpServerDto>> {
        Ok(self
            .effective_entries_with_plugin_overlay(overlay, sources)?
            .into_iter()
            .map(|entry| entry.dto)
            .collect())
    }

    /// Get a single server by name.
    pub fn get(&self, name: &str) -> Result<Option<McpServerDto>> {
        Ok(self.list()?.into_iter().find(|s| s.name == name))
    }

    /// Add or update a server (upsert by name). Validates the config.
    pub fn upsert(&self, dto: McpServerDto) -> Result<McpServerDto> {
        if dto.read_only || dto.source != "user" {
            return Err(CoreError::invalid(
                "plugin MCP servers are read-only; manage the owning plugin instead",
            ));
        }
        if dto.name.trim().is_empty() {
            return Err(CoreError::invalid("MCP server name must not be empty"));
        }
        let cfg = dto.to_config()?;
        let revision = self.revision()?;
        let mut state = revision.state()?;
        state.config.servers.insert(dto.name.clone(), cfg);
        state.enabled.insert(dto.name.clone(), dto.enabled);
        self.publish_state(&state, &revision, None)?;
        Ok(dto)
    }

    /// Remove a server by name. Returns whether it existed.
    pub fn remove(&self, name: &str) -> Result<bool> {
        let revision = self.revision()?;
        let mut state = revision.state()?;
        let existed = state.config.servers.remove(name).is_some();
        state.enabled.remove(name);
        if existed {
            self.publish_state(&state, &revision, None)?;
        }
        Ok(existed)
    }

    /// Enable / disable a server. Returns whether it existed.
    pub fn set_enabled(&self, name: &str, enabled: bool) -> Result<bool> {
        let revision = self.revision()?;
        let mut state = revision.state()?;
        if !state.config.servers.contains_key(name) {
            return Ok(false);
        }
        state.enabled.insert(name.to_string(), enabled);
        self.publish_state(&state, &revision, None)?;
        Ok(true)
    }

    /// The merged `.mcp.json` config of **enabled** servers (for the runtime to
    /// connect at session start).
    pub fn enabled_config(&self) -> Result<McpConfig> {
        let state = self.load_state()?;
        let servers = state
            .config
            .servers
            .iter()
            .filter(|(name, _)| state.enabled.get(*name).copied().unwrap_or(true))
            .map(|(n, c)| (n.clone(), c.clone()))
            .collect();
        self.merge_builtin_config(McpConfig { servers })
    }

    /// Enabled user MCP config plus a runtime-only overlay, used by plugins.
    /// Persisted user config wins on name collision; plugin callers should
    /// namespace server names before passing the overlay.
    pub fn enabled_config_with_overlay(&self, overlay: McpConfig) -> Result<McpConfig> {
        let mut config = self.enabled_config()?;
        for (name, server) in overlay.servers {
            if config.servers.contains_key(&name) {
                tracing::warn!(
                    server = name.as_str(),
                    "skipping plugin MCP overlay because a user MCP server has the same name"
                );
                continue;
            }
            config.servers.insert(name, server);
        }
        Ok(config)
    }

    /// Enabled user MCP config plus plugin overlay servers. User MCP entries
    /// win both on the runtime key and on the plugin's declared server name,
    /// even when the user entry is disabled.
    pub fn enabled_config_with_plugin_overlay(
        &self,
        overlay: McpConfig,
        sources: &BTreeMap<String, PluginMcpServerSource>,
    ) -> Result<McpConfig> {
        let mut config = self.enabled_config()?;
        for entry in self
            .effective_entries_with_plugin_overlay(overlay, sources)?
            .into_iter()
            .filter(|entry| {
                entry.dto.source == "plugin" && entry.dto.enabled && entry.dto.conflict.is_none()
            })
        {
            if config.servers.contains_key(&entry.dto.name) {
                tracing::warn!(
                    server = entry.dto.name.as_str(),
                    "skipping plugin MCP because an existing MCP server has the same runtime name"
                );
                continue;
            }
            config.servers.insert(entry.dto.name, entry.config);
        }
        Ok(config)
    }

    /// Connect every **enabled** server, run the `initialize` + `tools/list`
    /// handshake, and return a populated [`McpRegistry`] whose namespaced tools
    /// can be adapted into the runtime tool system (live tool registration).
    ///
    /// `${VAR}` placeholders in each server config are expanded from the process
    /// environment first. Connection failures are **non-fatal**: a server that
    /// can't be reached (or needs the `http` feature) is logged and skipped so
    /// one bad entry never blocks a chat run. Returns the registry plus the list
    /// of `(server, error)` pairs that failed, for surfacing in the UI.
    pub async fn connect_enabled(&self) -> Result<(McpRegistry, Vec<(String, String)>)> {
        self.connect_config(self.enabled_config()?).await
    }

    /// Connect enabled user MCP servers plus a runtime-only overlay. This path
    /// is intentionally not persisted and is used by enabled plugins.
    pub async fn connect_enabled_with_overlay(
        &self,
        overlay: McpConfig,
    ) -> Result<(McpRegistry, Vec<(String, String)>)> {
        self.connect_config(self.enabled_config_with_overlay(overlay)?)
            .await
    }

    /// Connect enabled user MCP servers plus plugin overlay servers.
    pub async fn connect_enabled_with_plugin_overlay(
        &self,
        overlay: McpConfig,
        sources: &BTreeMap<String, PluginMcpServerSource>,
    ) -> Result<(McpRegistry, Vec<(String, String)>)> {
        self.connect_config(self.enabled_config_with_plugin_overlay(overlay, sources)?)
            .await
    }

    async fn connect_config(
        &self,
        mut config: McpConfig,
    ) -> Result<(McpRegistry, Vec<(String, String)>)> {
        config = self.prepare_runtime_config(config).await?;

        // Connect (spawn + initialize) every server concurrently: the process
        // cold-start (npx/node) dominates, so fanning out turns a "sum of
        // servers" wait into "slowest server". tools/list then runs per server.
        let connects = config.servers.iter().map(|(name, cfg)| {
            let name = name.clone();
            let cfg = cfg.clone();
            async move {
                let result = Self::connect_one_resilient(&name, &cfg).await;
                (name, result)
            }
        });
        let connected = futures::future::join_all(connects).await;

        let mut registry = McpRegistry::new();
        let mut failures = Vec::new();
        for (name, result) in connected {
            match result {
                Ok((client, instructions)) => {
                    if let Err(e) = registry
                        .register_with_instructions(&name, client, instructions)
                        .await
                    {
                        failures.push((name, e.to_string()));
                    }
                }
                Err(e) => {
                    tracing::warn!(server = name.as_str(), error = %e, "MCP connect failed; skipping");
                    failures.push((name, e.to_string()));
                }
            }
        }
        Ok((registry, failures))
    }

    /// Read the host-published snapshot. This method never initializes MCP
    /// connections; `start_preparation` owns connection lifecycle.
    pub async fn connected_registry(&self) -> Result<(Arc<McpRegistry>, Vec<(String, String)>)> {
        self.connected_registry_for_config(self.enabled_config()?)
            .await
    }

    /// Close and drop the cached connected registry, if any.
    ///
    /// Plugin runtime changes can remove overlay MCP servers without touching
    /// the user's persisted MCP config, so callers need an explicit invalidation
    /// hook instead of waiting for the next effective-config fingerprint check.
    pub async fn invalidate_connected_registry(&self) -> Result<()> {
        self.reconcile_owner("legacy", BTreeSet::new()).await
    }

    /// Read the host-published snapshot for enabled user config plus overlay.
    pub async fn connected_registry_with_overlay(
        &self,
        overlay: McpConfig,
    ) -> Result<(Arc<McpRegistry>, Vec<(String, String)>)> {
        self.connected_registry_for_config(self.enabled_config_with_overlay(overlay)?)
            .await
    }

    /// Read the host-published snapshot for enabled user config plus plugin overlay.
    pub async fn connected_registry_with_plugin_overlay(
        &self,
        overlay: McpConfig,
        sources: &BTreeMap<String, PluginMcpServerSource>,
    ) -> Result<(Arc<McpRegistry>, Vec<(String, String)>)> {
        self.connected_registry_for_config(
            self.enabled_config_with_plugin_overlay(overlay, sources)?,
        )
        .await
    }

    async fn connected_registry_for_config(
        &self,
        config: McpConfig,
    ) -> Result<(Arc<McpRegistry>, Vec<(String, String)>)> {
        let mut registry = (*self.ready_registry()).clone();
        registry.retain_servers(|name| config.servers.contains_key(name));
        let failures = config
            .servers
            .keys()
            .filter_map(|name| {
                let status = self.cached_status(name);
                (status.status == "failed").then(|| {
                    (
                        name.clone(),
                        status.error.unwrap_or_else(|| "MCP startup failed".into()),
                    )
                })
            })
            .collect();
        Ok((Arc::new(registry), failures))
    }

    /// Connect a single server for the long-lived run registry, wrapping the
    /// transport with bounded auto-reconnect (§5.2 MCP resilience, Grok
    /// `mcp_restart.rs` backoff): if the server crashes mid-run, a later tool
    /// call transparently respawns it instead of staying dead for the session.
    async fn connect_one_resilient(
        name: &str,
        cfg: &McpServerConfig,
    ) -> Result<(Arc<McpClient>, Option<String>)> {
        Self::connect_one_resilient_progress(name, cfg, None).await
    }

    async fn connect_one_resilient_progress(
        name: &str,
        cfg: &McpServerConfig,
        phase: Option<&tokio::sync::watch::Sender<String>>,
    ) -> Result<(Arc<McpClient>, Option<String>)> {
        Self::connect_one_progress(name, cfg, phase, true, None, None).await
    }

    async fn connect_one_progress(
        name: &str,
        cfg: &McpServerConfig,
        phase: Option<&tokio::sync::watch::Sender<String>>,
        reconnect: bool,
        capture: Option<&(dyn Fn(Arc<dyn deepagent_mcp::McpTransport>) + Send + Sync)>,
        cancellation: Option<&deepagent_runtime::CancellationTree>,
    ) -> Result<(Arc<McpClient>, Option<String>)> {
        let transport = deepagent_mcp::lifecycle::connect::connect_transport_async(cfg).await?;
        if let Some(capture) = capture {
            capture(transport.clone());
        }
        let physical = transport.clone();
        let factory = Arc::new(deepagent_mcp::ConfigReconnectFactory::new(
            cfg.clone(),
            "deepagent-studio",
        ));
        let resilient: Arc<dyn deepagent_mcp::McpTransport> = if reconnect {
            Arc::new(deepagent_mcp::ReconnectingTransport::new(
                transport, factory,
            ))
        } else {
            transport
        };
        let client = Arc::new(McpClient::new(resilient));
        if let Some(phase) = phase {
            phase.send_replace(physical.startup_phase().into());
        }
        let initialize = async {
            tokio::time::timeout(
                cfg.startup_timeout()?,
                client.initialize("deepagent-studio"),
            )
            .await
            .unwrap_or_else(|_| Err(CoreError::other("MCP initialize timed out")))
        };
        let init = if let Some(cancellation) = cancellation {
            tokio::select! {
                biased;
                _ = cancellation.cancelled() => return Err(CoreError::other("managed MCP preparation cancelled")),
                result = initialize => result?,
            }
        } else {
            initialize.await?
        };
        let instructions = init
            .get("instructions")
            .and_then(|value| value.as_str())
            .map(str::to_string);
        tracing::info!(server = name, "MCP server initialized (self-healing)");
        Ok((client, instructions))
    }

    /// Test-connect a single (possibly unsaved) server config: expand `${VAR}`
    /// placeholders, connect + `initialize` + `tools/list`, then close the
    /// connection. Connection problems never error — they are captured as a
    /// `"failed"` status so the "test connection" button can render the reason.
    pub async fn test_server(&self, dto: McpServerDto) -> Result<McpConnectionStatusDto> {
        self.test_server_with_timeout(dto, None).await
    }

    async fn test_server_with_timeout(
        &self,
        dto: McpServerDto,
        startup_timeout: Option<Duration>,
    ) -> Result<McpConnectionStatusDto> {
        let mut config = McpConfig {
            servers: BTreeMap::from([(dto.name.clone(), dto.to_config()?)]),
        };
        // A settings-page probe must use the same global runtime environment
        // and project selection as the saved server's startup path.
        config = self.prepare_runtime_config(config).await?;
        let cfg = &config.servers[&dto.name];
        let timeout = startup_timeout
            .map(Ok)
            .unwrap_or_else(|| cfg.startup_timeout())?;
        Ok(Self::probe_with_timeout(&dto.name, cfg, timeout).await)
    }

    /// Read the host-published status of every saved server. This call never
    /// starts a process or network connection; enabled servers without a
    /// published result remain `"preparing"`. Results are ordered by name.
    pub async fn connection_status(&self) -> Result<Vec<McpConnectionStatusDto>> {
        let state = self.load_state()?;
        self.connection_status_for_entries(Self::user_entries(&state))
            .await
    }

    /// Host-published status of persisted user servers plus plugin overlay servers.
    pub async fn connection_status_with_plugin_overlay(
        &self,
        overlay: McpConfig,
        sources: &BTreeMap<String, PluginMcpServerSource>,
    ) -> Result<Vec<McpConnectionStatusDto>> {
        self.connection_status_for_entries(
            self.effective_entries_with_plugin_overlay(overlay, sources)?,
        )
        .await
    }

    async fn connection_status_for_entries(
        &self,
        entries: Vec<EffectiveMcpServer>,
    ) -> Result<Vec<McpConnectionStatusDto>> {
        Ok(entries
            .into_iter()
            .map(|entry| {
                if !entry.dto.enabled || entry.dto.conflict.is_some() {
                    McpConnectionStatusDto {
                        lifecycle: Default::default(),
                        name: entry.dto.name,
                        status: "disabled".into(),
                        error: entry.dto.conflict,
                        tools: Vec::new(),
                    }
                } else {
                    self.displayed_status(&entry)
                }
            })
            .collect())
    }

    /// Connect + `initialize` + `tools/list` one config, mapping any failure to
    /// a `"failed"` status. The startup deadline covers the entire handshake;
    /// timeout and protocol failures close the temporary transport before return.
    async fn probe_with_timeout(
        name: &str,
        cfg: &McpServerConfig,
        startup_timeout: Duration,
    ) -> McpConnectionStatusDto {
        let failed = |e: CoreError| McpConnectionStatusDto {
            lifecycle: Default::default(),
            name: name.to_string(),
            status: "failed".into(),
            error: Some(e.to_string()),
            tools: Vec::new(),
        };
        let transport = match deepagent_mcp::lifecycle::connect::connect_transport_async(cfg).await
        {
            Ok(transport) => transport,
            Err(error) => return failed(error),
        };
        let client = Arc::new(McpClient::new(transport));
        let handshake = async {
            client.initialize("deepagent-studio").await?;
            tracing::info!(server = name, "MCP server initialized for connection test");
            client.list_tools().await
        };
        let result = tokio::time::timeout(startup_timeout, handshake).await;
        let close_result = tokio::time::timeout(MCP_PROBE_SHUTDOWN_TIMEOUT, client.close()).await;
        let close_error = match close_result {
            Ok(Ok(())) => None,
            Ok(Err(error)) => Some(format!("MCP test transport shutdown failed: {error}")),
            Err(_) => Some(format!(
                "MCP test transport shutdown timed out after {} seconds",
                MCP_PROBE_SHUTDOWN_TIMEOUT.as_secs()
            )),
        };
        match result {
            Err(_) => failed(CoreError::other(format!(
                "MCP startup timed out after {} seconds{}",
                startup_timeout.as_secs(),
                close_error
                    .map(|error| format!("; {error}"))
                    .unwrap_or_default()
            ))),
            Ok(Err(error)) => failed(CoreError::other(match close_error {
                Some(close_error) => format!("{error}; {close_error}"),
                None => error.to_string(),
            })),
            Ok(Ok(_)) if close_error.is_some() => {
                failed(CoreError::other(close_error.expect("checked above")))
            }
            Ok(Ok(defs)) => McpConnectionStatusDto {
                lifecycle: McpStatusDetail {
                    phase: "connected".into(),
                    ..Default::default()
                },
                name: name.to_string(),
                status: "connected".into(),
                error: None,
                tools: defs
                    .into_iter()
                    .map(|d| McpToolInfoDto {
                        name: d.name,
                        description: d.description,
                    })
                    .collect(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service() -> McpService {
        McpService::new(Arc::new(Database::open_in_memory().unwrap()))
    }

    fn service_with_builtin(
        resource_root: &std::path::Path,
        data_root: &std::path::Path,
    ) -> McpService {
        service().with_builtin_mcp(resource_root.to_path_buf(), data_root.to_path_buf())
    }

    fn stdio_dto(name: &str) -> McpServerDto {
        McpServerDto {
            response_limit_bytes: None,
            name: name.to_string(),
            transport: "stdio".into(),
            enabled: true,
            command: Some("npx".into()),
            args: vec!["-y".into(), "server-filesystem".into()],
            env: BTreeMap::new(),
            cwd: None,
            url: None,
            headers: BTreeMap::new(),
            source: "user".into(),
            source_plugin_id: None,
            source_plugin_name: None,
            declared_name: None,
            source_path: None,
            read_only: false,
            conflict: None,
        }
    }

    #[tokio::test]
    async fn h126_persisted_budget_reaches_real_resilient_registry_without_business_replay() {
        let root = tempfile::tempdir().unwrap();
        let script = root.path().join("synthetic-budget.cjs");
        let calls = root.path().join("explicit-calls");
        std::fs::write(&script, r#"
const fs=require('node:fs'),rl=require('node:readline').createInterface({input:process.stdin});
rl.on('line',line=>{
 const r=JSON.parse(line);if(r.id===undefined)return;
 let result={};
 if(r.method==='initialize')result={protocolVersion:r.params.protocolVersion,
 capabilities:{tools:{}},serverInfo:{name:'synthetic-budget',version:'1'}};
 if(r.method==='tools/list')result={tools:[{name:'burst',inputSchema:{type:'object',properties:{large:{type:'boolean'}}}}]};
 if(r.method==='tools/call'){
  fs.appendFileSync(process.env.H126_CALLS,'once\n');
  result={content:[{type:'text',text:r.params.arguments.large?'x'.repeat(4096):'small'}]};
 }
 process.stdout.write(JSON.stringify({jsonrpc:'2.0',id:r.id,result})+'\n');
});
"#).unwrap();
        let db = Arc::new(Database::open_in_memory().unwrap());
        let original = McpService::new(db.clone());
        let mut dto = stdio_dto("bounded");
        dto.command = Some("node".into());
        dto.args = vec![script.to_string_lossy().into_owned()];
        dto.env
            .insert("H126_CALLS".into(), calls.to_string_lossy().into_owned());
        dto.response_limit_bytes = Some(512);
        original.upsert(dto).unwrap();
        let reopened = McpService::new(db);
        let (registry, failures) =
            tokio::time::timeout(Duration::from_secs(5), reopened.connect_enabled())
                .await
                .expect("synthetic MCP handshake deadline")
                .unwrap();
        assert!(failures.is_empty(), "{failures:?}");
        assert_eq!(registry.server_count(), 1);
        let small = registry
            .invoke("mcp__bounded__burst", serde_json::json!({"large":false}))
            .await;
        assert!(small.is_ok());
        let large = registry
            .invoke("mcp__bounded__burst", serde_json::json!({"large":true}))
            .await;
        registry.close_all().await.unwrap();
        assert!(
            matches!(large,Err(CoreError::RemoteOutcomeUnknown{source,..})
            if matches!(*source,CoreError::McpResponseTooLarge{limit_bytes:512,..}))
        );
        assert_eq!(std::fs::read_to_string(calls).unwrap(), "once\nonce\n");
    }

    #[test]
    fn h126_response_budget_survives_dto_persistence_enabled_overlay_and_edit() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let service = McpService::new(db.clone());
        let mut dto = stdio_dto("bounded");
        dto.response_limit_bytes = Some(4096);
        service.upsert(dto).unwrap();
        let reopened = McpService::new(db);
        let listed = reopened.list().unwrap().remove(0);
        assert_eq!(listed.response_limit_bytes, Some(4096));
        let wire = serde_json::to_value(&listed).unwrap();
        assert_eq!(wire["response_limit_bytes"], 4096);
        let mut edited: McpServerDto = serde_json::from_value(wire).unwrap();
        edited.args.push("synthetic-edit".into());
        reopened.upsert(edited).unwrap();
        assert_eq!(
            reopened.enabled_config().unwrap().servers["bounded"]
                .response_limit()
                .unwrap(),
            4096
        );
        let overlay = deepagent_mcp::McpConfig::parse(
            r#"{"mcpServers":{"plugin-budget":{"command":"node","response_limit_bytes":8192}}}"#,
        )
        .unwrap();
        assert_eq!(
            reopened
                .enabled_config_with_overlay(overlay)
                .unwrap()
                .servers["plugin-budget"]
                .response_limit_bytes,
            Some(8192)
        );
        let mut invalid = reopened.list().unwrap().remove(0);
        invalid.response_limit_bytes = Some(0);
        assert!(reopened.upsert(invalid).is_err());
        assert_eq!(
            reopened.enabled_config().unwrap().servers["bounded"].response_limit_bytes,
            Some(4096)
        );
    }

    #[test]
    fn enabled_config_includes_builtin_mcp() {
        let resource = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        std::fs::write(
            resource.path().join(".mcp.json"),
            r#"{"mcpServers":{"js-reverse":{"command":"node","args":["server.js"]}}}"#,
        )
        .unwrap();

        let config = service_with_builtin(resource.path(), data.path())
            .enabled_config()
            .unwrap();

        assert_eq!(
            config.servers["js-reverse"].command.as_deref(),
            Some("node")
        );
    }

    #[test]
    fn user_mcp_server_overrides_builtin_name() {
        let resource = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        std::fs::write(
            resource.path().join(".mcp.json"),
            r#"{"mcpServers":{"js-reverse":{"command":"builtin-node"}}}"#,
        )
        .unwrap();
        let service = service_with_builtin(resource.path(), data.path());
        let mut user = stdio_dto("js-reverse");
        user.command = Some("user-node".into());
        user.args.clear();
        service.upsert(user).unwrap();

        let config = service.enabled_config().unwrap();

        assert_eq!(
            config.servers["js-reverse"].command.as_deref(),
            Some("user-node")
        );
    }

    fn stdio_config(command: &str) -> McpServerConfig {
        McpServerConfig {
            response_limit_bytes: None,
            transport: None,
            command: Some(command.into()),
            args: Vec::new(),
            env: BTreeMap::new(),
            cwd: None,
            url: None,
            headers: BTreeMap::new(),
        }
    }

    #[test]
    fn concurrent_node_preparation_installs_once_with_the_selected_runtime() {
        let node = std::env::var_os("DEEPAGENT_NODE")
            .map(PathBuf::from)
            .filter(|path| path.is_file());
        let Some(node) = node else {
            return;
        };
        let npm_cli = node
            .parent()
            .map(|parent| parent.join("node_modules/npm/bin/npm-cli.js"));
        if !npm_cli.as_ref().is_some_and(|path| path.is_file()) {
            return;
        }
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join("package.json"),
            r#"{"name":"deepagent-mcp-fixture","version":"1.0.0","private":true,"dependencies":{"local-lib":"file:lib"},"scripts":{"postinstall":"node -e \"require('fs').appendFileSync('initialized.marker','ok')\""}}"#,
        )
        .unwrap();
        std::fs::write(
            root.path().join("package-lock.json"),
            r#"{"name":"deepagent-mcp-fixture","version":"1.0.0","lockfileVersion":3,"requires":true,"packages":{"":{"name":"deepagent-mcp-fixture","version":"1.0.0","dependencies":{"local-lib":"file:lib"}},"lib":{"name":"local-lib","version":"1.0.0"},"node_modules/local-lib":{"resolved":"lib","link":true}}}"#,
        )
        .unwrap();
        std::fs::create_dir(root.path().join("lib")).unwrap();
        std::fs::write(
            root.path().join("lib/package.json"),
            r#"{"name":"local-lib","version":"1.0.0"}"#,
        )
        .unwrap();
        let mut server = stdio_config(&node.display().to_string());
        server.cwd = Some(root.path().to_path_buf());
        server
            .env
            .insert("NPM_CONFIG_OFFLINE".into(), "true".into());
        let start = std::sync::Barrier::new(3);
        std::thread::scope(|scope| {
            for _ in 0..3 {
                scope.spawn(|| {
                    start.wait();
                    McpService::ensure_node_dependencies(&server, &BTreeMap::new()).unwrap();
                });
            }
        });
        assert!(root
            .path()
            .join("node_modules/.package-lock.json")
            .is_file());
        // A later connection should reuse the installed tree too.
        McpService::ensure_node_dependencies(&server, &BTreeMap::new()).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.path().join("initialized.marker")).unwrap(),
            "ok"
        );
    }

    fn plugin_source(
        runtime_name: &str,
        declared_name: &str,
        plugin_id: &str,
    ) -> PluginMcpServerSource {
        PluginMcpServerSource {
            plugin_id: plugin_id.to_string(),
            plugin_name: plugin_id
                .split_once('@')
                .map(|(name, _)| name)
                .unwrap_or(plugin_id)
                .to_string(),
            declared_name: declared_name.to_string(),
            runtime_name: runtime_name.to_string(),
            origin: "workspace".into(),
            source_path: Some("plugin/.mcp.json".to_string()),
        }
    }

    #[test]
    fn upsert_list_get_roundtrip() {
        let svc = service();
        assert!(svc.list().unwrap().is_empty());
        svc.upsert(stdio_dto("fs")).unwrap();
        let list = svc.list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "fs");
        assert_eq!(list[0].transport, "stdio");
        assert_eq!(list[0].command.as_deref(), Some("npx"));
        assert!(list[0].enabled);

        let got = svc.get("fs").unwrap().unwrap();
        assert_eq!(got.args, vec!["-y", "server-filesystem"]);
    }

    #[test]
    fn upsert_replaces_same_name() {
        let svc = service();
        svc.upsert(stdio_dto("fs")).unwrap();
        let mut updated = stdio_dto("fs");
        updated.command = Some("node".into());
        svc.upsert(updated).unwrap();
        let list = svc.list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].command.as_deref(), Some("node"));
    }

    #[test]
    fn http_server_requires_secure_url() {
        let svc = service();
        let mut dto = stdio_dto("api");
        dto.transport = "http".into();
        dto.command = None;
        dto.url = Some("http://evil.example.com/mcp".into());
        assert!(svc.upsert(dto).is_err()); // insecure url rejected by validate
    }

    #[test]
    fn http_server_accepts_https() {
        let svc = service();
        let mut dto = stdio_dto("api");
        dto.transport = "http".into();
        dto.command = None;
        dto.url = Some("https://mcp.example.com/mcp".into());
        assert!(svc.upsert(dto).is_ok());
    }

    #[test]
    fn enable_disable_and_enabled_config() {
        let svc = service();
        svc.upsert(stdio_dto("a")).unwrap();
        svc.upsert(stdio_dto("b")).unwrap();
        assert!(svc.set_enabled("b", false).unwrap());
        // enabled_config only contains "a".
        let cfg = svc.enabled_config().unwrap();
        assert!(cfg.servers.contains_key("a"));
        assert!(!cfg.servers.contains_key("b"));
        // list still shows both, b disabled.
        let list = svc.list().unwrap();
        assert_eq!(list.len(), 2);
        assert!(!list.iter().find(|s| s.name == "b").unwrap().enabled);
    }

    #[test]
    fn remove_server() {
        let svc = service();
        svc.upsert(stdio_dto("fs")).unwrap();
        assert!(svc.remove("fs").unwrap());
        assert!(svc.list().unwrap().is_empty());
        assert!(!svc.remove("fs").unwrap());
    }

    #[test]
    fn empty_name_rejected() {
        let svc = service();
        let mut dto = stdio_dto("");
        dto.name = "  ".into();
        assert!(svc.upsert(dto).is_err());
    }

    #[test]
    fn set_enabled_unknown_is_false() {
        let svc = service();
        assert!(!svc.set_enabled("ghost", true).unwrap());
    }

    #[tokio::test]
    async fn connect_enabled_skips_unreachable_servers() {
        let svc = service();
        // A stdio server whose command does not exist: connect must fail
        // gracefully (recorded as a failure, not an error), leaving an empty
        // registry rather than blocking the run.
        let mut dto = stdio_dto("ghost");
        dto.command = Some("definitely-not-a-real-binary-xyz".into());
        dto.args = vec![];
        svc.upsert(dto).unwrap();

        let (registry, failures) = svc.connect_enabled().await.unwrap();
        assert_eq!(registry.server_count(), 0);
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].0, "ghost");
    }

    #[tokio::test]
    async fn connect_enabled_empty_when_no_servers() {
        let svc = service();
        let (registry, failures) = svc.connect_enabled().await.unwrap();
        assert_eq!(registry.server_count(), 0);
        assert!(failures.is_empty());
    }

    #[tokio::test]
    async fn connect_enabled_ignores_disabled_servers() {
        let svc = service();
        let mut dto = stdio_dto("off");
        dto.command = Some("definitely-not-a-real-binary-xyz".into());
        svc.upsert(dto).unwrap();
        svc.set_enabled("off", false).unwrap();
        // Disabled server is not even attempted → no failures.
        let (_registry, failures) = svc.connect_enabled().await.unwrap();
        assert!(failures.is_empty());
    }

    #[tokio::test]
    async fn test_server_reports_failed_for_bad_command() {
        let svc = service();
        let mut dto = stdio_dto("ghost");
        dto.command = Some("definitely-not-a-real-binary-xyz".into());
        dto.args = vec![];
        // test_server never errors on connect problems — it captures them.
        let status = svc.test_server(dto).await.unwrap();
        assert_eq!(status.name, "ghost");
        assert_eq!(status.status, "failed");
        assert!(status.error.is_some());
        assert!(status.tools.is_empty());
    }

    #[tokio::test]
    async fn test_server_deadlines_stdio_initialize() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("held-mcp-probe.cjs");
        let started = dir.path().join("initialize-started");
        let release = dir.path().join("release-initialize");
        std::fs::write(
            &script,
            r#"
const fs = require('node:fs');
const readline = require('node:readline');
const started = process.argv[2];
const release = process.argv[3];
function reply(id, result) {
  process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id, result }) + '\n');
}
readline.createInterface({ input: process.stdin }).on('line', line => {
  const request = JSON.parse(line);
  if (request.method === 'initialize') {
    fs.writeFileSync(started, 'received');
    const timer = setInterval(() => {
      if (!fs.existsSync(release)) return;
      clearInterval(timer);
      reply(request.id, {
        protocolVersion: request.params.protocolVersion,
        capabilities: { tools: {} },
        serverInfo: { name: 'held-probe', version: '1' }
      });
    }, 10);
  } else if (request.method === 'tools/list') {
    reply(request.id, { tools: [] });
  } else if (request.id !== undefined) {
    reply(request.id, {});
  }
});
"#,
        )
        .unwrap();

        let svc = service();
        let mut dto = stdio_dto("held-probe");
        dto.command = Some("node".into());
        dto.args = vec![
            script.to_string_lossy().into_owned(),
            started.to_string_lossy().into_owned(),
            release.to_string_lossy().into_owned(),
        ];
        let probe = tokio::spawn(async move {
            svc.test_server_with_timeout(dto, Some(Duration::from_secs(2)))
                .await
        });

        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while !started.exists() {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the real MCP child must receive initialize");

        let began = tokio::time::Instant::now();
        let result = tokio::time::timeout(std::time::Duration::from_secs(4), probe)
            .await
            .expect("MCP probe must honor its startup deadline")
            .expect("MCP probe task must not panic")
            .unwrap();
        let elapsed = began.elapsed();

        eprintln!(
            "MCP initialize deadline: elapsed_ms={}, status={}, error={:?}",
            elapsed.as_millis(),
            result.status,
            result.error
        );
        assert!(
            result.status == "failed"
                && result
                    .error
                    .as_deref()
                    .is_some_and(|error| error.contains("MCP startup timed out")),
            "initialize timeout must be surfaced as a failed connection test"
        );
        assert!(elapsed < Duration::from_secs(4));
        assert!(
            !release.exists(),
            "the hung fixture was not manually released"
        );
    }

    #[tokio::test]
    async fn test_server_deadlines_stdio_tools_list() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("held-mcp-tools-list.cjs");
        let started = dir.path().join("tools-list-started");
        let release = dir.path().join("release-tools-list");
        std::fs::write(
            &script,
            r#"
const fs = require('node:fs');
const readline = require('node:readline');
const started = process.argv[2];
const release = process.argv[3];
function reply(id, result) {
  process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id, result }) + '\n');
}
readline.createInterface({ input: process.stdin }).on('line', line => {
  const request = JSON.parse(line);
  if (request.method === 'initialize') {
    reply(request.id, {
      protocolVersion: request.params.protocolVersion,
      capabilities: { tools: {} },
      serverInfo: { name: 'held-tools-list', version: '1' }
    });
  } else if (request.method === 'tools/list') {
    fs.writeFileSync(started, 'received');
    const timer = setInterval(() => {
      if (!fs.existsSync(release)) return;
      clearInterval(timer);
      reply(request.id, { tools: [] });
    }, 10);
  } else if (request.id !== undefined) {
    reply(request.id, {});
  }
});
"#,
        )
        .unwrap();

        let svc = service();
        let mut dto = stdio_dto("held-tools-list");
        dto.command = Some("node".into());
        dto.args = vec![
            script.to_string_lossy().into_owned(),
            started.to_string_lossy().into_owned(),
            release.to_string_lossy().into_owned(),
        ];
        let probe = tokio::spawn(async move {
            svc.test_server_with_timeout(dto, Some(Duration::from_secs(2)))
                .await
        });

        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while !started.exists() {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the real MCP child must receive tools/list after initialize");

        let began = tokio::time::Instant::now();
        let result = tokio::time::timeout(std::time::Duration::from_secs(4), probe)
            .await
            .expect("MCP probe must honor its startup deadline")
            .expect("MCP probe task must not panic")
            .unwrap();
        let elapsed = began.elapsed();

        eprintln!(
            "MCP tools/list deadline: elapsed_ms={}, status={}, error={:?}",
            elapsed.as_millis(),
            result.status,
            result.error
        );
        assert!(
            result.status == "failed"
                && result
                    .error
                    .as_deref()
                    .is_some_and(|error| error.contains("MCP startup timed out")),
            "tools/list timeout must be surfaced as a failed connection test"
        );
        assert!(elapsed < Duration::from_secs(4));
        assert!(
            !release.exists(),
            "the hung fixture was not manually released"
        );
    }

    #[tokio::test]
    async fn test_server_invalid_config_errors() {
        // An invalid DTO (insecure http url) is rejected before any connection
        // attempt — this is a genuine Err, not a "failed" status.
        let svc = service();
        let mut dto = stdio_dto("api");
        dto.transport = "http".into();
        dto.command = None;
        dto.url = Some("http://evil.example.com/mcp".into());
        assert!(svc.test_server(dto).await.is_err());
    }

    #[tokio::test]
    async fn connection_status_marks_disabled_without_connecting() {
        let svc = service();
        let mut dto = stdio_dto("off");
        dto.command = Some("definitely-not-a-real-binary-xyz".into());
        svc.upsert(dto).unwrap();
        svc.set_enabled("off", false).unwrap();

        let statuses = svc.connection_status().await.unwrap();
        assert_eq!(statuses.len(), 1);
        assert_eq!(statuses[0].name, "off");
        assert_eq!(statuses[0].status, "disabled");
        assert!(statuses[0].error.is_none());
    }

    #[tokio::test]
    async fn connection_status_reads_cached_state_without_starting_servers() {
        let svc = service();
        let mut dto = stdio_dto("ghost");
        dto.command = Some("definitely-not-a-real-binary-xyz".into());
        dto.args = vec![];
        svc.upsert(dto).unwrap();

        let statuses = svc.connection_status().await.unwrap();
        assert_eq!(statuses.len(), 1);
        assert_eq!(statuses[0].status, "preparing");
        assert!(statuses[0].error.is_none());
        assert!(statuses[0].tools.is_empty());
        assert_eq!(svc.cached_status("ghost").status, "preparing");
    }

    #[tokio::test]
    async fn connected_registry_only_reads_published_servers() {
        let svc = service();
        let mut dto = stdio_dto("ghost");
        dto.command = Some("definitely-not-a-real-binary-xyz".into());
        dto.args = vec![];
        svc.upsert(dto).unwrap();

        let (reg1, failures1) = svc.connected_registry().await.unwrap();
        assert!(failures1.is_empty());
        assert_eq!(reg1.server_count(), 0);
        assert_eq!(svc.cached_status("ghost").status, "preparing");

        // A config update is not itself a connection attempt. It only changes
        // the allow-list used to project the already-published host snapshot.
        let mut other = stdio_dto("ghost2");
        other.command = Some("definitely-not-a-real-binary-xyz".into());
        other.args = vec![];
        svc.upsert(other).unwrap();
        let (reg3, _) = svc.connected_registry().await.unwrap();
        assert_eq!(reg3.server_count(), 0);
        assert_eq!(svc.cached_status("ghost2").status, "preparing");
    }

    #[tokio::test]
    async fn invalidating_legacy_owner_does_not_start_connections() {
        let svc = service();
        let (reg1, failures) = svc.connected_registry().await.unwrap();
        assert!(failures.is_empty());
        assert_eq!(reg1.server_count(), 0);

        svc.invalidate_connected_registry().await.unwrap();

        let (reg2, _) = svc.connected_registry().await.unwrap();
        assert_eq!(reg2.server_count(), 0);
    }

    #[tokio::test]
    async fn connected_registry_does_not_initialize_plugin_overlay() {
        let svc = service();
        let mut overlay = McpConfig {
            servers: BTreeMap::new(),
        };
        overlay.servers.insert(
            "plugin__docs_plugin__docs".to_string(),
            stdio_config("definitely-not-a-real-binary-xyz"),
        );
        let mut sources = BTreeMap::new();
        sources.insert(
            "plugin__docs_plugin__docs".to_string(),
            plugin_source("plugin__docs_plugin__docs", "docs", "docs-plugin@workspace"),
        );

        let (reg1, failures1) = svc
            .connected_registry_with_plugin_overlay(overlay, &sources)
            .await
            .unwrap();
        assert!(failures1.is_empty());
        assert_eq!(reg1.server_count(), 0);
        assert_eq!(
            svc.cached_status("plugin__docs_plugin__docs").status,
            "preparing"
        );

        let (reg2, failures2) = svc
            .connected_registry_with_plugin_overlay(
                McpConfig {
                    servers: BTreeMap::new(),
                },
                &BTreeMap::new(),
            )
            .await
            .unwrap();

        assert!(failures2.is_empty());
        assert_eq!(reg2.server_count(), 0);
    }

    #[test]
    fn plugin_overlay_entries_are_listed_as_read_only() {
        let svc = service();
        let mut overlay = McpConfig {
            servers: BTreeMap::new(),
        };
        overlay.servers.insert(
            "plugin__docs_plugin__docs".to_string(),
            stdio_config("node"),
        );
        let mut sources = BTreeMap::new();
        sources.insert(
            "plugin__docs_plugin__docs".to_string(),
            plugin_source("plugin__docs_plugin__docs", "docs", "docs-plugin@workspace"),
        );

        let list = svc
            .list_with_plugin_overlay(overlay.clone(), &sources)
            .unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].source, "plugin");
        assert!(list[0].read_only);
        assert!(list[0].enabled);
        assert_eq!(
            list[0].source_plugin_id.as_deref(),
            Some("docs-plugin@workspace")
        );
        assert_eq!(list[0].declared_name.as_deref(), Some("docs"));

        let effective = svc
            .enabled_config_with_plugin_overlay(overlay, &sources)
            .unwrap();
        assert!(effective.servers.contains_key("plugin__docs_plugin__docs"));
    }

    #[test]
    fn user_mcp_server_name_has_priority_over_plugin_declared_name() {
        let svc = service();
        svc.upsert(stdio_dto("docs")).unwrap();
        svc.set_enabled("docs", false).unwrap();

        let mut overlay = McpConfig {
            servers: BTreeMap::new(),
        };
        overlay.servers.insert(
            "plugin__docs_plugin__docs".to_string(),
            stdio_config("node"),
        );
        let mut sources = BTreeMap::new();
        sources.insert(
            "plugin__docs_plugin__docs".to_string(),
            plugin_source("plugin__docs_plugin__docs", "docs", "docs-plugin@workspace"),
        );

        let list = svc
            .list_with_plugin_overlay(overlay.clone(), &sources)
            .unwrap();
        let plugin = list
            .iter()
            .find(|server| server.name == "plugin__docs_plugin__docs")
            .unwrap();
        assert!(plugin.read_only);
        assert!(!plugin.enabled);
        assert!(plugin
            .conflict
            .as_deref()
            .unwrap()
            .contains("user MCP server 'docs' has priority"));

        let effective = svc
            .enabled_config_with_plugin_overlay(overlay, &sources)
            .unwrap();
        assert!(effective.servers.is_empty());
    }

    #[tokio::test]
    async fn plugin_overlay_conflict_reports_disabled_status() {
        let svc = service();
        svc.upsert(stdio_dto("docs")).unwrap();

        let mut overlay = McpConfig {
            servers: BTreeMap::new(),
        };
        overlay.servers.insert(
            "plugin__docs_plugin__docs".to_string(),
            stdio_config("definitely-not-a-real-binary-xyz"),
        );
        let mut sources = BTreeMap::new();
        sources.insert(
            "plugin__docs_plugin__docs".to_string(),
            plugin_source("plugin__docs_plugin__docs", "docs", "docs-plugin@workspace"),
        );

        let statuses = svc
            .connection_status_with_plugin_overlay(overlay, &sources)
            .await
            .unwrap();
        let plugin = statuses
            .iter()
            .find(|status| status.name == "plugin__docs_plugin__docs")
            .unwrap();
        assert_eq!(plugin.status, "disabled");
        assert!(plugin
            .error
            .as_deref()
            .unwrap()
            .contains("user MCP server 'docs' has priority"));
    }

    #[tokio::test]
    async fn connection_status_mixes_states_in_name_order() {
        // Snapshot reads preserve the (name-sorted) order; enabled servers that
        // have not published a result remain preparing, while disabled stays explicit.
        let svc = service();
        for name in ["a_on", "b_off", "c_on"] {
            let mut dto = stdio_dto(name);
            dto.command = Some("definitely-not-a-real-binary-xyz".into());
            dto.args = vec![];
            svc.upsert(dto).unwrap();
        }
        svc.set_enabled("b_off", false).unwrap();

        let statuses = svc.connection_status().await.unwrap();
        let names: Vec<_> = statuses.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["a_on", "b_off", "c_on"]);
        assert_eq!(statuses[0].status, "preparing");
        assert_eq!(statuses[1].status, "disabled");
        assert_eq!(statuses[2].status, "preparing");
    }

    /// Live smoke test against the official MCP "everything" reference server.
    /// Ignored by default (needs network + npx). Run manually on Windows:
    ///   cargo test -p deepagent-app-core --lib -- --ignored everything
    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires network + npx (Node)"]
    async fn connects_to_everything_reference_server() {
        let svc = service();
        let dto = McpServerDto {
            response_limit_bytes: None,
            name: "everything".into(),
            transport: "stdio".into(),
            enabled: true,
            // On Windows `npx` is `npx.cmd`; spawn it via `cmd /c`.
            command: Some("cmd".into()),
            args: vec![
                "/c".into(),
                "npx".into(),
                "-y".into(),
                "@modelcontextprotocol/server-everything".into(),
            ],
            env: BTreeMap::new(),
            cwd: None,
            url: None,
            headers: BTreeMap::new(),
            source: "user".into(),
            source_plugin_id: None,
            source_plugin_name: None,
            declared_name: None,
            source_path: None,
            read_only: false,
            conflict: None,
        };
        let status = svc.test_server(dto).await.unwrap();
        assert_eq!(
            status.status, "connected",
            "connect error: {:?}",
            status.error
        );
        assert!(
            status.tools.iter().any(|t| t.name == "echo"),
            "expected an 'echo' tool, got: {:?}",
            status.tools.iter().map(|t| &t.name).collect::<Vec<_>>()
        );
    }
}
