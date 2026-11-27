//! Native-only UI preferences. Existing runtime settings never pass through this
//! collection. Former WebView localStorage import is tracked separately.
use super::{Result, Services};
use deepagent_core::clock::{Clock, SystemClock};
use deepagent_persistence::document_store::DocumentStore;
use serde::{de::DeserializeOwned, Serialize};

impl Services {
    pub fn ui_preferences<T: DeserializeOwned + Default>(&self, page: &'static str) -> Result<T> {
        match DocumentStore::new(&self.db)
            .get("native_ui_preferences_v1", page)
            .map_err(|e| e.to_string())?
        {
            Some(doc) => serde_json::from_str(&doc.body)
                .map_err(|_| format!("{page} 界面偏好格式错误，请先修复后重试")),
            None => Ok(T::default()),
        }
    }
    pub fn save_ui_preferences<T: Serialize>(&self, page: &'static str, value: &T) -> Result<()> {
        let body = serde_json::to_string(value).map_err(|_| "界面偏好序列化失败".to_owned())?;
        DocumentStore::new(&self.db)
            .put(
                "native_ui_preferences_v1",
                page,
                &body,
                None,
                SystemClock.now(),
            )
            .map_err(|e| e.to_string())
    }
}
