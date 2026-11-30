use super::{model, panel::FilePanel};
use crate::backend::files::FileEndpoint;
use arc_controls::{Button, ButtonSize, ButtonVariant, Select, SelectOption};
use gpui_kit::{
    assets::IconName,
    component::{ActiveTheme, Icon},
    prelude::*,
    *,
};

impl FilePanel {
    fn id(&self, name: &str) -> String {
        format!("{}-{name}", self.side)
    }
    fn button(
        &self,
        id: &'static str,
        label: &'static str,
        icon: IconName,
        disabled: bool,
        handler: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Button {
        Button::new(self.id(id))
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Sm)
            .icon(icon)
            .accessibility_label(label)
            .disabled(disabled)
            .on_click(cx.listener(move |p, _, w, cx| handler(p, w, cx)))
    }
    fn input(
        &self,
        id: &'static str,
        label: &'static str,
        state: &Entity<gpui_kit::component::input::InputState>,
    ) -> AnyElement {
        arc_controls::CompactInput::new(self.id(id), label, state).into_any_element()
    }
    fn endpoint_picker(&self, cx: &Context<Self>) -> AnyElement {
        let query = self.endpoint_search.read(cx).value().to_lowercase();
        let current = model::endpoint_key(&self.endpoint);
        let mut options = vec![SelectOption::new("local", "本地")];
        for c in &self.connections {
            let key = format!("ssh:{}", c.id);
            let label = format!(
                "{} · {}@{}:{}{}",
                c.name,
                c.username,
                c.host,
                c.port,
                if matches!(c.status, deepagent_ssh::SshStatus::Connected) {
                    ""
                } else {
                    " · 未连接"
                }
            );
            if key == current || label.to_lowercase().contains(&query) {
                options.push(SelectOption::new(key, label));
            }
        }
        div()
            .flex()
            .items_center()
            .gap_1()
            .pb_2()
            .min_w_0()
            .child(div().flex_1().min_w_0().child(self.input(
                "endpoint-search",
                "搜索端点",
                &self.endpoint_search,
            )))
            .child(
                div().flex_1().min_w_0().child(
                    Select::new(self.id("endpoint"), "端点")
                        .hide_label(true)
                        .disabled(!self.ready)
                        .value(current)
                        .options(options)
                        .menu_min_width(px(320.))
                        .on_value_change(
                            cx.listener(|p, value: &SharedString, w, cx| p.switch(value, w, cx)),
                        ),
                ),
            )
            .into_any_element()
    }
    fn navigation(&self, cx: &Context<Self>) -> AnyElement {
        let s = self.state();
        let invalid = self.busy || self.error.is_some();
        let parent = self.listing.as_ref().and_then(|l| l.files.parent.clone());
        div()
            .flex()
            .items_center()
            .gap_1()
            .p_1()
            .min_w_0()
            .child(self.button(
                "back",
                "后退",
                IconName::ArrowLeft,
                self.busy || s.index == 0,
                |p, w, cx| p.step(-1, w, cx),
                cx,
            ))
            .child(self.button(
                "forward",
                "前进",
                IconName::ArrowRight,
                self.busy || s.index + 1 >= s.paths.len(),
                |p, w, cx| p.step(1, w, cx),
                cx,
            ))
            .child(self.button(
                "parent",
                "上级",
                IconName::ArrowUp,
                invalid || parent.is_none(),
                move |p, w, cx| {
                    if let Some(path) = &parent {
                        p.load(path.clone(), None, w, cx);
                    }
                },
                cx,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(self.input("path", "目录路径", &self.address)),
            )
            .child(self.button(
                "refresh",
                "刷新目录",
                IconName::RefreshCw,
                self.busy,
                |p, w, cx| p.refresh(w, cx),
                cx,
            ))
            .child(self.button(
                "favorite",
                "收藏目录",
                IconName::Star,
                invalid || self.listing.is_none(),
                |p, w, cx| p.favorite(w, cx),
                cx,
            ))
            .into_any_element()
    }
    fn row(&self, index: usize, cx: &Context<Self>) -> AnyElement {
        let entry = &self.listing.as_ref().unwrap().files.entries[index];
        let selected = self.selected.contains(&entry.path);
        let side = self.side;
        div()
            .id(format!("{side}-file-row-{index}"))
            .test_support()
            .h(px(32.))
            .w_full()
            .flex()
            .items_center()
            .gap_1()
            .px_1()
            .rounded(px(4.))
            .when(selected, |d| d.bg(cx.theme().secondary))
            .child(
                arc_gpui::ui::Checkbox::new(format!("{side}-file-check-{index}"))
                    .accessibility_label(format!("选择 {}", entry.name))
                    .checked(selected)
                    .disabled(self.busy || self.error.is_some())
                    .on_checked_change(cx.listener(move |p, _, _, cx| p.select(index, true, cx))),
            )
            .child(
                div()
                    .id(format!("{side}-file-entry-{index}"))
                    .test_support()
                    .aria_label(entry.name.clone())
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_1()
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, e: &MouseDownEvent, w, cx| {
                            p.list_focus.focus(w, cx);
                            if e.click_count == 2 {
                                p.enter(index, w, cx);
                            } else {
                                p.select(index, e.modifiers.control, cx);
                            }
                        }),
                    )
                    .child(
                        Icon::new(if entry.is_dir {
                            IconName::Folder
                        } else {
                            IconName::File
                        })
                        .size_3p5()
                        .flex_shrink_0(),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(format!(
                        "{}{}",
                        entry.name,
                        if entry.is_symlink { " ↗" } else { "" }
                    )))
                    .when(!entry.is_dir, |d| {
                        d.child(
                            div()
                                .text_size(px(10.))
                                .text_color(cx.theme().muted_foreground)
                                .flex_shrink_0()
                                .child(format!("{} B", entry.size_bytes.as_deref().unwrap_or("?"))),
                        )
                    }),
            )
            .into_any_element()
    }
    fn footer(&self, cx: &Context<Self>) -> AnyElement {
        let disabled = self.selected.is_empty() || self.busy || self.error.is_some();
        div()
            .flex()
            .items_center()
            .gap_1()
            .border_t_1()
            .border_color(cx.theme().border)
            .p_1()
            .flex_shrink_0()
            .child(
                Button::new(self.id("copy-name"))
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .label("复制名称")
                    .disabled(disabled)
                    .on_click(cx.listener(|p, _, _, cx| p.copy(false, cx))),
            )
            .child(
                Button::new(self.id("copy-path"))
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .label("复制路径")
                    .disabled(disabled)
                    .on_click(cx.listener(|p, _, _, cx| p.copy(true, cx))),
            )
            .child(div().flex_1())
            .children(
                [
                    ("properties", "属性", super::PanelAction::Properties),
                    ("extract", "解压", super::PanelAction::Extract),
                    ("editor", "外部编辑", super::PanelAction::Editor),
                ]
                .into_iter()
                .map(|(id, label, action)| {
                    Button::new(self.id(id))
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .label(label)
                        .disabled(
                            disabled
                                || self.selected.len() != 1
                                || self.endpoint == FileEndpoint::Local,
                        )
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(super::Requested(action))))
                }),
            )
            .child(
                div()
                    .id(self.id("count"))
                    .test_support()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!(
                        "{} / {}",
                        self.selected.len(),
                        self.listing.as_ref().map_or(0, |l| l.files.entries.len())
                    )),
            )
            .into_any_element()
    }
}
impl Render for FilePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let saved = self.state();
        let weak = cx.entity().downgrade();
        let count = self.visible.len();
        let disabled = self.busy || self.error.is_some() || self.listing.is_none();
        div()
            .id(self.id("file-panel"))
            .relative()
            .test_support()
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .px_1()
            .when(self.side == "left", |d| d.pr(px(40.)))
            .child(self.endpoint_picker(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded(px(8.))
                    .bg(crate::theme::workspace(cx))
                    .flex()
                    .flex_col()
                    .child(self.navigation(cx))
                    .when(!saved.favorites.is_empty(), |d| {
                        d.child(
                            div()
                                .id(self.id("favorites"))
                                .overflow_x_scroll()
                                .flex()
                                .flex_shrink_0()
                                .px_2()
                                .children(saved.favorites.iter().enumerate().map(|(i, path)| {
                                    let path = path.clone();
                                    Button::new(format!("{}-favorite-path-{i}", self.side))
                                        .variant(ButtonVariant::Ghost)
                                        .size(ButtonSize::Sm)
                                        .label(path.clone())
                                        .on_click(cx.listener(move |p, _, w, cx| {
                                            p.load(path.clone(), None, w, cx)
                                        }))
                                })),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .pb_2()
                            .border_b_1()
                            .border_color(cx.theme().border)
                            .child(div().flex_1().min_w(px(90.)).child(self.input(
                                "filter",
                                "搜索文件",
                                &self.filter,
                            )))
                            .child(
                                Select::new(self.id("sort"), "排序")
                                    .hide_label(true)
                                    .menu_min_width(px(140.))
                                    .width(px(90.))
                                    .value(saved.sort.key())
                                    .options([
                                        SelectOption::new("name", "名称"),
                                        SelectOption::new("size", "大小"),
                                        SelectOption::new("modified", "修改时间"),
                                    ])
                                    .on_value_change(
                                        cx.listener(|p, v: &SharedString, w, cx| p.sort(v, w, cx)),
                                    ),
                            )
                            .child(
                                Button::new(self.id("open-terminal"))
                                    .variant(ButtonVariant::Ghost)
                                    .size(ButtonSize::Sm)
                                    .icon(IconName::SquareTerminal)
                                    .label("在此打开终端")
                                    .disabled(disabled || self.endpoint == FileEndpoint::Local)
                                    .on_click(cx.listener(|p, _, _, cx| p.open_terminal(cx))),
                            ),
                    )
                    .when(self.busy, |d| {
                        d.child(div().px_2().text_xs().child("正在读取目录…"))
                    })
                    .when_some(self.error.clone(), |d, e| {
                        d.child(
                            div()
                                .id(self.id("file-error"))
                                .test_support()
                                .px_2()
                                .py_1()
                                .text_xs()
                                .text_color(cx.theme().danger)
                                .child(e),
                        )
                    })
                    .child(
                        div()
                            .id(self.id("file-list-region"))
                            .test_support()
                            .track_focus(&self.list_focus)
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .on_key_down(cx.listener(Self::key))
                            .when(!self.busy && count == 0 && self.error.is_none(), |d| {
                                d.child(
                                    div()
                                        .id(self.id("empty-directory"))
                                        .test_support()
                                        .px_3()
                                        .py_2()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child("没有匹配的文件"),
                                )
                            })
                            .child(
                                uniform_list(self.id("file-list"), count, move |range, _, cx| {
                                    weak.update(cx, |p, cx| {
                                        range.map(|i| p.row(p.visible[i], cx)).collect::<Vec<_>>()
                                    })
                                    .unwrap_or_default()
                                })
                                .track_scroll(&self.scroll)
                                .flex_1()
                                .min_h_0(),
                            ),
                    )
                    .child(self.footer(cx)),
            )
            .when(self.side == "left", |d| {
                d.child(
                    div()
                        .absolute()
                        .right(px(3.))
                        .top(relative(0.45))
                        .w(px(32.))
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            Button::new("files-copy-right")
                                .variant(ButtonVariant::Secondary)
                                .icon(IconName::ArrowRight)
                                .accessibility_label("向右复制")
                                .on_click(cx.listener(|_, _, _, cx| {
                                    cx.emit(super::Requested(super::PanelAction::CopyRight))
                                })),
                        )
                        .child(
                            Button::new("files-copy-left")
                                .variant(ButtonVariant::Secondary)
                                .icon(IconName::ArrowLeft)
                                .accessibility_label("向左复制")
                                .on_click(cx.listener(|_, _, _, cx| {
                                    cx.emit(super::Requested(super::PanelAction::CopyLeft))
                                })),
                        ),
                )
            })
    }
}
