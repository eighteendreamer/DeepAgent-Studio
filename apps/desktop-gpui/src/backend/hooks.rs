use super::{Result, Services};
use deepagent_hooks::{HookAction, HookActionType, HookDefinitions};
use serde_json::{json, Value};
#[derive(Clone)]
pub struct Group {
    pub source: String,
    pub event: String,
    pub index: usize,
    pub matcher: Option<String>,
    pub actions: Vec<HookAction>,
}
pub struct Snapshot {
    pub json: String,
    pub groups: Vec<Group>,
    pub errors: Vec<String>,
}
pub fn parse(raw: &str, source: &str) -> Result<Vec<Group>> {
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    let defs = HookDefinitions::parse(raw).map_err(|e| e.to_string())?;
    Ok(defs
        .hooks
        .into_iter()
        .flat_map(|(event, groups)| {
            groups.into_iter().enumerate().map(move |(index, g)| Group {
                source: source.into(),
                event: event.clone(),
                index,
                matcher: g.matcher,
                actions: g.hooks,
            })
        })
        .collect())
}
pub fn load(s: &Services) -> Result<Snapshot> {
    let raw = s.settings.hooks_json().map_err(|e| e.to_string())?;
    let mut groups = parse(&raw, "user")?;
    let mut errors = Vec::new();
    let projection = s
        .ext
        .plugins()?
        .configured_projection()
        .map_err(|e| e.to_string())?;
    let encoded = serde_json::to_string(&projection.hook_definitions).map_err(|e| e.to_string())?;
    groups.extend(parse(&encoded, "plugin")?);
    errors.extend(
        projection
            .errors
            .into_iter()
            .map(|e| format!("{}: {}", e.plugin_id, e.message)),
    );
    Ok(Snapshot {
        json: raw,
        groups,
        errors,
    })
}
pub fn append(s: &Services, expected: String, incoming: String) -> Result<Snapshot> {
    parse(&incoming, "user")?;
    let current = s.settings.hooks_json().map_err(|e| e.to_string())?;
    if current != expected {
        return Err("钩子配置已被其他窗口修改，请刷新后重试；新增草稿已保留".into());
    }
    let mut base: Value = if current.trim().is_empty() {
        json!({"hooks":{}})
    } else {
        serde_json::from_str(&current).map_err(|e| e.to_string())?
    };
    let input: Value = serde_json::from_str(&incoming).map_err(|e| e.to_string())?;
    let target = base
        .get_mut("hooks")
        .and_then(Value::as_object_mut)
        .ok_or("hooks 必须是对象")?;
    for (event, groups) in input["hooks"].as_object().ok_or("缺少 hooks 对象")? {
        let existing = target.entry(event.clone()).or_insert_with(|| json!([]));
        existing.as_array_mut().ok_or("钩子分组格式无效")?.extend(
            groups
                .as_array()
                .ok_or("钩子分组必须为数组")?
                .iter()
                .cloned(),
        );
    }
    s.settings
        .set_hooks_json(&serde_json::to_string_pretty(&base).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    load(s)
}
pub fn remove(s: &Services, expected: String, event: String, index: usize) -> Result<Snapshot> {
    let raw = s.settings.hooks_json().map_err(|e| e.to_string())?;
    if raw != expected {
        return Err("钩子配置已变化，请刷新后再删除".into());
    }
    let mut doc: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    let groups = doc["hooks"][&event].as_array_mut().ok_or("分组已不存在")?;
    if index >= groups.len() {
        return Err("分组已不存在".into());
    }
    groups.remove(index);
    if groups.is_empty() {
        doc["hooks"].as_object_mut().unwrap().remove(&event);
    }
    s.settings
        .set_hooks_json(&serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    load(s)
}
pub fn test(s: &Services, raw: String) -> Result<deepagent_app_core::HookActionTestResult> {
    let target = parse(&raw, "user")?
        .into_iter()
        .find_map(|g| {
            g.actions
                .into_iter()
                .find(|a| a.action_type == HookActionType::Command && !a.command.trim().is_empty())
                .map(|a| (g.event, g.matcher, a))
        })
        .ok_or("没有可测试的 command hook")?;
    s.async_runtime
        .block_on(deepagent_app_core::test_hook_action(
            &target.0,
            target.1.as_deref(),
            target.2,
            None,
            None,
        ))
        .map_err(|e| e.to_string())
}
