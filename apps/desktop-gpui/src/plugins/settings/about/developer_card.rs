use gpui_kit::{
    base::{FocusableExt as _, StyledExt as _},
    component::{
        avatar::Avatar,
        button::{Button, ButtonVariants},
        ActiveTheme, IconName, Sizable,
    },
    prelude::*,
    *,
};

use super::{
    contact_dialog,
    model::{AboutCopy, Developer},
    support_dialog,
};
use crate::host::actions::{dispatch, HostAction};

pub struct DeveloperControls {
    pub developer: Developer,
    contact: FocusHandle,
    support: FocusHandle,
}

impl DeveloperControls {
    pub fn new(developer: Developer, cx: &mut App) -> Self {
        Self {
            developer,
            contact: cx.focus_handle(),
            support: cx.focus_handle(),
        }
    }
}

pub fn card(
    copy: &AboutCopy,
    controls: &DeveloperControls,
    width: Pixels,
    cx: &App,
) -> impl IntoElement {
    let developer = controls.developer;
    let contact_focus = controls.contact.clone();
    let support_focus = controls.support.clone();
    let contact_copy = copy.clone();
    let support_copy = copy.clone();
    let id = developer.id();
    div()
        .id(SharedString::from(format!("developer-{id}")))
        .test_support()
        .w(width)
        .flex_shrink_0()
        .flex()
        .flex_col()
        .border_t_1()
        .border_color(cx.theme().border)
        .pt_5()
        .child(
            div()
                .flex()
                .justify_between()
                .mb_4()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_base()
                                .font_semibold()
                                .child(copy.developer(developer, "name")),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(copy.developer(developer, "role")),
                        ),
                )
                .child(
                    Avatar::new()
                        .with_size(px(48.))
                        .name(copy.developer(developer, "name"))
                        .src(SharedString::from(developer.avatar())),
                ),
        )
        .child(
            div()
                .min_h(px(80.))
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(super::text::paragraph(
                    SharedString::from(format!("developer-bio-{id}")),
                    copy.developer(developer, "bio"),
                )),
        )
        .child(
            Button::new(SharedString::from(format!("developer-repo-{id}")))
                .self_start()
                .px_0()
                .text()
                .focus_ring(false)
                .text_color(cx.theme().muted_foreground)
                .text_xs()
                .h(px(20.))
                .mt_4()
                .icon(gpui_kit::component::Icon::new(gpui_kit::assets::IconName::CodeXml).size_4())
                .label(copy.text("contact.repository"))
                .child(gpui_kit::component::Icon::new(IconName::ExternalLink).size_4())
                .on_click(move |_, window, cx| {
                    dispatch(
                        HostAction::OpenRepository(developer.repository()),
                        window,
                        cx,
                    )
                }),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .mt_5()
                .gap_2()
                .child(
                    Button::new(SharedString::from(format!("developer-contact-{id}")))
                        .ghost()
                        .focus_ring(false)
                        .icon(IconName::CircleUser)
                        .bg(cx.theme().muted)
                        .track_focus(&controls.contact)
                        .label(copy.text("actions.contact"))
                        .on_click(move |_, window, cx| {
                            contact_focus.focus(window, cx);
                            contact_dialog::open(contact_copy.clone(), developer, window, cx)
                        }),
                )
                .child(
                    Button::new(SharedString::from(format!("developer-support-{id}")))
                        .ghost()
                        .focus_ring(false)
                        .icon(IconName::Star)
                        .bg(cx.theme().muted)
                        .track_focus(&controls.support)
                        .label(copy.text("actions.support"))
                        .on_click(move |_, window, cx| {
                            support_focus.focus(window, cx);
                            support_dialog::open(support_copy.clone(), developer, window, cx)
                        }),
                ),
        )
}
