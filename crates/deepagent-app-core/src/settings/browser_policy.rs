use super::{AppSettings, BrowserSettings, CoreError, Result, SettingsService};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserAccessRule {
    #[default]
    Ask,
    Allow,
    Block,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkTarget {
    #[default]
    Builtin,
    System,
}

fn enabled_by_default() -> bool {
    true
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BrowserPolicy {
    #[serde(default)]
    pub webmcp_enabled: bool,
    #[serde(default)]
    pub webmcp_sites: BTreeMap<String, BrowserAccessRule>,
    #[serde(default)]
    pub downloads: BTreeMap<String, BrowserAccessRule>,
    #[serde(default)]
    pub cameras: BTreeMap<String, BrowserAccessRule>,
    #[serde(default)]
    pub microphones: BTreeMap<String, BrowserAccessRule>,
    #[serde(default)]
    pub default_download: BrowserAccessRule,
    #[serde(default)]
    pub download_dir: Option<std::path::PathBuf>,
    #[serde(default = "enabled_by_default")]
    pub ask_destination: bool,
    #[serde(default)]
    pub selection_only: bool,
    #[serde(default)]
    pub web_links: LinkTarget,
    #[serde(default)]
    pub local_links: LinkTarget,
    #[serde(default = "enabled_by_default")]
    pub show_full_url: bool,
    pub revision: u64,
    pub ai_enabled: bool,
    #[serde(default)]
    pub history_access: BrowserAccessRule,
    pub default_access: BrowserAccessRule,
    pub origins: BTreeMap<String, BrowserAccessRule>,
    // Older hosts cannot enforce origin rules. Keep their master switch off.
    pub manual_enabled: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct BrowserPreferences {
    #[serde(flatten)]
    pub browser: BrowserSettings,
    pub policy: BrowserPolicy,
}

impl From<&AppSettings> for BrowserPreferences {
    fn from(s: &AppSettings) -> Self {
        let mut browser = s.browser.clone();
        let policy = s
            .browser_policy_v1
            .clone()
            .unwrap_or_else(|| BrowserPolicy {
                revision: 0,
                webmcp_enabled: false,
                webmcp_sites: BTreeMap::new(),
                downloads: BTreeMap::new(),
                cameras: BTreeMap::new(),
                microphones: BTreeMap::new(),
                default_download: BrowserAccessRule::Ask,
                download_dir: None,
                ask_destination: true,
                selection_only: false,
                web_links: LinkTarget::Builtin,
                local_links: LinkTarget::Builtin,
                show_full_url: true,
                ai_enabled: browser.enabled,
                history_access: BrowserAccessRule::Ask,
                // No extra site prompt on migration. Existing approval rules still apply.
                default_access: BrowserAccessRule::Allow,
                origins: BTreeMap::new(),
                manual_enabled: browser.enabled,
            });
        browser.enabled = policy.manual_enabled;
        Self { browser, policy }
    }
}

impl BrowserPreferences {
    pub(super) fn store(mut self, settings: &mut AppSettings) -> Result<()> {
        if self.policy.revision
            != settings
                .browser_policy_v1
                .as_ref()
                .map_or(0, |p| p.revision)
        {
            return Err(CoreError::invalid("browser_settings_conflict"));
        }
        BrowserSettings::normalize_domains(&mut self.browser.allowed_domains)?;
        BrowserSettings::normalize_domains(&mut self.browser.blocked_domains)?;
        self.policy.revision = self
            .policy
            .revision
            .checked_add(1)
            .ok_or_else(|| CoreError::invalid("browser_settings_conflict"))?;
        self.policy.manual_enabled = self.browser.enabled;
        for rules in [
            &mut self.policy.origins,
            &mut self.policy.webmcp_sites,
            &mut self.policy.downloads,
            &mut self.policy.cameras,
            &mut self.policy.microphones,
        ] {
            for (origin, rule) in std::mem::take(rules) {
                let key = normalize_origin(&origin)?;
                if rules.insert(key, rule).is_some() {
                    return Err(CoreError::invalid("browser_duplicate_origin"));
                }
            }
        }
        if self
            .policy
            .download_dir
            .as_ref()
            .is_some_and(|dir| !dir.is_absolute())
        {
            return Err(CoreError::invalid("browser_invalid_directory"));
        }
        if !self.policy.ai_enabled
            || self.policy.default_access != BrowserAccessRule::Allow
            || self
                .policy
                .origins
                .values()
                .any(|r| *r != BrowserAccessRule::Allow)
        {
            self.browser.enabled = false;
        }
        settings.browser = self.browser;
        settings.browser_policy_v1 = Some(self.policy);
        Ok(())
    }
}

fn normalize_origin(raw: &str) -> Result<String> {
    let invalid = || CoreError::invalid("browser_invalid_origin");
    let raw = raw.trim();
    let (_, authority) = raw.split_once("://").ok_or_else(invalid)?;
    let authority = authority.strip_suffix('/').unwrap_or(authority);
    if authority.is_empty()
        || authority.contains(['/', '\\', '@', '*', '?', '#', '%'])
        || authority.chars().any(char::is_whitespace)
        || authority.ends_with(':')
    {
        return Err(invalid());
    }
    let url = reqwest::Url::parse(raw).map_err(|_| invalid())?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none_or(|host| {
            host.ends_with('.')
                || host.starts_with('.')
                || host.contains("..")
                || matches!(
                    host,
                    "tauri.localhost" | "asset.localhost" | "ipc.localhost"
                )
        })
    {
        return Err(invalid());
    }
    Ok(url.origin().ascii_serialization())
}

impl BrowserPolicy {
    /// Only managed layers may set the deployment-wide ceiling.
    pub fn webmcp_permitted() -> bool {
        let Some(dir) = deepagent_context::default_managed_dir() else {
            return true;
        };
        let overlay = deepagent_context::ConfigLoader::new(&dir)
            .with_user_home(None)
            .with_managed_dir(Some(dir))
            .load();
        overlay.errors.is_empty()
            && overlay
                .layers
                .iter()
                .filter(|layer| layer.scope() == deepagent_context::ConfigScope::Managed)
                .filter_map(|layer| layer.value.pointer("/browser_use/allow_webmcp"))
                .all(|value| value.as_bool() == Some(true))
    }

    pub fn webmcp_access(&self, origin: &str) -> BrowserAccessRule {
        use BrowserAccessRule::*;
        let browse = self.access(origin);
        let tools = self
            .webmcp_sites
            .get(origin)
            .copied()
            .unwrap_or(if self.webmcp_enabled { Ask } else { Block });
        match (browse, tools) {
            (Block, _) | (_, Block) => Block,
            (Ask, _) | (_, Ask) => Ask,
            (Allow, Allow) => Allow,
        }
    }

    pub fn access(&self, origin: &str) -> BrowserAccessRule {
        // Reject ambiguous host spellings instead of falling back to a looser default.
        if !normalize_origin(origin).is_ok_and(|key| key == origin) {
            return BrowserAccessRule::Block;
        }
        self.origins
            .get(origin)
            .copied()
            .unwrap_or(self.default_access)
    }
}

impl SettingsService {
    pub fn browser_preferences(&self) -> Result<BrowserPreferences> {
        Ok(BrowserPreferences::from(
            &self.load_current_settings()?.unwrap_or_default(),
        ))
    }

    pub fn set_browser_preferences(&self, value: BrowserPreferences) -> Result<BrowserPreferences> {
        let saved = self.update_settings(|settings| value.clone().store(settings))?;
        Ok(BrowserPreferences::from(&saved))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use BrowserAccessRule::*;

    #[test]
    fn browser_policy_keeps_legacy_link_behavior_and_roundtrips_preferences() {
        let mut s = AppSettings {
            browser_policy_v1: Some(
                serde_json::from_value(serde_json::json!({
                    "revision":3, "manual_enabled":true, "ai_enabled":false,
                    "origins":{}, "default_access":"block"
                }))
                .unwrap(),
            ),
            ..AppSettings::default()
        };
        let mut p = BrowserPreferences::from(&s);
        assert_eq!(p.policy.web_links, LinkTarget::Builtin);
        assert_eq!(p.policy.local_links, LinkTarget::Builtin);
        assert!(p.policy.show_full_url);
        assert!(p.policy.ask_destination && !p.policy.selection_only);
        assert!(!p.policy.webmcp_enabled && p.policy.webmcp_sites.is_empty());
        assert_eq!(p.policy.default_download, Ask);
        assert_eq!(p.policy.download_dir, None);
        assert!(p.policy.downloads.is_empty());
        assert!(p.policy.cameras.is_empty() && p.policy.microphones.is_empty());
        p.policy.local_links = LinkTarget::System;
        p.policy.show_full_url = false;
        p.store(&mut s).unwrap();
        let saved: AppSettings = serde_json::from_value(serde_json::to_value(s).unwrap()).unwrap();
        let policy = BrowserPreferences::from(&saved).policy;
        assert_eq!(policy.local_links, LinkTarget::System);
        assert_eq!(policy.web_links, LinkTarget::Builtin);
        assert!(!policy.show_full_url && !policy.ai_enabled);
        assert_eq!(policy.default_access, Block);
    }

    #[test]
    fn webmcp_never_relaxes_browsing_rules() {
        let mut s = AppSettings::default();
        let mut p = BrowserPreferences::from(&s);
        let site = "https://example.org";
        assert_eq!(p.policy.webmcp_access(site), Block);
        p.policy.webmcp_enabled = true;
        assert_eq!(p.policy.webmcp_access(site), Ask);
        p.policy
            .webmcp_sites
            .insert("https://EXAMPLE.org:443".into(), Allow);
        p.store(&mut s).unwrap();
        let mut policy = BrowserPreferences::from(&s).policy;
        assert_eq!(policy.webmcp_access(site), Allow);
        policy.origins.insert(site.into(), Ask);
        assert_eq!(policy.webmcp_access(site), Ask);
        policy.origins.insert(site.into(), Block);
        assert_eq!(policy.webmcp_access(site), Block);
        policy.origins.clear();
        policy.webmcp_sites.insert(site.into(), Block);
        assert_eq!(policy.webmcp_access(site), Block);
    }

    #[test]
    fn browser_policy_keeps_device_and_download_rules_independent() {
        let mut settings = AppSettings::default();
        let mut p = BrowserPreferences::from(&settings);
        let origin = "https://example.org";
        p.policy
            .downloads
            .insert("https://Example.org:443/".into(), Block);
        p.policy.cameras.insert(origin.into(), Ask);
        p.policy.microphones.insert(origin.into(), Allow);
        p.policy.download_dir = Some("relative/path".into());
        assert!(p.clone().store(&mut settings).is_err());
        p.policy.download_dir = Some(std::env::temp_dir());
        p.policy.selection_only = true;
        p.store(&mut settings).unwrap();
        let saved = BrowserPreferences::from(&settings).policy;
        assert_eq!(saved.downloads[origin], Block);
        assert_eq!(saved.cameras[origin], Ask);
        assert_eq!(saved.microphones[origin], Allow);
        assert!(saved.origins.is_empty() && saved.selection_only);
        assert_eq!(saved.download_dir, Some(std::env::temp_dir()));
    }

    #[test]
    fn browser_policy_migrates_without_granting_and_rejects_stale_writes() {
        let mut s: AppSettings = serde_json::from_value(serde_json::json!({
            "browser":{"enabled":false,"screenshots_enabled":false,"require_approval":true,
                "allowed_domains":["example.org"],"blocked_domains":["private.example.org"]}
        }))
        .unwrap();
        let mut p = BrowserPreferences::from(&s);
        assert!(!p.browser.enabled && !p.policy.ai_enabled && p.policy.origins.is_empty());
        let old = p.clone();
        assert_eq!(p.policy.history_access, Ask);
        assert_eq!(p, BrowserPreferences::from(&s));
        p.policy.history_access = Block;
        p.browser.enabled = true;
        p.store(&mut s).unwrap();
        assert!(old.store(&mut s).is_err());
        assert!(!s.browser.enabled);
        let saved = BrowserPreferences::from(&s);
        assert_eq!(saved.policy.history_access, Block);
        assert!(saved.browser.enabled && !saved.policy.ai_enabled);
        assert!(saved.browser.require_approval && !saved.browser.screenshots_enabled);
        assert_eq!(saved.browser.allowed_domains, ["example.org"]);
        assert_eq!(saved.browser.blocked_domains, ["private.example.org"]);
    }

    #[test]
    fn browser_policy_exact_origins_and_removal() {
        let mut s = AppSettings::default();
        let mut p = BrowserPreferences::from(&s);
        assert_eq!(p.policy.access("https://example.org."), Block);
        p.policy.default_access = Block;
        p.policy
            .origins
            .insert("https://Example.org:443/".into(), Ask);
        p.store(&mut s).unwrap();
        let mut p = BrowserPreferences::from(&s);
        assert_eq!(p.policy.access("https://example.org"), Ask);
        for site in [
            "https://example.org:444",
            "http://example.org",
            "https://www.example.org",
        ] {
            assert_eq!(p.policy.access(site), Block);
        }
        p.policy.origins.insert("https://EXAMPLE.org".into(), Allow);
        assert!(p.clone().store(&mut s).is_err());
        p.policy.origins.clear();
        p.store(&mut s).unwrap();
        assert_eq!(
            BrowserPreferences::from(&s)
                .policy
                .access("https://example.org"),
            Block
        );
        for site in [
            "https://*.org",
            "https://x/?q",
            "file:///",
            "https://a@b",
            "https://example.org/a/..",
            "https://tauri.localhost",
            "https://x#f",
        ] {
            assert!(normalize_origin(site).is_err(), "{site}");
        }
    }
}
