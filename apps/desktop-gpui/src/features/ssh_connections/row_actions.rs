//! Compact presentation of Arc 0.1.0's popover: reuse its entrance sampling
//! and Kit base lifecycle, as the SDK does, with application-sized Arc buttons.
//! No separate menu open/focus/dismissal state machine.
use super::{form, trust, view::ConnectionManager};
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
    owner: &Entity<ConnectionManager>,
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
    let edit_owner = owner.downgrade();
    let trust_owner = owner.downgrade();
    let remove_owner = owner.downgrade();
    let menu_owner = owner.downgrade();
    let menu_lifecycle = owner.downgrade();
    let confirm_id = remove.clone();
    let on_edit = move |_: &ClickEvent, w: &mut Window, cx: &mut App| {
        let _ = edit_owner.update(cx, |p, cx| {
            form::open(
                Some(edit.clone()),
                cx.entity().downgrade(),
                p.dialogs.clone(),
                w,
                cx,
            )
        });
    };
    let on_trust = move |_: &ClickEvent, w: &mut Window, cx: &mut App| {
        let _ = trust_owner.update(cx, |p, cx| {
            trust::open(
                connection.clone(),
                cx.entity().downgrade(),
                p.dialogs.clone(),
                w,
                cx,
            )
        });
    };
    let on_remove = move |_: &ClickEvent, w: &mut Window, cx: &mut App| {
        let _ = remove_owner.update(cx, |p, cx| p.remove(remove.clone(), w, cx));
    };
    Popover::new(("ssh-actions", i))
        .anchor(Anchor::TopRight)
        .offset(px(6.))
        .trigger_with(move |_, _, _| trigger.into_any_element())
        .on_open_change(move |_, _, cx| {
            let _ = menu_lifecycle.update(cx, |p, cx| {
                p.confirming_delete = None;
                cx.notify();
            });
        })
        .content(move |_, w, cx| {
            let manager = menu_owner.upgrade().expect("live connection menu");
            let requires_confirmation = manager.read(cx).picker_only;
            let confirmed = manager.read(cx).confirming_delete.as_ref() == Some(&confirm_id);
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
                        .child(div().w_full().child(if confirmed {
                            "确认删除"
                        } else {
                            "删除"
                        }))
                        .on_click(move |event, w, cx| {
                            if requires_confirmation && !confirmed {
                                let _ = menu_owner.update(cx, |p, cx| {
                                    p.confirming_delete = Some(confirm_id.clone());
                                    cx.notify();
                                });
                                popup.update(cx, |_, cx| cx.notify());
                                return;
                            }
                            popup.update(cx, |p, cx| p.dismiss(w, cx));
                            on_remove(event, w, cx);
                        }),
                )
        })
        .into_any_element()
}
