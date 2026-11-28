use super::{
    dialogs::{self, Operation},
    view::AppearancePage,
};
use crate::theme;
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        menu::{DropdownMenu, PopupMenuItem},
    },
    prelude::*,
    *,
};
impl AppearancePage {
    pub(super) fn preset_controls(&self, cx: &mut Context<Self>) -> Div {
        let value = self.value(cx);
        let v = value.variant(theme::system_dark(cx));
        let disabled = self.disabled(cx);
        let selected = value.selected_preset_ids[&v].clone();
        let preset = value.presets().find(|p| p.id == selected);
        let label = preset
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "自定义".into());
        let is_custom = selected.starts_with("custom-");
        let page = cx.entity().downgrade();
        let presets = value
            .presets()
            .filter(|p| p.variants.contains_key(&v))
            .cloned()
            .collect::<Vec<_>>();
        let menu = Button::new("appearance-presets")
            .outline()
            .label(label)
            .disabled(disabled)
            .dropdown_menu(move |mut menu, _, _| {
                for preset in &presets {
                    let id = preset.id.clone();
                    let owner = page.clone();
                    let p = &preset.variants[&v];
                    let swatches = [p.accent.clone(), p.background.clone(), p.foreground.clone()];
                    let name = preset.name.clone();
                    menu = menu.item(
                        PopupMenuItem::element(move |_, _| {
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_4()
                                .child(name.clone())
                                .child(div().flex().gap_1().children(swatches.iter().map(|c| {
                                    div()
                                        .size(px(10.))
                                        .rounded_full()
                                        .border_1()
                                        .border_color(rgba(0x80808066))
                                        .bg(theme::color(c))
                                })))
                        })
                        .checked(id == selected)
                        .on_click(move |_, w, cx| {
                            let _ =
                                owner.update(cx, |p, cx| p.change(w, cx, |s, v| s.select(v, &id)));
                        }),
                    );
                }
                menu
            });
        let mut actions = div().flex().items_center().gap_2().flex_wrap();
        if is_custom {
            actions = actions.child(
                Button::new("appearance-save-preset")
                    .ghost()
                    .label("保存为方案")
                    .disabled(disabled)
                    .on_click(cx.listener(|p, _, w, cx| {
                        dialogs::open(p.theme.clone(), Operation::Save, w, cx)
                    })),
            );
        }
        actions = actions
            .child(
                Button::new("appearance-import")
                    .ghost()
                    .label("导入")
                    .disabled(disabled)
                    .on_click(cx.listener(|p, _, w, cx| {
                        dialogs::open(p.theme.clone(), Operation::Import, w, cx)
                    })),
            )
            .child(
                Button::new("appearance-copy")
                    .ghost()
                    .label(if self.copied {
                        "已复制"
                    } else {
                        "复制主题"
                    })
                    .disabled(disabled)
                    .on_click(cx.listener(|p, _, w, cx| p.copy_theme(w, cx))),
            )
            .child(menu);
        if let Some(preset) = preset.filter(|p| p.source != "builtin") {
            let id = preset.id.clone();
            let name = preset.name.clone();
            let delete_id = id.clone();
            actions = actions
                .child(
                    Button::new("appearance-rename")
                        .ghost()
                        .label("重命名")
                        .disabled(disabled)
                        .on_click(cx.listener(move |p, _, w, cx| {
                            dialogs::open(
                                p.theme.clone(),
                                Operation::Rename(id.clone(), name.clone()),
                                w,
                                cx,
                            )
                        })),
                )
                .child(
                    Button::new("appearance-delete")
                        .ghost()
                        .label("删除")
                        .disabled(disabled)
                        .on_click(cx.listener(move |p, _, w, cx| {
                            dialogs::open(
                                p.theme.clone(),
                                Operation::Delete(delete_id.clone()),
                                w,
                                cx,
                            )
                        })),
                );
        }
        actions
    }
}
