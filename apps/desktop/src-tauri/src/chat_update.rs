//! Chat downloads never enter the frontend's install-on-close queue.
use deepagent_app_core::run_assembler::{DesktopUpdater, UpdateId, UpdateInfo};
use deepagent_core::error::{CoreError, Result};
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::sync::Mutex;

struct Release {
    id: UpdateId,
    update: Update,
    bytes: Option<Vec<u8>>,
}
impl Release {
    fn info(&self) -> UpdateInfo {
        UpdateInfo {
            id: self.id,
            version: self.update.version.clone(),
            downloaded: self.bytes.is_some(),
        }
    }
}
pub(super) struct Updater {
    app: AppHandle,
    release: Mutex<Option<Release>>,
}
impl Updater {
    pub(super) fn new(app: AppHandle) -> Self {
        Self {
            app,
            release: Mutex::new(None),
        }
    }
    fn audit(&self, event: &'static str, version: &str) {
        let _ = self.app.state::<super::AppState>().runtime_logs.append(
            super::NewRuntimeLogEntry::info("update", event)
                .with_source("desktop-tauri")
                .with_data(serde_json::json!({"version":version})),
        );
    }
}
fn unavailable() -> CoreError {
    CoreError::other("desktop update unavailable or stale")
}
fn trusted_package(url: &tauri::Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && match url.host_str() {
            Some("github.com") => url
                .path()
                .to_ascii_lowercase()
                .starts_with("/eighteendreamer/deepagent-studio/releases/download/"),
            Some("download.deepagent.studio") => url.path().starts_with("/releases/"),
            _ => false,
        }
}
#[async_trait::async_trait]
impl DesktopUpdater for Updater {
    fn current_version(&self) -> String {
        self.app.package_info().version.to_string()
    }
    fn staged(&self) -> Option<UpdateInfo> {
        self.release.try_lock().ok()?.as_ref().map(Release::info)
    }
    async fn check(&self) -> Result<Option<UpdateInfo>> {
        let mut slot = self.release.try_lock().map_err(|_| unavailable())?;
        if let Some(ready) = slot.as_ref().filter(|r| r.bytes.is_some()) {
            return Ok(Some(ready.info()));
        }
        *slot = None;
        let updater = self
            .app
            .updater_builder()
            .timeout(Duration::from_secs(6))
            .build()
            .map_err(|_| unavailable())?;
        let Some(mut update) = updater.check().await.map_err(|_| unavailable())? else {
            return Ok(None);
        };
        if !trusted_package(&update.download_url) || update.signature.trim().is_empty() {
            return Err(unavailable());
        }
        update.timeout = Some(Duration::from_secs(120));
        let release = Release {
            id: UpdateId::new_v4(),
            update,
            bytes: None,
        };
        let info = release.info();
        *slot = Some(release);
        Ok(Some(info))
    }
    async fn download(&self, id: UpdateId) -> Result<usize> {
        let mut slot = self.release.try_lock().map_err(|_| unavailable())?;
        let release = slot
            .as_mut()
            .filter(|r| r.id == id && r.bytes.is_none())
            .ok_or_else(unavailable)?;
        // Tauri verifies the signature before returning the bytes.
        let bytes = release
            .update
            .download(|_, _| {}, || {})
            .await
            .map_err(|_| unavailable())?;
        let count = bytes.len();
        release.bytes = Some(bytes);
        self.audit("chat_update_verified", &release.update.version);
        Ok(count)
    }
    fn install(&self, id: UpdateId) -> Result<()> {
        let mut slot = self.release.try_lock().map_err(|_| unavailable())?;
        let release = slot
            .as_ref()
            .filter(|r| r.id == id)
            .ok_or_else(unavailable)?;
        let bytes = release.bytes.as_deref().ok_or_else(unavailable)?;
        release.update.verify(bytes).map_err(|_| unavailable())?;
        super::runtime_prepare_for_update(self.app.clone()).map_err(|_| unavailable())?;
        // On Windows the installer can exit the host before the call returns.
        self.audit("chat_update_install_requested", &release.update.version);
        release.update.install(bytes).map_err(|_| unavailable())?;
        *slot = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chat_update_only_accepts_release_assets_from_the_configured_publishers() {
        for (url,expected) in [
            ("https://github.com/eighteendreamer/DeepAgent-Studio/releases/download/v1/app.exe",true),
            ("https://download.deepagent.studio/releases/v1/app.zip",true),
            ("http://download.deepagent.studio/releases/app.exe",false),
            ("https://github.com/another/project/releases/download/v1/app.exe",false),
            ("https://github.com.example.org/eighteendreamer/DeepAgent-Studio/releases/download/v1/app.exe",false),
            ("https://download.deepagent.studio:8443/releases/app.exe",false),
            ("https://user@download.deepagent.studio/releases/app.exe",false),
        ] {assert_eq!(trusted_package(&url.parse().unwrap()),expected)}
    }
}
