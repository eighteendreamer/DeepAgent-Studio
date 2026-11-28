//! Shared AppCore services for settings; construction never starts a server or SSH session.
use super::Result;
use deepagent_app_core::{
    data_root::UserPaths,
    plugin_loader::PluginRoots,
    secret_store::{ssh::SqliteSshConfigStore, SecretStore},
    McpService, PluginService, ProjectService, RuntimeBroker, RuntimeService,
};
use deepagent_persistence::Database;
use std::sync::{Arc, OnceLock};
pub struct Extensions {
    pub runtime: Arc<RuntimeService>,
    pub mcp: Arc<McpService>,
    pub projects: Arc<ProjectService>,
    paths: UserPaths,
    plugins: OnceLock<PluginService>,
    ssh: OnceLock<Arc<deepagent_ssh::SshService>>,
    db: Arc<Database>,
    secrets: Arc<dyn SecretStore>,
}
impl Extensions {
    pub fn new(
        db: Arc<Database>,
        secrets: Arc<dyn SecretStore>,
        projects: Arc<ProjectService>,
    ) -> Self {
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
        Self {
            runtime,
            mcp,
            projects,
            paths,
            plugins: OnceLock::new(),
            ssh: OnceLock::new(),
            db,
            secrets,
        }
    }
    pub fn plugins(&self) -> Result<&PluginService> {
        #[cfg(test)]
        let session = Vec::new();
        #[cfg(not(test))]
        let session = deepagent_app_core::builtin_resources::session_plugin_roots_from_env();
        let root = self
            .projects
            .active()
            .map_err(|e| e.to_string())?
            .map(std::path::PathBuf::from);
        let plugins = self.plugins.get_or_init(|| {
            PluginService::new(
                PluginRoots {
                    session,
                    builtin: self.paths.builtin_plugins.clone(),
                    workspace: root.as_ref().map(|p| p.join(".deepagent/plugins")),
                    personal: self.paths.plugins.clone(),
                },
                &self.paths.root,
            )
        });
        plugins.set_active_workspace_root(root);
        Ok(plugins)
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
}
