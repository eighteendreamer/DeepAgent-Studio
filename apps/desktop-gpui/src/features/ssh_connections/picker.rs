//! Remote presentation of the same connection manager used in Settings.
use super::{
    dialogs::{Dialogs, Spec},
    form, importer,
    view::ConnectionManager,
};
use arc_controls::{Button, ButtonSize, ButtonVariant};
use gpui_kit::{component::ActiveTheme, prelude::*, *};
use std::rc::Rc;

struct Picker {
    manager: WeakEntity<ConnectionManager>,
}

pub(super) fn open(
    manager: WeakEntity<ConnectionManager>,
    dialogs: Entity<Dialogs>,
    w: &mut Window,
    cx: &mut App,
) {
    let Some(manager) = manager.upgrade() else {
        return;
    };
    let footer_manager = manager.downgrade();
    let body = cx.new(|cx| {
        cx.observe(&manager, |_, _, cx| cx.notify()).detach();
        Picker {
            manager: manager.downgrade(),
        }
    });
    let mut spec = Spec::new("选择连接", 540.);
    spec.footer = Some(Rc::new(move |cx| {
        let Some(manager) = footer_manager.upgrade() else {
            return div().into_any_element();
        };
        let import_manager = manager.clone();
        let busy = manager.read(cx).busy;
        div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(
                Button::new("remote-new-connection")
                    .size(ButtonSize::Sm)
                    .label("新建 SSH 连接")
                    .disabled(busy)
                    .on_click(move |_, w, cx| {
                        let dialogs = manager.read(cx).dialogs.clone();
                        form::open(None, manager.downgrade(), dialogs, w, cx);
                    }),
            )
            .child(
                Button::new("remote-import-connections")
                    .size(ButtonSize::Sm)
                    .variant(ButtonVariant::Ghost)
                    .label("导入 OpenSSH 配置")
                    .disabled(busy)
                    .on_click(move |_, w, cx| {
                        let dialogs = import_manager.read(cx).dialogs.clone();
                        importer::open(import_manager.downgrade(), dialogs, w, cx);
                    }),
            )
            .into_any_element()
    }));
    dialogs.update(cx, |p, cx| p.push(body, spec, w, cx));
}

impl Render for Picker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(manager_entity) = self.manager.upgrade() else {
            return div().id("remote-connection-dialog").test_support();
        };
        let manager = manager_entity.read(cx);
        let mut list = div()
            .id("remote-connection-dialog")
            .test_support()
            .w_full()
            .min_h(px(80.))
            .flex()
            .flex_col()
            .gap(px(4.));
        if let Some(error) = &manager.error {
            let owner = self.manager.clone();
            list = list
                .child(div().text_color(cx.theme().danger).child(error.clone()))
                .child(
                    Button::new("remote-connections-retry")
                        .label("重试")
                        .disabled(manager.busy)
                        .on_click(move |_, w, cx| {
                            let _ = owner.update(cx, |p, cx| p.refresh(w, cx));
                        }),
                );
        } else if manager.busy {
            list = list.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("读取中…"),
            );
        } else if manager.items.is_empty() {
            list = list.child(
                div()
                    .id("remote-connections-empty")
                    .test_support()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("暂无 SSH 连接"),
            );
        }
        for (i, item) in manager.items.iter().enumerate() {
            let id = item.id.clone();
            let owner = self.manager.clone();
            let selected = manager.selected().is_some_and(|c| c.id == item.id);
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div().flex_1().min_w_0().child(
                            Button::new(("remote-connection", i))
                                .variant(ButtonVariant::Ghost)
                                .full_surface()
                                .accessibility_label(format!("选择 {}", item.name))
                                .disabled(manager.busy || manager.error.is_some())
                                .child(
                                    div()
                                        .w_full()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.))
                                        .child(
                                            svg()
                                                .path("connection-icons/server.svg")
                                                .size(px(16.))
                                                .text_color(cx.theme().muted_foreground)
                                                .flex_shrink_0(),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_left()
                                                .text_size(px(12.))
                                                .child(div().truncate().child(item.name.clone()))
                                                .child(
                                                    div()
                                                        .text_size(px(10.))
                                                        .text_color(cx.theme().muted_foreground)
                                                        .truncate()
                                                        .child(format!(
                                                            "{}@{}:{}",
                                                            item.username, item.host, item.port
                                                        )),
                                                ),
                                        )
                                        .when(selected, |d| {
                                            d.child(div().text_size(px(11.)).child("已选择"))
                                        }),
                                )
                                .on_click(move |_, w, cx| {
                                    let _ = owner.update(cx, |p, cx| p.select(&id, w, cx));
                                }),
                        ),
                    )
                    .child(super::row_actions::menu(
                        i,
                        item.clone(),
                        manager.busy,
                        &manager_entity,
                    )),
            );
        }
        list
    }
}
