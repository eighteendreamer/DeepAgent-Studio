//! Cache plugin admission only until the existing plugin access revision changes.
use super::*;
use crate::plugin_service::PluginService;

#[derive(Clone)]
pub(super) struct OfficeAccess {
    plugins: Option<Arc<PluginService>>,
    snapshot: Arc<Mutex<Option<(u64, bool)>>>,
}

impl OfficeAccess {
    pub(super) fn new(plugins: Option<Arc<PluginService>>) -> Self {
        Self {
            plugins,
            snapshot: Arc::default(),
        }
    }

    pub(super) fn allowed(&self) -> Result<bool> {
        // Embedders without a plugin service keep their explicit with_office opt-in.
        let Some(plugins) = &self.plugins else {
            return Ok(true);
        };
        let revision = *plugins.subscribe_access_changes().borrow();
        let mut snapshot = self
            .snapshot
            .lock()
            .map_err(|_| CoreError::other("Office access cache poisoned"))?;
        if let Some((cached, allowed)) = *snapshot {
            if cached == revision {
                return Ok(allowed);
            }
        }
        let allowed = plugins
            .list_summaries()?
            .iter()
            .any(|plugin| plugin.id == "office-agent@builtin" && plugin.enabled);
        if *plugins.subscribe_access_changes().borrow() != revision {
            return Err(CoreError::invalid(
                "Office plugin configuration changed; retry the operation",
            ));
        }
        *snapshot = Some((revision, allowed));
        Ok(allowed)
    }

    pub(super) fn require(&self) -> Result<()> {
        if self.allowed()? {
            return Ok(());
        }
        tracing::info!(
            plugin_id = "office-agent@builtin",
            "Office tool denied: plugin disabled or missing"
        );
        Err(CoreError::invalid(
            "Office Agent plugin is disabled or unavailable",
        ))
    }
}
