-- Applied once, atomically, by Database::open on both first install and upgrade.
CREATE TABLE IF NOT EXISTS model_usd_prices (
    model TEXT NOT NULL CHECK (length(trim(model)) > 0 AND model = lower(trim(model))),
    min_input_tokens INTEGER NOT NULL DEFAULT 0 CHECK (min_input_tokens >= 0),
    max_input_tokens INTEGER CHECK (max_input_tokens IS NULL OR max_input_tokens >= min_input_tokens),
    input_price REAL NOT NULL CHECK (input_price >= 0 AND input_price <= 1.7976931348623157e308),
    output_price REAL NOT NULL CHECK (output_price >= 0 AND output_price <= 1.7976931348623157e308),
    cache_read_price REAL NOT NULL CHECK (cache_read_price >= 0 AND cache_read_price <= 1.7976931348623157e308),
    cache_write_price REAL NOT NULL CHECK (cache_write_price >= 0 AND cache_write_price <= 1.7976931348623157e308),
    cache_write_long_price REAL NOT NULL CHECK (cache_write_long_price >= 0 AND cache_write_long_price <= 1.7976931348623157e308),
    source_url TEXT NOT NULL CHECK (length(source_url) > 0),
    verified_at TEXT NOT NULL,
    rate_scope TEXT NOT NULL,
    currency TEXT NOT NULL DEFAULT 'USD' CHECK (currency = 'USD'),
    PRIMARY KEY (model, min_input_tokens)
);

-- Monetary values used to be CNY. Explicitly discard them and the old budget;
-- never relabel a numeric amount or convert it at an invented exchange rate.
-- Stable cost IDs are retained because receipts refer to them.
DROP TRIGGER IF EXISTS costs_audit_insert;
DROP TRIGGER IF EXISTS costs_audit_update;
ALTER TABLE costs DROP COLUMN cost_yuan;
ALTER TABLE costs ADD COLUMN cost_usd REAL;
ALTER TABLE costs ADD COLUMN cache_write_price REAL;
ALTER TABLE costs ADD COLUMN cache_write_long_price REAL;
UPDATE costs SET input_cache_hit_price=NULL, input_cache_miss_price=NULL,
                 output_price=NULL, pricing_source=NULL;
DELETE FROM documents WHERE collection='settings' AND id='cost-budget';
UPDATE documents SET body=json_remove(body,'$.pricing_catalog')
WHERE collection='settings' AND id='app' AND json_valid(body);
UPDATE run_events SET data=json_set(json_remove(data,'$.cost_yuan'),'$.cost_usd',NULL,'$.version',2)
WHERE event_type IN ('model_call_usage','model_call_usage_failed') AND json_valid(data);
