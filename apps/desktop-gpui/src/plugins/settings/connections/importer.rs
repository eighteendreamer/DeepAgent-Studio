use super::{fields as f, form, view::ConnectionsPage};
use deepagent_ssh::*;
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        input::{InputEvent, InputState},
        WindowExt,
    },
    prelude::*,
    *,
};
pub(super) fn open(parent: WeakEntity<ConnectionsPage>, w: &mut Window, cx: &mut App) {
    let editor = cx.new(|cx| Importer::new(parent, w, cx));
    w.open_dialog(cx, move |dialog, _, cx| {
        crate::theme::dialog(dialog, cx)
            .title("导入 SSH 配置")
            .width(px(500.))
            .keyboard(!editor.read(cx).busy)
            .close_button(!editor.read(cx).busy)
            .child(editor.clone())
    });
}
struct Importer {
    path: Entity<InputState>,
    alias: Entity<InputState>,
    preview: Option<SshConfigImportPreview>,
    busy: bool,
    error: Option<String>,
    parent: WeakEntity<ConnectionsPage>,
}
impl Importer {
    fn new(parent: WeakEntity<ConnectionsPage>, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let path = f::input("", false, w, cx);
        let alias = f::input("", false, w, cx);
        for input in [&path, &alias] {
            cx.subscribe(input, |p, _, event, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                p.preview = None;
                p.error = None;
                cx.notify();
            })
            .detach();
        }
        Self {
            path,
            alias,
            preview: None,
            busy: false,
            error: None,
            parent,
        }
    }
    fn preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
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
            |p, r, _, _| {
                p.busy = false;
                match r {
                    Ok(v) => {
                        p.preview = Some(v);
                        p.error = None;
                    }
                    Err(e) => p.error = Some(e),
                }
            },
        );
        cx.notify();
    }
}
impl Render for Importer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(f::path(
                "SSH config 文件（留空使用默认路径）",
                &self.path,
                self.busy,
                cx,
            ))
            .child(f::field("主机别名", &self.alias, self.busy))
            .child(
                Button::new("ssh-import-preview")
                    .outline()
                    .label(if self.busy { "解析中…" } else { "预览" })
                    .disabled(self.busy)
                    .on_click(cx.listener(|p, _, w, cx| p.preview(w, cx))),
            );
        if let Some(preview) = &self.preview {
            for (i, alias) in preview.aliases.iter().enumerate() {
                let alias = alias.clone();
                body = body.child(
                    Button::new(("ssh-import-alias", i))
                        .ghost()
                        .label(alias.clone())
                        .disabled(self.busy)
                        .on_click(cx.listener(move |p, _, w, cx| {
                            p.alias
                                .update(cx, |s, cx| s.set_value(alias.clone(), w, cx));
                            p.preview(w, cx);
                        })),
                );
            }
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
                    .child(
                        Button::new("ssh-import-apply")
                            .primary()
                            .label("应用到新建表单")
                            .disabled(self.busy)
                            .on_click(cx.listener(move |p, _, w, cx| {
                                w.close_dialog(cx);
                                form::open_imported(connection.clone(), p.parent.clone(), w, cx);
                            })),
                    );
            }
        }
        if let Some(e) = &self.error {
            body = body.child(e.clone());
        }
        body.child(
            "仅解析所选文件；不会执行 ProxyCommand、Include 或打开私钥。应用后需检查表单并保存。",
        )
    }
}
