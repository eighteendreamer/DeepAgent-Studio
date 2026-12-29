pub mod actions;
mod detached_window;
mod more_menu;
mod settings_frame;
mod settings_menu;
mod workspace_frame;

#[cfg(test)]
mod performance_tests;
#[cfg(test)]
pub(crate) mod tests;

use arc_resizable::ResizableState;
use std::collections::HashMap;

use gpui_kit::{
    assets::IconName,
    base::Disableable as _,
    component::{
        button::{Button, ButtonVariants},
        ActiveTheme, Selectable, TitleBar,
    },
    prelude::*,
    *,
};

use crate::plugins::registry::{self, PAGES};

/// Owns the plugin slot and window chrome only; page business stays in plugins.
pub struct DesktopHost {
    pages: HashMap<&'static str, AnyView>,
    active_id: &'static str,
    settings_split: Entity<ResizableState>,
    workspace_split: Entity<ResizableState>,
    canvas_window: Option<AnyWindowHandle>,
    search_focus: FocusHandle,
    remote_return_id: &'static str,
    shortcut_focus: FocusHandle,
}

impl DesktopHost {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::theme::attach(window, cx);
        crate::features::shortcuts::load(window, cx);
        let shortcut_focus = cx.focus_handle();
        shortcut_focus.focus(window, cx);
        Self {
            pages: HashMap::from([(PAGES[0].id, (PAGES[0].mount)(window, cx))]),
            active_id: PAGES[0].id,
            settings_split: cx.new(ResizableState::new),
            workspace_split: cx.new(ResizableState::new),
            canvas_window: None,
            search_focus: cx.focus_handle(),
            remote_return_id: "chat",
            shortcut_focus,
        }
    }

    fn toggle_directory(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = registry::find(self.active_id).expect("active page registered");
        if page.settings_icon.is_some() {
            self.settings_split
                .update(cx, |state, cx| state.toggle(0, cx));
            cx.notify();
        } else if page.workspace_directory {
            self.workspace_split
                .update(cx, |state, cx| state.toggle(0, cx));
            cx.notify();
        } else if let Some(toggle) = page.toggle_directory {
            toggle(&self.pages[&self.active_id], window, cx);
        }
    }

    fn select(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if id == "canvas" {
            if let Some(handle) = self.canvas_window {
                if handle
                    .update(cx, |_, window, _| window.activate_window())
                    .is_ok()
                {
                    return;
                }
                self.canvas_window = None;
            }
            match detached_window::open(id, cx) {
                Ok(handle) => self.canvas_window = Some(handle),
                Err(error) => {
                    eprintln!("Canvas preview window failed: {error}");
                    crate::feedback::error("无法打开画布窗口，请重试。", window, cx);
                }
            }
            return;
        }
        // Re-selecting a retained page must not reset its state or subscriptions.
        if self.active_id == id {
            return;
        }
        if let Some(page) = registry::find(id) {
            if let Some(deactivate) = registry::find(self.active_id).and_then(|p| p.on_deactivate) {
                deactivate(&self.pages[self.active_id], window, cx);
            }
            if id == "remote" {
                self.remote_return_id = self.active_id;
            }
            let retained = self.pages.contains_key(id);
            self.pages
                .entry(id)
                .or_insert_with(|| (page.mount)(window, cx));
            self.active_id = id;
            if retained {
                if let Some(activate) = page.on_activate {
                    activate(&self.pages[id], window, cx);
                    // Activation may change loading flags before the asynchronous reply.
                    // Invalidate this retained slot, not every cached descendant in the window.
                    App::notify(cx, self.pages[id].entity_id());
                }
            }
            cx.notify();
        }
    }

    fn new_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.select("chat", window, cx);
        crate::plugins::chat::prepare_new(&self.pages["chat"], window, cx);
    }

    fn navigation(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("navigation-rail")
            .test_support()
            .w(px(64.))
            .h_full()
            .flex_none()
            .bg(cx.theme().sidebar)
            .flex()
            .flex_col()
            .items_center()
            .py_3()
            .gap_3()
            .child(
                Button::new("nav-chat")
                    .ghost()
                    .icon(IconName::House)
                    .size(px(40.))
                    .selected(self.active_id == "chat")
                    .tooltip(PAGES[0].label)
                    .on_click(cx.listener(|host, _, window, cx| host.select("chat", window, cx))),
            )
            .child(
                Button::new("nav-new")
                    .ghost()
                    .icon(IconName::SquarePen)
                    .size(px(40.))
                    .tooltip("新对话")
                    .on_click(cx.listener(|host, _, window, cx| host.new_chat(window, cx))),
            )
            .child(
                Button::new("nav-search")
                    .ghost()
                    .icon(IconName::Search)
                    .size(px(40.))
                    .tooltip("搜索")
                    .track_focus(&self.search_focus)
                    .on_click(cx.listener(|host, _, window, cx| {
                        host.search_focus.focus(window, cx);
                        crate::features::search::open(window, cx);
                    })),
            )
            .children(
                [
                    ("nav-layers", IconName::Layers, "skills"),
                    ("nav-book", IconName::BookOpen, "knowledge"),
                ]
                .into_iter()
                .map(|(id, icon, route)| {
                    Button::new(id)
                        .ghost()
                        .icon(icon)
                        .size(px(40.))
                        .selected(self.active_id == route)
                        .tooltip(registry::find(route).expect("rail route registered").label)
                        .on_click(
                            cx.listener(move |host, _, window, cx| host.select(route, window, cx)),
                        )
                }),
            )
            .child({
                let host = cx.entity().downgrade();
                more_menu::trigger(self.active_id, move |id, window, cx| {
                    if let Err(error) = host.update(cx, |host, cx| host.select(id, window, cx)) {
                        eprintln!("Overflow navigation failed: {error}");
                    }
                })
            })
            .child(div().flex_1())
            .child(settings_menu::trigger(
                registry::find(self.active_id).is_some_and(|page| page.settings_icon.is_some()),
                cx.listener(|host, _, window, cx| {
                    host.select(
                        registry::settings_pages()
                            .next()
                            .expect("settings page registered")
                            .id,
                        window,
                        cx,
                    )
                }),
            ))
    }
}

impl Render for DesktopHost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active = registry::find(self.active_id).expect("active page registered");
        let page = self.pages[&self.active_id].clone();
        let is_settings = active.settings_icon.is_some();
        let content = if is_settings {
            let host = cx.entity().downgrade();
            settings_frame::SettingsFrame {
                active,
                content: page,
                split: self.settings_split.clone(),
                on_select: std::rc::Rc::new(move |id, window, cx| {
                    if let Err(error) = host.update(cx, |host, cx| host.select(id, window, cx)) {
                        eprintln!("Settings navigation failed: {error}");
                    }
                }),
            }
            .into_any_element()
        } else if active.workspace_directory {
            workspace_frame::render(
                page.into_any_element(),
                &self.workspace_split,
                cx.listener(|host, _, window, cx| host.toggle_directory(window, cx)),
                cx.listener(|host, _, window, cx| host.new_chat(window, cx)),
                cx,
            )
            .into_any_element()
        } else {
            page.into_any_element()
        };
        let root = div()
            .key_context("StudioHost")
            .track_focus(&self.shortcut_focus)
            .on_key_down(cx.listener(|host, event: &KeyDownEvent, w, cx| {
                if let Some(command) = crate::features::shortcuts::command(event, w, cx) {
                    match command.as_str() {
                        "newChat" => host.new_chat(w, cx),
                        "toggleSidebar" => host.toggle_directory(w, cx),
                        "settings" => host.select("settings.usage", w, cx),
                        "keyboardShortcuts" | "showShortcuts" => {
                            host.select("settings.shortcuts", w, cx)
                        }
                        "searchChats" => crate::features::search::open(w, cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                }
            }))
            .on_action(
                cx.listener(|host, _: &actions::ReturnFromRemote, window, cx| {
                    let target = host.remote_return_id;
                    host.select(target, window, cx);
                }),
            )
            .on_action(cx.listener(|host, _: &actions::ComposeAutomation, w, cx| {
                host.new_chat(w, cx);
                crate::plugins::chat::compose_automation(&host.pages["chat"], w, cx);
            }))
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(crate::theme::host_background(cx))
            .font_family(cx.theme().font_family.clone())
            .text_color(cx.theme().foreground)
            .child(crate::theme::wallpaper_layer(cx))
            .child(
                TitleBar::new()
                    .bg(cx.theme().sidebar)
                    .border_b_0()
                    .h(px(40.))
                    .child(
                        div()
                            // Keep native caption hit testing off interactive controls.
                            .occlude()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                Button::new("toggle-directory")
                                    .ghost()
                                    .icon(IconName::PanelLeft)
                                    .tooltip("展开 / 收起左侧边栏")
                                    .disabled(
                                        !is_settings
                                            && !active.workspace_directory
                                            && active.toggle_directory.is_none(),
                                    )
                                    .on_click(cx.listener(|host, _, window, cx| {
                                        host.toggle_directory(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("navigate-back")
                                    .ghost()
                                    .icon(IconName::ArrowLeft)
                                    .disabled(true)
                                    .tooltip("后退（待迁移）"),
                            )
                            .child(
                                Button::new("navigate-forward")
                                    .ghost()
                                    .icon(IconName::ArrowRight)
                                    .disabled(true)
                                    .tooltip("前进（待迁移）"),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(self.navigation(cx))
                    .child(div().flex_1().min_w_0().h_full().child(content)),
            )
            .children(crate::feedback::copy_notification(window, cx));
        crate::performance::frame(self.active_id, root)
    }
}
