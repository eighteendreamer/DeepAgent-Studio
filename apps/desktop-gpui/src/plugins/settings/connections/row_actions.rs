//! Compact presentation of Arc 0.1.0's popover: reuse its entrance sampling
//! and Kit base lifecycle, as the SDK does, with application-sized Arc buttons.
//! No separate menu open/focus/dismissal state machine.
use super::{form, trust, view::ConnectionsPage};
use arc_controls::{Button, ButtonSize, ButtonVariant};
use arc_gpui::{
    motion::{is_reduced_motion, motion_now},
    ui::overlay::popover::enter_progress,
};
use deepagent_ssh::SshConnectionDto;
use gpui_kit::{assets::IconName, base::Popover, component::ActiveTheme, prelude::*, *};

pub(super) fn menu(
    i: usize,
    connection: SshConnectionDto,
    disabled: bool,
    cx: &mut Context<ConnectionsPage>,
) -> impl IntoElement {
    let trigger = Button::new(("ssh-more", i))
        .size(ButtonSize::Sm)
        .variant(ButtonVariant::Ghost)
        .icon(IconName::Ellipsis)
        .accessibility_label(format!("{}的更多操作", connection.name))
        .anchors_layer(true)
        .disabled(disabled);
    if disabled {
        return trigger.into_any_element();
    }
    let edit = connection.clone();
    let remove = connection.id.clone();
    let on_edit = cx.listener(move |p, _, w, cx| {
        form::open(
            Some(edit.clone()),
            cx.entity().downgrade(),
            p.dialogs.clone(),
            w,
            cx,
        )
    });
    let on_trust = cx.listener(move |p, _, w, cx| {
        trust::open(
            connection.clone(),
            cx.entity().downgrade(),
            p.dialogs.clone(),
            w,
            cx,
        )
    });
    let on_remove = cx.listener(move |p, _, w, cx| p.remove(remove.clone(), w, cx));
    Popover::new(("ssh-actions", i))
        .anchor(Anchor::TopRight)
        .offset(px(6.))
        .trigger_with(move |_, _, _| trigger.into_any_element())
        .content(move |_, w, cx| {
            // Stable keyed state preserves the SDK entrance across repaints.
            let opened = w.use_keyed_state(("ssh-actions-enter", i), cx, |_, cx| motion_now(cx));
            let (fade, slide) =
                enter_progress(motion_now(cx) - *opened.read(cx), is_reduced_motion(cx));
            if slide < 0.999 || fade < 0.999 {
                w.request_animation_frame();
            }
            let popup = cx.entity();
            let edit_popup = popup.clone();
            let trust_popup = popup.clone();
            div()
                .id(("ssh-actions-panel", i))
                .test_support()
                .w(px(148.))
                .p(px(4.))
                .rounded(px(6.))
                .border_1()
                .border_color(cx.theme().border)
                .bg(crate::theme::card(cx))
                .opacity(fade)
                .mt(px(-5. * (1. - slide)))
                .flex()
                .flex_col()
                .child(
                    Button::new(("ssh-edit", i))
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Ghost)
                        .full_surface()
                        .child(div().w_full().child("编辑"))
                        .on_click(move |event, w, cx| {
                            edit_popup.update(cx, |p, cx| p.dismiss(w, cx));
                            on_edit(event, w, cx);
                        }),
                )
                .child(
                    Button::new(("ssh-trust", i))
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Ghost)
                        .full_surface()
                        .child(div().w_full().child("主机信任"))
                        .on_click(move |event, w, cx| {
                            trust_popup.update(cx, |p, cx| p.dismiss(w, cx));
                            on_trust(event, w, cx);
                        }),
                )
                .child(
                    Button::new(("ssh-delete", i))
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Ghost)
                        .foreground(cx.theme().danger)
                        .full_surface()
                        .child(div().w_full().child("删除"))
                        .on_click(move |event, w, cx| {
                            popup.update(cx, |p, cx| p.dismiss(w, cx));
                            on_remove(event, w, cx);
                        }),
                )
        })
        .into_any_element()
}
