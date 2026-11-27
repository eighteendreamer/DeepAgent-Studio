use crate::backend::{Result, Services};
use deepagent_app_core::{
    SandboxMode, ToolSearchMode, WebSearchEngineId as Engine, WebSearchSettings,
    WebSearchSettingsView,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UiPreferences {
    pub approval: String,
    pub dependencies: bool,
}
impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            approval: "onDemand".into(),
            dependencies: true,
        }
    }
}
pub struct Snapshot {
    pub sandbox: SandboxMode,
    pub tool_mode: ToolSearchMode,
    pub threshold: usize,
    pub search: WebSearchSettingsView,
    pub has_key: bool,
    pub catalog: bool,
    pub budget: usize,
    pub review: bool,
    pub review_model: Option<String>,
    pub models: Vec<String>,
    pub ui: UiPreferences,
}
pub fn load(s: &Services) -> Result<Snapshot> {
    let st = &s.settings;
    Ok(Snapshot {
        sandbox: st.sandbox_mode().map_err(|e| e.to_string())?,
        tool_mode: st.tool_search_mode().map_err(|e| e.to_string())?,
        threshold: st.tool_search_auto_threshold().map_err(|e| e.to_string())?,
        search: st.web_search_settings_view().map_err(|e| e.to_string())?,
        has_key: st
            .anysearch_api_key()
            .map_err(|e| e.to_string())?
            .is_some_and(|v| !v.trim().is_empty()),
        catalog: st.skill_catalog_enabled().map_err(|e| e.to_string())?,
        budget: st.skill_catalog_char_budget().map_err(|e| e.to_string())?,
        review: st
            .skill_install_ai_review_enabled()
            .map_err(|e| e.to_string())?,
        review_model: st
            .skill_install_ai_review_model()
            .map_err(|e| e.to_string())?,
        models: s
            .models
            .active_models()
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|m| format!("{}/{}", m.provider_id, m.model_name))
            .collect(),
        ui: s.ui_preferences("config")?,
    })
}
pub enum Change {
    Sandbox(SandboxMode),
    ToolMode(ToolSearchMode),
    Threshold(Option<usize>),
    Search(WebSearchSettings),
    Key(String),
    ClearKey,
    Catalog(bool),
    Budget(usize),
    Review(bool),
    ReviewModel(Option<String>),
    Ui(UiPreferences),
}
pub fn save(s: &Services, change: Change) -> Result<Snapshot> {
    let st = &s.settings;
    match change {
        Change::Sandbox(v) => st.set_sandbox_mode(v).map(|_| ()),
        Change::ToolMode(v) => st.set_tool_search_mode(v),
        Change::Threshold(v) => st.set_tool_search_auto_threshold(v),
        Change::Search(v) => st.set_web_search_settings(v),
        Change::Key(v) => st.set_anysearch_api_key(&v),
        Change::ClearKey => st.clear_anysearch_api_key(),
        Change::Catalog(v) => st.set_skill_catalog_enabled(v),
        Change::Budget(v) => {
            if v > 32000 {
                return Err("字符预算必须在 0 - 32000 之间".into());
            }
            st.set_skill_catalog_char_budget(v)
        }
        Change::Review(v) => st.set_skill_install_ai_review_enabled(v),
        Change::ReviewModel(v) => st.set_skill_install_ai_review_model(v),
        Change::Ui(v) => {
            s.save_ui_preferences("config", &v)?;
            return load(s);
        }
    }
    .map_err(|e| e.to_string())?;
    load(s)
}
pub fn label(id: Engine) -> &'static str {
    match id {
        Engine::Deepseek => "DeepSeek Search",
        Engine::Anysearch => "AnySearch",
        Engine::Searxng => "SearXNG",
        Engine::Duckduckgo => "DuckDuckGo",
    }
}
pub fn hint(id: Engine) -> &'static str {
    match id {
        Engine::Deepseek => "请在「模型」设置中启用 DeepSeek 官方供应商并配置 API Key。",
        Engine::Anysearch => "请输入 AnySearch API Key，失焦后自动保存，也可直接点击测试。",
        Engine::Searxng => "请输入支持 JSON 搜索的 SearXNG 实例地址。",
        Engine::Duckduckgo => "无需配置 API Key。",
    }
}
pub fn reorder(settings: &mut WebSearchSettings, source: Engine, target: Engine) {
    if source == target {
        return;
    }
    if let (Some(from), Some(to)) = (
        settings.engines.iter().position(|e| e.id == source),
        settings.engines.iter().position(|e| e.id == target),
    ) {
        let item = settings.engines.remove(from);
        settings.engines.insert(to, item);
    }
}
pub fn number(value: &str, maximum: Option<usize>) -> Result<Option<usize>> {
    if value.trim().is_empty() {
        return Ok(None);
    }
    let n = value
        .trim()
        .parse::<usize>()
        .map_err(|_| "请输入整数".to_string())?;
    if maximum.is_some_and(|max| n > max) || (maximum.is_none() && n == 0) {
        return Err(if maximum.is_some() {
            "字符预算必须在 0 - 32000 之间"
        } else {
            "阈值必须为正整数"
        }
        .into());
    }
    Ok(Some(n))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reorder_moves_in_both_directions_without_losing_engine_config() {
        let mut v = WebSearchSettings::default();
        let original = v.engines.clone();
        reorder(&mut v, Engine::Deepseek, Engine::Duckduckgo);
        assert_eq!(v.engines[3], original[0]);
        reorder(&mut v, Engine::Deepseek, Engine::Anysearch);
        assert_eq!(v.engines, original);
        assert_eq!(number("", None).unwrap(), None);
        assert!(number("0", None).is_err());
        assert!(number("32001", Some(32000)).is_err());
        assert!(number("1x", None).is_err());
        assert_eq!(number("0", Some(32000)).unwrap(), Some(0));
    }
}
