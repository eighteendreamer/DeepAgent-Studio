use gpui_kit::assets::IconName;

/// Navigation metadata only; category business stays in its own page plugin.
pub struct SettingsCategory {
    pub id: &'static str,
    pub title: &'static str,
    pub icon: IconName,
}

macro_rules! categories {
    ($(($id:literal, $title:literal, $icon:ident)),* $(,)?) => {
        pub const CATEGORIES: &[SettingsCategory] = &[$(SettingsCategory {
            id: concat!("settings.", $id), title: $title, icon: IconName::$icon,
        }),*];
    };
}

// Order and IDs follow desktop/src/components/SettingsSidebar.tsx.
categories![
    ("usage", "使用统计", ChartColumnIncreasing),
    ("general", "常规", Settings),
    ("appearance", "外观", Sun),
    ("pet", "宠物", PawPrint),
    ("config", "配置", SlidersHorizontal),
    ("models", "模型", Boxes),
    ("personalize", "个性化", CircleUser),
    ("shortcuts", "键盘快捷键", Keyboard),
    ("resources", "按需下载资源", Download),
    ("mcp", "MCP 服务器", Server),
    ("hooks", "钩子", Anchor),
    ("connections", "连接", Link),
    ("git", "Git", GitBranch),
    ("env", "环境", Leaf),
    ("worktree", "工作树", GitFork),
    ("browser", "浏览器", Compass),
    ("computer", "电脑操控", Monitor),
    ("project_map_debug", "项目地图调试", Network),
    ("archive", "已归档对话", Archive),
    ("about", "关于", Info),
];

pub fn find(id: &str) -> Option<&'static SettingsCategory> {
    CATEGORIES.iter().find(|category| category.id == id)
}
