#![allow(dead_code)]
//! Environment diagnostics for `/doctor`.
//!
//! Inspired by Claude Code's doctor flow: keep each check small, structured,
//! and paired with a concrete repair hint so the UI can render a scan-friendly
//! green/yellow/red report.

use std::path::Path;
use std::process::Command;

use deepagent_core::error::{CoreError, Result};
use deepagent_persistence::Database;
use serde::{Deserialize, Serialize};

#[cfg(test)]
use crate::settings::WebSearchSettings;
use crate::settings::{SettingsService, WebSearchSettingsView};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Severity for one diagnostic check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagStatus {
    /// Check passed.
    Ok,
    /// Check is degraded or unavailable but not necessarily blocking.
    Warning,
    /// Check failed and likely blocks normal agent use.
    Error,
}

/// One structured diagnostic result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticResult {
    /// Stable display name.
    pub name: String,
    /// Green/yellow/red status.
    pub status: DiagStatus,
    /// Short diagnosis.
    pub detail: String,
    /// Optional actionable repair hint.
    pub fix_hint: Option<String>,
}

impl DiagnosticResult {
    fn ok(name: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            status: DiagStatus::Ok,
            detail: detail.into(),
            fix_hint: None,
        }
    }

    fn warning(
        name: impl Into<String>,
        detail: impl Into<String>,
        fix_hint: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            status: DiagStatus::Warning,
            detail: detail.into(),
            fix_hint: Some(fix_hint.into()),
        }
    }

    fn error(
        name: impl Into<String>,
        detail: impl Into<String>,
        fix_hint: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            status: DiagStatus::Error,
            detail: detail.into(),
            fix_hint: Some(fix_hint.into()),
        }
    }
}

/// Run the full doctor suite.
pub async fn run_diagnostics(
    settings: &SettingsService,
    db: &Database,
    workspace_root: &Path,
    app_data_dir: &Path,
) -> Vec<DiagnosticResult> {
    let mut results = Vec::with_capacity(6);
    // The selected provider's SDK /models request also checks connectivity,
    // including configured HTTP proxy/TLS policy. A fixed-host TCP probe would
    // diagnose another service and bypass that policy.
    results.push(check_api_key(settings).await);
    results.push(check_web_search(settings));
    results.push(check_git());
    results.push(check_workspace_permissions(workspace_root));
    results.push(check_database(db));
    results.push(check_disk_space(app_data_dir));
    results
}

fn check_web_search(settings: &SettingsService) -> DiagnosticResult {
    match settings.web_search_settings_view() {
        Ok(config) => diagnose_web_search_config(config),
        Err(e) => DiagnosticResult::warning(
            "Web search",
            format!("could not read web-search settings: {e}"),
            "Initialize settings, then choose a web-search provider in Settings.",
        ),
    }
}

fn diagnose_web_search_config(config: WebSearchSettingsView) -> DiagnosticResult {
    let enabled: Vec<_> = config
        .settings
        .engines
        .iter()
        .filter(|engine| engine.enabled)
        .collect();
    if enabled.is_empty() {
        return DiagnosticResult::warning(
            "Web search",
            "all search engines are disabled; web_fetch remains available",
            "Enable one or more search engines in Settings when current web results are needed.",
        );
    }
    let pending = config
        .engine_statuses
        .iter()
        .filter(|status| status.state == crate::settings::WebSearchConfigState::NeedsConfiguration)
        .count();
    if pending > 0 {
        DiagnosticResult::warning(
            "Web search",
            format!("{pending} enabled search engine(s) need configuration; readiness does not verify network availability"),
            "Configure an API key or SearXNG instance in Settings, or disable that engine.",
        )
    } else {
        let names = enabled
            .iter()
            .map(|engine| engine.id.label())
            .collect::<Vec<_>>()
            .join(", ");
        DiagnosticResult::ok(
            "Web search",
            format!("configured engines: {names}; network reachability was not tested"),
        )
    }
}

/// Render diagnostics into the slash-command acknowledgement.
pub fn format_diagnostics(results: &[DiagnosticResult]) -> String {
    let mut out = String::from("Doctor diagnostics:\n");
    for result in results {
        let mark = match result.status {
            DiagStatus::Ok => "[OK]",
            DiagStatus::Warning => "[WARN]",
            DiagStatus::Error => "[ERROR]",
        };
        out.push_str(&format!("- {mark} {}: {}", result.name, result.detail));
        if let Some(hint) = &result.fix_hint {
            out.push_str(&format!(" Fix: {hint}"));
        }
        out.push('\n');
    }
    out.trim_end().to_string()
}

async fn check_api_key(settings: &SettingsService) -> DiagnosticResult {
    match settings.harness_models().validate_selected_provider().await {
        Ok(count) => DiagnosticResult::ok(
            "API Key",
            format!("selected provider returned {count} model(s)"),
        ),
        Err(error) => DiagnosticResult::error(
            "API Key",
            sanitize_diagnostic_error(&error, ""),
            "Check the selected provider, model and API key in Settings.",
        ),
    }
}

fn sanitize_diagnostic_error(error: &CoreError, configured_key: &str) -> String {
    let mut detail = error.to_string();
    if !configured_key.trim().is_empty() {
        detail = detail.replace(configured_key, "[redacted]");
    }

    let mut redact_next = false;
    let mut words = Vec::new();
    for word in detail.split_whitespace() {
        if redact_next {
            words.push("[redacted]".to_string());
            redact_next = false;
        } else if word.eq_ignore_ascii_case("bearer") {
            words.push(word.to_string());
            redact_next = true;
        } else if let Some(start) = word.find("sk-") {
            words.push(format!("{}sk-…", &word[..start]));
        } else {
            words.push(word.to_string());
        }
    }

    let mut sanitized = words.join(" ");
    if sanitized.chars().count() > 2_000 {
        sanitized = sanitized.chars().take(2_000).collect();
        sanitized.push('…');
    }
    sanitized
}

fn check_git() -> DiagnosticResult {
    let version = deepagent_workspace::git_sdk::library_version();
    DiagnosticResult::ok("Git", format!("Built-in libgit2 {}.{}.{}; external Git is optional for native local operations (remote CLI compatibility, worktree lifecycle and hooks may still need it)", version.0, version.1, version.2))
}

fn check_workspace_permissions(root: &Path) -> DiagnosticResult {
    if let Err(e) = std::fs::create_dir_all(root) {
        return DiagnosticResult::error(
            "Workspace permissions",
            format!("workspace directory is not accessible: {e}"),
            "Choose a writable project folder or fix directory permissions.",
        );
    }
    let path = root.join(format!(".deepagent_doctor_{}.tmp", std::process::id()));
    match std::fs::write(&path, b"doctor") {
        Ok(()) => {
            let _ = std::fs::remove_file(&path);
            DiagnosticResult::ok(
                "Workspace permissions",
                format!("read/write check passed in {}", root.display()),
            )
        }
        Err(e) => DiagnosticResult::error(
            "Workspace permissions",
            format!("could not write {}: {e}", path.display()),
            "Choose a writable project folder or fix directory permissions.",
        ),
    }
}

fn check_database(db: &Database) -> DiagnosticResult {
    match db.with_conn(|conn| {
        let value: String = conn
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .map_err(|e| CoreError::Persistence(e.to_string()))?;
        Ok(value)
    }) {
        Ok(value) if value == "ok" => DiagnosticResult::ok("Database", "SQLite integrity_check ok"),
        Ok(value) => DiagnosticResult::error(
            "Database",
            format!("SQLite integrity_check returned: {value}"),
            "Back up the app data directory and recreate the database.",
        ),
        Err(e) => DiagnosticResult::error(
            "Database",
            format!("could not run SQLite integrity_check: {e}"),
            "Restart the app; if this repeats, back up and recreate the database.",
        ),
    }
}

fn check_disk_space(app_data_dir: &Path) -> DiagnosticResult {
    match available_space_bytes(app_data_dir) {
        Ok(bytes) if bytes >= 100 * 1024 * 1024 => DiagnosticResult::ok(
            "Disk space",
            format!(
                "{} free near {}",
                format_bytes(bytes),
                app_data_dir.display()
            ),
        ),
        Ok(bytes) => DiagnosticResult::warning(
            "Disk space",
            format!(
                "only {} free near {}",
                format_bytes(bytes),
                app_data_dir.display()
            ),
            "Free at least 100 MB on the app-data volume.",
        ),
        Err(e) => DiagnosticResult::warning(
            "Disk space",
            format!("could not determine free space: {e}"),
            "Ensure the app-data directory is on a healthy writable volume.",
        ),
    }
}

#[cfg(windows)]
fn available_space_bytes(path: &Path) -> Result<u64> {
    let root = drive_root(path).ok_or_else(|| CoreError::other("path has no drive root"))?;
    let script = format!("(Get-PSDrive -Name '{}').Free", root.trim_end_matches(':'));
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-Command", &script]);
    configure_hidden_process(&mut cmd);
    let output = cmd
        .output()
        .map_err(|e| CoreError::other(format!("failed to run PowerShell: {e}")))?;
    if !output.status.success() {
        return Err(CoreError::other(format!(
            "PowerShell exited with {}",
            output.status
        )));
    }
    parse_u64_stdout(&output.stdout)
}

#[cfg(not(windows))]
fn available_space_bytes(path: &Path) -> Result<u64> {
    let output = Command::new("df")
        .args(["-Pk", &path.to_string_lossy()])
        .output()
        .map_err(|e| CoreError::other(format!("failed to run df: {e}")))?;
    if !output.status.success() {
        return Err(CoreError::other(format!(
            "df exited with {}",
            output.status
        )));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout
        .lines()
        .nth(1)
        .ok_or_else(|| CoreError::other("df output was missing data row"))?;
    let available_kb = line
        .split_whitespace()
        .nth(3)
        .ok_or_else(|| CoreError::other("df output was missing available column"))?
        .parse::<u64>()
        .map_err(|e| CoreError::other(format!("bad df available column: {e}")))?;
    Ok(available_kb * 1024)
}

#[cfg(windows)]
fn drive_root(path: &Path) -> Option<String> {
    let path = std::path::PathBuf::from(path);
    let mut components = path.components();
    match components.next()? {
        std::path::Component::Prefix(prefix) => Some(prefix.as_os_str().to_string_lossy().into()),
        _ => None,
    }
}

#[cfg(windows)]
fn parse_u64_stdout(stdout: &[u8]) -> Result<u64> {
    String::from_utf8_lossy(stdout)
        .trim()
        .parse::<u64>()
        .map_err(|e| CoreError::other(format!("bad free-space output: {e}")))
}

fn configure_hidden_process(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

fn format_bytes(bytes: u64) -> String {
    const MB: u64 = 1024 * 1024;
    const GB: u64 = 1024 * MB;
    if bytes >= GB {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    } else {
        format!("{} MB", bytes / MB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret_store::MemorySecretStore;
    use async_trait::async_trait;
    use deepagent_core::error::Result;
    use deepagent_models::transport::{EventSink, HttpTransport, MockTransport, TransportRequest};
    use std::sync::Arc;

    struct ErrorTransport(String);

    #[async_trait]
    impl HttpTransport for ErrorTransport {
        fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
            let message = self.0.clone();
            crate::sdk_http_fixture::routed_status(
                move |_| {
                    (
                        401,
                        serde_json::json!({"error":{
                            "type":"authentication_error","code":"invalid_api_key","message":message
                        }})
                        .to_string(),
                    )
                },
                |_| {},
            )
        }

        async fn stream(
            &self,
            _request: TransportRequest,
            _sink: &mut dyn EventSink,
        ) -> Result<()> {
            panic!("doctor must use SDK model discovery")
        }
    }

    fn settings_with_models(db: Arc<Database>) -> SettingsService {
        let body = r#"{"object":"list","data":[
            {"id":"deepseek-v4-flash","object":"model","owned_by":"deepseek"},
            {"id":"deepseek-v4-pro","object":"model","owned_by":"deepseek"}
        ]}"#;
        SettingsService::new(
            db,
            Arc::new(MockTransport::with_get_json(body)),
            Arc::new(MemorySecretStore::new()),
        )
    }

    #[test]
    fn formats_statuses_with_hints() {
        let results = vec![
            DiagnosticResult::ok("Git", "git version 2"),
            DiagnosticResult::warning("Disk", "low", "free space"),
            DiagnosticResult::error("API", "missing", "set key"),
        ];
        let text = format_diagnostics(&results);
        assert!(text.contains("[OK] Git"));
        assert!(text.contains("[WARN] Disk"));
        assert!(text.contains("Fix: free space"));
        assert!(text.contains("[ERROR] API"));
    }

    #[test]
    fn database_integrity_check_passes_for_fresh_db() {
        let db = Database::open_in_memory().unwrap();
        let result = check_database(&db);
        assert_eq!(result.status, DiagStatus::Ok);
    }

    #[test]
    fn workspace_permission_check_writes_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let result = check_workspace_permissions(dir.path());
        assert_eq!(result.status, DiagStatus::Ok);
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn web_search_diagnostic_warns_when_enabled_engine_needs_configuration() {
        let mut settings = WebSearchSettings::default();
        for engine in &mut settings.engines {
            engine.enabled = engine.id == crate::settings::WebSearchEngineId::Searxng;
        }
        let result = diagnose_web_search_config(WebSearchSettingsView {
            engine_statuses: vec![crate::settings::WebSearchEngineStatus {
                id: crate::settings::WebSearchEngineId::Searxng,
                state: crate::settings::WebSearchConfigState::NeedsConfiguration,
                last_test: None,
            }],
            settings,
        });
        assert_eq!(result.status, DiagStatus::Warning);
        assert!(result.detail.contains("need configuration"));
    }

    #[test]
    fn web_search_diagnostic_reports_deepseek_first() {
        let mut settings = WebSearchSettings::default();
        for engine in &mut settings.engines {
            engine.enabled = engine.id == crate::settings::WebSearchEngineId::Duckduckgo;
        }
        let result = diagnose_web_search_config(WebSearchSettingsView {
            settings,
            engine_statuses: vec![crate::settings::WebSearchEngineStatus {
                id: crate::settings::WebSearchEngineId::Duckduckgo,
                state: crate::settings::WebSearchConfigState::Ready,
                last_test: None,
            }],
        });
        assert_eq!(result.status, DiagStatus::Ok);
        assert!(result.detail.contains("duckduckgo"));
    }

    #[tokio::test]
    async fn api_key_check_validates_with_models_endpoint() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let settings = settings_with_models(db);
        crate::registry_fixture::configure(&settings, "sk-test")
            .await
            .unwrap();
        let result = check_api_key(&settings).await;
        assert_eq!(result.status, DiagStatus::Ok);
    }

    #[tokio::test]
    async fn diagnostics_use_provider_sdk_validation_without_an_unrelated_host_probe() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let settings = settings_with_models(db.clone());
        crate::registry_fixture::configure(&settings, "synthetic")
            .await
            .unwrap();
        let directory = tempfile::tempdir().unwrap();
        let results = run_diagnostics(&settings, &db, directory.path(), directory.path()).await;
        assert_eq!(results.len(), 6);
        assert_eq!(results[0].name, "API Key");
        assert_eq!(results[0].status, DiagStatus::Ok);
        assert!(results.iter().all(|result| result.name != "Network"));
        assert!(results
            .iter()
            .all(|result| !result.detail.contains("api.deepseek.com")));
    }

    #[tokio::test]
    async fn audit_api_key_check_redacts_credentials_reflected_by_get_errors() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let secret = "sk-audit-secret-placeholder";
        let secrets = Arc::new(MemorySecretStore::new());
        let configured = SettingsService::new(
            db.clone(),
            Arc::new(MockTransport::with_get_json(
                r#"{"data":[{"id":"doctor-model"}]}"#,
            )),
            secrets.clone(),
        );
        crate::registry_fixture::configure(&configured, secret)
            .await
            .unwrap();
        let transport = Arc::new(ErrorTransport(format!(
            "GET /models returned 401: credential rejected: Bearer {secret}"
        )));
        let settings = SettingsService::new(db, transport, secrets);

        let result = check_api_key(&settings).await;

        assert_eq!(result.status, DiagStatus::Error);
        assert!(
            !result.detail.contains(secret),
            "doctor diagnostic contains the API key: {}",
            result.detail
        );
    }
}
