//! ModelResolver (plan §8): the single place that turns one explicitly selected,
//! activated harness model into a credential-free route.
//!
//! The resolver never falls back to another model. A disabled provider, an
//! inactive model, or a protocol without a runtime codec is an error. The API key
//! is not read here; the admitted worker binds it through SettingsService.

use deepagent_core::error::{CoreError, Result};
use deepagent_models::{CapabilitySource, ModelCapability, WireMode};
use deepagent_persistence::Database;
use deepagent_persistence::harness_registry::{HarnessModel, HarnessProvider};
use deepagent_persistence::model_catalog::ModelCatalogModel;
use serde_json::{Map, Value, json};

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

pub(crate) fn tool_route_key(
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
    let stored: serde_json::Value = serde_json::from_str(&model.capabilities)
        .map_err(|_| CoreError::invalid("invalid registry model capabilities JSON"))?;
    let resolved = resolve_catalog_fields(db, provider, model, &stored)?;
    let context_window =
        resolved_catalog_capacity(db, provider, model, &resolved, "context_window")?
            .unwrap_or(model.context_window);
    let output_limit = resolved_catalog_capacity(db, provider, model, &resolved, "output_limit")?
        .unwrap_or(model.output_limit);
    let defaults = ModelCapability {
        model_id: model.model_name.clone(),
        context_window: capacity(context_window)?,
        effective_context_window: None,
        max_output_tokens: capacity(output_limit)?,
        supports_tools: true,
        supports_thinking: true,
        supports_json_output: true,
        inline_thinking_tags: false,
        tool_protocol: None,
        input_modalities: None,
        effort: None,
        thinking: None,
        capability_source: CapabilitySource::UserOverride,
        fallback_reason: None,
    };
    // Existing seeds store the full capability; fetched models may store a
    // partial object. Never infer another provider's features from its model id.
    let mut value = serde_json::to_value(&defaults)?;
    let stored = resolved;
    let fields = stored
        .as_object()
        .ok_or_else(|| CoreError::invalid("registry model capabilities must be an object"))?;
    value.as_object_mut().unwrap().extend(fields.clone());
    let protocol = model.protocol.as_deref().unwrap_or(&provider.protocol);
    let key = tool_route_key(provider, model, protocol)?;
    // Legacy unscoped declarations cannot prove which endpoint supplied them.
    let policy = stored["tool_route_overrides"].get(&key).or_else(|| {
        (stored["tool_protocol_route"].as_str() == Some(key.as_str()))
            .then(|| stored.get("tool_protocol"))
            .flatten()
    });
    value["tool_protocol"] = policy.cloned().unwrap_or(Value::Null);
    // Registry columns own identity and limits; embedded legacy metadata may be stale.
    value["model_id"] = defaults.model_id.into();
    value["context_window"] = defaults.context_window.into();
    value["max_output_tokens"] = defaults.max_output_tokens.into();
    let thinking = registry_thinking(db, provider, model, &stored)?;
    let mut capability: ModelCapability = serde_json::from_value(value)
        .map_err(|_| CoreError::invalid("invalid registry model capability fields"))?;
    let full_context = stored
        .get("use_full_context")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    if !full_context {
        capability.effective_context_window = Some(capability.context_window.min(272_000));
    }
    capability.supports_thinking = thinking
        .levels()
        .iter()
        .any(|level| *level != deepagent_models::thinking::ThinkingLevel::Off);
    capability.thinking = Some(thinking);
    Ok(capability)
}

/// Shared by settings projections and the immutable runtime route snapshot.
pub(crate) fn registry_thinking(
    db: &Database,
    provider: &HarnessProvider,
    model: &HarnessModel,
    stored: &serde_json::Value,
) -> Result<deepagent_models::thinking::ThinkingCapabilities> {
    let mut capabilities = resolve_catalog_fields(db, provider, model, stored)?;
    if !capabilities.is_object() {
        return Err(CoreError::invalid(
            "registry model capabilities must be an object",
        ));
    }
    capabilities["max_output_tokens"] = model.output_limit.into();
    deepagent_models::thinking::ThinkingCapabilities::for_route(
        &provider.model_url,
        &model.model_name,
        wire_mode_for_protocol(model.protocol.as_deref().unwrap_or(&provider.protocol))?,
        &capabilities,
    )
}

/// Resolve provider, catalog, and fallback metadata without changing the stored
/// row. Explicit user overrides remain in `capability_overrides`.
pub(crate) fn resolve_catalog_fields(
    db: &Database,
    provider: &HarnessProvider,
    model: &HarnessModel,
    stored: &Value,
) -> Result<Value> {
    let mut fields = stored
        .as_object()
        .cloned()
        .ok_or_else(|| CoreError::invalid("registry model capabilities must be an object"))?;
    let overrides = override_fields(&fields);
    if !fields.contains_key("reasoning_source") && fields.contains_key("thinking_levels") {
        fields.insert("reasoning_source".into(), "user".into());
    }
    if !fields.contains_key("reasoning_source")
        && fields.contains_key("reasoning_efforts")
        && !fields.contains_key("effort")
    {
        fields.insert("reasoning_source".into(), "user".into());
    }
    if !fields.contains_key("input_modalities_source") && fields.contains_key("input_modalities") {
        fields.insert("input_modalities_source".into(), "provider".into());
    }
    let catalog = selected_catalog_model(db, provider, model, &fields)?;

    if let Some(catalog) = &catalog {
        fields.insert(
            "catalog_model_id".into(),
            format!("{}/{}", catalog.vendor_id, catalog.model_id).into(),
        );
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
        let modalities = catalog
            .as_ref()
            .map(|entry| entry.input_modalities.clone())
            .filter(|modalities| !modalities.is_empty())
            .unwrap_or_else(|| vec!["text".into(), "image".into()]);
        let source = if catalog
            .as_ref()
            .is_some_and(|entry| !entry.input_modalities.is_empty())
        {
            "catalog"
        } else {
            "fallback"
        };
        fields.insert("input_modalities".into(), serde_json::to_value(modalities)?);
        fields.insert("input_modalities_source".into(), source.into());
    }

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
            fields.remove("reasoning_default");
            fields.insert("reasoning_source".into(), "provider".into());
        } else if let Some(catalog) = &catalog {
            let messages_wire =
                wire_mode_for_protocol(model.protocol.as_deref().unwrap_or(&provider.protocol))?
                    == WireMode::Messages;
            let mut efforts = catalog_efforts(catalog, messages_wire);
            if catalog.reasoning {
                let anthropic_messages = catalog.vendor_id == "anthropic"
                    && wire_mode_for_protocol(
                        model.protocol.as_deref().unwrap_or(&provider.protocol),
                    )? == WireMode::Messages;
                if anthropic_messages
                    && !catalog_has_effort_levels(catalog)
                    && anthropic_can_disable_thinking(&model.model_name)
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
        if reasoning_source == "user" {
            if let Some(levels) = fields.get("reasoning_efforts").and_then(Value::as_object) {
                let level = if levels.contains_key("medium") {
                    Some("medium")
                } else {
                    ["low", "high", "max"]
                        .into_iter()
                        .find(|level| levels.get(*level).is_some_and(|wire| !wire.is_null()))
                };
                if let Some(level) = level {
                    fields.insert("reasoning_default".into(), level.into());
                }
            }
        } else if reasoning_source == "fallback" {
            fields.insert("reasoning_default".into(), "medium".into());
        } else if let Some(catalog) = &catalog {
            let adaptive_messages = catalog.vendor_id == "anthropic"
                && wire_mode_for_protocol(model.protocol.as_deref().unwrap_or(&provider.protocol))?
                    == WireMode::Messages
                && is_claude_adaptive_model(&model.model_name);
            if adaptive_messages {
                fields.remove("reasoning_default");
            } else if catalog.vendor_id == "anthropic"
                && wire_mode_for_protocol(model.protocol.as_deref().unwrap_or(&provider.protocol))?
                    == WireMode::Messages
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
        if let Some(catalog) = &catalog {
            if catalog.vendor_id == "anthropic"
                && wire_mode_for_protocol(model.protocol.as_deref().unwrap_or(&provider.protocol))?
                    == WireMode::Messages
                && catalog.reasoning
            {
                fields.insert(
                    "thinking_format".into(),
                    if is_claude_adaptive_model(&model.model_name) {
                        "adaptive"
                    } else {
                        "budget"
                    }
                    .into(),
                );
            } else if fields.get("reasoning_source").and_then(Value::as_str) == Some("fallback") {
                fields.insert("thinking_format".into(), "effort_only".into());
            }
        } else if fields.get("reasoning_source").and_then(Value::as_str) == Some("fallback") {
            fields.insert("thinking_format".into(), "effort_only".into());
        }
    }

    Ok(Value::Object(fields))
}

fn override_fields(fields: &Map<String, Value>) -> std::collections::HashSet<String> {
    fields
        .get("capability_overrides")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

pub(crate) fn selected_catalog_model(
    db: &Database,
    provider: &HarnessProvider,
    model: &HarnessModel,
    fields: &Map<String, Value>,
) -> Result<Option<ModelCatalogModel>> {
    if let Some(id) = fields.get("catalog_model_id").and_then(Value::as_str) {
        if let Some((vendor, model_id)) = id.split_once('/') {
            if let Some(found) = db.find_model_catalog_model(vendor, model_id)? {
                return Ok(Some(found));
            }
        }
    }

    let vendor_hint =
        normalize_vendor_hint(&provider.channel).or_else(|| normalize_vendor_hint(&provider.id));
    let mut candidate = model.model_name.as_str();
    loop {
        let candidates = db.find_model_catalog_candidates(candidate)?;
        if !candidates.is_empty() {
            if let Some(vendor) = vendor_hint.as_deref() {
                if let Some(found) = candidates.iter().find(|entry| entry.vendor_id == vendor) {
                    return Ok(Some(found.clone()));
                }
            }
            return Ok(candidates.into_iter().next());
        }
        let Some((_, rest)) = candidate.split_once('/') else {
            return Ok(None);
        };
        candidate = rest;
    }
}

pub(crate) fn catalog_context_window(catalog: &ModelCatalogModel) -> Option<i64> {
    catalog
        .context_window
        .and_then(|value| i64::try_from(value).ok())
}

pub(crate) fn catalog_output_limit(catalog: &ModelCatalogModel) -> Option<i64> {
    catalog
        .output_limit
        .and_then(|value| i64::try_from(value).ok())
}

fn resolved_catalog_capacity(
    db: &Database,
    provider: &HarnessProvider,
    model: &HarnessModel,
    resolved: &Value,
    field: &str,
) -> Result<Option<i64>> {
    let source_key = format!("{field}_source");
    let source = resolved.get(&source_key).and_then(Value::as_str);
    if matches!(source, Some("provider" | "user")) {
        return Ok(None);
    }
    let overrides = override_fields(
        resolved
            .as_object()
            .ok_or_else(|| CoreError::invalid("registry model capabilities must be an object"))?,
    );
    if overrides.contains(field) {
        return Ok(None);
    }
    let Some(catalog) = selected_catalog_model(
        db,
        provider,
        model,
        resolved.as_object().expect("object checked above"),
    )?
    else {
        return Ok(None);
    };
    Ok(match field {
        "context_window" => catalog_context_window(&catalog),
        "output_limit" => catalog_output_limit(&catalog),
        _ => None,
    })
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
