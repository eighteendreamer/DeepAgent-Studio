//! Synthetic USD ledger rates, explicitly installed only by accounting tests.
use deepagent_app_core::{CostService, ModelPricing};
use deepagent_persistence::{model_pricing::ModelPricingStore, Database};
use std::{collections::HashMap, sync::Arc};

pub fn install(db: &Arc<Database>) {
    CostService::new(db.clone())
        .set_pricing(HashMap::from([
            (
                "deepseek-flash".into(),
                ModelPricing {
                    input_cache_hit_per_million: 0.02,
                    input_cache_miss_per_million: 1.0,
                    output_per_million: 4.0,
                },
            ),
            (
                "deepseek-v4-pro".into(),
                ModelPricing {
                    input_cache_hit_per_million: 0.15,
                    input_cache_miss_per_million: 4.5,
                    output_per_million: 13.5,
                },
            ),
        ]))
        .unwrap();
}

pub fn prices(db: &Database) -> HashMap<String, ModelPricing> {
    let catalog = ModelPricingStore::new(db).catalog().unwrap();
    ["deepseek-flash", "deepseek-v4-pro"]
        .into_iter()
        .map(|model| {
            let price = catalog.find(model, 0).unwrap();
            (
                model.into(),
                ModelPricing {
                    input_cache_hit_per_million: price.cache_read,
                    input_cache_miss_per_million: price.input,
                    output_per_million: price.output,
                },
            )
        })
        .collect()
}
