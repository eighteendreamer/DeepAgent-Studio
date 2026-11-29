use super::{
    model::{text, TEMPLATES},
    view::AutomationPage,
};
use arc_controls::Button;
use gpui_kit::{
    component::{ActiveTheme, WindowExt},
    prelude::*,
    *,
};

pub(super) fn help(w: &mut Window, cx: &mut App) {
    w.open_dialog(cx, |d, _, cx| {
        crate::theme::dialog(d, cx)
            .centered()
            .title(text("helpTitle"))
            .width(px(448.))
            .child(
                div()
                    .id("automation-help-dialog")
                    .test_support()
                    .text_size(px(13.))
                    .line_height(px(24.))
                    .text_color(cx.theme().muted_foreground)
                    .child(text("helpBody")),
            )
    });
}
pub(super) fn open(page: WeakEntity<AutomationPage>, w: &mut Window, cx: &mut App) {
    let editor = cx.new(|cx| Templates::new(page, w, cx));
    w.open_dialog(cx, move |d, _, cx| {
        crate::theme::dialog(d, cx)
            .centered()
            .title(text("viewTemplates"))
            .width(px(512.))
            .keyboard(!editor.read(cx).waiting)
            .close_button(!editor.read(cx).waiting)
            .overlay_closable(!editor.read(cx).waiting)
            .child(editor.clone())
    });
}
struct Templates {
    page: WeakEntity<AutomationPage>,
    waiting: bool,
}
impl Templates {
    fn new(page: WeakEntity<AutomationPage>, w: &mut Window, cx: &mut Context<Self>) -> Self {
        if let Some(owner) = page.upgrade() {
            cx.observe_in(&owner, w, |d, owner, w, cx| {
                let p = owner.read(cx);
                if d.waiting && p.busy.is_none() {
                    d.waiting = false;
                    if p.error.is_none() {
                        w.close_dialog(cx);
                    }
                }
                cx.notify();
            })
            .detach();
        }
        Self {
            page,
            waiting: false,
        }
    }
}
impl Render for Templates {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.page.upgrade();
        let busy = page.as_ref().and_then(|p| p.read(cx).busy.clone());
        let mut body = div()
            .id("automation-template-dialog")
            .test_support()
            .flex()
            .flex_col()
            .gap_2();
        for &template in TEMPLATES {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .rounded_xl()
                    .border_1()
                    .border_color(cx.theme().border)
                    .p_3()
                    .child(
                        div()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(text(template.id)),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(cx.theme().muted_foreground)
                                    .child(text(&format!("schedule.{}", template.id))),
                            ),
                    )
                    .child(
                        Button::new(SharedString::from(format!(
                            "automation-template-create-{}",
                            template.id
                        )))
                        .label(text(if busy.as_deref() == Some(template.id) {
                            "saving"
                        } else {
                            "save"
                        }))
                        .disabled(busy.is_some())
                        .on_click(cx.listener(move |d, _, w, cx| {
                            if d.waiting {
                                return;
                            }
                            if let Some(p) = d.page.upgrade() {
                                if p.read(cx).busy.is_some() {
                                    return;
                                }
                                d.waiting = true;
                                p.update(cx, |p, cx| p.create_template(template, w, cx));
                                cx.notify();
                            }
                        })),
                    ),
            );
        }
        if let Some(error) = page.as_ref().and_then(|p| p.read(cx).error.clone()) {
            body = body.child(
                div()
                    .text_size(px(12.))
                    .text_color(cx.theme().danger)
                    .child(error),
            );
        }
        body.child(
            div()
                .pt_1()
                .text_size(px(12.))
                .text_color(cx.theme().muted_foreground)
                .child(text("expires")),
        )
    }
}
