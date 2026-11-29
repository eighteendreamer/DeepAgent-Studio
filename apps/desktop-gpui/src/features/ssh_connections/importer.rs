use super::{fields as f, form, view::ConnectionManager};
use arc_controls::{Button, ButtonVariant};
use deepagent_ssh::*;
use gpui_kit::{
    component::input::{InputEvent, InputState},
    prelude::*,
    *,
};
pub(super) fn open(
    parent: WeakEntity<ConnectionManager>,
    dialogs: Entity<super::dialogs::Dialogs>,
    w: &mut Window,
    cx: &mut App,
) {
    let editor = cx.new(|cx| Importer::new(parent, dialogs.clone(), w, cx));
    let guard = editor.clone();
    let mut spec = super::dialogs::Spec::new("导入 OpenSSH 配置", 460.);
    spec.busy = std::rc::Rc::new(move |cx| guard.read(cx).busy);
    dialogs.update(cx, |p, cx| p.push(editor, spec, w, cx));
}
pub(super) struct Importer {
    dialogs: Entity<super::dialogs::Dialogs>,
    aliases: Vec<String>,
    path: Entity<InputState>,
    alias: Entity<InputState>,
    preview: Option<SshConfigImportPreview>,
    busy: bool,
    error: Option<String>,
    parent: WeakEntity<ConnectionManager>,
}
impl Importer {
    fn new(
        parent: WeakEntity<ConnectionManager>,
        dialogs: Entity<super::dialogs::Dialogs>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let path = cx.new(|cx| InputState::new(w, cx).placeholder("~/.ssh/config"));
        let alias = f::input("", false, w, cx);
        for input in [&path, &alias] {
            cx.subscribe(input, |p, input, event, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                p.preview = None;
                if input.entity_id() == p.path.entity_id() {
                    p.aliases.clear();
                }
                p.error = None;
                cx.notify();
            })
            .detach();
        }
        Self {
            dialogs,
            aliases: Vec::new(),
            path,
            alias,
            preview: None,
            busy: false,
            error: None,
            parent,
        }
    }
    fn preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.preview = None;
        let path = f::optional(&self.path, cx);
        let alias = f::optional(&self.alias, cx);
        crate::backend::run(
            w,
            cx,
            move |s| {
                s.async_runtime
                    .block_on(preview_ssh_config(
                        path,
                        alias,
                        SshConfigOverrides::default(),
                    ))
                    .map_err(|e| e.to_string())
            },
            |p, r, w, cx| {
                p.busy = false;
                match r {
                    Ok(v) => {
                        p.aliases = v.aliases.clone();
                        p.preview = Some(v);
                        p.error = None;
                    }
                    Err(e) => {
                        crate::feedback::error(e.clone(), w, cx);
                        p.error = Some(e);
                    }
                }
            },
        );
        cx.notify();
    }
}
impl Render for Importer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = f::card(cx)
            .p(px(12.))
            .flex()
            .flex_col()
            .gap_3()
            .child(f::path("导入 OpenSSH 配置", &self.path, self.busy, cx))
            .child(f::field("Host 别名", &self.alias, self.busy))
            .child(
                Button::new("ssh-import-preview")
                    .variant(ButtonVariant::Secondary)
                    .label(if self.busy {
                        "解析中…"
                    } else {
                        "预览配置"
                    })
                    .disabled(self.busy)
                    .on_click(cx.listener(|p, _, w, cx| p.preview(w, cx))),
            );
        if !self.aliases.is_empty() {
            body = body.child(f::dropdown(
                "ssh-import-alias-select",
                f::value(&self.alias, cx),
                self.aliases
                    .iter()
                    .map(|a| (a.clone(), a.clone()))
                    .collect(),
                self.busy,
                cx,
                |p, v, w, cx| {
                    p.alias.update(cx, |s, cx| s.set_value(v, w, cx));
                    p.preview = None;
                    cx.notify();
                },
            ));
        }
        if let Some(preview) = &self.preview {
            if let Some(connection) = &preview.connection {
                let connection = connection.clone();
                body = body
                    .child(format!(
                        "{}@{}:{} · {} 个身份文件{}",
                        connection.target.username,
                        connection.target.host,
                        connection.target.port,
                        connection.target.identity_files.len(),
                        if connection.jump.is_some() {
                            " · 经过 SSH 跳板"
                        } else {
                            ""
                        }
                    ))
                    .child(format!(
                        "IdentityFile：{}",
                        if connection.target.identity_files.is_empty() {
                            "—".into()
                        } else {
                            connection.target.identity_files.join(" · ")
                        }
                    ))
                    .child(format!(
                        "ProxyJump：{}",
                        connection
                            .jump
                            .as_ref()
                            .map(|j| format!(
                                "{}@{}:{} · {}",
                                j.username,
                                j.host,
                                j.port,
                                j.identity_files.join(" · ")
                            ))
                            .unwrap_or_else(|| "—".into())
                    ))
                    .child(
                        Button::new("ssh-import-apply")
                            .variant(ButtonVariant::Primary)
                            .label("应用到新建表单")
                            .disabled(self.busy)
                            .on_click(cx.listener(move |p, _, w, cx| {
                                p.dialogs.update(cx, |d, cx| d.dismiss(w, cx));
                                form::open_imported(
                                    connection.clone(),
                                    p.parent.clone(),
                                    p.dialogs.clone(),
                                    w,
                                    cx,
                                );
                            })),
                    );
            }
            if preview.connection.is_none() && preview.aliases.is_empty() {
                body = body.child("未找到可导入的 Host 别名");
            }
        }
        if let Some(e) = &self.error {
            body = body.child(e.clone());
        }
        body
    }
}
