use crate::{
    features::shortcuts::{self, Bindings, CATALOG},
    plugins::settings::{controls as ui, copy},
};
use gpui_kit::{
    base::Disableable,
    component::{
        button::Button,
        input::{Input, InputState},
        ActiveTheme, Sizable,
    },
    prelude::*,
    *,
};
pub struct ShortcutsPage {
    query: Entity<InputState>,
    pub(super) busy: bool,
}
impl ShortcutsPage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        shortcuts::load(w, cx);
        let query = cx.new(|cx| InputState::new(w, cx).placeholder("搜索快捷键"));
        cx.observe(&query, |_, _, cx| cx.notify()).detach();
        Self { query, busy: false }
    }
}
impl Render for ShortcutsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.query.read(cx).value().to_lowercase();
        let b = cx.global::<Bindings>().clone();
        let mut count = 0;
        let mut list = ui::card(cx).child(ui::row(
            copy::text("settings.shortcuts.command"),
            "",
            div()
                .w(px(300.))
                .child(copy::text("settings.shortcuts.keybinding")),
            cx,
        ));
        for def in CATALOG.iter() {
            let name = if def.id == "openCanvas" {
                copy::text("chatView.tools.canvas")
            } else {
                copy::text(&format!("settings.shortcuts.{}", def.id))
            };
            let desc = copy::text(&format!("settings.shortcuts.{}Desc", def.id));
            let slots = b.slots(&def.id);
            if !format!(
                "{name} {desc} {}",
                slots
                    .iter()
                    .flatten()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" ")
            )
            .to_lowercase()
            .contains(query.trim())
            {
                continue;
            }
            count += 1;
            let mut keys = div().w(px(300.)).flex().flex_wrap().gap_2();
            for (slot, value) in slots.into_iter().enumerate() {
                let id = def.id.clone();
                keys = keys.child(
                    arc_controls::ShortcutRecorder::new(
                        format!("shortcut-{}-{slot}", def.id),
                        name.clone(),
                    )
                    .hide_label(true)
                    .value(value.map(Into::into))
                    .reset_value(def.keys.get(slot).cloned().map(Into::into))
                    .warn_reserved(false)
                    .require_modifier(false)
                    .placeholder("未指定")
                    .width(px(140.))
                    .disabled(!shortcuts::supported(&def.id) || !b.loaded || self.busy)
                    .on_value_change(cx.listener(
                        move |p, value: &Option<SharedString>, w, cx| {
                            p.save_binding(
                                &id,
                                slot,
                                value.as_ref().map(ToString::to_string),
                                w,
                                cx,
                            );
                        },
                    )),
                );
            }
            list = list.child(ui::row(name, desc, keys, cx));
        }
        if count == 0 {
            list = list.child(
                div()
                    .p_6()
                    .text_color(cx.theme().muted_foreground)
                    .child("没有找到匹配的快捷键"),
            );
        }
        ui::page("shortcuts-page", "键盘快捷键", cx).child(
            ui::body()
                .when(!b.loaded, |d| {
                    d.child(
                        Button::new("shortcuts-reload")
                            .outline()
                            .label("重试加载快捷键")
                            .disabled(b.loading)
                            .on_click(cx.listener(|_, _, w, cx| shortcuts::load(w, cx))),
                    )
                })
                .child(
                    div()
                        .id("shortcuts-search")
                        .test_support()
                        .child(Input::new(&self.query).small().focus_bordered(false)),
                )
                .child(list),
        )
    }
}
