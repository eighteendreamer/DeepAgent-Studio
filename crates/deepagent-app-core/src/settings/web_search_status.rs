//! A small settings projection of real engine tests, in the existing SQLite
//! document store. RunStore/run_events still own the full execution history.
use super::*;
use sha2::{Digest, Sha256};

const TEST_COLLECTION: &str = "web_search_engine_tests";

#[derive(Serialize, Deserialize)]
struct StoredTest {
    schema_version: u8,
    config_fingerprint: String,
    last_test: WebSearchEngineTestStatus,
}

impl SettingsService {
    /// Hash only this engine's effective endpoint and credential. Priority,
    /// strategy and other engines do not change an isolated engine test.
    pub(crate) fn web_search_test_fingerprint(
        config: &WebSearchRuntimeConfig,
        engine: WebSearchEngineId,
    ) -> Result<String> {
        let settings = config
            .settings
            .engines
            .iter()
            .find(|item| item.id == engine)
            .ok_or_else(|| CoreError::invalid("missing web_search engine"))?;
        let key = match engine {
            WebSearchEngineId::Deepseek => config.deepseek_api_key.as_deref(),
            WebSearchEngineId::Anysearch => config.anysearch_api_key.as_deref(),
            _ => None,
        };
        let bytes = serde_json::to_vec(&(engine, &settings.base_url, key))?;
        Ok(format!("{:x}", Sha256::digest(bytes)))
    }

    #[cfg(any(feature = "web", test))]
    pub(crate) fn record_web_search_test(
        &self,
        engine: WebSearchEngineId,
        config_fingerprint: String,
        ok: bool,
    ) -> Result<()> {
        let tested_at_ms = now_ms();
        let body = serde_json::to_string(&StoredTest {
            schema_version: 1,
            config_fingerprint,
            last_test: WebSearchEngineTestStatus { ok, tested_at_ms },
        })?;
        DocumentStore::new(&self.db).put(
            TEST_COLLECTION,
            engine.label(),
            &body,
            None,
            Timestamp::from_millis(tested_at_ms),
        )?;
        tracing::debug!(
            engine = engine.label(),
            ok,
            "persisted web_search engine test status"
        );
        Ok(())
    }

    pub(super) fn web_search_last_test(
        &self,
        engine: WebSearchEngineId,
        config: &WebSearchRuntimeConfig,
    ) -> Result<Option<WebSearchEngineTestStatus>> {
        let Some(body) =
            DocumentStore::new(&self.db).get_body_bounded(TEST_COLLECTION, engine.label(), 1024)?
        else {
            return Ok(None);
        };
        let stored: StoredTest = serde_json::from_str(&body).map_err(|_| {
            CoreError::Persistence("invalid persisted web_search engine test status".into())
        })?;
        Ok((stored.schema_version == 1
            && stored.config_fingerprint == Self::web_search_test_fingerprint(config, engine)?)
        .then_some(stored.last_test))
    }
}
