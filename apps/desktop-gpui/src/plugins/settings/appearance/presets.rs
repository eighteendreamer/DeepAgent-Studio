use super::{
    dialogs::{self, Operation},
    view::AppearancePage,
};
use crate::theme;
use arc_ui::{
    Button, ButtonSize, ButtonVariant, MorphSearchable, MorphSelect, MorphSelectAlign,
    MorphSelectOption,
};
use gpui_kit::{prelude::*, *};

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
        let editable = preset.filter(|p| p.source != "builtin").cloned();
        let palette = value.palette(v);
        let mut options = value
            .presets()
            .filter(|p| p.variants.contains_key(&v))
            .map(|p| MorphSelectOption::new(p.id.clone(), p.name.clone()))
            .collect::<Vec<_>>();
        if editable.is_some() {
            options.extend([
                MorphSelectOption::new("__rename", "重命名"),
                MorphSelectOption::new("__delete", "删除"),
            ]);
        }
        let selector = MorphSelect::new("appearance-presets", "主题方案")
            .hide_label(true)
            .value(selected.clone())
            .placeholder(label)
            .options(options)
            .disabled(disabled)
            .panel_width(260.)
            .max_list_height(330.)
            .align(MorphSelectAlign::End)
            .searchable(MorphSearchable::Disabled)
            .on_value_change(cx.listener(move |p, key: &SharedString, w, cx| {
                if let Some(preset) = &editable {
                    let operation = match key.as_ref() {
                        "__rename" => {
                            Some(Operation::Rename(preset.id.clone(), preset.name.clone()))
                        }
                        "__delete" => Some(Operation::Delete(preset.id.clone())),
                        _ => None,
                    };
                    if let Some(operation) = operation {
                        dialogs::open(p.theme.clone(), operation, w, cx);
                        return;
                    }
                }
                p.change(w, cx, |s, v| s.select(v, key));
            }));
        let mut actions = div().flex().items_center().gap_2().flex_wrap();
        if selected.starts_with("custom-") {
            actions = actions.child(
                Button::new("appearance-save-preset")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .label("保存为方案")
                    .anchors_layer(true)
                    .disabled(disabled)
                    .on_click(cx.listener(|p, _, w, cx| {
                        dialogs::open(p.theme.clone(), Operation::Save, w, cx)
                    })),
            );
        }
        actions
            .child(
                Button::new("appearance-import")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .label("导入")
                    .anchors_layer(true)
                    .disabled(disabled)
                    .on_click(cx.listener(|p, _, w, cx| {
                        dialogs::open(p.theme.clone(), Operation::Import, w, cx)
                    })),
            )
            .child(
                Button::new("appearance-copy")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .label(if self.copied {
                        "已复制"
                    } else {
                        "复制主题"
                    })
                    .disabled(disabled)
                    .on_click(cx.listener(|p, _, w, cx| p.copy_theme(w, cx))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div().flex().children(
                            [&palette.background, &palette.foreground, &palette.accent]
                                .into_iter()
                                .map(|c| div().size(px(12.)).rounded_full().bg(theme::color(c))),
                        ),
                    )
                    .child(selector),
            )
    }
}
