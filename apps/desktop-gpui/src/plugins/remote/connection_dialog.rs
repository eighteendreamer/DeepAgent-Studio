use gpui_kit::{
    assets::IconName,
    component::{ActiveTheme, WindowExt},
    prelude::*,
    *,
};

/// Connection selector shell only. No credentials or SSH runtime are loaded.
pub fn open(window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, |dialog, _, cx| {
        crate::theme::dialog(dialog, cx)
            .centered()
            .width(px(600.))
            .title("选择连接")
            .child(
                div()
                    .id("remote-connection-dialog")
                    .test_support()
                    .h(px(180.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("连接列表尚未接入，请使用原桌面端。"),
            )
            .footer(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(crate::ui::unavailable(
                        "remote-new-connection",
                        "新建 SSH 连接",
                        IconName::Plus,
                    ))
                    .child(crate::ui::unavailable(
                        "remote-import-connections",
                        "导入 SSH 配置",
                        IconName::Download,
                    )),
            )
    });
}
