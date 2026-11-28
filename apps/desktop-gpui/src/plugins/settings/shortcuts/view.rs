use crate::{
    features::shortcuts::{self, Bindings, CATALOG},
    plugins::settings::{controls as ui, copy},
};
use gpui_kit::{
    base::Disableable,
    component::{
        button::Button,
        input::{Input, InputState},
        ActiveTheme,
    },
    prelude::*,
    *,
};
pub struct ShortcutsPage {
    query: Entity<InputState>,
}
impl ShortcutsPage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        shortcuts::load(w, cx);
        let query = cx.new(|cx| InputState::new(w, cx).placeholder("搜索快捷键"));
        cx.observe(&query, |_, _, cx| cx.notify()).detach();
        Self { query }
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
            let name = copy::text(&format!("settings.shortcuts.{}", def.id));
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
                let title = name.clone();
                keys = keys.child(
                    Button::new(format!("shortcut-{}-{slot}", def.id))
                        .outline()
                        .label(value.as_deref().unwrap_or("未指定").replace(
                            "mod+",
                            if cfg!(target_os = "macos") {
                                "⌘+"
                            } else {
                                "Ctrl+"
                            },
                        ))
                        .disabled(!shortcuts::supported(&def.id) || !b.loaded)
                        .tooltip(if shortcuts::supported(&def.id) {
                            "点击录入快捷键"
                        } else {
                            "此命令尚未接入原生执行"
                        })
                        .on_click(cx.listener(move |_, _, w, cx| {
                            super::recorder::open(id.clone(), slot, title.clone(), w, cx)
                        })),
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
                        .child(Input::new(&self.query)),
                )
                .child(list),
        )
    }
}
