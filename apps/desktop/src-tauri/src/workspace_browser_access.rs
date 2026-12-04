//! Host admission derived from PluginService; the action path performs no file I/O.
use deepagent_app_core::PluginService;
use std::sync::Mutex;
use tokio::sync::watch;

pub(super) const PLUGIN_ID: &str = "browser@builtin";
pub(super) const ACCESS_EVENT: &str = "workspace-browser://access-changed";

pub(super) struct BrowserAccess {
    changes: watch::Receiver<u64>,
    snapshot: Mutex<Option<(u64, bool)>>,
}

impl BrowserAccess {
    pub(super) fn new(changes: watch::Receiver<u64>) -> Self {
        Self {
            changes,
            snapshot: Mutex::new(None),
        }
    }

    /// Called on the blocking pool at startup and on management changes only.
    pub(super) fn refresh(&self, plugins: &PluginService) -> Result<bool, String> {
        let revision = *self.changes.borrow();
        let apps = plugins.list_apps();
        let mut snapshot = self.snapshot.lock().map_err(|e| e.to_string())?;
        if *self.changes.borrow() != revision {
            return Err("Browser plugin configuration changed; retry the operation".into());
        }
        let apps = apps.map_err(|error| {
            *snapshot = None;
            error.to_string()
        })?;
        let enabled = apps
            .iter()
            .any(|app| app.plugin_id == PLUGIN_ID && app.component == "builtin:browser");
        *snapshot = Some((revision, enabled));
        Ok(enabled)
    }

    pub(super) fn require(&self) -> Result<(), String> {
        let snapshot = self.snapshot.lock().map_err(|e| e.to_string())?;
        if snapshot.is_some_and(|(revision, enabled)| enabled && revision == *self.changes.borrow())
        {
            return Ok(());
        }
        Err("Browser plugin is disabled, unavailable or being refreshed".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_plugin_access_revokes_stale_handles_and_recovers_after_refresh() {
        let dir = tempfile::tempdir().unwrap();
        let plugins = PluginService::new(
            deepagent_app_core::PluginRoots {
                session: vec![],
                builtin: std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/plugins"),
                workspace: None,
                personal: dir.path().join("personal"),
            },
            dir.path().join("state"),
        );
        plugins.set_enabled(PLUGIN_ID, true).unwrap();
        let access = BrowserAccess::new(plugins.subscribe_access_changes());
        assert!(access.require().is_err(), "startup must fail closed");
        assert!(access.refresh(&plugins).unwrap());
        assert!(access.require().is_ok());
        plugins.set_enabled(PLUGIN_ID, false).unwrap();
        assert!(access.require().is_err(), "revoke before the watcher runs");
        assert!(!access.refresh(&plugins).unwrap());
        assert!(access.require().is_err());
        plugins.set_enabled(PLUGIN_ID, true).unwrap();
        assert!(
            access.require().is_err(),
            "stale grants cannot become valid again"
        );
        assert!(access.refresh(&plugins).unwrap());
        let state_path = dir.path().join("state/plugins/state.json");
        let saved = std::fs::read(&state_path).unwrap();
        std::fs::write(&state_path, b"{invalid").unwrap();
        assert!(access.refresh(&plugins).is_err());
        assert!(
            access.require().is_err(),
            "failed reads must discard a cached grant"
        );
        std::fs::write(&state_path, saved).unwrap();
        assert!(access.refresh(&plugins).unwrap());
        assert!(access.require().is_ok());
        plugins.reload().unwrap();
        assert!(
            access.require().is_err(),
            "reload also invalidates admission"
        );
        assert!(access.refresh(&plugins).unwrap());
    }

    #[test]
    fn browser_plugin_access_denies_a_missing_provider() {
        let dir = tempfile::tempdir().unwrap();
        let plugins = PluginService::new(
            deepagent_app_core::PluginRoots {
                session: vec![],
                builtin: dir.path().join("empty"),
                workspace: None,
                personal: dir.path().join("personal"),
            },
            dir.path().join("state"),
        );
        let access = BrowserAccess::new(plugins.subscribe_access_changes());
        assert!(!access.refresh(&plugins).unwrap());
        assert!(access.require().is_err());
    }
}
