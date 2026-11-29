use gpui_kit::{
    assets::IconName,
    base::{ElementExt as _, FocusableExt as _, StyledExt as _},
    component::{
        button::{Button, ButtonVariants},
        ActiveTheme, Icon,
    },
    prelude::*,
    *,
};

use super::{
    developer_card,
    model::{AboutCopy, Developer},
};
use crate::host::actions::{dispatch, HostAction, Repository};

pub struct AboutPage {
    copy: AboutCopy,
    developers: [developer_card::DeveloperControls; 2],
    available_width: Pixels,
}

impl AboutPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            copy: AboutCopy::default(),
            developers: Developer::ALL
                .map(|developer| developer_card::DeveloperControls::new(developer, cx)),
            available_width: px(700.),
        }
    }
}

impl Render for AboutPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let narrow = self.available_width < px(700.);
        let padding = if narrow { px(24.) } else { px(40.) };
        let width = (self.available_width - padding * 2.)
            .max(px(120.))
            .min(px(700.));
        let card_width = if width < px(540.) {
            width
        } else {
            (width - px(32.)) / 2.
        };
        let muted = cx.theme().muted_foreground;
        let page = cx.entity().downgrade();
        let measured = self.available_width;
        div()
            .id("about-page")
            .test_support()
            .size_full()
            .bg(crate::theme::workspace(cx))
            .text_color(cx.theme().foreground)
            .on_prepaint(move |bounds, window, cx| {
                if bounds.size.width != measured {
                    window.defer(cx, move |_, cx| {
                        let _ = page.update(cx, |page, cx| {
                            page.available_width = bounds.size.width;
                            cx.notify();
                        });
                    });
                }
            })
            .overflow_y_scroll()
            .p(padding)
            .child(
                div()
                    .w(width)
                    .mx_auto()
                    .flex()
                    .flex_col()
                    .pb(px(80.))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_baseline()
                            .justify_between()
                            .gap_3()
                            .child(div().text_2xl().font_semibold().child("DeepAgent Studio"))
                            .child(
                                div()
                                    .id("about-version")
                                    .test_support()
                                    .aria_label(concat!("v", env!("DEEPAGENT_PRODUCT_VERSION")))
                                    .text_xs()
                                    .text_color(muted)
                                    .child(self.copy.text("project.version")),
                            ),
                    )
                    .child(
                        div()
                            .mt_8()
                            .text_lg()
                            .font_semibold()
                            .child(self.copy.text("project.title")),
                    )
                    .child(
                        div()
                            .mt_3()
                            .text_sm()
                            .text_color(muted)
                            .child(super::text::paragraph(
                                "about-description",
                                self.copy.text("project.description"),
                            )),
                    )
                    .child(
                        div()
                            .mt_8()
                            .text_lg()
                            .font_semibold()
                            .child(self.copy.text("stack.title")),
                    )
                    .child(
                        div()
                            .mt_4()
                            .pb_10()
                            .border_b_1()
                            .border_color(cx.theme().border)
                            .flex()
                            .flex_wrap()
                            .gap_x_8()
                            .gap_y_3()
                            .children(
                                [
                                    ("GPUI Kit", "0.11.0", IconName::Monitor),
                                    ("Rust", "stable", IconName::Cpu),
                                    ("DeepSeek API", "原生模型层", IconName::Bot),
                                    ("SQLite + MCP", "持久化与工具扩展", IconName::Database),
                                ]
                                .into_iter()
                                .map(|(name, detail, icon)| {
                                    div()
                                        .w(card_width)
                                        .flex()
                                        .items_center()
                                        .gap_3()
                                        .py_1()
                                        .text_sm()
                                        .child(Icon::new(icon).size_4().text_color(muted))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_ellipsis()
                                                .font_medium()
                                                .child(name),
                                        )
                                        .child(div().text_xs().text_color(muted).child(detail))
                                }),
                            ),
                    )
                    .child(
                        div()
                            .pt_10()
                            .text_lg()
                            .font_semibold()
                            .child(self.copy.text("developer.title")),
                    )
                    .child(div().mt_6().flex().flex_wrap().gap_8().children(
                        self.developers.iter().map(|controls| {
                            developer_card::card(&self.copy, controls, card_width, cx)
                        }),
                    ))
                    .child(
                        div().mt_10().flex().child(
                            Button::new("about-open-repository")
                                .text()
                                .focus_ring(false)
                                .text_color(muted)
                                .text_xs()
                                .h(px(20.))
                                .px_0()
                                .icon(Icon::new(IconName::CodeXml).size_4())
                                .label(self.copy.text("contact.github"))
                                .child(Icon::new(IconName::ExternalLink).size_4())
                                .on_click(|_, window, cx| {
                                    dispatch(
                                        HostAction::OpenRepository(Repository::Project),
                                        window,
                                        cx,
                                    )
                                }),
                        ),
                    ),
            )
    }
}
