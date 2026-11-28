use super::{
    dialogs::{self, Operation},
    view::AppearancePage,
};
use crate::theme;
use gpui_kit::{
    assets::IconName,
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        menu::{DropdownMenu, PopupMenuItem},
        ActiveTheme, Icon,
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
        let editable = preset.filter(|p| p.source != "builtin").cloned();
        let palette = value.palette(v);
        let colors = [&palette.background, &palette.foreground, &palette.accent];
        let presets = value
            .presets()
            .filter(|p| p.variants.contains_key(&v))
            .cloned()
            .collect::<Vec<_>>();
        let menu = Button::new("appearance-presets")
            .outline()
            .bg(cx.theme().muted)
            .accessibility_label(label.clone())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex().children(
                        colors.into_iter().map(|color| {
                            div().size(px(14.)).rounded_full().bg(theme::color(color))
                        }),
                    ))
                    .child(label),
            )
            .child(Icon::new(IconName::ChevronDown).size(px(14.)))
            .cursor(theme::options::pointer_cursor(cx))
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
                if let Some(preset) = &editable {
                    menu = menu.separator();
                    for (label, operation) in [
                        (
                            "重命名",
                            Operation::Rename(preset.id.clone(), preset.name.clone()),
                        ),
                        ("删除", Operation::Delete(preset.id.clone())),
                    ] {
                        let owner = page.clone();
                        menu = menu.item(PopupMenuItem::new(label).on_click(move |_, w, cx| {
                            let _ = owner.update(cx, |p, cx| {
                                dialogs::open(p.theme.clone(), operation.clone(), w, cx)
                            });
                        }));
                    }
                }
                menu
            });
        let mut actions = div().flex().items_center().gap_2().flex_wrap();
        if is_custom {
            actions = actions.child(
                Button::new("appearance-save-preset")
                    .ghost()
                    .label("保存为方案")
                    .cursor(theme::options::pointer_cursor(cx))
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
                    .cursor(theme::options::pointer_cursor(cx))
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
                    .cursor(theme::options::pointer_cursor(cx))
                    .disabled(disabled)
                    .on_click(cx.listener(|p, _, w, cx| p.copy_theme(w, cx))),
            )
            .child(menu);
        actions
    }
}
