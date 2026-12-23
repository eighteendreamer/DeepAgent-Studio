#![allow(dead_code)]
//! One resource-grant boundary for native applications and isolated browsers.
use super::*;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserProfile {
    IsolatedNew,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserGrant {
    #[serde(flatten)]
    pub application: ComputerGrant,
    pub profile: BrowserProfile,
    pub origins: Vec<String>,
}

impl BrowserGrant {
    pub(super) fn permits(&self, url: &str) -> Result<()> {
        let parsed = reqwest::Url::parse(url).map_err(|_| {
            CoreError::invalid("browser navigation requires an absolute http(s) URL")
        })?;
        if !matches!(parsed.scheme(), "http" | "https")
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || !self
                .origins
                .contains(&parsed.origin().ascii_serialization())
        {
            return Err(CoreError::invalid(
                "browser origin is outside the authorized scope",
            ));
        }
        Ok(())
    }
}

pub(super) fn exact_origins(origins: Vec<String>) -> Result<Vec<String>> {
    if origins.is_empty() || origins.len() > 32 {
        return Err(CoreError::invalid(
            "authorize between 1 and 32 exact browser origins",
        ));
    }
    let mut result = Vec::new();
    for origin in origins {
        let raw = origin.trim();
        let parsed = reqwest::Url::parse(raw)
            .map_err(|_| CoreError::invalid("browser scope requires exact http(s) origins"))?;
        let canonical = parsed.origin().ascii_serialization();
        if !matches!(parsed.scheme(), "http" | "https")
            || parsed.host_str().is_none_or(|host| host.contains('*'))
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.path() != "/"
            || parsed.query().is_some()
            || parsed.fragment().is_some()
            || raw.trim_end_matches('/') != canonical
        {
            return Err(CoreError::invalid("browser scope requires exact canonical origins without credentials, paths or wildcards"));
        }
        if !result.contains(&canonical) {
            result.push(canonical);
        }
    }
    result.sort();
    Ok(result)
}

#[derive(Clone)]
pub(super) enum ResourceGrant {
    Desktop(ComputerGrant),
    Browser(BrowserGrant),
}

impl ResourceGrant {
    pub fn identity(&self) -> &ComputerGrant {
        match self {
            Self::Desktop(grant) => grant,
            Self::Browser(grant) => &grant.application,
        }
    }
    pub fn browser(&self) -> Option<&BrowserGrant> {
        match self {
            Self::Browser(grant) => Some(grant),
            Self::Desktop(_) => None,
        }
    }
    pub fn arguments(&self) -> Result<serde_json::Value> {
        Ok(match self {
            Self::Desktop(grant) => serde_json::to_value(grant)?,
            Self::Browser(grant) => serde_json::to_value(grant)?,
        })
    }
    pub fn current(&self, state: &State) -> bool {
        match self {
            Self::Desktop(grant) => state.grant.as_ref() == Some(grant),
            Self::Browser(grant) => state.browser_grant.as_ref() == Some(grant),
        }
    }
    pub fn persisted(&self, settings: &SettingsService) -> Result<bool> {
        Ok(match self {
            Self::Desktop(grant) => settings.computer_grant()?.as_ref() == Some(grant),
            Self::Browser(grant) => settings.browser_grant()?.as_ref() == Some(grant),
        })
    }
    pub fn save(&self, settings: &SettingsService, enabled: bool) -> Result<()> {
        match self {
            Self::Desktop(grant) => settings.save_computer_grant(enabled.then_some(grant)),
            Self::Browser(grant) => settings.save_browser_grant(enabled.then_some(grant)),
        }
    }
    pub fn publish(self, state: &mut State) {
        match self {
            Self::Desktop(grant) => state.grant = Some(grant),
            Self::Browser(grant) => state.browser_grant = Some(grant),
        }
    }
}
