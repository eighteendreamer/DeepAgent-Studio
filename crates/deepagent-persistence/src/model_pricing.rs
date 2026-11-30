//! USD per million tokens. Database rows are the only runtime price authority.
use crate::{map_sqlite, Database};
use deepagent_core::error::{CoreError, Result};
use rusqlite::{params, Row};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct UsdModelPrice {
    pub model: String,
    pub min_input_tokens: u64,
    pub max_input_tokens: Option<u64>,
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write: f64,
    pub cache_write_long: f64,
    pub source_url: String,
    pub verified_at: String,
    pub rate_scope: String,
}

impl UsdModelPrice {
    pub fn calculate(
        &self,
        input: u64,
        output: u64,
        read: u64,
        write: u64,
        write_long: u64,
    ) -> Option<f64> {
        let read = read.min(input);
        let write = write.min(input - read);
        let hour = write_long.min(write);
        let total = ((input - read - write) as f64 * self.input
            + output as f64 * self.output
            + read as f64 * self.cache_read
            + (write - hour) as f64 * self.cache_write
            + hour as f64 * self.cache_write_long)
            / 1_000_000.0;
        total.is_finite().then_some(total)
    }
    fn validate(&self) -> Result<()> {
        if self.model.is_empty()
            || self.model != self.model.trim().to_ascii_lowercase()
            || self.source_url.is_empty()
            || self.verified_at.is_empty()
            || self.rate_scope.is_empty()
            || self
                .max_input_tokens
                .is_some_and(|max| max < self.min_input_tokens)
            || self.min_input_tokens > i64::MAX as u64
            || self
                .max_input_tokens
                .is_some_and(|max| max > i64::MAX as u64)
            || [
                self.input,
                self.output,
                self.cache_read,
                self.cache_write,
                self.cache_write_long,
            ]
            .into_iter()
            .any(|rate| !rate.is_finite() || rate < 0.0)
        {
            return Err(CoreError::invalid("invalid USD model price"));
        }
        Ok(())
    }
}

/// One consistent catalog per calculation, not a long-lived in-memory cache.
pub struct UsdPriceCatalog(HashMap<String, Vec<UsdModelPrice>>);
impl UsdPriceCatalog {
    pub fn find(&self, model: &str, input: u64) -> Option<&UsdModelPrice> {
        let model = model.trim().rsplit('/').next()?.to_ascii_lowercase();
        self.0.get(&model)?.iter().rev().find(|price| {
            input >= price.min_input_tokens && price.max_input_tokens.is_none_or(|max| input <= max)
        })
    }
}

pub struct ModelPricingStore<'a> {
    db: &'a Database,
}
impl<'a> ModelPricingStore<'a> {
    pub fn new(db: &'a Database) -> Self {
        Self { db }
    }
    pub fn catalog(&self) -> Result<UsdPriceCatalog> {
        self.db.with_conn(|conn| {
            let mut query = conn.prepare("SELECT model,min_input_tokens,max_input_tokens,input_price,output_price,cache_read_price,cache_write_price,cache_write_long_price,source_url,verified_at,rate_scope FROM model_usd_prices WHERE currency='USD' ORDER BY model,min_input_tokens").map_err(map_sqlite)?;
            let rows = query.query_map([], decode).map_err(map_sqlite)?;
            let mut catalog: HashMap<String, Vec<UsdModelPrice>> = HashMap::new();
            for price in rows {
                let price = price.map_err(map_sqlite)?;
                price.validate()?;
                let tiers = catalog.entry(price.model.clone()).or_default();
                if tiers.last().is_some_and(|lower| overlaps(lower, &price)) {
                    return Err(CoreError::invalid("overlapping USD model price tiers"));
                }
                tiers.push(price);
            }
            Ok(UsdPriceCatalog(catalog))
        })
    }
    /// Explicit database edits are immediately visible to every host. Initialization
    /// is a migration, so normal reopen never restores deleted/changed prices.
    pub fn replace_all(&self, prices: &[UsdModelPrice]) -> Result<()> {
        for price in prices {
            price.validate()?;
        }
        let mut ordered = prices.iter().collect::<Vec<_>>();
        ordered.sort_by_key(|price| (&price.model, price.min_input_tokens));
        for pair in ordered.windows(2) {
            if overlaps(pair[0], pair[1]) {
                return Err(CoreError::invalid("overlapping USD model price tiers"));
            }
        }
        self.db.with_conn(|conn| {
            let transaction = conn.unchecked_transaction().map_err(map_sqlite)?;
            transaction.execute("DELETE FROM model_usd_prices", []).map_err(map_sqlite)?;
            for price in prices {
                transaction.execute("INSERT INTO model_usd_prices(model,min_input_tokens,max_input_tokens,input_price,output_price,cache_read_price,cache_write_price,cache_write_long_price,source_url,verified_at,rate_scope) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)", params![price.model,price.min_input_tokens,price.max_input_tokens,price.input,price.output,price.cache_read,price.cache_write,price.cache_write_long,price.source_url,price.verified_at,price.rate_scope]).map_err(map_sqlite)?;
            }
            transaction.commit().map_err(map_sqlite)
        })
    }
}

fn overlaps(lower: &UsdModelPrice, upper: &UsdModelPrice) -> bool {
    lower.model == upper.model
        && lower
            .max_input_tokens
            .is_none_or(|max| max >= upper.min_input_tokens)
}

fn decode(row: &Row<'_>) -> rusqlite::Result<UsdModelPrice> {
    Ok(UsdModelPrice {
        model: row.get(0)?,
        min_input_tokens: row.get(1)?,
        max_input_tokens: row.get(2)?,
        input: row.get(3)?,
        output: row.get(4)?,
        cache_read: row.get(5)?,
        cache_write: row.get(6)?,
        cache_write_long: row.get(7)?,
        source_url: row.get(8)?,
        verified_at: row.get(9)?,
        rate_scope: row.get(10)?,
    })
}

#[cfg(test)]
#[path = "tests/model_pricing_tests.rs"]
mod tests;
