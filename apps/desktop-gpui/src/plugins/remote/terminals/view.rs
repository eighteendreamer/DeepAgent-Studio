use super::*;
use crate::backend::terminal::State;
use crate::features::terminal::layout::{Axis, Direction, MAX_PANES, MAX_TABS};
use arc_controls::{Button, ButtonSize, ButtonVariant};
use arc_gpui::ui::{ContextMenu, ContextMenuItem};
use gpui_kit::{assets::IconName, component::ActiveTheme};
#[derive(Clone)]
struct TabDrag {
    tab: String,
    workspace: EntityId,
    label: String,
}
impl Render for TabDrag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_1()
            .rounded(px(6.))
            .bg(cx.theme().secondary)
            .child(self.label.clone())
    }
}
impl Workspace {
    fn menu(&self, id: &str, cx: &Context<Self>) -> ContextMenu {
        let locked = self.busy || !self.ready || self.retired || self.prompt.is_some();
        let mut items = vec![];
        let owner = cx.entity().downgrade();
        let target = id.to_string();
        items.push(
            ContextMenuItem::new("new", "新建终端标签")
                .icon(IconName::Plus)
                .disabled(locked || self.tabs.len() >= MAX_TABS)
                .on_select(move |_, w, cx| {
                    let _ = owner.update(cx, |p, cx| {
                        p.focus_tab(&target, w, cx);
                        p.add(None, w, cx);
                    });
                }),
        );
        for (key, label, direction) in [
            ("left", "向左分栏", Direction::Left),
            ("right", "向右分栏", Direction::Right),
            ("top", "向上分栏", Direction::Top),
            ("bottom", "向下分栏", Direction::Bottom),
        ] {
            let owner = cx.entity().downgrade();
            let target = id.to_string();
            items.push(
                ContextMenuItem::new(key, label)
                    .disabled(
                        locked
                            || self.tabs.len() >= MAX_TABS
                            || self.layout.panes().len() >= MAX_PANES,
                    )
                    .on_select(move |_, w, cx| {
                        let _ = owner.update(cx, |p, cx| {
                            p.focus_tab(&target, w, cx);
                            p.add(Some(direction), w, cx);
                        });
                    }),
            );
        }
        if self.saved.is_some() {
            let owner = cx.entity().downgrade();
            items.push(
                ContextMenuItem::new("restore", "恢复已保存布局")
                    .disabled(
                        locked
                            || self
                                .tabs
                                .values()
                                .any(|v| v.read(cx).state() == State::Locked),
                    )
                    .on_select(move |_, w, cx| {
                        let _ = owner.update(cx, |p, cx| p.open_prompt(Prompt::Restore, w, cx));
                    }),
            );
        }
        if let Some(view) = self.tabs.get(id) {
            let state = view.read(cx).state();
            let view = view.clone();
            items.push(
                ContextMenuItem::new(
                    "lock",
                    if state == State::Locked {
                        "解锁终端"
                    } else {
                        "锁定终端"
                    },
                )
                .disabled(self.busy || !matches!(state, State::Running | State::Locked))
                .on_select(move |_, w, cx| view.update(cx, |p, cx| p.request_lock(w, cx))),
            );
            if state == State::ControlLost {
                let view = self.tabs[id].clone();
                items.push(
                    ContextMenuItem::new("takeover", "接管输入").on_select(move |_, w, cx| {
                        view.update(cx, |p, cx| p.request_takeover(w, cx))
                    }),
                );
            }
            if self.tabs[id].read(cx).stopped() {
                let owner = cx.entity().downgrade();
                let target = id.to_string();
                items.push(
                    ContextMenuItem::new("reopen", "重新打开终端")
                        .disabled(locked)
                        .on_select(move |_, w, cx| {
                            let _ = owner.update(cx, |p, cx| p.reopen(&target, w, cx));
                        }),
                );
            }
        }
        let owner = cx.entity().downgrade();
        let target = id.to_string();
        items.push(
            ContextMenuItem::new("close", "关闭终端标签")
                .icon(IconName::X)
                .destructive(true)
                .disabled(locked)
                .on_select(move |_, w, cx| {
                    let _ = owner.update(cx, |p, cx| p.request_close(target.clone(), w, cx));
                }),
        );
        ContextMenu::new(format!("terminal-menu-{id}"))
            .label("终端菜单")
            .items(items)
            .child(
                div()
                    .id(format!("terminal-menu-trigger-{id}"))
                    .test_support()
                    .h(px(28.))
                    .px_2()
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .child("⋯"),
            )
    }
    fn pane(&self, id: &str, tabs: &[String], active: &str, cx: &Context<Self>) -> AnyElement {
        let pane = id.to_string();
        let workspace = cx.entity_id();
        let busy = self.busy || !self.ready || self.prompt.is_some();
        let header = div()
            .flex()
            .items_center()
            .gap_1()
            .h(px(32.))
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .id(format!("terminal-tabs-{id}"))
                    .overflow_x_scroll()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .children(
                        tabs.iter()
                            .filter_map(|tab| self.specs.iter().find(|s| &s.id == tab))
                            .map(|spec| {
                                let tab = spec.id.clone();
                                let pane = pane.clone();
                                let before = tab.clone();
                                let close = tab.clone();
                                let drag = TabDrag {
                                    tab: tab.clone(),
                                    workspace,
                                    label: spec.name.clone(),
                                };
                                let tab_view = self.tabs[&tab].read(cx);
                                let state = tab_view.state();
                                let label = format!(
                                    "{}{}{}",
                                    spec.name,
                                    if state == State::Locked {
                                        " · 锁定"
                                    } else {
                                        ""
                                    },
                                    if tab_view.stopped() {
                                        " · 已结束"
                                    } else {
                                        ""
                                    }
                                );
                                div()
                                    .id(format!("terminal-tab-{}", spec.id))
                                    .test_support()
                                    .role(Role::Tab)
                                    .aria_label(spec.name.clone())
                                    .h(px(28.))
                                    .rounded(px(5.))
                                    .px_2()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .border_1()
                                    .border_color(cx.theme().border)
                                    .cursor_pointer()
                                    .flex_shrink_0()
                                    .when(spec.id == active, |d| d.bg(cx.theme().secondary))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |p, _, w, cx| p.focus_tab(&tab, w, cx)),
                                    )
                                    .when(!busy, |d| {
                                        d.on_drag(drag, |drag, _, _, cx| cx.new(|_| drag.clone()))
                                    })
                                    .on_drop(cx.listener(move |p, drag: &TabDrag, w, cx| {
                                        if drag.workspace == cx.entity_id() {
                                            p.move_tab(&drag.tab, &pane, Some(&before), w, cx);
                                            cx.stop_propagation();
                                        }
                                    }))
                                    .child(div().max_w(px(160.)).truncate().child(label))
                                    .child(
                                        div()
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation()
                                            })
                                            .child(
                                                Button::new(format!(
                                                    "terminal-tab-close-{}",
                                                    spec.id
                                                ))
                                                .variant(ButtonVariant::Ghost)
                                                .size(ButtonSize::Sm)
                                                .icon(IconName::X)
                                                .accessibility_label(format!("关闭 {}", spec.name))
                                                .disabled(busy)
                                                .on_click(cx.listener(move |p, _, w, cx| {
                                                    cx.stop_propagation();
                                                    p.request_close(close.clone(), w, cx);
                                                })),
                                            ),
                                    )
                            }),
                    ),
            )
            .when(!tabs.is_empty(), |d| d.child(self.menu(active, cx)))
            .child(
                Button::new(format!("terminal-new-{id}"))
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .icon(IconName::Plus)
                    .accessibility_label("新建终端标签")
                    .disabled(busy || self.tabs.len() >= MAX_TABS)
                    .on_click({
                        let active = active.to_string();
                        cx.listener(move |p, _, w, cx| {
                            p.focus_tab(&active, w, cx);
                            p.add(None, w, cx);
                        })
                    }),
            );
        let pane = id.to_string();
        div()
            .id(format!("terminal-pane-{id}"))
            .test_support()
            .size_full()
            .min_w_0()
            .min_h_0()
            .relative()
            .flex()
            .flex_col()
            .border_1()
            .border_color(if self.layout.pane_for(&self.focused) == Some(id) {
                cx.theme().muted_foreground
            } else {
                cx.theme().border
            })
            .on_drop(cx.listener(move |p, drag: &TabDrag, w, cx| {
                if drag.workspace == cx.entity_id() {
                    p.move_tab(&drag.tab, &pane, None, w, cx);
                    cx.stop_propagation();
                }
            }))
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .when_some(self.tabs.get(active).cloned(), |d, view| d.child(view))
                    .when(tabs.is_empty(), |d| {
                        d.child(
                            div()
                                .id("terminal-empty")
                                .test_support()
                                .p_4()
                                .text_sm()
                                .child("暂无终端，点击 + 新建"),
                        )
                    }),
            )
            .into_any_element()
    }
    fn tree(&mut self, node: &Node, cx: &mut Context<Self>) -> AnyElement {
        match node {
            Node::Pane { id, tabs, active } => self.pane(id, tabs, active, cx),
            Node::Split {
                id,
                axis,
                ratio,
                first,
                second,
            } => {
                let state = self
                    .splits
                    .entry(id.clone())
                    .or_insert_with(|| cx.new(arc_resizable::ResizableState::new))
                    .clone();
                let first_view = self.tree(first, cx);
                let second_view = self.tree(second, cx);
                let owner = cx.entity().downgrade();
                let split = id.clone();
                let mut group = arc_resizable::ResizablePanels::new(format!("terminal-split-{id}"))
                    .fill()
                    .with_state(&state)
                    .panel(
                        arc_resizable::ResizablePanel::new(
                            first.id().to_string(),
                            "终端分栏",
                            ratio * 100.,
                            first_view,
                        )
                        .min_size(96.),
                    )
                    .panel(
                        arc_resizable::ResizablePanel::new(
                            second.id().to_string(),
                            "终端分栏",
                            (1. - ratio) * 100.,
                            second_view,
                        )
                        .min_size(96.),
                    )
                    .on_layout_change(move |shares, w, cx| {
                        if let Some(first) = shares.first() {
                            let _ = owner.update(cx, |p, cx| {
                                if p.layout.ratio(&split, *first / 100.) {
                                    p.schedule_save(w, cx);
                                }
                            });
                        }
                    });
                if *axis == Axis::Vertical {
                    group = group.vertical();
                }
                group.into_any_element()
            }
        }
    }
}
impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let node = self.layout.clone();
        let content = self.tree(&node, cx);
        div()
            .id("remote-terminal-workspace")
            .test_support()
            .size_full()
            .min_w_0()
            .min_h_0()
            .relative()
            .flex()
            .flex_col()
            .when_some(self.error.as_ref(), |d, e| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(e.clone()),
                )
                .when(!self.ready, |d| {
                    d.child(
                        Button::new("terminal-layout-retry")
                            .variant(ButtonVariant::Secondary)
                            .size(ButtonSize::Sm)
                            .label("重新读取布局")
                            .disabled(self.loading)
                            .on_click(cx.listener(|p, _, w, cx| p.read_layout(w, cx))),
                    )
                })
            })
            .child(div().flex_1().min_h_0().child(content))
            .when(self.prompt.is_some(), |d| d.child(self.dialog(cx)))
    }
}
