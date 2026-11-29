use super::view::ExtensionsPage;
use crate::backend::{self, plugins};
use arc_controls::{Button, ButtonVariant};
use deepagent_app_core::{plugin_service::PluginDependentDto, PluginDto, PluginSummaryDto};
use gpui_kit::{
    component::{ActiveTheme, WindowExt},
    prelude::*,
    *,
};

#[derive(Clone)]
pub(super) struct Target {
    pub id: String,
    pub name: String,
    pub origin: String,
    pub enabled: bool,
    pub required_by: Vec<PluginDependentDto>,
}
impl From<PluginSummaryDto> for Target {
    fn from(p: PluginSummaryDto) -> Self {
        Self {
            id: p.id,
            name: p.display_name,
            origin: p.origin,
            enabled: p.enabled,
            required_by: p.required_by,
        }
    }
}
impl From<PluginDto> for Target {
    fn from(p: PluginDto) -> Self {
        Self {
            id: p.id,
            name: p.display_name,
            origin: p.origin,
            enabled: p.enabled,
            required_by: p.required_by,
        }
    }
}
#[derive(Clone, Copy)]
enum Action {
    Set(bool),
    Remove,
}
fn apply(s: &backend::Services, id: &str, action: Action) -> backend::Result<()> {
    match action {
        Action::Set(enabled) => plugins::set_enabled(s, id, enabled).map(|_| ()),
        Action::Remove => plugins::uninstall(s, id),
    }
}
impl ExtensionsPage {
    pub(super) fn toggle(
        &mut self,
        target: impl Into<Target>,
        enabled: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = target.into();
        if self.busy.contains(&target.id) {
            return;
        }
        if !enabled && target.enabled && !target.required_by.is_empty() {
            confirm(target, Action::Set(false), cx.entity().downgrade(), w, cx);
        } else {
            self.mutate(target, Action::Set(enabled), w, cx);
        }
    }
    pub(super) fn remove(
        &mut self,
        target: impl Into<Target>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = target.into();
        if self.busy.contains(&target.id) {
            return;
        }
        if matches!(target.origin.as_str(), "builtin" | "workspace" | "session") {
            self.toggle(target, false, w, cx);
        } else {
            confirm(target, Action::Remove, cx.entity().downgrade(), w, cx);
        }
    }
    fn mutate(&mut self, target: Target, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        self.busy.insert(target.id.clone());
        self.error = None;
        let id = target.id;
        let completed = id.clone();
        backend::run(
            w,
            cx,
            move |s| apply(s, &id, action),
            move |p, r, w, cx| {
                p.busy.remove(&completed);
                match r {
                    Ok(()) => p.load(w, cx),
                    Err(e) => {
                        p.error = Some(e.clone());
                        crate::feedback::error(e, w, cx);
                    }
                }
            },
        );
        cx.notify();
    }
}
fn confirm(
    target: Target,
    action: Action,
    page: WeakEntity<ExtensionsPage>,
    w: &mut Window,
    cx: &mut App,
) {
    let title = format!(
        "{} {}",
        if matches!(action, Action::Remove) {
            "卸载"
        } else {
            "禁用"
        },
        target.name
    );
    let editor = cx.new(|_| Confirmation {
        target,
        action,
        page,
        busy: false,
        error: None,
    });
    w.open_dialog(cx, move |d, _, cx| {
        crate::theme::dialog(d, cx)
            .centered()
            .title(title.clone())
            .width(px(480.))
            .overlay_closable(false)
            .keyboard(!editor.read(cx).busy)
            .close_button(!editor.read(cx).busy)
            .child(editor.clone())
    });
}
struct Confirmation {
    target: Target,
    action: Action,
    page: WeakEntity<ExtensionsPage>,
    busy: bool,
    error: Option<String>,
}
impl Confirmation {
    fn submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let id = self.target.id.clone();
        let action = self.action;
        let _ = self.page.update(cx, |p, cx| {
            p.busy.insert(id.clone());
            cx.notify();
        });
        backend::run(
            w,
            cx,
            move |s| apply(s, &id, action),
            |d, r, w, cx| {
                d.busy = false;
                let _ = d.page.update(cx, |p, cx| {
                    p.busy.remove(&d.target.id);
                    cx.notify();
                });
                match r {
                    Ok(()) => {
                        let _ = d.page.update(cx, |p, cx| {
                            if matches!(d.action, Action::Remove) {
                                p.back(cx);
                            }
                            p.load(w, cx);
                        });
                        w.close_dialog(cx);
                    }
                    Err(e) => d.error = Some(e),
                }
            },
        );
        cx.notify();
    }
}
impl Render for Confirmation {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let removing = matches!(self.action, Action::Remove);
        let mut body = div()
            .id("plugin-confirm-dialog")
            .test_support()
            .flex()
            .flex_col()
            .gap_4()
            .text_size(px(13.))
            .child(if removing {
                "确认卸载这个插件？插件数据将保留。"
            } else {
                "禁用这个插件后，依赖它的已启用插件会失去对应运行时能力。"
            });
        for p in &self.target.required_by {
            body = body.child(
                div()
                    .rounded_lg()
                    .p_3()
                    .bg(cx.theme().muted)
                    .child(p.display_name.clone())
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(cx.theme().muted_foreground)
                            .child(p.id.clone()),
                    ),
            );
        }
        if let Some(e) = &self.error {
            body = body.child(div().text_color(cx.theme().danger).child(e.clone()));
        }
        body.child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("plugin-confirm-cancel")
                        .variant(ButtonVariant::Secondary)
                        .label("取消")
                        .disabled(self.busy)
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                )
                .child(
                    Button::new("plugin-confirm-submit")
                        .variant(ButtonVariant::Danger)
                        .label(if removing {
                            "卸载插件"
                        } else {
                            "禁用插件"
                        })
                        .loading(self.busy)
                        .on_click(cx.listener(|d, _, w, cx| d.submit(w, cx))),
                ),
        )
    }
}
