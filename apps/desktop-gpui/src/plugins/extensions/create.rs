use super::view::ExtensionsPage;
use crate::backend::{self, plugins};
use arc_controls::{Button, ButtonVariant};
use deepagent_app_core::CreatePluginDraftDto;
use gpui_kit::{
    component::{
        input::{Input, InputState, Textarea, TextareaState},
        ActiveTheme, WindowExt,
    },
    prelude::*,
    *,
};
use std::cell::Cell;

pub(super) fn open(page: WeakEntity<ExtensionsPage>, w: &mut Window, cx: &mut App) {
    let editor = cx.new(|cx| Create::new(page, w, cx));
    let first = Cell::new(true);
    w.open_dialog(cx, move |d, w, cx| {
        if first.replace(false) {
            editor.read(cx).name.focus_handle(cx).focus(w, cx);
        }
        crate::theme::dialog(d, cx)
            .centered()
            .title("创建插件")
            .width(px(520.))
            .overlay_closable(false)
            .keyboard(!editor.read(cx).busy)
            .close_button(!editor.read(cx).busy)
            .child(editor.clone())
    });
}
struct Create {
    page: WeakEntity<ExtensionsPage>,
    name: Entity<InputState>,
    description: Entity<TextareaState>,
    directory: Entity<InputState>,
    category: Entity<InputState>,
    busy: bool,
    error: Option<String>,
}
impl Create {
    fn new(page: WeakEntity<ExtensionsPage>, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(w, cx).placeholder("office-helper"));
        let description = cx.new(|cx| {
            TextareaState::new(w, cx).placeholder("这个插件提供哪些技能、命令、MCP 或 hooks")
        });
        let directory = cx.new(|cx| InputState::new(w, cx).placeholder("office-helper"));
        let category = cx.new(|cx| InputState::new(w, cx).default_value("Developer Tools"));
        for input in [&name, &directory, &category] {
            cx.observe(input, |_, _, cx| cx.notify()).detach();
        }
        cx.observe(&description, |_, _, cx| cx.notify()).detach();
        Self {
            page,
            name,
            description,
            directory,
            category,
            busy: false,
            error: None,
        }
    }
    fn submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.name.read(cx).value().trim().is_empty() {
            return;
        }
        let draft = CreatePluginDraftDto {
            name: self.name.read(cx).value().to_string(),
            description: Some(self.description.read(cx).value().to_string()),
            directory: Some(self.directory.read(cx).value().to_string())
                .filter(|s| !s.trim().is_empty()),
            category: Some(self.category.read(cx).value().to_string()),
        };
        self.busy = true;
        self.error = None;
        backend::run(
            w,
            cx,
            move |s| plugins::create(s, draft),
            |d, result, w, cx| {
                d.busy = false;
                match result {
                    Ok(plugin) => {
                        let _ = d.page.update(cx, |p, cx| {
                            p.origin = "personal";
                            p.load(w, cx);
                            p.select(plugin.id, w, cx);
                        });
                        w.close_dialog(cx);
                        crate::feedback::success("插件已创建", w, cx);
                    }
                    Err(e) => d.error = Some(e),
                }
            },
        );
        cx.notify();
    }
}
impl Render for Create {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .id("plugin-create-dialog")
            .test_support()
            .flex()
            .flex_col()
            .gap_4()
            .text_size(px(13.));
        body = body
            .child(
                div().child(div().mb_2().child("名称")).child(
                    div().id("plugin-create-name").test_support().child(
                        Input::new(&self.name)
                            .aria_label("名称")
                            .focus_bordered(false)
                            .disabled(self.busy),
                    ),
                ),
            )
            .child(
                div().child(div().mb_2().child("说明")).child(
                    Textarea::new(&self.description)
                        .h(px(88.))
                        .appearance(false)
                        .border_1()
                        .border_color(cx.theme().border)
                        .rounded_md()
                        .p_3()
                        .disabled(self.busy),
                ),
            );
        for (id, label, input) in [
            ("plugin-create-directory", "目录", &self.directory),
            ("plugin-create-category", "分类", &self.category),
        ] {
            body = body.child(
                div().child(div().mb_2().child(label)).child(
                    div().id(id).test_support().child(
                        Input::new(input)
                            .aria_label(label)
                            .focus_bordered(false)
                            .disabled(self.busy),
                    ),
                ),
            );
        }
        if let Some(error) = &self.error {
            body = body.child(div().text_color(cx.theme().danger).child(error.clone()));
        }
        body.child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("plugin-create-cancel")
                        .variant(ButtonVariant::Secondary)
                        .label("取消")
                        .disabled(self.busy)
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                )
                .child(
                    Button::new("plugin-create-submit")
                        .label("创建")
                        .loading(self.busy)
                        .disabled(self.name.read(cx).value().trim().is_empty())
                        .on_click(cx.listener(|d, _, w, cx| d.submit(w, cx))),
                ),
        )
    }
}
