use deepagent_app_core::{plugin_service::*, PluginSummaryDto};
use gpui_kit::{
    assets::IconName,
    component::{ActiveTheme, Icon},
    prelude::*,
    *,
};
pub(super) const CATEGORIES: &[(&str, &str)] = &[
    ("Featured", "精选"),
    ("Productivity", "效率"),
    ("Developer Tools", "开发工具"),
    ("Data & Analytics", "数据与分析"),
    ("Creativity", "创意"),
    ("Security", "安全"),
    ("Other", "其他"),
];
pub(super) fn origin(v: &str) -> &str {
    match v {
        "builtin" => "DeepAgent 提供",
        "workspace" => "工作区",
        "personal" => "个人",
        "session" => "会话",
        v => v,
    }
}
pub(super) fn category(v: &str) -> &str {
    CATEGORIES
        .iter()
        .find(|(key, _)| *key == v)
        .map_or(v, |(_, label)| *label)
}
pub(super) fn group(p: &PluginSummaryDto) -> &str {
    let v = p.category.as_deref().unwrap_or("Developer Tools");
    if CATEGORIES.iter().any(|(key, _)| *key == v) {
        v
    } else {
        "Other"
    }
}
pub(super) fn matches(p: &PluginSummaryDto, origin: &str, query: &str) -> bool {
    (origin == "all" || p.origin == origin)
        && (query.is_empty()
            || format!(
                "{} {} {} {} {} {} {} {}",
                p.id,
                p.name,
                p.display_name,
                p.description,
                p.developer.as_deref().unwrap_or_default(),
                p.category.as_deref().unwrap_or_default(),
                p.keywords.join(" "),
                p.capabilities.join(" ")
            )
            .to_lowercase()
            .contains(query))
}
#[derive(Clone, Copy)]
pub(super) enum Tone {
    Neutral,
    Ok,
    Warn,
    Info,
    Danger,
}
pub(super) fn badge(label: impl Into<SharedString>, tone: Tone, cx: &App) -> Div {
    let color: Hsla = match tone {
        Tone::Ok => rgb(0x059669).into(),
        Tone::Warn => rgb(0xb45309).into(),
        Tone::Info => rgb(0x0284c7).into(),
        Tone::Danger => cx.theme().danger,
        Tone::Neutral => cx.theme().muted_foreground,
    };
    div()
        .flex_none()
        .px_2()
        .py(px(2.))
        .rounded_full()
        .text_size(px(11.))
        .line_height(px(16.))
        .text_color(color)
        .bg(color.opacity(0.07))
        .child(label.into())
}
pub(super) fn status(enabled: bool, available: bool, cx: &App) -> Div {
    let (text, tone) = if !available {
        ("不可用", Tone::Warn)
    } else if enabled {
        ("已启用", Tone::Ok)
    } else {
        ("已禁用", Tone::Neutral)
    };
    badge(text, tone, cx)
}
pub(super) fn icon(name: &str, path: Option<&str>, brand: Option<&str>, size: f32) -> Div {
    let fallback = match name.to_lowercase().as_str() {
        n if n.contains("browser") || n.contains("chrome") => IconName::Globe,
        n if n.contains("computer") => IconName::Monitor,
        n if n.contains("office") || n.contains("doc") => IconName::FileText,
        n if n.contains("meeting") || n.contains("record") => IconName::Mic,
        _ => IconName::Puzzle,
    };
    let color = brand
        .and_then(|s| u32::from_str_radix(s.trim_start_matches('#'), 16).ok())
        .unwrap_or(0x334155);
    let base = div()
        .size(px(size))
        .flex_none()
        .rounded_lg()
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center();
    if let Some(path) = path {
        base.child(
            img(std::path::PathBuf::from(path))
                .size(px(size))
                .object_fit(ObjectFit::Contain)
                .with_fallback(move || {
                    Icon::new(fallback).size(px(size * 0.55)).into_any_element()
                }),
        )
    } else {
        base.bg(rgb(color)).child(
            Icon::new(fallback)
                .size(px(size * 0.55))
                .text_color(rgb(0xffffff)),
        )
    }
}
pub(super) fn state(v: PluginLifecycleState) -> (&'static str, Tone) {
    use PluginLifecycleState::*;
    match v {
        Preparing => ("准备中", Tone::Neutral),
        Discovered => ("已发现", Tone::Neutral),
        Parsed => ("已解析", Tone::Neutral),
        Installed => ("已安装", Tone::Neutral),
        RuntimeReady => ("运行时就绪", Tone::Info),
        Executable => ("可执行", Tone::Ok),
        Verified => ("已验证", Tone::Ok),
        Incomplete => ("待补全", Tone::Warn),
        Failed => ("失败", Tone::Danger),
    }
}
pub(super) fn health(v: PluginHealthStatus) -> (&'static str, Tone) {
    use PluginHealthStatus::*;
    match v {
        Ready => ("健康", Tone::Ok),
        NeedsConfiguration => ("需要配置", Tone::Warn),
        NeedsAuthorization => ("需要授权", Tone::Warn),
        ConnectionUnavailable => ("连接不可用", Tone::Info),
        RuntimeUnavailable => ("运行时不可用", Tone::Info),
        Incomplete => ("待补全", Tone::Warn),
        Failed => ("失败", Tone::Danger),
        Unknown => ("未知", Tone::Neutral),
    }
}
pub(super) fn execution(v: PluginExecutionKind) -> (&'static str, Tone) {
    use PluginExecutionKind::*;
    match v {
        HostBacked => ("宿主适配器", Tone::Ok),
        SkillOnly => ("仅技能", Tone::Ok),
        Subprocess => ("子进程", Tone::Info),
        ManagedRuntime => ("托管运行时", Tone::Warn),
        McpSidecar => ("MCP Sidecar", Tone::Neutral),
    }
}
pub(super) fn license(v: PluginLicenseStatus) -> (&'static str, Tone) {
    use PluginLicenseStatus::*;
    match v {
        FirstParty => ("第一方", Tone::Ok),
        BundledThirdParty => ("第三方内置", Tone::Info),
        MarketplaceOnly => ("仅市场", Tone::Warn),
        Missing => ("缺失", Tone::Danger),
        Unknown => ("未知", Tone::Neutral),
    }
}
pub(super) fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .mb_4()
        .child(text.into())
}
pub(super) fn empty(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .w_full()
        .p_8()
        .rounded_lg()
        .border_1()
        .border_dashed()
        .border_color(cx.theme().border)
        .text_center()
        .text_size(px(13.))
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}
pub(super) fn plain(id: String, value: &str) -> gpui_kit::component::text::TextView {
    let escaped = value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\n', "<br>");
    gpui_kit::component::text::TextView::html(SharedString::from(id), escaped).selectable(true)
}
