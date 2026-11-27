use gpui_kit::{
    assets::IconName,
    component::{
        button::{Button, ButtonVariants},
        input::{Input, InputState},
        Selectable,
    },
    prelude::*,
    *,
};

pub struct SkillsPage {
    market: bool,
    search: Entity<InputState>,
}
impl SkillsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            market: false,
            search: cx.new(|cx| InputState::new(window, cx).placeholder("搜索技能或触发短语")),
        }
    }
}
impl Render for SkillsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut tabs = div().flex().flex_wrap().items_center().gap_2();
        for (id, label, market) in [
            ("skills-market", "技能市场", true),
            ("skills-installed", "已安装", false),
        ] {
            tabs = tabs.child(
                Button::new(id)
                    .ghost()
                    .label(label)
                    .selected(self.market == market)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.market = market;
                        cx.notify();
                    })),
            );
        }
        crate::ui::page(
            "skills-page",
            "技能",
            "系统从 .deepagent/skills 自动发现技能，按需渐进式披露。",
            cx,
        )
        .child(tabs)
        .child(
            Input::new(&self.search)
                .accessibility_id("skills-search")
                .aria_label("搜索技能"),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(crate::ui::unavailable(
                    "skills-refresh",
                    "刷新",
                    IconName::RefreshCw,
                ))
                .child(crate::ui::unavailable(
                    "skills-install",
                    "导入 ZIP",
                    IconName::FileArchive,
                )),
        )
        .child(
            div()
                .id("skills-content")
                .test_support()
                .aria_label(if self.market {
                    "技能市场"
                } else {
                    "已安装"
                })
                .flex_1()
                .flex()
                .flex_col()
                .child(crate::ui::pending(
                    IconName::Layers,
                    if self.market {
                        "技能市场尚未接入，请使用原桌面端。"
                    } else {
                        "技能列表尚未接入，请使用原桌面端。"
                    },
                    cx,
                )),
        )
    }
}
