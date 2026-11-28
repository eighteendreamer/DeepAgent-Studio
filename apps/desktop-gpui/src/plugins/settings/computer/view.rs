use super::super::{controls as ui, copy};
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        ActiveTheme, WindowExt,
    },
    prelude::*,
    *,
};
pub struct ComputerPage;
impl ComputerPage {
    fn install(w: &mut Window, cx: &mut App) {
        w.open_dialog(cx, |dialog, _, cx| {
            crate::theme::dialog(dialog, cx)
                .title(copy::text("settings.computer.installChrome"))
                .width(px(560.))
                .child(
                    div()
                        .id("computer-extension-dialog")
                        .test_support()
                        .flex()
                        .flex_col()
                        .gap_4()
                        .child(copy::text("settings.computer.developedBy"))
                        .child(
                            ui::card(cx)
                                .p_5()
                                .gap_3()
                                .child("Chrome · openai-bundled")
                                .child(copy::text("settings.computer.providedBy"))
                                .child(copy::text("settings.computer.category"))
                                .child(copy::text("settings.computer.about"))
                                .child(
                                    div()
                                        .text_xs()
                                        .child(include_str!("extension-description.txt")),
                                )
                                .child(copy::text("settings.computer.includes"))
                                .child(copy::text("settings.computer.browserExtension"))
                                .child("Codex Chrome Extension")
                                .child(copy::text("settings.computer.skills"))
                                .child("Chrome")
                                .child(copy::text("settings.computer.features"))
                                .child("Interactive · Read"),
                        ),
                )
                .footer(
                    Button::new("computer-extension-close")
                        .primary()
                        .label(copy::text("settings.computer.installChrome"))
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                )
        });
    }
}
impl Render for ComputerPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        ui::page("computer-page", copy::text("settings.computer.title"), cx).child(
            ui::body()
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(copy::text("settings.computer.desc")),
                )
                .child(copy::text("settings.computer.control"))
                .child(
                    ui::card(cx).child(ui::row(
                        "Google Chrome",
                        copy::text("settings.computer.extensionNotConnected"),
                        Button::new("computer-install")
                            .outline()
                            .label(copy::text("settings.computer.install"))
                            .on_click(|_, w, cx| Self::install(w, cx)),
                        cx,
                    )),
                )
                .child(copy::text("settings.computer.alwaysAllowed"))
                .child(
                    ui::card(cx)
                        .p_4()
                        .child(copy::text("settings.computer.none")),
                ),
        )
    }
}
