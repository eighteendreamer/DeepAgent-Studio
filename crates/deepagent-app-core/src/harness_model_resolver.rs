//! ModelResolver (plan §8): the single place that turns one explicitly selected,
//! activated harness model into a credential-free route.
//!
//! The resolver never falls back to another model. A disabled provider, an
//! inactive model, or a protocol without a runtime codec is an error. The API key
//! is not read here; the admitted worker binds it through SettingsService.

use deepagent_core::error::{CoreError, Result};
use deepagent_models::{CapabilitySource, ModelCapability, WireMode};
use deepagent_persistence::harness_registry::{HarnessModel, HarnessProvider};
use deepagent_persistence::model_catalog::ModelCatalogModel;
use deepagent_persistence::Database;
use serde_json::{json, Map, Value};

/// Maps a registry protocol onto a wire the runtime can speak.
pub fn wire_mode_for_protocol(protocol: &str) -> Result<WireMode> {
    match protocol {
        "responses" => Ok(WireMode::Responses),
        "chat_completions" => Ok(WireMode::ChatCompletions),
        "messages" => Ok(WireMode::Messages),
        other => Err(CoreError::invalid(format!("unknown protocol `{other}`"))),
    }
}

/// A credential-free route for one activated model.
#[derive(Debug, Clone)]
pub struct ResolvedRoute {
    pub provider_id: String,
    pub model_name: String,
    pub base_url: String,
    pub wire_mode: WireMode,
    pub context_window: i64,
    pub output_limit: i64,
    pub capability: ModelCapability,
    pub protocol: String,
    pub provider_revision: i64,
    pub(crate) api_key_ref: String,
}

/// Resolve the explicitly selected model. Both the provider and the model must be
/// enabled/activated; no other model is considered.
pub fn resolve_active_model(
    db: &Database,
    provider_id: &str,
    model_name: &str,
) -> Result<ResolvedRoute> {
    db.ensure_bundled_model_catalog()?;
    let (provider, model) = db
        .harness_model_route(provider_id, model_name)?
        .ok_or_else(|| {
            CoreError::invalid(format!(
                "unknown model `{model_name}` under provider `{provider_id}`"
            ))
        })?;
    if !provider.enabled {
        return Err(CoreError::invalid(format!(
            "provider `{provider_id}` is disabled"
        )));
    }
    if !model.active {
        return Err(CoreError::invalid(format!(
            "model `{model_name}` is not activated"
        )));
    }
    let route = route(db, provider, model)?;
    tracing::debug!(
        provider_id = %route.provider_id,
        model_name = %route.model_name,
        wire_mode = ?route.wire_mode,
        "resolved active harness model"
    );
    Ok(route)
}

fn route(db: &Database, provider: HarnessProvider, model: HarnessModel) -> Result<ResolvedRoute> {
    // A model may override the provider protocol (plan §2).
    let protocol = model
        .protocol
        .as_deref()
        .unwrap_or(&provider.protocol)
        .to_owned();
    let wire_mode = wire_mode_for_protocol(&protocol)?;
    let capability = registry_capability(db, &provider, &model)?;
    let context_window = i64::try_from(capability.context_window)
        .map_err(|_| CoreError::invalid("resolved model context exceeds i64"))?;
    let output_limit = i64::try_from(capability.max_output_tokens)
        .map_err(|_| CoreError::invalid("resolved model output limit exceeds i64"))?;
    Ok(ResolvedRoute {
        provider_id: provider.id,
        model_name: model.model_name,
        base_url: provider.model_url,
        wire_mode,
        context_window,
        output_limit,
        api_key_ref: provider.api_key_ref,
        capability,
        protocol,
        provider_revision: provider.revision,
    })
}

pub(crate) fn capability_route_key(
    provider: &HarnessProvider,
    model: &HarnessModel,
    protocol: &str,
) -> Result<String> {
    crate::run_capabilities::capability_hash(&(
        &provider.id,
        provider.model_url.trim_end_matches('/'),
        &model.model_name,
        protocol,
    ))
}

pub(crate) fn registry_capability(
    db: &Database,
    provider: &HarnessProvider,
    model: &HarnessModel,
) -> Result<ModelCapability> {
    let capacity = |value: i64| {
        usize::try_from(value)
            .ok()
            .filter(|value| *value > 0)
            .ok_or_else(|| CoreError::invalid("registry model capacities must be positive"))
    };
    let mut model = model.clone();
    let stored = resolve_metadata(db, provider, &mut model, MetadataUpdate::Stored)?;
    let (capability_source, fallback_reason) = capacity_source(
        stored["context_window_source"]
            .as_str()
            .unwrap_or("fallback"),
        stored["output_limit_source"].as_str().unwrap_or("fallback"),
    );
    let defaults = ModelCapability {
        metering: Default::default(),
        model_id: model.model_name.clone(),
        context_window: capacity(model.context_window)?,
        effective_context_window: None,
        max_output_tokens: capacity(model.output_limit)?,
        supports_tools: true,
        supports_thinking: true,
        supports_json_output: true,
        inline_thinking_tags: false,
        tool_protocol: None,
        input_modalities: None,
        effort: None,
        thinking: None,
        capability_source,
        fallback_reason,
    };
    // Existing seeds store the full capability; fetched models may store a
    // partial object. Never infer another provider's features from its model id.
    let mut value = serde_json::to_value(&defaults)?;
    let fields = stored
        .as_object()
        .ok_or_else(|| CoreError::invalid("registry model capabilities must be an object"))?;
    value.as_object_mut().unwrap().extend(fields.clone());
    let key = stored["metadata_route"]
        .as_str()
        .ok_or_else(|| CoreError::invalid("invalid metadata route"))?;
    // Legacy unscoped declarations cannot prove which endpoint supplied them.
    let policy = stored["tool_route_overrides"].get(key).or_else(|| {
        (stored["tool_protocol_route"].as_str() == Some(key))
            .then(|| stored.get("tool_protocol"))
            .flatten()
    });
    value["tool_protocol"] = policy.cloned().unwrap_or(Value::Null);
    // Never reuse a prior effective template after a catalog change. Only the
    // declaration itself is stored. The catalog candidate is resolved on read.
    let mut metering: deepagent_models::tokenizer::TokenMetering = stored
        .get("deepagent_metering")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|_| CoreError::invalid("invalid model metering declaration"))?
        .unwrap_or_default();
    if let Some((vendor, id)) = stored["catalog_model_id"]
        .as_str()
        .and_then(|id| id.split_once('/'))
    {
        metering = metering.with_catalog(vendor, id);
    }
    value["metering"] = serde_json::to_value(metering)?;
    // Registry columns own identity and limits; embedded legacy metadata may be stale.
    value["model_id"] = defaults.model_id.into();
    value["context_window"] = defaults.context_window.into();
    value["max_output_tokens"] = defaults.max_output_tokens.into();
    value["capability_source"] = serde_json::to_value(defaults.capability_source)?;
    value["fallback_reason"] = serde_json::to_value(defaults.fallback_reason)?;
    let thinking = registry_thinking(provider, &model, &stored)?;
    let mut capability: ModelCapability = serde_json::from_value(value)
        .map_err(|_| CoreError::invalid("invalid registry model capability fields"))?;
    let full_context = stored
        .get("use_full_context")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    capability.effective_context_window =
        (!full_context).then(|| working_window(model.context_window, false) as usize);
    capability.supports_thinking = thinking
        .levels()
        .iter()
        .any(|level| *level != deepagent_models::thinking::ThinkingLevel::Off);
    capability.thinking = Some(thinking);
    Ok(capability)
}

/// Shared by settings projections and the immutable runtime route snapshot.
pub(crate) fn registry_thinking(
    provider: &HarnessProvider,
    model: &HarnessModel,
    stored: &serde_json::Value,
) -> Result<deepagent_models::thinking::ThinkingCapabilities> {
    let mut capabilities = stored.clone();
    if !capabilities.is_object() {
        return Err(CoreError::invalid(
            "registry model capabilities must be an object",
        ));
    }
    capabilities["max_output_tokens"] = model.output_limit.min(model.context_window).into();
    deepagent_models::thinking::ThinkingCapabilities::for_route(
        &provider.model_url,
        &model.model_name,
        wire_mode_for_protocol(model.protocol.as_deref().unwrap_or(&provider.protocol))?,
        &capabilities,
    )
}

// Registry capacities are editable ceilings. A request's default is a separate budget.
pub(crate) const DEFAULT_CONTEXT_WINDOW: i64 =
    deepagent_models::capability::FALLBACK_CONTEXT_WINDOW as i64;
const DEFAULT_OUTPUT_LIMIT: i64 = 131_072;
const DEFAULT_MESSAGES_OUTPUT_LIMIT: i64 = 128_000;
pub(crate) fn output_fallback(wire: WireMode) -> i64 {
    match wire {
        WireMode::Messages => DEFAULT_MESSAGES_OUTPUT_LIMIT,
        _ => DEFAULT_OUTPUT_LIMIT,
    }
}

pub(crate) fn working_window(context: i64, full: bool) -> i64 {
    if full {
        context
    } else {
        context.min(272_000)
    }
}

fn capacity_source(context: &str, output: &str) -> (CapabilitySource, Option<String>) {
    let source = match (context, output) {
        ("provider", "provider") => CapabilitySource::ProviderMetadata,
        ("user", "user") => CapabilitySource::UserOverride,
        ("catalog", "catalog") => CapabilitySource::BundledOfficialSnapshot,
        ("fallback", "fallback") => CapabilitySource::ConservativeFallback,
        _ => CapabilitySource::Mixed,
    };
    let reason = matches!(
        source,
        CapabilitySource::ConservativeFallback | CapabilitySource::Mixed
    )
    .then(|| format!("context_window={context}; max_output_tokens={output}"));
    (source, reason)
}

fn resolve_limit(
    fields: &mut Map<String, Value>,
    field: &str,
    current: i64,
    pinned: bool,
    declared: Option<u64>,
    catalog: Option<u64>,
    fallback: i64,
) -> Result<i64> {
    let key = format!("{field}_source");
    let source = fields.get(&key).and_then(Value::as_str);
    let legacy_custom = source.is_none()
        && match field {
            "context_window" => current != DEFAULT_CONTEXT_WINDOW,
            _ => !matches!(
                current,
                DEFAULT_OUTPUT_LIMIT | DEFAULT_MESSAGES_OUTPUT_LIMIT
            ),
        };
    let (value, source) = if pinned || legacy_custom || source == Some("user") {
        (current, "user")
    } else if let Some(value) = declared {
        (
            i64::try_from(value).map_err(|_| CoreError::invalid("invalid discovered capacity"))?,
            "provider",
        )
    } else if source == Some("provider") {
        (current, "provider")
    } else if let Some(value) = catalog {
        (
            i64::try_from(value).map_err(|_| CoreError::invalid("invalid catalog capacity"))?,
            "catalog",
        )
    } else {
        (fallback, "fallback")
    };
    if value <= 0 || (field == "output_limit" && u32::try_from(value).is_err()) {
        return Err(CoreError::invalid("invalid registry model capacity"));
    }
    fields.insert(key, source.into());
    Ok(value)
}

/// A successful listing can omit a previously configured model. Reading saved
/// settings or failing to fetch the listing is not evidence of a withdrawal.
pub(crate) enum MetadataUpdate<'a> {
    Stored,
    Listed(&'a deepagent_models::ModelInfo),
    Missing,
}

/// Use one resolution path for settings refresh and read-only runtime admission.
/// Only the settings service persists the normalized copy.
pub(crate) fn resolve_metadata(
    db: &Database,
    provider: &HarnessProvider,
    model: &mut HarnessModel,
    update: MetadataUpdate<'_>,
) -> Result<Value> {
    let mut fields: Map<String, Value> = serde_json::from_str(&model.capabilities)
        .map_err(|_| CoreError::invalid("invalid registry model capabilities JSON"))?;
    let protocol = model.protocol.as_deref().unwrap_or(&provider.protocol);
    let wire = wire_mode_for_protocol(protocol)?;
    let key = capability_route_key(provider, model, protocol)?;
    let mut overrides = override_fields(&fields);
    // Preserve explicit fields from legacy rows that predate source tracking.
    if !fields.contains_key("reasoning_source") {
        for field in ["thinking_format", "reasoning_default"] {
            if fields.contains_key(field) {
                overrides.insert(field.to_owned());
            }
        }
        if fields.contains_key("thinking_levels") || fields.contains_key("reasoning_efforts") {
            fields.insert("reasoning_source".into(), "user".into());
        }
        if !overrides.is_empty() {
            fields.insert(
                "capability_overrides".into(),
                serde_json::to_value(&overrides)?,
            );
        }
    }
    let changed = fields
        .get("metadata_route")
        .and_then(Value::as_str)
        .is_some_and(|old| old != key);
    // A fresh listing is a snapshot, not a patch. Do not carry a missing field
    // from an older response or an unrelated endpoint into the next request.
    let refreshed = protocol == provider.protocol && !matches!(update, MetadataUpdate::Stored);
    if changed || refreshed {
        for field in [
            "context_window",
            "output_limit",
            "input_modalities",
            "reasoning",
        ] {
            let source = format!("{field}_source");
            if fields.get(&source).and_then(Value::as_str) == Some("provider") {
                fields.insert(source, "fallback".into());
                if field == "input_modalities" && !overrides.contains(field) {
                    fields.remove(field);
                }
            }
        }
        fields.remove("effort");
        fields.remove("deepagent_metering");
        fields.remove("catalog_owner");
        if fields.get("tool_protocol_source").and_then(Value::as_str) == Some("provider") {
            fields.remove("tool_protocol");
            fields.remove("tool_protocol_source");
            fields.remove("tool_protocol_route");
        }
    }
    fields.insert("metadata_route".into(), key.clone().into());
    // A listing refers to the protocol used for discovery. An override
    // pointing at another codec must not inherit that listing's declarations.
    let discovered = match update {
        MetadataUpdate::Listed(info) if refreshed => Some(info),
        _ => None,
    };
    if let Some(info) = discovered {
        if !info.deepagent_metering.is_empty() {
            fields.insert(
                "deepagent_metering".into(),
                serde_json::to_value(info.deepagent_metering)?,
            );
        }
        if let Some(owner) = normalize_vendor_hint(&info.owned_by) {
            fields.insert("catalog_owner".into(), owner.into());
        }
        if let Some(policy) = info.tool_protocol {
            fields.insert("tool_protocol".into(), serde_json::to_value(policy)?);
            fields.insert("tool_protocol_source".into(), "provider".into());
            fields.insert("tool_protocol_route".into(), key.into());
        }
        if let Some(modalities) = &info.input_modalities {
            if !overrides.contains("input_modalities")
                && fields
                    .get("input_modalities_source")
                    .and_then(Value::as_str)
                    != Some("user")
            {
                fields.insert("input_modalities".into(), serde_json::to_value(modalities)?);
                fields.insert("input_modalities_source".into(), "provider".into());
            }
        }
        if let Some(effort) = &info.effort {
            fields.insert("effort".into(), serde_json::to_value(effort)?);
        }
    }

    let catalog = selected_catalog_model(db, model, &fields)?;
    model.context_window = resolve_limit(
        &mut fields,
        "context_window",
        model.context_window,
        overrides.contains("context_window"),
        discovered.and_then(|i| i.context_window),
        catalog.as_ref().and_then(|c| c.context_window),
        DEFAULT_CONTEXT_WINDOW,
    )?;
    model.output_limit = resolve_limit(
        &mut fields,
        "output_limit",
        model.output_limit,
        overrides.contains("output_limit"),
        discovered.and_then(|i| i.max_output_tokens),
        catalog.as_ref().and_then(|c| c.output_limit),
        output_fallback(wire),
    )?;
    if fields.get("catalog_source").and_then(Value::as_str) == Some("auto") {
        fields.remove("catalog_model_id");
        fields.remove("catalog_source");
    }
    if let Some(row) = &catalog {
        if !fields.contains_key("catalog_model_id") {
            fields.insert(
                "catalog_model_id".into(),
                format!("{}/{}", row.vendor_id, row.model_id).into(),
            );
            fields.insert("catalog_source".into(), "auto".into());
        }
    }
    if !fields.contains_key("input_modalities_source") && fields.contains_key("input_modalities") {
        fields.insert("input_modalities_source".into(), "provider".into());
    }
    let modalities_source = fields
        .get("input_modalities_source")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !overrides.contains("input_modalities")
        && (modalities_source.is_empty()
            || modalities_source == "catalog"
            || modalities_source == "fallback")
    {
        if let Some(entry) = catalog
            .as_ref()
            .filter(|entry| !entry.input_modalities.is_empty())
        {
            fields.insert(
                "input_modalities".into(),
                serde_json::to_value(&entry.input_modalities)?,
            );
            fields.insert("input_modalities_source".into(), "catalog".into());
        } else {
            fields.remove("input_modalities");
            fields.insert("input_modalities_source".into(), "fallback".into());
        }
    }

    resolve_reasoning(&mut fields, &overrides, catalog.as_ref(), wire);
    Ok(Value::Object(fields))
}

fn resolve_reasoning(
    fields: &mut Map<String, Value>,
    overrides: &std::collections::BTreeSet<String>,
    catalog: Option<&ModelCatalogModel>,
    wire: WireMode,
) {
    let reasoning_source = fields
        .get("reasoning_source")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !overrides.contains("reasoning_efforts")
        && (reasoning_source.is_empty()
            || reasoning_source == "catalog"
            || reasoning_source == "fallback")
    {
        if fields.get("effort").is_some_and(|effort| !effort.is_null()) {
            // A live provider declaration outranks the shared catalog.
            fields.remove("reasoning_efforts");
            if !overrides.contains("reasoning_default") {
                fields.remove("reasoning_default");
            }
            fields.insert("reasoning_source".into(), "provider".into());
        } else if let Some(catalog) = catalog {
            let messages_wire = wire == WireMode::Messages;
            let mut efforts = catalog_efforts(catalog, messages_wire);
            if catalog.reasoning {
                let anthropic_messages = catalog.vendor_id == "anthropic" && messages_wire;
                if anthropic_messages
                    && !catalog_has_effort_levels(catalog)
                    && anthropic_can_disable_thinking(&catalog.model_id)
                {
                    if let Some(levels) = efforts.as_object_mut() {
                        levels.insert("off".into(), Value::Null);
                    }
                }
                fields.insert("reasoning_efforts".into(), efforts);
                fields.insert("reasoning_source".into(), "catalog".into());
            } else {
                fields.insert("reasoning_efforts".into(), Value::Bool(false));
                fields.insert("reasoning_source".into(), "catalog".into());
            }
        } else {
            fields.insert(
                "reasoning_efforts".into(),
                json!({"low":"low","medium":"medium","high":"high"}),
            );
            fields.insert("reasoning_source".into(), "fallback".into());
        }
    }

    let reasoning_source = fields
        .get("reasoning_source")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !overrides.contains("reasoning_default") {
        if matches!(reasoning_source, "fallback" | "provider" | "user") {
            fields.remove("reasoning_default");
        } else if let Some(catalog) = catalog {
            let adaptive_messages = catalog.vendor_id == "anthropic"
                && wire == WireMode::Messages
                && is_claude_adaptive_model(&catalog.model_id);
            if adaptive_messages {
                fields.remove("reasoning_default");
            } else if catalog.vendor_id == "anthropic"
                && wire == WireMode::Messages
                && !catalog_has_effort_levels(catalog)
            {
                fields.insert("reasoning_default".into(), "off".into());
            } else if catalog.reasoning {
                fields.insert(
                    "reasoning_default".into(),
                    catalog_default_effort(catalog).into(),
                );
            } else {
                fields.remove("reasoning_default");
            }
        }
    }

    if !overrides.contains("thinking_format") {
        fields.remove("thinking_format");
        if let Some(entry) = catalog.filter(|entry| {
            entry.vendor_id == "anthropic" && wire == WireMode::Messages && entry.reasoning
        }) {
            let format = if is_claude_adaptive_model(&entry.model_id) {
                "adaptive"
            } else {
                "budget"
            };
            fields.insert("thinking_format".into(), format.into());
        }
    }
}

pub(crate) fn override_fields(fields: &Map<String, Value>) -> std::collections::BTreeSet<String> {
    fields
        .get("capability_overrides")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn selected_catalog_model(
    db: &Database,
    model: &HarnessModel,
    fields: &Map<String, Value>,
) -> Result<Option<ModelCatalogModel>> {
    // Old rows did not distinguish manual pins from automatic choices. Preserve
    // their saved selection until edited instead of silently remapping a user pin.
    if fields.get("catalog_source").and_then(Value::as_str) != Some("auto") {
        if let Some(id) = fields.get("catalog_model_id").and_then(Value::as_str) {
            let Some((vendor, name)) = id.split_once('/') else {
                return Ok(None);
            };
            return db.find_model_catalog_model(vendor, name);
        }
    }
    let name = &model.model_name;
    let owner = fields.get("catalog_owner").and_then(Value::as_str);
    if let Some(owner) = owner {
        if let Some(entry) = db.find_model_catalog_model(owner, name)? {
            return Ok(Some(entry));
        }
    }
    if let Some((namespace, local)) = name.split_once('/') {
        if let Some(vendor) = normalize_vendor_hint(namespace) {
            if owner.is_some_and(|owner| owner != vendor) {
                return Ok(None);
            }
            if let Some(entry) = db.find_model_catalog_model(&vendor, local)? {
                return Ok(Some(entry));
            }
        }
    }
    // Display names, provider IDs, hostnames and SQL ordering are not evidence.
    if owner.is_some() {
        return Ok(None);
    }
    let candidates = db.find_model_catalog_candidates(name)?;
    if candidates.len() == 1 {
        return Ok(candidates.into_iter().next());
    }
    Ok(None)
}

fn normalize_vendor_hint(value: &str) -> Option<String> {
    let normalized: String = value
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    if normalized.is_empty() {
        return None;
    }
    Some(match normalized.as_str() {
        "googleai" | "google" => "google".into(),
        "moonshot" | "moonshotai" => "moonshotai".into(),
        "zhipu" | "zhipuai" | "glm" => "zhipuai".into(),
        "alibaba" | "qwen" => "alibaba".into(),
        other => other.to_owned(),
    })
}

fn catalog_efforts(catalog: &ModelCatalogModel, messages_wire: bool) -> Value {
    let mut levels = Map::new();
    for option in &catalog.reasoning_options {
        if option.get("type").and_then(Value::as_str) != Some("effort") {
            continue;
        }
        for value in option
            .get("values")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            let (level, wire) = match value.to_ascii_lowercase().as_str() {
                "none" | "off" => ("off", None),
                "minimal" => ("low", Some("minimal")),
                "low" => ("low", Some("low")),
                "medium" => ("medium", Some("medium")),
                "high" => ("high", Some("high")),
                "xhigh" if !messages_wire => ("max", Some("xhigh")),
                "xhigh" | "max" | "ultra" => ("max", Some("max")),
                _ => continue,
            };
            levels.insert(level.into(), wire.map_or(Value::Null, Value::from));
        }
    }
    if levels.is_empty() {
        for level in ["low", "medium", "high"] {
            levels.insert(level.into(), level.into());
        }
    }
    Value::Object(levels)
}

fn catalog_has_effort_levels(catalog: &ModelCatalogModel) -> bool {
    catalog.reasoning_options.iter().any(|option| {
        option.get("type").and_then(Value::as_str) == Some("effort")
            && option
                .get("values")
                .and_then(Value::as_array)
                .is_some_and(|values| {
                    values.iter().any(|value| {
                        value.as_str().is_some_and(|value| {
                            !matches!(value.to_ascii_lowercase().as_str(), "none" | "off")
                        })
                    })
                })
    })
}

fn catalog_default_effort(catalog: &ModelCatalogModel) -> &'static str {
    let values = catalog
        .reasoning_options
        .iter()
        .filter(|option| option.get("type").and_then(Value::as_str) == Some("effort"))
        .flat_map(|option| {
            option
                .get("values")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
        })
        .filter_map(Value::as_str)
        .collect::<Vec<_>>();
    if values
        .iter()
        .any(|value| value.eq_ignore_ascii_case("medium"))
    {
        return "medium";
    }
    values
        .iter()
        .filter_map(|value| match value.to_ascii_lowercase().as_str() {
            "none" | "off" => None,
            "minimal" | "low" => Some("low"),
            "high" => Some("high"),
            "xhigh" => Some("xhigh"),
            "max" | "ultra" => Some("max"),
            _ => None,
        })
        .next()
        .unwrap_or("medium")
}

fn is_claude_adaptive_model(model_id: &str) -> bool {
    let normalized = model_id.to_ascii_lowercase().replace('.', "-");
    let Some(start) = normalized.find("claude-") else {
        return false;
    };
    let name = &normalized[start..];
    ["opus", "sonnet", "haiku"].iter().any(|family| {
        let Some(after_family) = name.split_once(&format!("{family}-")) else {
            return false;
        };
        let digits = after_family
            .1
            .split(|character: char| !character.is_ascii_digit())
            .filter(|part| !part.is_empty())
            .take(2)
            .filter_map(|part| part.parse::<u16>().ok())
            .collect::<Vec<_>>();
        let version =
            digits.first().copied().unwrap_or(0) * 100 + digits.get(1).copied().unwrap_or(0);
        match *family {
            "opus" => version >= 406,
            "sonnet" => version == 406 || version >= 500,
            "haiku" => version >= 500,
            _ => false,
        }
    })
}

fn anthropic_can_disable_thinking(model_id: &str) -> bool {
    let normalized = model_id.to_ascii_lowercase().replace('.', "-");
    let Some(start) = normalized.find("claude-") else {
        return true;
    };
    let name = &normalized[start..];
    let Some((family, rest)) = ["opus", "sonnet", "haiku", "fable", "mythos"]
        .iter()
        .find_map(|family| {
            name.split_once(&format!("{family}-"))
                .map(|(_, rest)| (*family, rest))
        })
    else {
        return true;
    };
    let digits = rest
        .split(|character: char| !character.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .take(2)
        .filter_map(|part| part.parse::<u16>().ok())
        .collect::<Vec<_>>();
    let version = digits.first().copied().unwrap_or(0) * 100 + digits.get(1).copied().unwrap_or(0);
    !matches!(family, "opus" if version >= 505)
        && !matches!(family, "sonnet" if version >= 505)
        && !matches!(family, "fable" | "mythos")
}
