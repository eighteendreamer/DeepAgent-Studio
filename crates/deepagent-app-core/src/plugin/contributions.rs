//! DAS manifest extension v1. These are declarations, never execution authority.
use std::{collections::BTreeSet, io::Read, path::Path};

use deepagent_core::{CoreError, Result};
use serde::{Deserialize, Serialize};

use super::spec::{
    path::{resolve_existing_within, resolve_plugin_relative},
    schema::DEEPAGENT_EXTENSION_NAMESPACE,
};
use crate::runtime_service::Platform;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginContributions {
    pub version: u32,
    pub contributions: Vec<PluginContribution>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PluginContribution {
    HostTool {
        id: String,
        binding: String,
    },
    Page {
        id: String,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        placement: PagePlacement,
        entry: PageEntry,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        category: Option<String>,
    },
    DownloadResource {
        id: String,
        title: String,
        version: String,
        artifacts: Vec<DownloadArtifact>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PagePlacement {
    Settings,
    RightSidebar,
    MoreMenu,
}

impl PagePlacement {
    pub(crate) fn supports_settings_schema(&self) -> bool {
        matches!(self, Self::Settings | Self::MoreMenu)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PageEntry {
    HostComponent { binding: String },
    SettingsSchema { path: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DownloadArtifact {
    pub platform: Platform,
    pub url: String,
    pub sha256: String,
    pub archive: DownloadArchive,
    pub size_bytes: u64,
    pub probe: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadArchive {
    Zip,
    Raw,
}

fn invalid(reason: impl std::fmt::Display) -> CoreError {
    CoreError::invalid(format!(
        "extensions.{DEEPAGENT_EXTENSION_NAMESPACE}: {reason}"
    ))
}

impl PluginContributions {
    pub(crate) fn parse(root: &Path, value: &serde_json::Value) -> Result<Self> {
        let Some(version) = value.get("version").and_then(serde_json::Value::as_u64) else {
            return Err(invalid("contribution version must be an integer"));
        };
        if version != 1 {
            return Err(invalid(format!(
                "unsupported contribution version {version}"
            )));
        }
        let parsed: Self = serde_json::from_value(value.clone()).map_err(|error| {
            invalid(deepagent_core::redaction::scrub_secret_literals(
                &error.to_string(),
            ))
        })?;
        let mut ids = BTreeSet::new();
        for contribution in &parsed.contributions {
            let (kind, id) = contribution.identity();
            deepagent_tools::validate_tool_name(id).map_err(invalid)?;
            if !ids.insert((kind, id)) {
                return Err(invalid(format!("duplicate {kind} id '{id}'")));
            }
            contribution.validate(root)?;
        }
        Ok(parsed)
    }
}

impl PluginContribution {
    fn identity(&self) -> (&'static str, &str) {
        match self {
            Self::HostTool { id, .. } => ("host_tool", id),
            Self::Page { id, .. } => ("page", id),
            Self::DownloadResource { id, .. } => ("download_resource", id),
        }
    }

    fn validate(&self, root: &Path) -> Result<()> {
        match self {
            Self::HostTool { binding, .. } => validate_binding(binding),
            Self::Page {
                title,
                description,
                icon,
                category,
                placement,
                entry,
                ..
            } => {
                nonempty(title, "page title")?;
                if let Some(description) = description {
                    nonempty(description, "page description")?;
                }
                if let Some(icon) = icon {
                    nonempty(icon, "page icon")?;
                }
                if let Some(category) = category {
                    nonempty(category, "page category")?;
                }
                match entry {
                    PageEntry::HostComponent { binding } => validate_binding(binding),
                    PageEntry::SettingsSchema { path } => {
                        if !placement.supports_settings_schema() {
                            return Err(invalid(
                                "settings_schema needs settings or more_menu placement",
                            ));
                        }
                        read_settings_schema(root, path)?;
                        Ok(())
                    }
                }
            }
            Self::DownloadResource {
                title,
                version,
                artifacts,
                ..
            } => {
                nonempty(title, "resource title")?;
                nonempty(version, "resource version")?;
                if artifacts.is_empty() {
                    return Err(invalid("resource needs at least one artifact"));
                }
                let mut platforms = std::collections::HashSet::new();
                for artifact in artifacts {
                    if !platforms.insert(artifact.platform) {
                        return Err(invalid("duplicate resource platform"));
                    }
                    artifact.validate()?;
                }
                Ok(())
            }
        }
    }
}

pub(crate) fn read_settings_schema(root: &Path, path: &str) -> Result<serde_json::Value> {
    let candidate = resolve_plugin_relative(root, path)
        .map_err(|_| invalid("settings schema must use a contained ./ path"))?;
    let candidate = resolve_existing_within(root, &candidate)
        .map_err(|_| invalid("settings schema must exist inside the plugin package"))?;
    if !candidate.is_file() {
        return Err(invalid("settings schema must be a file"));
    }
    let metadata =
        std::fs::metadata(&candidate).map_err(|_| invalid("settings schema file is unreadable"))?;
    if metadata.len() > 1024 * 1024 {
        return Err(invalid("settings schema exceeds the 1 MiB limit"));
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    std::fs::File::open(&candidate)
        .map_err(|_| invalid("settings schema file is unreadable"))?
        .take(1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| invalid("settings schema file is unreadable"))?;
    if bytes.len() > 1024 * 1024 {
        return Err(invalid("settings schema exceeds the 1 MiB limit"));
    }
    let schema: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|_| invalid("settings schema is not valid JSON"))?;
    validate_settings_schema(&schema)?;
    Ok(schema)
}

pub(crate) fn validate_settings_schema(schema: &serde_json::Value) -> Result<()> {
    if schema.get("type").and_then(serde_json::Value::as_str) != Some("object") {
        return Err(invalid("settings schema type must be object"));
    }
    let Some(properties) = schema
        .get("properties")
        .and_then(serde_json::Value::as_object)
    else {
        return Err(invalid("settings schema properties must be an object"));
    };
    if properties.len() > 64 {
        return Err(invalid("settings schema supports at most 64 properties"));
    }
    if schema
        .get("additionalProperties")
        .and_then(serde_json::Value::as_bool)
        != Some(false)
    {
        return Err(invalid(
            "settings schema must set additionalProperties to false",
        ));
    }
    for (name, field) in properties {
        deepagent_tools::validate_tool_name(name).map_err(invalid)?;
        let Some(kind) = field.get("type").and_then(serde_json::Value::as_str) else {
            return Err(invalid(format!("setting '{name}' needs a field type")));
        };
        if !matches!(kind, "string" | "boolean" | "number" | "integer") {
            return Err(invalid(format!(
                "setting '{name}' has an unsupported field type"
            )));
        }
        for display_field in ["title", "description"] {
            if let Some(value) = field.get(display_field) {
                if !value.is_string() {
                    return Err(invalid(format!(
                        "setting '{name}' {display_field} must be a string"
                    )));
                }
            }
        }
        if let Some(options) = field.get("enum") {
            let Some(options) = options.as_array() else {
                return Err(invalid(format!("setting '{name}' enum must be an array")));
            };
            if options.is_empty() || options.len() > 128 {
                return Err(invalid(format!(
                    "setting '{name}' enum must contain 1 to 128 values"
                )));
            }
            if options
                .iter()
                .any(|value| !settings_value_matches_type(value, kind))
            {
                return Err(invalid(format!(
                    "setting '{name}' enum value has the wrong type"
                )));
            }
        }
        if let Some(default) = field.get("default") {
            if !settings_value_matches_type(default, kind) {
                return Err(invalid(format!(
                    "setting '{name}' default has the wrong type"
                )));
            }
            if field
                .get("enum")
                .and_then(serde_json::Value::as_array)
                .is_some_and(|options| !options.contains(default))
            {
                return Err(invalid(format!(
                    "setting '{name}' default is outside its enum"
                )));
            }
            validate_setting_value_constraints(name, field, default)?;
        }
        for length_field in ["minLength", "maxLength"] {
            if field
                .get(length_field)
                .is_some_and(|value| value.as_u64().map_or(true, |length| length > 65_536))
            {
                return Err(invalid(format!(
                    "setting '{name}' {length_field} must be between 0 and 65536"
                )));
            }
        }
        let minimum_length = field.get("minLength").and_then(serde_json::Value::as_u64);
        let maximum_length = field.get("maxLength").and_then(serde_json::Value::as_u64);
        if minimum_length
            .zip(maximum_length)
            .is_some_and(|(minimum, maximum)| minimum > maximum)
        {
            return Err(invalid(format!(
                "setting '{name}' has an invalid length range"
            )));
        }
        for numeric_field in ["minimum", "maximum"] {
            if field
                .get(numeric_field)
                .is_some_and(|value| value.as_f64().is_none())
            {
                return Err(invalid(format!(
                    "setting '{name}' {numeric_field} must be a number"
                )));
            }
        }
        let minimum = field.get("minimum").and_then(serde_json::Value::as_f64);
        let maximum = field.get("maximum").and_then(serde_json::Value::as_f64);
        if minimum
            .zip(maximum)
            .is_some_and(|(minimum, maximum)| minimum > maximum)
        {
            return Err(invalid(format!(
                "setting '{name}' has an invalid numeric range"
            )));
        }
    }
    if let Some(required) = schema.get("required") {
        let Some(required) = required.as_array() else {
            return Err(invalid("settings schema required must be an array"));
        };
        let mut names = BTreeSet::new();
        for name in required {
            let Some(name) = name.as_str() else {
                return Err(invalid("settings schema required entries must be strings"));
            };
            if !properties.contains_key(name) || !names.insert(name) {
                return Err(invalid(
                    "settings schema required references an unknown or duplicate property",
                ));
            }
        }
    }
    Ok(())
}

pub(crate) fn settings_value_matches_type(value: &serde_json::Value, kind: &str) -> bool {
    match kind {
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "number" => value.as_f64().is_some(),
        "integer" => value.as_i64().is_some() || value.as_u64().is_some(),
        _ => false,
    }
}

fn validate_setting_value_constraints(
    name: &str,
    field: &serde_json::Value,
    value: &serde_json::Value,
) -> Result<()> {
    if let Some(text) = value.as_str() {
        let length = text.chars().count() as u64;
        if field
            .get("minLength")
            .and_then(serde_json::Value::as_u64)
            .is_some_and(|minimum| length < minimum)
            || field
                .get("maxLength")
                .and_then(serde_json::Value::as_u64)
                .is_some_and(|maximum| length > maximum)
        {
            return Err(invalid(format!(
                "setting '{name}' has an invalid string length"
            )));
        }
    }
    if let Some(number) = value.as_f64() {
        if field
            .get("minimum")
            .and_then(serde_json::Value::as_f64)
            .is_some_and(|minimum| number < minimum)
            || field
                .get("maximum")
                .and_then(serde_json::Value::as_f64)
                .is_some_and(|maximum| number > maximum)
        {
            return Err(invalid(format!(
                "setting '{name}' is outside its numeric range"
            )));
        }
    }
    Ok(())
}

pub(crate) fn default_settings_values(schema: &serde_json::Value) -> Result<serde_json::Value> {
    validate_settings_schema(schema)?;
    let properties = schema
        .get("properties")
        .and_then(serde_json::Value::as_object)
        .expect("validated settings schema has properties");
    let mut values = serde_json::Map::new();
    for (name, field) in properties {
        let kind = field
            .get("type")
            .and_then(serde_json::Value::as_str)
            .expect("validated settings property has type");
        let value = field
            .get("default")
            .cloned()
            .or_else(|| {
                field
                    .get("enum")
                    .and_then(serde_json::Value::as_array)
                    .and_then(|options| options.first().cloned())
            })
            .unwrap_or_else(|| match kind {
                "string" => serde_json::Value::String(String::new()),
                "boolean" => serde_json::Value::Bool(false),
                "number" => serde_json::json!(0),
                "integer" => serde_json::json!(0),
                _ => serde_json::Value::Null,
            });
        values.insert(name.clone(), value);
    }
    Ok(serde_json::Value::Object(values))
}

pub(crate) fn validate_settings_values(
    schema: &serde_json::Value,
    values: &serde_json::Value,
) -> Result<()> {
    validate_settings_schema(schema)?;
    let Some(values) = values.as_object() else {
        return Err(invalid("plugin settings values must be an object"));
    };
    if serde_json::to_vec(values).map_err(CoreError::from)?.len() > 64 * 1024 {
        return Err(invalid("plugin settings values exceed the 64 KiB limit"));
    }
    let properties = schema
        .get("properties")
        .and_then(serde_json::Value::as_object)
        .expect("validated settings schema has properties");
    if values.keys().any(|key| !properties.contains_key(key)) {
        return Err(invalid("plugin settings contain an unknown property"));
    }
    if let Some(required) = schema.get("required").and_then(serde_json::Value::as_array) {
        if required
            .iter()
            .filter_map(serde_json::Value::as_str)
            .any(|key| !values.contains_key(key))
        {
            return Err(invalid("plugin settings omit a required property"));
        }
    }
    for (name, value) in values {
        let field = properties
            .get(name)
            .expect("unknown settings properties were rejected");
        let kind = field
            .get("type")
            .and_then(serde_json::Value::as_str)
            .expect("validated settings property has type");
        if !settings_value_matches_type(value, kind) {
            return Err(invalid(format!(
                "plugin setting '{name}' has the wrong value type"
            )));
        }
        if field
            .get("enum")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|options| !options.contains(value))
        {
            return Err(invalid(format!(
                "plugin setting '{name}' is outside its allowed values"
            )));
        }
        validate_setting_value_constraints(name, field, value)?;
    }
    Ok(())
}

fn nonempty(value: &str, field: &str) -> Result<()> {
    if value.trim().is_empty() || value.chars().any(char::is_control) {
        return Err(invalid(format!("{field} must contain displayable text")));
    }
    Ok(())
}

fn validate_binding(binding: &str) -> Result<()> {
    if binding.len() > 128
        || binding
            .split('.')
            .any(|part| deepagent_tools::validate_tool_name(part).is_err())
    {
        return Err(invalid("host binding must be a dotted identifier"));
    }
    Ok(())
}

impl DownloadArtifact {
    fn validate(&self) -> Result<()> {
        let url = reqwest::Url::parse(&self.url).map_err(|_| invalid("invalid resource URL"))?;
        if url.scheme() != "https"
            || url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || url.query().is_some()
        {
            return Err(invalid(
                "resource URL must use HTTPS without credentials, query or fragment",
            ));
        }
        if self.sha256.len() != 64
            || !self.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            || self.size_bytes == 0
        {
            return Err(invalid(
                "resource needs a SHA-256 checksum and positive size",
            ));
        }
        let probe = super::spec::path::normalize_safe_relative(&self.probe)
            .map_err(|_| invalid("resource probe must be a safe relative path"))?;
        if probe == Path::new(".") {
            return Err(invalid("resource probe must name a file"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod settings_schema_tests {
    use super::*;

    #[test]
    fn settings_schema_defaults_and_values_obey_the_declared_contract() {
        let schema = serde_json::json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "name": {"type":"string", "minLength":1, "maxLength":8, "default":"demo"},
                "enabled": {"type":"boolean", "default":false},
                "level": {"type":"integer", "minimum":1, "maximum":3, "default":2},
                "style": {"type":"string", "enum":["brief","full"]}
            },
            "required": ["name", "enabled", "level", "style"]
        });

        let defaults = default_settings_values(&schema).unwrap();
        assert_eq!(defaults["style"], "brief");
        validate_settings_values(&schema, &defaults).unwrap();
        assert!(validate_settings_values(
            &schema,
            &serde_json::json!({"name":"too-long-label", "enabled":true, "level":2, "style":"full"})
        )
        .is_err());
        assert!(validate_settings_values(
            &schema,
            &serde_json::json!({"name":"demo", "enabled":true, "level":4, "style":"full"})
        )
        .is_err());
        assert!(validate_settings_values(
            &schema,
            &serde_json::json!({"name":"demo", "enabled":true, "level":2, "style":"unknown"})
        )
        .is_err());
    }

    #[test]
    fn settings_schema_rejects_unsupported_or_unbounded_fields() {
        for schema in [
            serde_json::json!({"type":"object", "properties":{}, "additionalProperties":true}),
            serde_json::json!({"type":"object", "properties":{"value":{"type":"array"}}, "additionalProperties":false}),
            serde_json::json!({"type":"object", "properties":{"value":{"type":"string", "maxLength":70000}}, "additionalProperties":false}),
        ] {
            assert!(validate_settings_schema(&schema).is_err());
        }
    }
}
