//! Shared AppCore services for settings; construction never starts a server or SSH session.
use super::Result;
use deepagent_app_core::{
    data_root::UserPaths,
    plugin_loader::PluginRoots,
    secret_store::{ssh::SqliteSshConfigStore, SecretStore},
    McpService, PluginService, ProjectService, RuntimeBroker, RuntimeService,
};
use deepagent_persistence::Database;
use std::sync::{atomic::AtomicU64, Arc, Mutex, OnceLock};
pub struct Extensions {
    pub runtime: Arc<RuntimeService>,
    pub mcp: Arc<McpService>,
    pub projects: Arc<ProjectService>,
    paths: UserPaths,
    plugins: Arc<PluginService>,
    pub plugin_revision: Arc<AtomicU64>,
    pub plugin_mutations: Mutex<()>,
    ssh: OnceLock<Arc<deepagent_ssh::SshService>>,
    terminals: OnceLock<Result<Arc<super::terminal::NativeTerminals>>>,
    files: OnceLock<Result<Arc<super::file_ops::NativeFiles>>>,
    db: Arc<Database>,
    secrets: Arc<dyn SecretStore>,
}
impl Extensions {
    pub fn new(
        db: Arc<Database>,
        secrets: Arc<dyn SecretStore>,
        projects: Arc<ProjectService>,
    ) -> Result<Self> {
        let paths = UserPaths::under(db.data_root());
        let bundle = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.join("resources")))
            .unwrap_or_else(|| paths.root.join("resources"));
        #[cfg(test)]
        let fallbacks = Vec::new();
        #[cfg(not(test))]
        let fallbacks = vec![bundle.join("runtimes")]
            .into_iter()
            .filter(|p| p.is_dir())
            .collect::<Vec<_>>();
        let runtime = Arc::new(
            RuntimeService::with_lookup_roots(
                std::slice::from_ref(&paths.runtimes),
                &fallbacks,
                Arc::new(deepagent_app_core::runtime_service::ReqwestDownloader::default()),
            )
            .with_state_root(&paths.root),
        );
        let broker = Arc::new(RuntimeBroker::new(runtime.clone()));
        let mcp = Arc::new(
            McpService::new(db.clone())
                .with_runtime(broker, projects.clone())
                .with_builtin_mcp(
                    deepagent_app_core::builtin_resources::locate_builtin_mcp_dir(&bundle)
                        .join("js-reverse"),
                    paths.mcp.join("js-reverse"),
                ),
        );
        #[cfg(test)]
        let source: Option<std::path::PathBuf> = None;
        #[cfg(not(test))]
        let source = {
            let development = cfg!(debug_assertions)
                .then(|| {
                    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                        .ancestors()
                        .map(|p| p.join("apps/desktop/src-tauri/resources/plugins"))
                        .find(|p| p.is_dir())
                })
                .flatten();
            Some(
                deepagent_app_core::builtin_resources::locate_builtin_plugins_dir(
                    &bundle,
                    development.as_deref(),
                ),
            )
        };
        let builtin =
            deepagent_app_core::plugin_storage::prepare_builtin_plugins(&paths, source.as_deref())
                .map_err(|e| format!("准备内置插件失败：{e}"))?;
        #[cfg(test)]
        let session = Vec::new();
        #[cfg(not(test))]
        let session = deepagent_app_core::builtin_resources::session_plugin_roots_from_env();
        let plugins = Arc::new(
            PluginService::new(
                PluginRoots {
                    session,
                    builtin,
                    workspace: None,
                    personal: paths.plugins.clone(),
                },
                &paths.root,
            )
            .with_database(db.clone())
            .map_err(|error| format!("initialize plugin database catalog: {error}"))?,
        );
        Ok(Self {
            runtime,
            mcp,
            projects,
            paths,
            plugins,
            plugin_revision: Arc::new(AtomicU64::new(1)),
            plugin_mutations: Mutex::new(()),
            ssh: OnceLock::new(),
            terminals: OnceLock::new(),
            files: OnceLock::new(),
            db,
            secrets,
        })
    }
    pub fn plugins(&self) -> Result<Arc<PluginService>> {
        let root = self
            .projects
            .active()
            .map_err(|e| e.to_string())?
            .map(std::path::PathBuf::from);
        self.plugins.set_active_workspace_root(root);
        Ok(self.plugins.clone())
    }
    pub fn ssh(&self) -> Arc<deepagent_ssh::SshService> {
        self.ssh
            .get_or_init(|| {
                Arc::new(
                    deepagent_ssh::SshService::with_config_store(
                        self.paths.root.clone(),
                        Arc::new(SqliteSshConfigStore {
                            secrets: self.secrets.clone(),
                            legacy_path: self.paths.ssh.join("connections.json"),
                        }),
                    )
                    .with_host_key_store(Arc::new(
                        deepagent_ssh::SshHostKeyStore::new(self.db.clone()),
                    )),
                )
            })
            .clone()
    }
    pub fn terminals(&self) -> Result<Arc<super::terminal::NativeTerminals>> {
        self.terminals
            .get_or_init(|| {
                super::terminal::NativeTerminals::new(self.ssh(), self.db.clone()).map(Arc::new)
            })
            .clone()
    }
    pub fn files(&self) -> Result<Arc<super::file_ops::NativeFiles>> {
        self.files
            .get_or_init(|| {
                super::file_ops::NativeFiles::new(
                    self.db.clone(),
                    self.ssh(),
                    self.paths.root.clone(),
                )
                .map(Arc::new)
            })
            .clone()
    }
    pub fn shutdown_files(&self, rt: &tokio::runtime::Runtime) -> Result<()> {
        if let Some(Ok(files)) = self.files.get() {
            rt.block_on(async {
                tokio::time::timeout(std::time::Duration::from_secs(8), files.shutdown())
                    .await
                    .map_err(|_| "等待文件任务清理超时".to_string())?
            })?;
        }
        Ok(())
    }
    pub fn shutdown_terminals(&self, runtime: &tokio::runtime::Runtime) -> Result<()> {
        if let Some(Ok(host)) = &self.terminals.get() {
            runtime.block_on(async {
                tokio::time::timeout(std::time::Duration::from_secs(8), host.shutdown())
                    .await
                    .map_err(|_| "等待原生终端清理超时".to_string())
            })?;
        }
        Ok(())
    }
}
