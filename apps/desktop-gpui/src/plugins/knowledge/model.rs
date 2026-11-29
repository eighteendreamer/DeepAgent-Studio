use deepagent_app_core::KnowledgeDto;
use gpui_kit::assets::IconName;
pub(super) const KINDS: &[(&str, &str)] = &[
    ("pitfall", "坑"),
    ("solution", "解决方法"),
    ("command", "命令"),
    ("config", "配置"),
    ("note", "笔记"),
    ("memory", "记忆"),
];
pub(super) fn kind(v: &str) -> &str {
    KINDS.iter().find(|(k, _)| *k == v).map_or(v, |(_, l)| *l)
}
pub(super) fn scope(v: &str) -> &str {
    if v == "project" {
        "项目"
    } else {
        "全局"
    }
}
pub(super) fn visual(v: &str) -> (IconName, u32, u32) {
    match v {
        "pitfall" => (IconName::TriangleAlert, 0xfee2e2, 0xdc2626),
        "solution" => (IconName::Wrench, 0xdcfce7, 0x16a34a),
        "command" => (IconName::Terminal, 0xf3f4f6, 0x4b5563),
        "config" => (IconName::SlidersHorizontal, 0xdbeafe, 0x2563eb),
        "memory" => (IconName::Brain, 0xede9fe, 0x7c3aed),
        _ => (IconName::StickyNote, 0xfef9c3, 0xa16207),
    }
}
pub(super) fn matches(e: &KnowledgeDto, q: &str) -> bool {
    q.is_empty()
        || e.title.to_lowercase().contains(q)
        || e.body.to_lowercase().contains(q)
        || e.tags.iter().any(|t| t.to_lowercase().contains(q))
}
pub(super) fn tags(v: &str) -> Vec<String> {
    v.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}
pub(super) fn columns(width: f32) -> usize {
    ((width - 24.) / 326.).floor().clamp(1., 3.) as usize
}
