//! Shared model metadata catalog. Catalog rows describe upstream models and
//! remain separate from user-owned provider routes and activation state.

use std::collections::HashSet;

use deepagent_core::error::{CoreError, Result};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{map_sqlite, Database};

const BUNDLED_SNAPSHOT: &str = include_str!("model_catalog/models-dev.v1.json");
const FIRST_PARTY_ORDER: &[&str] = &[
    "anthropic",
    "openai",
    "google",
    "xai",
    "deepseek",
    "moonshotai",
    "zhipuai",
    "alibaba",
    "minimax",
    "mistral",
    "cohere",
    "meta",
    "xiaomi",
];

/// One provider/model record from the shared capability directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelCatalogModel {
    pub vendor_id: String,
    pub vendor_name: String,
    pub model_id: String,
    pub model_name: String,
    pub context_window: Option<u64>,
    pub output_limit: Option<u64>,
    #[serde(default)]
    pub input_modalities: Vec<String>,
    pub reasoning: bool,
    #[serde(default)]
    pub reasoning_options: Vec<Value>,
}

/// Complete, replaceable catalog snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelCatalogSnapshot {
    pub source: String,
    pub source_version: String,
    pub source_fetched_at: String,
    pub source_sha256: String,
    pub models: Vec<ModelCatalogModel>,
}

/// Provenance and row count for the currently installed snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelCatalogMetadata {
    pub source: String,
    pub source_version: String,
    pub source_fetched_at: String,
    pub source_sha256: String,
    pub model_count: usize,
}

/// Result from checking or installing the bundled snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelCatalogImport {
    pub imported: bool,
    pub metadata: ModelCatalogMetadata,
}

impl ModelCatalogSnapshot {
    fn validate(&self) -> Result<()> {
        if self.source.trim().is_empty()
            || self.source_version.trim().is_empty()
            || self.source_fetched_at.trim().is_empty()
            || self.source_sha256.len() != 64
            || !self
                .source_sha256
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
            || self.models.is_empty()
        {
            return Err(CoreError::invalid(
                "invalid model catalog snapshot metadata",
            ));
        }

        let mut identities = HashSet::with_capacity(self.models.len());
        for model in &self.models {
            if model.vendor_id.trim().is_empty()
                || model.vendor_name.trim().is_empty()
                || model.model_id.trim().is_empty()
                || model.model_name.trim().is_empty()
                || model
                    .context_window
                    .is_some_and(|value| value > i64::MAX as u64)
                || model
                    .output_limit
                    .is_some_and(|value| value > i64::MAX as u64)
                || model
                    .reasoning_options
                    .iter()
                    .any(|option| !option.is_object())
                || !identities.insert((&model.vendor_id, &model.model_id))
            {
                return Err(CoreError::invalid(format!(
                    "invalid or duplicate model catalog entry `{}/{}`",
                    model.vendor_id, model.model_id
                )));
            }
        }
        Ok(())
    }

    fn metadata(&self) -> ModelCatalogMetadata {
        ModelCatalogMetadata {
            source: self.source.clone(),
            source_version: self.source_version.clone(),
            source_fetched_at: self.source_fetched_at.clone(),
            source_sha256: self.source_sha256.clone(),
            model_count: self.models.len(),
        }
    }
}

impl Database {
    /// Install or upgrade the bundled models.dev snapshot. Import and metadata
    /// replacement happen in one SQLite transaction. Repeated calls with the
    /// same source hash are cheap no-ops.
    pub fn ensure_bundled_model_catalog(&self) -> Result<ModelCatalogImport> {
        let snapshot: ModelCatalogSnapshot =
            serde_json::from_str(BUNDLED_SNAPSHOT).map_err(|error| {
                CoreError::Persistence(format!("invalid bundled model catalog: {error}"))
            })?;
        snapshot.validate()?;
        let metadata = snapshot.metadata();
        if self
            .model_catalog_metadata()?
            .is_some_and(|current| current.source_sha256 == metadata.source_sha256)
        {
            return Ok(ModelCatalogImport {
                imported: false,
                metadata,
            });
        }
        self.replace_model_catalog_snapshot(&snapshot)?;
        Ok(ModelCatalogImport {
            imported: true,
            metadata,
        })
    }

    /// Atomically replace every catalog row and its provenance metadata.
    pub fn replace_model_catalog_snapshot(&self, snapshot: &ModelCatalogSnapshot) -> Result<()> {
        snapshot.validate()?;
        let metadata = snapshot.metadata();
        self.with_conn(|conn| {
            let transaction = conn.unchecked_transaction().map_err(map_sqlite)?;
            transaction
                .execute("DELETE FROM model_catalog_models", [])
                .map_err(map_sqlite)?;
            for model in &snapshot.models {
                let input_modalities = serde_json::to_string(&model.input_modalities)?;
                let reasoning_options = serde_json::to_string(&model.reasoning_options)?;
                transaction
                    .execute(
                        "INSERT INTO model_catalog_models
                            (vendor_id, vendor_name, model_id, model_name, context_window,
                             output_limit, input_modalities, reasoning, reasoning_options)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                        params![
                            model.vendor_id,
                            model.vendor_name,
                            model.model_id,
                            model.model_name,
                            model.context_window,
                            model.output_limit,
                            input_modalities,
                            i64::from(model.reasoning),
                            reasoning_options,
                        ],
                    )
                    .map_err(map_sqlite)?;
            }
            transaction
                .execute(
                    "INSERT INTO model_catalog_meta
                        (singleton, source, source_version, source_fetched_at, source_sha256, model_count)
                     VALUES (1, ?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(singleton) DO UPDATE SET
                        source = excluded.source,
                        source_version = excluded.source_version,
                        source_fetched_at = excluded.source_fetched_at,
                        source_sha256 = excluded.source_sha256,
                        model_count = excluded.model_count",
                    params![
                        metadata.source,
                        metadata.source_version,
                        metadata.source_fetched_at,
                        metadata.source_sha256,
                        metadata.model_count as i64,
                    ],
                )
                .map_err(map_sqlite)?;
            transaction.commit().map_err(map_sqlite)
        })
    }

    /// Read the installed snapshot's source and version information.
    pub fn model_catalog_metadata(&self) -> Result<Option<ModelCatalogMetadata>> {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT source, source_version, source_fetched_at, source_sha256, model_count
                 FROM model_catalog_meta WHERE singleton = 1",
                [],
                |row| {
                    Ok(ModelCatalogMetadata {
                        source: row.get(0)?,
                        source_version: row.get(1)?,
                        source_fetched_at: row.get(2)?,
                        source_sha256: row.get(3)?,
                        model_count: row.get(4)?,
                    })
                },
            )
            .optional()
            .map_err(map_sqlite)
        })
    }

    /// Find all providers that publish an exact model id. First-party vendors
    /// are ordered before aggregators, matching NextCoWork's catalog policy.
    pub fn find_model_catalog_candidates(&self, model_id: &str) -> Result<Vec<ModelCatalogModel>> {
        let model_id = model_id.trim();
        if model_id.is_empty() {
            return Ok(Vec::new());
        }
        self.with_conn(|conn| {
            let mut statement = conn
                .prepare(&format!(
                    "SELECT vendor_id, vendor_name, model_id, model_name, context_window,
                            output_limit, input_modalities, reasoning, reasoning_options
                     FROM model_catalog_models WHERE model_id = ?1
                     ORDER BY {} vendor_id",
                    first_party_order_sql()
                ))
                .map_err(map_sqlite)?;
            let rows = statement
                .query_map([model_id], decode_model)
                .map_err(map_sqlite)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
                .map_err(map_sqlite)
        })
    }

    /// Find one exact vendor/model id pair.
    pub fn find_model_catalog_model(
        &self,
        vendor_id: &str,
        model_id: &str,
    ) -> Result<Option<ModelCatalogModel>> {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT vendor_id, vendor_name, model_id, model_name, context_window,
                        output_limit, input_modalities, reasoning, reasoning_options
                 FROM model_catalog_models WHERE vendor_id = ?1 AND model_id = ?2",
                params![vendor_id, model_id],
                decode_model,
            )
            .optional()
            .map_err(map_sqlite)
        })
    }

    /// Search model id, display name, or vendor name. Results are bounded and
    /// deterministic, with exact model ids and first-party vendors first.
    pub fn search_model_catalog(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<ModelCatalogModel>> {
        if !(1..=500).contains(&limit) {
            return Err(CoreError::invalid(
                "model catalog search limit must be between 1 and 500",
            ));
        }
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let folded = query.to_ascii_lowercase();
        self.with_conn(|conn| {
            let mut statement = conn
                .prepare(&format!(
                    "SELECT vendor_id, vendor_name, model_id, model_name, context_window,
                            output_limit, input_modalities, reasoning, reasoning_options
                     FROM model_catalog_models
                     WHERE instr(lower(model_id), ?1) > 0
                        OR instr(lower(model_name), ?1) > 0
                        OR instr(lower(vendor_id), ?1) > 0
                        OR instr(lower(vendor_name), ?1) > 0
                     ORDER BY CASE WHEN lower(model_id) = ?1 THEN 0 ELSE 1 END,
                              {} vendor_id, model_id
                     LIMIT ?2",
                    first_party_order_sql()
                ))
                .map_err(map_sqlite)?;
            let rows = statement
                .query_map(params![folded, limit as i64], decode_model)
                .map_err(map_sqlite)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
                .map_err(map_sqlite)
        })
    }
}

fn first_party_order_sql() -> String {
    let cases = FIRST_PARTY_ORDER
        .iter()
        .enumerate()
        .map(|(rank, vendor)| format!("WHEN '{vendor}' THEN {rank}"))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "CASE vendor_id {cases} ELSE {} END,",
        FIRST_PARTY_ORDER.len()
    )
}

fn decode_model(row: &Row<'_>) -> rusqlite::Result<ModelCatalogModel> {
    let input_modalities: String = row.get(6)?;
    let reasoning_options: String = row.get(8)?;
    let parse_error = |error: serde_json::Error| {
        rusqlite::Error::FromSqlConversionFailure(6, rusqlite::types::Type::Text, Box::new(error))
    };
    let modalities = serde_json::from_str(&input_modalities).map_err(parse_error)?;
    let options = serde_json::from_str(&reasoning_options).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(8, rusqlite::types::Type::Text, Box::new(error))
    })?;
    Ok(ModelCatalogModel {
        vendor_id: row.get(0)?,
        vendor_name: row.get(1)?,
        model_id: row.get(2)?,
        model_name: row.get(3)?,
        context_window: row.get(4)?,
        output_limit: row.get(5)?,
        input_modalities: modalities,
        reasoning: row.get::<_, i64>(7)? != 0,
        reasoning_options: options,
    })
}

#[cfg(test)]
#[path = "tests/model_catalog_tests.rs"]
mod tests;
