#![allow(dead_code)]
//! Resource grants live behind SettingsService, never in a second approval store.
use super::*;
use crate::computer_control::{BrowserGrant, ComputerGrant};
use deepagent_core::clock::{Clock, SystemClock};

const COMPUTER_SETTINGS_ID: &str = "computer_control_v1";
const BROWSER_SETTINGS_ID: &str = "computer_browser_v1";

impl SettingsService {
    pub(crate) fn computer_data_root(&self) -> std::path::PathBuf {
        self.db.data_root().to_path_buf()
    }
    pub fn computer_grant(&self) -> Result<Option<ComputerGrant>> {
        let mut grant: Option<ComputerGrant> = self.read_control_grant(COMPUTER_SETTINGS_ID)?;
        if let Some(active) = grant.as_mut().filter(|grant| {
            grant
                .expires_at
                .is_some_and(|expires_at| expires_at > crate::computer_control::now_ms())
        }) {
            // Preserve active approvals when migrating them to the new permanent
            // desktop grant. An expired grant is never revived.
            active.expires_at = None;
            self.save_control_grant(COMPUTER_SETTINGS_ID, grant.as_ref())?;
        }
        Ok(grant)
    }

    pub fn browser_grant(&self) -> Result<Option<BrowserGrant>> {
        let grant: Option<BrowserGrant> = self.read_control_grant(BROWSER_SETTINGS_ID)?;
        if grant
            .as_ref()
            .is_some_and(|grant| grant.application.expires_at.is_none())
        {
            return Err(CoreError::invalid(
                "browser authorization requires an expiration",
            ));
        }
        Ok(grant)
    }

    fn read_control_grant<T: serde::de::DeserializeOwned>(&self, id: &str) -> Result<Option<T>> {
        DocumentStore::new(&self.db)
            .get(SETTINGS_COLLECTION, id)?
            .map(|doc| serde_json::from_str(&doc.body).map_err(CoreError::from))
            .transpose()
            .map(Option::flatten)
    }

    pub(crate) fn save_computer_grant(&self, grant: Option<&ComputerGrant>) -> Result<()> {
        self.save_control_grant(COMPUTER_SETTINGS_ID, grant)
    }

    pub(crate) fn save_browser_grant(&self, grant: Option<&BrowserGrant>) -> Result<()> {
        self.save_control_grant(BROWSER_SETTINGS_ID, grant)
    }

    fn save_control_grant<T: serde::Serialize>(&self, id: &str, grant: Option<&T>) -> Result<()> {
        DocumentStore::new(&self.db).put(
            SETTINGS_COLLECTION,
            id,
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
