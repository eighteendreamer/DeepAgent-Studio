//! Owned installations use the existing resource installer and install ledger.
//! Unknown external installations are never inferred to be owned directories.
use super::*;
use crate::install_ledger::{
    InstallKind, InstallSource, InstallSourceKind, LedgerEntry, LedgerStore,
};
use crate::runtime_service::{Downloader, RuntimeService};
use deepagent_tools::ToolExecutionContext;
use std::path::{Path, PathBuf};
#[path = "managed/external.rs"]
mod external;
#[path = "managed/filesystem.rs"]
mod filesystem;
#[path = "managed/install.rs"]
mod install;
#[path = "managed/removal.rs"]
mod removal;
use filesystem::*;
#[cfg(test)]
#[path = "managed/tests.rs"]
mod tests;

#[derive(Clone)]
pub struct LocalAgentCliManagementBackend {
    root: PathBuf,
    resources: PathBuf,
    home: PathBuf,
    runtime: Arc<crate::RuntimeBroker>,
    downloader: Arc<dyn Downloader>,
}
impl LocalAgentCliManagementBackend {
    pub fn new(
        root: PathBuf,
        resources: PathBuf,
        runtime: Arc<crate::RuntimeBroker>,
        downloader: Arc<dyn Downloader>,
    ) -> Result<Self> {
        if !root.is_absolute() || !resources.starts_with(&root) {
            return Err(CoreError::invalid(
                "CLI resources must be inside the configured data root",
            ));
        }
        Ok(Self {
            root,
            resources,
            home: crate::data_root::home_dir()
                .ok_or_else(|| CoreError::invalid("user home unavailable"))?,
            runtime,
            downloader,
        })
    }
    fn ledger(&self) -> LedgerStore {
        LedgerStore::at(
            &self.root,
            self.root.join(crate::install_ledger::LEDGER_FILE),
        )
    }
    fn base(&self, id: &str) -> PathBuf {
        self.resources.join("agent-clis").join(id)
    }
    fn entry(&self, id: &str) -> Result<Option<LedgerEntry>> {
        Ok(self
            .ledger()
            .read()?
            .entries
            .into_iter()
            .find(|e| e.kind == InstallKind::Runtime && e.id == ledger_id(id)))
    }
}
fn ledger_id(id: &str) -> String {
    format!("agent-cli:{id}")
}
struct Prepared {
    host: LocalAgentCliManagementBackend,
    request: AgentCliManagementRequest,
    preview: AgentCliManagementPreview,
    release: Option<releases::Release>,
    previous: Option<LedgerEntry>,
    targets: Vec<Target>,
    progress: Option<AgentCliManagementProgressFn>,
    npm: Option<external::NpmRemoval>,
    external_program: Option<PathBuf>,
    extra_preserved: Vec<String>,
}

#[async_trait]
impl AgentCliManagementBackend for LocalAgentCliManagementBackend {
    async fn after_publish(&self, cli_id: &str) -> Result<Vec<String>> {
        let host = self.clone();
        let cli_id = cli_id.to_string();
        tokio::task::spawn_blocking(move || {
            let base = host.base(&cli_id);
            checked(&base, &host.root)?;
            let _lock = deepagent_persistence::fs_commit::lock_operation_file(
                &base.join("management.lock"),
            )
            .map_err(io)?;
            let Some(mut entry) = host.entry(&cli_id)? else {
                return Ok(vec![]);
            };
            let program = entry.absolute_path(&host.root)?;
            let mut retained = vec![];
            let mut notes = vec![];
            for relative in &entry.sidecars {
                let path = host.root.join(relative);
                checked(&path, &base)?;
                if program.starts_with(&path) {
                    retained.push(relative.clone());
                    continue;
                }
                if path.exists() {
                    if let Err(error) = std::fs::remove_dir_all(&path) {
                        notes.push(format!("旧版清理失败 {}: {error}", path.display()));
                        retained.push(relative.clone());
                    }
                }
            }
            entry.sidecars = retained;
            host.ledger().record(entry)?;
            Ok(notes)
        })
        .await
        .map_err(|e| CoreError::other(format!("CLI old version cleanup worker: {e}")))?
    }
    async fn prepare(
        &self,
        request: AgentCliManagementRequest,
        installations: Vec<AgentCliInstallation>,
        context: ToolExecutionContext,
    ) -> Result<Box<dyn AgentCliPreparedManagement>> {
        let definition = catalog()?
            .into_iter()
            .find(|entry| entry.id == request.cli_id)
            .ok_or_else(|| CoreError::invalid("unknown CLI management recipe"))?;
        let host = self.clone();
        let id = request.cli_id.clone();
        let previous = tokio::task::spawn_blocking(move || host.entry(&id))
            .await
            .map_err(|e| CoreError::other(e.to_string()))??;
        if request.operation == AgentCliManagementOperation::Uninstall {
            let host = self.clone();
            return tokio::task::spawn_blocking(move || {
                host.prepare_removal(request, installations, previous)
            })
            .await
            .map_err(|e| CoreError::other(e.to_string()))?;
        }
        if definition.install_mode == "official_site" {
            return Ok(Box::new(Prepared {
                host: self.clone(),
                preview: AgentCliManagementPreview {
                    cli_id: request.cli_id.clone(),
                    operation: request.operation,
                    source: Some(definition.website.clone()),
                    blockers: vec![format!(
                        "请使用官方安装入口：{}；安装后刷新状态",
                        definition.website
                    )],
                    ..Default::default()
                },
                request,
                release: None,
                previous,
                targets: vec![],
                progress: None,
                npm: None,
                external_program: None,
                extra_preserved: vec![],
            }));
        }
        let host = self.clone();
        let cli_id = request.cli_id.clone();
        let handle = tokio::runtime::Handle::current();
        let release = tokio::task::spawn_blocking(move || {
            let scratch = host.root.join("cache/agent-cli-metadata");
            checked(&scratch, &host.root)?;
            handle.block_on(releases::latest(
                &cli_id,
                &releases::Lookup {
                    downloader: host.downloader.as_ref(),
                    scratch: &scratch,
                    control: &context,
                },
            ))
        })
        .await
        .map_err(|e| CoreError::other(format!("CLI release lookup worker: {e}")))??;
        let mut warnings = release.warnings.clone();
        if !installations.is_empty() && previous.is_none() {
            warnings.push("现有外部安装将保留；本次创建独立的受管实例".into());
        }
        let mut preview = AgentCliManagementPreview {
            cli_id: request.cli_id.clone(),
            operation: request.operation,
            version: Some(release.entry.version.clone()),
            source: Some(release.source.clone()),
            items: vec![AgentCliManagementItem {
                path: self.base(&request.cli_id).to_string_lossy().into_owned(),
                kind: "managed_program".into(),
                shared: false,
                selected: true,
            }],
            warnings,
            ..Default::default()
        };
        if request.operation == AgentCliManagementOperation::Update
            && previous.as_ref().and_then(|e| e.version.as_ref()) == Some(&release.entry.version)
        {
            preview.blockers.push("当前受管实例已是官方最新版本".into());
        }
        Ok(Box::new(Prepared {
            host: self.clone(),
            request,
            preview,
            release: Some(release),
            previous,
            targets: vec![],
            progress: None,
            npm: None,
            external_program: None,
            extra_preserved: vec![],
        }))
    }
}

#[async_trait]
impl AgentCliPreparedManagement for Prepared {
    fn preview(&self) -> AgentCliManagementPreview {
        self.preview.clone()
    }
    fn set_progress(&mut self, progress: AgentCliManagementProgressFn) {
        self.progress = Some(progress);
    }
    async fn apply(
        self: Box<Self>,
        context: ToolExecutionContext,
    ) -> Result<AgentCliManagementOutcome> {
        // Install/extract/hash/ledger locks never occupy a Tokio worker or UI thread.
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || runtime.block_on(self.apply_inner(context)))
            .await
            .map_err(|e| CoreError::other(format!("CLI management worker: {e}")))?
    }
}
impl Prepared {
    fn notify(&self, phase: &str) {
        self.notify_log(phase, None);
    }
    fn notify_log(&self, phase: &str, message: Option<String>) {
        if let Some(progress) = &self.progress {
            progress(AgentCliManagementProgress {
                cli_id: self.request.cli_id.clone(),
                phase: phase.into(),
                downloaded: 0,
                total: None,
                logs: message
                    .into_iter()
                    .map(|message| AgentCliManagementLog {
                        sequence: 0,
                        timestamp_ms: 0,
                        message,
                    })
                    .collect(),
            });
        }
    }
    async fn apply_inner(
        self: Box<Self>,
        context: ToolExecutionContext,
    ) -> Result<AgentCliManagementOutcome> {
        if !self.preview.blockers.is_empty() {
            return Err(CoreError::invalid(self.preview.blockers.join("; ")));
        }
        let base = self.host.base(&self.request.cli_id);
        checked(&base, &self.host.root)?;
        std::fs::create_dir_all(&base).map_err(io)?;
        let _lock =
            deepagent_persistence::fs_commit::lock_operation_file(&base.join("management.lock"))
                .map_err(io)?;
        if self.host.entry(&self.request.cli_id)? != self.previous {
            return Err(CoreError::invalid(
                "CLI installation changed; preview again",
            ));
        }
        if context.is_cancelled() {
            return Err(CoreError::other("CLI management cancelled"));
        }
        if self.request.operation == AgentCliManagementOperation::Uninstall {
            return self.remove(&context).await;
        }
        self.install(&base, &context).await
    }
}
fn timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(i64::MAX as u128) as i64
}

pub(super) fn managed_rows(root: &Path) -> Result<Vec<AgentCliInstallation>> {
    let ledger = LedgerStore::at(root, root.join(crate::install_ledger::LEDGER_FILE));
    ledger
        .read()?
        .entries
        .into_iter()
        .filter(|e| e.kind == InstallKind::Runtime && e.id.starts_with("agent-cli:"))
        .map(|e| {
            let cli_id = e.id.trim_start_matches("agent-cli:").to_string();
            let path = e.absolute_path(root)?;
            checked(&path, root)?;
            Ok(AgentCliInstallation {
                cli_id,
                path: path.to_string_lossy().into_owned(),
                version: e.version,
                source: "managed".into(),
                probe_status: "probe_failed".into(),
                checked_at: 0,
            })
        })
        .collect()
}
