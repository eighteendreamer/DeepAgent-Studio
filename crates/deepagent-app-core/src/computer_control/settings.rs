//! Resource grants live behind SettingsService, never in a second approval store.
use super::*;
use crate::computer_control::ComputerGrant;
use deepagent_core::clock::{Clock, SystemClock};

const COMPUTER_SETTINGS_ID: &str = "computer_control_v1";

impl SettingsService {
    pub(crate) fn computer_data_root(&self) -> std::path::PathBuf {
        self.db.data_root().to_path_buf()
    }
    pub fn computer_grant(&self) -> Result<Option<ComputerGrant>> {
        DocumentStore::new(&self.db)
            .get(SETTINGS_COLLECTION, COMPUTER_SETTINGS_ID)?
            .map(|doc| serde_json::from_str(&doc.body).map_err(CoreError::from))
            .transpose()
            .map(Option::flatten)
    }

    pub(crate) fn save_computer_grant(&self, grant: Option<&ComputerGrant>) -> Result<()> {
        DocumentStore::new(&self.db).put(
            SETTINGS_COLLECTION,
            COMPUTER_SETTINGS_ID,
            &serde_json::to_string(&grant)?,
            None,
            SystemClock.now(),
        )?;
        self.access_changes
            .send_modify(|revision| *revision = revision.wrapping_add(1));
        Ok(())
    }

    pub(crate) fn subscribe_access_changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.access_changes.subscribe()
    }
}
