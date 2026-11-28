use super::view::SkillsPage;
use gpui_kit::base::Disableable as _;
use gpui_kit::{
    assets::IconName,
    component::{
        button::{Button, ButtonVariants},
        input::Input,
        popover::Popover,
        ActiveTheme, Icon, Sizable,
    },
    prelude::*,
    *,
};
impl SkillsPage {
    pub(super) fn header(&self, cx: &App) -> impl IntoElement {
        div()
            .id("skills-header")
            .test_support()
            .max_w(px(1024.))
            .w_full()
            .mx_auto()
            .mb_6()
            .child(
                div()
                    .text_size(px(30.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("技能"),
            )
            .child(
                div()
                    .mt_2()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .text_size(px(14.))
                    .text_color(cx.theme().muted_foreground)
                    .child("系统从")
                    .child(
                        div()
                            .px_2()
                            .rounded_sm()
                            .bg(cx.theme().muted)
                            .text_size(px(12.))
                            .child(".deepagent/skills"),
                    )
                    .child("自动发现技能，按需渐进式披露。"),
            )
    }
    pub(super) fn toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = div()
            .flex()
            .items_center()
            .p_1()
            .rounded_full()
            .bg(cx.theme().muted)
            .children(
                [
                    (true, "市场", "skills-market"),
                    (false, "已安装", "skills-installed"),
                ]
                .into_iter()
                .map(|(market, text, id)| {
                    Button::new(id)
                        .ghost()
                        .label(text)
                        .text_size(px(14.))
                        .rounded_full()
                        .h(px(32.))
                        .px_4()
                        .when(self.market == market, |b| {
                            b.bg(cx.theme().foreground.opacity(0.1))
                        })
                        .on_click(cx.listener(move |p, _, w, cx| p.switch_tab(market, w, cx)))
                }),
            );
        let mut actions = div().flex().items_center().gap_2().child(
            div()
                .id("skills-search")
                .test_support()
                .w(px(if self.width < 460. { 180. } else { 256. }))
                .child(
                    Input::new(&self.search)
                        .accessibility_id("skills-search")
                        .aria_label("搜索技能")
                        .prefix(Icon::new(IconName::Search).small())
                        .focus_bordered(false)
                        .bg(cx.theme().muted)
                        .border_0()
                        .rounded_lg()
                        .text_size(px(12.))
                        .h(px(32.)),
                ),
        );
        if self.market {
            let provider = self.provider.clone();
            let content = provider.clone();
            actions = actions.child(
                Popover::new("skills-provider-popover")
                    .anchor(Anchor::TopRight)
                    .trigger(
                        Button::new("skills-provider")
                            .ghost()
                            .icon(IconName::Settings)
                            .accessibility_label("技能市场设置")
                            .h(px(32.))
                            .w(px(32.))
                            .bg(cx.theme().muted),
                    )
                    .on_open_change(move |open, w, cx| {
                        provider.update(cx, |p, cx| p.visibility(*open, w, cx))
                    })
                    .content(move |_, _, _| content.clone()),
            );
        } else {
            actions = actions
                .child(
                    Button::new("skills-refresh")
                        .ghost()
                        .icon(IconName::RefreshCw)
                        .accessibility_label("刷新技能")
                        .tooltip("刷新")
                        .disabled(self.busy)
                        .h(px(32.))
                        .w(px(32.))
                        .bg(cx.theme().muted)
                        .on_click(cx.listener(|p, _, w, cx| p.load(true, w, cx))),
                )
                .child(
                    Button::new("skills-zip")
                        .ghost()
                        .icon(IconName::FileArchive)
                        .accessibility_label("导入 ZIP")
                        .tooltip("导入 ZIP")
                        .h(px(32.))
                        .w(px(32.))
                        .bg(cx.theme().muted)
                        .on_click(cx.listener(|_, _, w, cx| super::install::pick_zip(w, cx))),
                );
        }
        div()
            .id("skills-toolbar")
            .test_support()
            .w_full()
            .max_w(px(1024.))
            .mx_auto()
            .mb_6()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_3()
            .child(tabs)
            .child(actions)
    }
}
