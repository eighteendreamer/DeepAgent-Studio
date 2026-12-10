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
                        if *placement != PagePlacement::Settings {
                            return Err(invalid("settings_schema needs settings placement"));
                        }
                        let candidate = resolve_plugin_relative(root, path)
                            .map_err(|_| invalid("settings schema must use a contained ./ path"))?;
                        let candidate =
                            resolve_existing_within(root, &candidate).map_err(|_| {
                                invalid("settings schema must exist inside the plugin package")
                            })?;
                        if !candidate.is_file() {
                            return Err(invalid("settings schema must be a file"));
                        }
                        let metadata = std::fs::metadata(&candidate)
                            .map_err(|_| invalid("settings schema file is unreadable"))?;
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
                        let schema: serde_json::Value = serde_json::from_slice(&bytes)
                            .map_err(|_| invalid("settings schema is not valid JSON"))?;
                        if !schema.is_object() {
                            return Err(invalid("settings schema root must be a JSON object"));
                        }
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
