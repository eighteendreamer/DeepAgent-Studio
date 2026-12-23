//! Harness model service (plan §3, §8): the backend of the main settings
//! "模型" page. Providers and models live in the harness registry tables;
//! API keys live in the secret store under a per-provider name and never
//! leave the backend. The canvas provider registry is not used here.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use deepagent_core::error::{CoreError, Result};
use deepagent_models::balance::{fetch_balance_by_kind, BalanceAmount, BalanceKind};
use deepagent_models::discovery::ModelDiscovery;
use deepagent_models::thinking::{
    ReasoningEfforts, ThinkingCapabilities, ThinkingFormat, ThinkingLevel,
};
use deepagent_models::transport::HttpTransport;
use deepagent_persistence::harness_registry::{HarnessModel, HarnessProvider, HARNESS_PROTOCOLS};
use deepagent_persistence::model_catalog::ModelCatalogModel;
use deepagent_persistence::Database;
use serde::{Deserialize, Serialize};

use crate::SecretStore;

use crate::harness_model_resolver::{
    capability_route_key, output_fallback, override_fields, registry_thinking, resolve_metadata,
    working_window, MetadataUpdate, DEFAULT_CONTEXT_WINDOW,
};

/// Provider as shown to the UI. Carries presence of a key, never the key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessProviderView {
    pub id: String,
    pub channel: String,
    pub logo: String,
    pub website_url: String,
    pub model_url: String,
    pub protocol: String,
    pub balance_kind: String,
    pub enabled: bool,
    pub has_api_key: bool,
    pub revision: i64,
}

/// Create or update a provider. `api_key: None` keeps the stored key.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessProviderInput {
    pub id: Option<String>,
    pub channel: String,
    pub logo: String,
    #[serde(default)]
    pub website_url: Option<String>,
    pub model_url: String,
    pub protocol: String,
    pub balance_kind: String,
    pub enabled: bool,
    pub api_key: Option<String>,
}

/// One activated model, ready for the chat model list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveModelView {
    #[serde(default)]
    pub has_api_key: bool,
    pub provider_id: String,
    pub provider_channel: String,
    pub provider_logo: String,
    pub model_url: String,
    pub model_name: String,
    pub display_name: String,
    /// The model's own protocol when set, otherwise the provider's.
    pub protocol: String,
    pub context_window: i64,
    pub effective_context_window: i64,
    pub output_limit: i64,
    pub thinking_levels: Vec<String>,
    #[serde(default)]
    pub thinking_distinct: Vec<String>,
    pub thinking_disable: bool,
    pub reasoning_effort: Option<String>,
    pub default_reasoning_effort: Option<String>,
}

/// One model under a provider, as shown on the settings page. Plain DTO so
/// the persistence row never crosses the Tauri boundary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessModelView {
    pub provider_id: String,
    pub model_name: String,
    pub display_name: String,
    /// `None` inherits the provider protocol.
    pub protocol: Option<String>,
    pub context_window: i64,
    pub protocol_context_window: i64,
    pub effective_context_window: i64,
    pub output_limit: i64,
    pub input_modalities: Vec<String>,
    pub supports_thinking: bool,
    pub use_full_context: bool,
    pub catalog_model_id: Option<String>,
    pub active: bool,
    pub inline_thinking_tags: bool,
    pub thinking_levels: Vec<String>,
    pub thinking_distinct: Vec<String>,
    pub thinking_disable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_efforts: Option<ReasoningEfforts>,
    pub effective_reasoning_efforts: ReasoningEfforts,
    pub thinking_format: Option<ThinkingFormat>,
    pub effective_thinking_format: ThinkingFormat,
    pub default_reasoning_effort: Option<ThinkingLevel>,
    pub effective_default_reasoning_effort: Option<ThinkingLevel>,
}

/// Editable model fields. Identity and activation are owned by the registry.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessModelInput {
    pub provider_id: String,
    pub model_name: String,
    pub display_name: String,
    pub protocol: Option<String>,
    pub context_window: i64,
    pub output_limit: i64,
    #[serde(default)]
    pub use_full_context: bool,
    #[serde(default)]
    pub catalog_model_id: Option<String>,
    #[serde(default)]
    pub inline_thinking_tags: bool,
    #[serde(default, deserialize_with = "deserialize_reasoning_declaration")]
    pub reasoning_efforts: Option<ReasoningEfforts>,
    #[serde(default)]
    pub default_reasoning_effort: Option<ThinkingLevel>,
    #[serde(default)]
    pub thinking_format: Option<ThinkingFormat>,
}

/// Public catalog search projection for the desktop settings bridge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessCatalogModelView {
    pub vendor_id: String,
    pub vendor_name: String,
    pub model_id: String,
    pub model_name: String,
    pub context_window: Option<u64>,
    pub output_limit: Option<u64>,
    pub input_modalities: Vec<String>,
    pub reasoning: bool,
    pub reasoning_options: Vec<serde_json::Value>,
}

impl From<ModelCatalogModel> for HarnessCatalogModelView {
    fn from(model: ModelCatalogModel) -> Self {
        Self {
            vendor_id: model.vendor_id,
            vendor_name: model.vendor_name,
            model_id: model.model_id,
            model_name: model.model_name,
            context_window: model.context_window,
            output_limit: model.output_limit,
            input_modalities: model.input_modalities,
            reasoning: model.reasoning,
            reasoning_options: model.reasoning_options,
        }
    }
}

fn deserialize_reasoning_declaration<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<ReasoningEfforts>, D::Error> {
    ReasoningEfforts::deserialize(deserializer).map(Some)
}

/// Normalized balance for one registered harness provider. The API key never
/// crosses this DTO boundary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessBalanceView {
    pub provider_id: String,
    pub balance_kind: String,
    pub amount: BalanceAmount,
    pub available: Option<bool>,
}

impl HarnessModelView {
    fn from_model(provider: &HarnessProvider, model: HarnessModel) -> Result<Self> {
        let value: serde_json::Value = serde_json::from_str(&model.capabilities)
            .map_err(|_| CoreError::invalid("invalid registry model capabilities JSON"))?;
        let resolved = &value;
        let thinking = registry_thinking(provider, &model, resolved)?;
        let use_full_context = resolved
            .get("use_full_context")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let input_modalities = resolved
            .get("input_modalities")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(serde_json::Value::as_str)
            .map(str::to_owned)
            .collect();
        let overrides = override_fields(
            value
                .as_object()
                .ok_or_else(|| CoreError::invalid("invalid registry metadata"))?,
        );
        let catalog_model_id = resolved
            .get("catalog_model_id")
            .filter(|_| resolved["catalog_source"] != "auto")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        let effective_context_window = working_window(model.context_window, use_full_context);
        let reasoning_efforts = if resolved["reasoning_source"] == "user" {
            ThinkingCapabilities::declaration(&value)?.or_else(|| {
                value
                    .get("thinking_levels")
                    .map(|_| thinking.reasoning_efforts.clone())
            })
        } else {
            None
        };
        Ok(Self {
            inline_thinking_tags: resolved
                .get("inline_thinking_tags")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            reasoning_efforts,
            thinking_format: value
                .get("thinking_format")
                .filter(|_| overrides.contains("thinking_format"))
                .map(|v| serde_json::from_value(v.clone()))
                .transpose()
                .map_err(|_| CoreError::invalid("invalid reasoning transport format"))?,
            effective_thinking_format: thinking.thinking_format,
            effective_reasoning_efforts: thinking.reasoning_efforts.clone(),
            default_reasoning_effort: value
                .get("reasoning_default")
                .filter(|_| overrides.contains("reasoning_default"))
                .map(|value| serde_json::from_value(value.clone()))
                .transpose()
                .map_err(|_| CoreError::invalid("invalid reasoning default level"))?,
            effective_default_reasoning_effort: thinking.default_effort,
            provider_id: model.provider_id,
            model_name: model.model_name,
            display_name: model.display_name,
            protocol: model.protocol,
            context_window: model.context_window,
            protocol_context_window: model.context_window,
            effective_context_window,
            output_limit: model.output_limit,
            supports_thinking: thinking
                .levels()
                .iter()
                .any(|level| *level != ThinkingLevel::Off),
            input_modalities,
            use_full_context,
            catalog_model_id,
            active: model.active,
            thinking_levels: thinking
                .levels()
                .iter()
                .map(|level| level.label().into())
                .collect(),
            thinking_distinct: thinking
                .distinct_levels()
                .iter()
                .map(|level| level.label().into())
                .collect(),
            thinking_disable: thinking.levels().is_empty()
                || thinking.distinct_levels().contains(&ThinkingLevel::Off),
        })
    }
}

/// Secret name holding one provider's API key.
fn secret_name(provider_id: &str) -> String {
    format!("harness_provider:{provider_id}")
}

fn validate_provider_logo(logo: &str) -> Result<()> {
    use base64::Engine;
    if logo.is_empty() || matches!(logo, "/providers/layso.webp" | "/providers/deepseek.svg") {
        return Ok(());
    }
    let Some((header, encoded)) = logo.split_once(',') else {
        return Err(CoreError::invalid(
            "provider logo must be an uploaded image",
        ));
    };
    if !matches!(
        header,
        "data:image/png;base64"
            | "data:image/jpeg;base64"
            | "data:image/webp;base64"
            | "data:image/gif;base64"
    ) || encoded.len() > 1_398_104
    {
        return Err(CoreError::invalid(
            "provider logo must be PNG, JPEG, WebP or GIF, at most 1 MB",
        ));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| CoreError::invalid("invalid provider logo encoding"))?;
    if bytes.is_empty() || bytes.len() > 1_048_576 {
        return Err(CoreError::invalid("provider logo must be at most 1 MB"));
    }
    Ok(())
}

pub struct HarnessModelService {
    db: Arc<Database>,
    secrets: Arc<dyn SecretStore>,
    transport: Arc<dyn HttpTransport>,
}

impl HarnessModelService {
    pub fn new(
        db: Arc<Database>,
        secrets: Arc<dyn SecretStore>,
        transport: Arc<dyn HttpTransport>,
    ) -> Self {
        Self {
            db,
            secrets,
            transport,
        }
    }

    pub fn list_providers(&self) -> Result<Vec<HarnessProviderView>> {
        self.db
            .list_harness_providers()?
            .into_iter()
            .map(|provider| self.view(provider))
            .collect()
    }

    /// Sign out of configured providers; model configuration stays in SQLite.
    pub fn clear_credentials(&self) -> Result<()> {
        for provider in self.db.list_harness_providers()? {
            self.secrets.delete(&provider.api_key_ref)?;
        }
        Ok(())
    }

    /// Authenticate against the stored provider route, then persist only its key.
    /// A valid empty listing is enough: onboarding does not configure any models.
    pub async fn connect_provider(&self, provider_id: &str, api_key: &str) -> Result<()> {
        let key = api_key.trim();
        if key.is_empty() {
            return Err(CoreError::invalid("enter an API key"));
        }
        let provider = self
            .provider(provider_id)?
            .filter(|provider| provider.enabled)
            .ok_or_else(|| CoreError::invalid("select an enabled provider"))?;
        self.discover_models(&provider.model_url, &provider.protocol, key)
            .await?;
        if self.provider(provider_id)?.as_ref() != Some(&provider) {
            return Err(CoreError::invalid(
                "provider changed during validation; retry",
            ));
        }
        self.secrets.set(&provider.api_key_ref, key)
    }

    async fn discover_models(
        &self,
        url: &str,
        protocol: &str,
        key: &str,
    ) -> Result<Vec<deepagent_models::discovery::ModelInfo>> {
        let wire = crate::harness_model_resolver::wire_mode_for_protocol(protocol)?;
        ModelDiscovery::with_base_url(self.transport.clone(), url)
            .with_wire_mode(wire)
            .list_models(key)
            .await
            .map_err(|error| {
                let detail = error.to_string();
                if key.is_empty() || !detail.contains(key) {
                    error
                } else {
                    CoreError::other(detail.replace(key, "[redacted]"))
                }
            })
    }

    /// Read-only diagnostic against the exact selected provider and protocol.
    pub async fn validate_selected_provider(&self) -> Result<usize> {
        let selected = self
            .selected_model()?
            .ok_or_else(|| CoreError::invalid("select a model in Settings first"))?;
        let provider = self
            .provider(&selected.provider_id)?
            .ok_or_else(|| CoreError::invalid("selected provider is missing"))?;
        let key = self
            .secrets
            .get(&provider.api_key_ref)?
            .filter(|key| !key.trim().is_empty())
            .ok_or_else(|| CoreError::invalid("selected provider has no API key"))?;
        let models = self
            .discover_models(&provider.model_url, &selected.protocol, &key)
            .await?;
        if models.is_empty() {
            return Err(CoreError::invalid("selected provider returned no models"));
        }
        Ok(models.len())
    }

    /// Create or update a provider. The key, when given, is written to the
    /// secret store before the row, after the protocol is validated.
    pub fn save_provider(&self, input: HarnessProviderInput) -> Result<HarnessProviderView> {
        if !HARNESS_PROTOCOLS.contains(&input.protocol.as_str()) {
            return Err(CoreError::Persistence(format!(
                "unknown harness protocol `{}`",
                input.protocol
            )));
        }
        let id = input
            .id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("prov-{}", uuid::Uuid::new_v4()));
        let previous = self.provider(&id)?;
        let website_url = input.website_url.unwrap_or_else(|| {
            previous
                .as_ref()
                .map(|provider| provider.website_url.clone())
                .unwrap_or_default()
        });
        if !website_url.is_empty() {
            let url = reqwest::Url::parse(&website_url)
                .map_err(|_| CoreError::invalid("invalid provider website URL"))?;
            if !matches!(url.scheme(), "https" | "http")
                || url.host_str().is_none()
                || !url.username().is_empty()
                || url.password().is_some()
            {
                return Err(CoreError::invalid(
                    "provider website must be an HTTP(S) URL without credentials",
                ));
            }
        }
        if previous
            .as_ref()
            .is_none_or(|provider| provider.logo != input.logo)
        {
            validate_provider_logo(&input.logo)?;
        }
        let api_key_ref = previous
            .map(|provider| provider.api_key_ref)
            .unwrap_or_else(|| secret_name(&id));
        if let Some(key) = input
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|key| !key.is_empty())
        {
            self.secrets.set(&api_key_ref, key)?;
        }
        let provider = HarnessProvider {
            id: id.clone(),
            channel: input.channel,
            logo: input.logo,
            website_url,
            model_url: input.model_url,
            protocol: input.protocol,
            api_key_ref,
            balance_kind: input.balance_kind,
            enabled: input.enabled,
            revision: 0,
        };
        self.db.save_harness_provider(&provider)?;
        let saved = self
            .provider(&id)?
            .ok_or_else(|| CoreError::Persistence(format!("provider `{id}` not stored")))?;
        self.view(saved)
    }

    /// Remove a provider, its models and its stored key.
    pub fn remove_provider(&self, provider_id: &str) -> Result<bool> {
        let Some(provider) = self.provider(provider_id)? else {
            return Ok(false);
        };
        let removed = self.db.remove_harness_provider(provider_id)?;
        if removed {
            self.secrets.delete(&provider.api_key_ref)?;
        }
        Ok(removed)
    }

    /// Fetch the provider's `GET /models` with its stored key and store the
    /// result. New models start inactive; saved model configuration is retained.
    pub async fn fetch_models(&self, provider_id: &str) -> Result<Vec<HarnessModelView>> {
        self.db.ensure_bundled_model_catalog()?;
        let provider = self.provider(provider_id)?.ok_or_else(|| {
            CoreError::Persistence(format!("unknown harness provider `{provider_id}`"))
        })?;
        let key = self.secrets.get(&provider.api_key_ref)?.ok_or_else(|| {
            CoreError::Persistence(format!("provider `{provider_id}` has no API key"))
        })?;
        let wire_mode = crate::harness_model_resolver::wire_mode_for_protocol(&provider.protocol)?;
        let output_limit_fallback = output_fallback(wire_mode);
        let discovered = self
            .discover_models(&provider.model_url, &provider.protocol, &key)
            .await?;
        let mut existing: HashMap<_, _> = self
            .db
            .list_harness_models(&provider.id)?
            .into_iter()
            .map(|model| (model.model_name.clone(), model))
            .collect();
        let mut names = HashSet::new();
        let mut models: Vec<HarnessModel> = discovered
            .into_iter()
            .map(|info| -> Result<HarnessModel> {
                if info.id.trim().is_empty() || !names.insert(info.id.clone()) {
                    return Err(CoreError::invalid(
                        "discovered model ids must be nonempty and unique",
                    ));
                }
                let mut model = if let Some(saved) = existing.remove(&info.id) {
                    saved
                } else {
                    HarnessModel {
                        provider_id: provider.id.clone(),
                        display_name: info.id.clone(),
                        model_name: info.id.clone(),
                        protocol: None,
                        context_window: DEFAULT_CONTEXT_WINDOW,
                        output_limit: output_limit_fallback,
                        capabilities: "{}".into(),
                        active: false,
                    }
                };
                self.refresh_model_metadata(&provider, &mut model, MetadataUpdate::Listed(&info))?;
                Ok(model)
            })
            .collect::<Result<_>>()?;
        for mut model in existing.into_values() {
            let before = model.clone();
            self.refresh_model_metadata(&provider, &mut model, MetadataUpdate::Missing)?;
            if model != before {
                models.push(model);
            }
        }
        self.db
            .save_harness_models_for_provider(&provider, &models)?;
        self.list_models(&provider.id)
    }

    pub fn list_models(&self, provider_id: &str) -> Result<Vec<HarnessModelView>> {
        let Some(provider) = self.provider(provider_id)? else {
            return Ok(Vec::new());
        };
        self.db.ensure_bundled_model_catalog()?;
        let mut models = self.db.list_harness_models(provider_id)?;
        let mut changed = Vec::new();
        for model in &mut models {
            let before = model.clone();
            self.refresh_model_metadata(&provider, model, MetadataUpdate::Stored)?;
            if *model != before {
                changed.push(model.clone());
            }
        }
        if !changed.is_empty() {
            self.db
                .save_harness_models_for_provider(&provider, &changed)?;
        }
        models
            .into_iter()
            .map(|model| HarnessModelView::from_model(&provider, model))
            .collect()
    }

    pub fn search_model_catalog(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<HarnessCatalogModelView>> {
        self.db.ensure_bundled_model_catalog()?;
        self.db
            .search_model_catalog(query, limit)
            .map(|models| models.into_iter().map(Into::into).collect())
    }

    fn refresh_model_metadata(
        &self,
        provider: &HarnessProvider,
        model: &mut HarnessModel,
        update: MetadataUpdate<'_>,
    ) -> Result<()> {
        let mut resolved = resolve_metadata(&self.db, provider, model, update)?;
        registry_thinking(provider, model, &resolved)?;
        // Reordering the same keys must not rewrite a registry row on every refresh.
        resolved.sort_all_objects();
        model.capabilities = serde_json::to_string(&resolved)?;
        Ok(())
    }

    pub fn save_model(&self, input: HarnessModelInput) -> Result<HarnessModelView> {
        if input.display_name.trim().is_empty()
            || input.context_window <= 0
            || input.output_limit <= 0
            || u32::try_from(input.output_limit).is_err()
        {
            return Err(CoreError::invalid(
                "model name and positive request capacities are required",
            ));
        }
        if input
            .protocol
            .as_deref()
            .is_some_and(|protocol| !HARNESS_PROTOCOLS.contains(&protocol))
        {
            return Err(CoreError::invalid("unknown harness model protocol"));
        }
        let (provider, mut model) = self
            .db
            .harness_model_route(&input.provider_id, &input.model_name)?
            .ok_or_else(|| CoreError::invalid("unknown harness model"))?;
        let mut capabilities: serde_json::Value = serde_json::from_str(&model.capabilities)
            .map_err(|_| CoreError::invalid("invalid registry model capabilities JSON"))?;
        let fields = capabilities
            .as_object_mut()
            .ok_or_else(|| CoreError::invalid("registry model capabilities must be an object"))?;
        for legacy in ["thinking_levels", "thinking_distinct", "thinking_disable"] {
            fields.remove(legacy);
        }
        let mut overrides = override_fields(fields);
        fields.remove("catalog_model_id");
        fields.remove("catalog_source");
        if let Some(catalog_model_id) = input
            .catalog_model_id
            .as_deref()
            .filter(|id| !id.trim().is_empty())
        {
            let (vendor, catalog_model) = catalog_model_id
                .split_once('/')
                .ok_or_else(|| CoreError::invalid("invalid catalog model id"))?;
            if self
                .db
                .find_model_catalog_model(vendor, catalog_model)?
                .is_none()
            {
                return Err(CoreError::invalid("catalog model selection does not exist"));
            }
            fields.insert("catalog_model_id".into(), catalog_model_id.into());
            fields.insert("catalog_source".into(), "user".into());
        }
        if let Some(efforts) = input.reasoning_efforts {
            fields.insert("reasoning_efforts".into(), serde_json::to_value(efforts)?);
            overrides.insert("reasoning_efforts".into());
            fields.insert("reasoning_source".into(), "user".into());
        } else {
            fields.remove("reasoning_efforts");
            overrides.remove("reasoning_efforts");
            fields.remove("reasoning_source");
        }
        if let Some(default) = input.default_reasoning_effort {
            fields.insert("reasoning_default".into(), serde_json::to_value(default)?);
            overrides.insert("reasoning_default".into());
        } else {
            fields.remove("reasoning_default");
            overrides.remove("reasoning_default");
        }
        if let Some(format) = input.thinking_format {
            fields.insert("thinking_format".into(), serde_json::to_value(format)?);
            overrides.insert("thinking_format".into());
        } else {
            fields.remove("thinking_format");
            overrides.remove("thinking_format");
        }
        if input.inline_thinking_tags {
            fields.insert("inline_thinking_tags".into(), true.into());
            overrides.insert("inline_thinking_tags".into());
        } else {
            fields.remove("inline_thinking_tags");
            overrides.remove("inline_thinking_tags");
        }
        if input.context_window != model.context_window {
            overrides.insert("context_window".into());
        }
        if input.output_limit != model.output_limit {
            overrides.insert("output_limit".into());
        }
        fields.insert(
            "capability_overrides".into(),
            serde_json::to_value(overrides.iter().collect::<Vec<_>>())?,
        );
        fields.insert("use_full_context".into(), input.use_full_context.into());
        if overrides.contains("context_window") {
            fields.insert("context_window_source".into(), "user".into());
        }
        if overrides.contains("output_limit") {
            fields.insert("output_limit_source".into(), "user".into());
        }
        model.context_window = input.context_window;
        model.output_limit = input.output_limit;
        model.display_name = input.display_name.trim().into();
        model.protocol = input.protocol;
        model.capabilities = serde_json::to_string(&capabilities)?;
        self.refresh_model_metadata(&provider, &mut model, MetadataUpdate::Stored)?;
        let view = HarnessModelView::from_model(&provider, model.clone())?;
        self.db
            .save_harness_models_for_provider(&provider, &[model])?;
        Ok(view)
    }

    /// Configure one route without changing its activation or credentials.
    /// Clearing an override restores the matching provider declaration, if any.
    pub fn set_tool_protocol(
        &self,
        provider_id: &str,
        model_name: &str,
        policy: Option<deepagent_models::ToolProtocol>,
    ) -> Result<()> {
        let (provider, mut row) = self
            .db
            .harness_model_route(provider_id, model_name)?
            .ok_or_else(|| CoreError::invalid("unknown harness model"))?;
        let mut fields: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(&row.capabilities)?;
        let key = capability_route_key(
            &provider,
            &row,
            row.protocol.as_deref().unwrap_or(&provider.protocol),
        )?;
        let policies = fields
            .entry("tool_route_overrides")
            .or_insert_with(|| serde_json::json!({}))
            .as_object_mut()
            .ok_or_else(|| CoreError::invalid("invalid tool route overrides"))?;
        if let Some(policy) = policy {
            policies.insert(key, serde_json::to_value(policy)?);
        } else {
            policies.remove(&key);
        }
        row.capabilities = serde_json::to_string(&fields)?;
        self.db
            .save_harness_models_for_provider(&provider, &[row])?;
        Ok(())
    }

    pub fn set_model_active(
        &self,
        provider_id: &str,
        model_name: &str,
        active: bool,
    ) -> Result<bool> {
        self.db
            .set_harness_model_active(provider_id, model_name, active)
    }

    /// Query one provider through the balance adapter selected in its registry
    /// row. `none` is a successful no-op with no fabricated amount.
    pub async fn fetch_balance(&self, provider_id: &str) -> Result<HarnessBalanceView> {
        let provider = self.provider(provider_id)?.ok_or_else(|| {
            CoreError::Persistence(format!("unknown harness provider `{provider_id}`"))
        })?;
        let kind = BalanceKind::parse(&provider.balance_kind)?;
        let key = if kind == BalanceKind::None {
            String::new()
        } else {
            self.secrets.get(&provider.api_key_ref)?.ok_or_else(|| {
                CoreError::Persistence(format!("provider `{provider_id}` has no API key"))
            })?
        };
        let snapshot =
            fetch_balance_by_kind(self.transport.clone(), &provider.model_url, &key, kind).await?;
        Ok(HarnessBalanceView {
            provider_id: provider.id,
            balance_kind: kind.as_str().into(),
            amount: snapshot.amount,
            available: snapshot.available,
        })
    }

    /// Activated models under enabled providers, for the chat model list.
    pub fn active_models(&self) -> Result<Vec<ActiveModelView>> {
        self.db.ensure_bundled_model_catalog()?;
        let mut credentials = std::collections::HashMap::new();
        self.db
            .active_harness_models()?
            .into_iter()
            .map(|(provider, model)| {
                let has_api_key = match credentials.entry(provider.api_key_ref.clone()) {
                    std::collections::hash_map::Entry::Occupied(entry) => *entry.get(),
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        *entry.insert(self.has_api_key(&provider)?)
                    }
                };
                self.active_view(provider, model, has_api_key)
            })
            .collect()
    }

    /// Persist one active model as the next chat selection. The runtime reads
    /// this record only when admitting a new user turn.
    pub fn select_model(&self, provider_id: &str, model_name: &str) -> Result<ActiveModelView> {
        self.select_model_with_reasoning(provider_id, model_name, None)
    }

    pub fn select_model_with_reasoning(
        &self,
        provider_id: &str,
        model_name: &str,
        effort: Option<&str>,
    ) -> Result<ActiveModelView> {
        self.db.ensure_bundled_model_catalog()?;
        let (provider, model) = self
            .db
            .harness_model_route(provider_id, model_name)?
            .ok_or_else(|| CoreError::invalid("unknown harness model selection"))?;
        if !provider.enabled || !model.active {
            return Err(CoreError::invalid("harness model is not active"));
        }
        let has_api_key = self.has_api_key(&provider)?;
        let mut view = self.active_view(provider, model, has_api_key)?;
        let route =
            crate::harness_model_resolver::resolve_active_model(&self.db, provider_id, model_name)?;
        let auto = effort.is_none_or(|value| value == "auto");
        let requested = effort
            .filter(|value| *value != "auto")
            .map(|effort| {
                deepagent_models::ReasoningEffort::parse(effort)
                    .ok_or_else(|| CoreError::invalid("unknown reasoning effort"))
            })
            .transpose()?;
        let unsupported_off = requested == Some(deepagent_models::ReasoningEffort::None)
            && !route.capability.supports_thinking;
        view.reasoning_effort = if auto {
            Some("auto".into())
        } else if unsupported_off {
            Some("off".into())
        } else {
            route
                .capability
                .resolve_reasoning_effort(requested)?
                .map(|effort| effort.label().into())
        };
        self.db.set_harness_chat_model_selection(
            provider_id,
            model_name,
            if unsupported_off {
                Some("auto")
            } else {
                view.reasoning_effort.as_deref()
            },
        )?;
        Ok(view)
    }

    /// Slash commands use the activated catalog, with a provider prefix for duplicates.
    pub fn select_model_by_name(&self, name: &str) -> Result<ActiveModelView> {
        let model = self.find_active_model(name)?;
        self.select_model(&model.provider_id, &model.model_name)
    }

    pub(crate) fn find_active_model(&self, name: &str) -> Result<ActiveModelView> {
        let matches: Vec<_> = self
            .active_models()?
            .into_iter()
            .filter(|model| {
                model.model_name == name
                    || format!("{}/{}", model.provider_id, model.model_name) == name
            })
            .collect();
        match matches.as_slice() {
            [model] => Ok(model.clone()),
            [] => Err(CoreError::invalid(format!(
                "model '{name}' is not activated under an enabled provider"
            ))),
            _ => Err(CoreError::invalid(format!(
                "model '{name}' belongs to multiple providers; use /model <provider_id>/<model_name>: {}",
                matches
                    .iter()
                    .map(|model| format!("{}/{}", model.provider_id, model.model_name))
                    .collect::<Vec<_>>()
                    .join(", ")
            ))),
        }
    }

    pub fn selected_model(&self) -> Result<Option<ActiveModelView>> {
        self.db.ensure_bundled_model_catalog()?;
        let Some(selection) = self.db.harness_chat_model_selection()? else {
            return Ok(None);
        };
        let Some((provider, model)) = self
            .db
            .harness_model_route(&selection.provider_id, &selection.model_name)?
        else {
            return Ok(None);
        };
        if !provider.enabled || !model.active {
            return Ok(None);
        }
        let has_api_key = self.has_api_key(&provider)?;
        let mut view = self.active_view(provider, model, has_api_key)?;
        let route = crate::harness_model_resolver::resolve_active_model(
            &self.db,
            &selection.provider_id,
            &selection.model_name,
        )?;
        let auto = selection
            .reasoning_effort
            .as_deref()
            .is_none_or(|value| value == "auto");
        let requested = selection
            .reasoning_effort
            .as_deref()
            .filter(|value| *value != "auto")
            .map(|effort| {
                deepagent_models::ReasoningEffort::parse(effort)
                    .ok_or_else(|| CoreError::invalid("unknown stored reasoning effort"))
            })
            .transpose()?;
        view.reasoning_effort = if auto {
            Some("auto".into())
        } else {
            route
                .capability
                .resolve_reasoning_effort(requested)?
                .map(|effort| effort.label().into())
        };
        Ok(Some(view))
    }

    fn provider(&self, provider_id: &str) -> Result<Option<HarnessProvider>> {
        Ok(self
            .db
            .list_harness_providers()?
            .into_iter()
            .find(|provider| provider.id == provider_id))
    }

    fn has_api_key(&self, provider: &HarnessProvider) -> Result<bool> {
        Ok(self
            .secrets
            .get(&provider.api_key_ref)?
            .is_some_and(|key| !key.trim().is_empty()))
    }

    fn view(&self, provider: HarnessProvider) -> Result<HarnessProviderView> {
        let has_api_key = self.has_api_key(&provider)?;
        Ok(HarnessProviderView {
            id: provider.id,
            channel: provider.channel,
            logo: provider.logo,
            website_url: provider.website_url,
            model_url: provider.model_url,
            protocol: provider.protocol,
            balance_kind: provider.balance_kind,
            enabled: provider.enabled,
            has_api_key,
            revision: provider.revision,
        })
    }

    fn active_view(
        &self,
        provider: HarnessProvider,
        model: HarnessModel,
        has_api_key: bool,
    ) -> Result<ActiveModelView> {
        let capability =
            crate::harness_model_resolver::registry_capability(&self.db, &provider, &model)?;
        let thinking = capability
            .thinking
            .as_ref()
            .ok_or_else(|| CoreError::invalid("missing registry thinking policy"))?;
        let default_reasoning_effort = thinking
            .default_effort
            .map(deepagent_models::ReasoningEffort::from)
            .map(|effort| effort.label().to_owned());
        let effective_context_window = capability.working_window();
        Ok(ActiveModelView {
            has_api_key,
            reasoning_effort: None,
            default_reasoning_effort,
            protocol: model.protocol.unwrap_or_else(|| provider.protocol.clone()),
            provider_id: provider.id,
            provider_channel: provider.channel,
            provider_logo: provider.logo,
            model_url: provider.model_url,
            model_name: model.model_name,
            display_name: model.display_name,
            context_window: i64::try_from(capability.context_window)
                .map_err(|_| CoreError::invalid("resolved model context exceeds i64"))?,
            effective_context_window: i64::try_from(effective_context_window)
                .map_err(|_| CoreError::invalid("effective context window exceeds i64"))?,
            output_limit: i64::try_from(capability.max_output_tokens)
                .map_err(|_| CoreError::invalid("resolved model output limit exceeds i64"))?,
            thinking_levels: thinking
                .levels()
                .iter()
                .map(|level| level.label().to_owned())
                .collect(),
            thinking_distinct: thinking
                .distinct_levels()
                .iter()
                .map(|level| level.label().to_owned())
                .collect(),
            thinking_disable: thinking.levels().is_empty()
                || thinking.distinct_levels().contains(&ThinkingLevel::Off),
        })
    }
}
