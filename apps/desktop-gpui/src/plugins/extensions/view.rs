use gpui_kit::{
    assets::IconName,
    base::StyledExt as _,
    component::input::{Input, InputState},
    prelude::*,
    *,
};
pub struct ExtensionsPage {
    search: Entity<InputState>,
}
impl ExtensionsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            search: cx.new(|cx| InputState::new(window, cx).placeholder("搜索插件、能力或来源")),
        }
    }
}
impl Render for ExtensionsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::page(
            "plugins-page",
            "插件",
            "管理本地、工作区、内置和市场来源的插件能力。",
            cx,
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(crate::ui::unavailable(
                    "plugins-refresh",
                    "刷新",
                    IconName::RefreshCw,
                ))
                .child(crate::ui::unavailable(
                    "plugins-directory-install",
                    "目录安装",
                    IconName::Folder,
                ))
                .child(crate::ui::unavailable(
                    "plugins-zip-install",
                    "Zip 安装",
                    IconName::FileArchive,
                ))
                .child(crate::ui::unavailable(
                    "plugins-create",
                    "创建",
                    IconName::Plus,
                )),
        )
        .child(
            Input::new(&self.search)
                .accessibility_id("plugins-search")
                .aria_label("搜索插件"),
        )
        .child(div().text_sm().font_semibold().child("已启用 / 已安装"))
        .child(crate::ui::pending(
            IconName::Puzzle,
            "插件列表尚未接入，请使用原桌面端。",
            cx,
        ))
    }
}
