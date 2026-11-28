use super::{
    credentials::Credentials,
    fields as f,
    options::OptionsForm,
    routing::{policy, Routing},
    view::ConnectionsPage,
};
use deepagent_ssh::*;
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        input::InputState,
        ActiveTheme, WindowExt,
    },
    prelude::*,
    *,
};
use std::{cell::Cell, rc::Rc};
pub(super) struct ConnectionForm {
    id: Option<String>,
    name: Entity<InputState>,
    host: Entity<InputState>,
    port: Entity<InputState>,
    user: Entity<InputState>,
    auth: Entity<Credentials>,
    known: Entity<InputState>,
    policy: SshHostKeyPolicy,
    routing: Entity<Routing>,
    options: Entity<OptionsForm>,
    expanded: bool,
    pub busy: Rc<Cell<bool>>,
    error: Option<String>,
    parent: WeakEntity<ConnectionsPage>,
}
pub(super) fn open(
    dto: Option<SshConnectionDto>,
    parent: WeakEntity<ConnectionsPage>,
    w: &mut Window,
    cx: &mut App,
) {
    let editing = dto.is_some();
    let editor = cx.new(|cx| ConnectionForm::new(dto, parent, w, cx));
    w.open_dialog(cx, move |dialog, _, cx| {
        crate::theme::dialog(dialog, cx)
            .title(if editing {
                "编辑 SSH 连接"
            } else {
                "新建 SSH 连接"
            })
            .width(px(500.))
            .overlay_closable(false)
            .keyboard(!editor.read(cx).busy.get())
            .close_button(!editor.read(cx).busy.get())
            .footer(ConnectionForm::footer(&editor, cx))
            .child(editor.clone())
    });
}
impl ConnectionForm {
    pub fn new(
        dto: Option<SshConnectionDto>,
        parent: WeakEntity<ConnectionsPage>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let busy = Rc::new(Cell::new(false));
        let auth = cx.new(|cx| match &dto {
            Some(dto) => Credentials::from_connection(dto, busy.clone(), w, cx),
            None => Credentials::new(SshAuthType::Password, busy.clone(), w, cx),
        });
        let routing = cx.new(|cx| Routing::new(dto.as_ref(), busy.clone(), w, cx));
        let options = cx.new(|cx| OptionsForm::new(dto.as_ref(), busy.clone(), w, cx));
        Self {
            id: dto.as_ref().map(|d| d.id.clone()),
            name: f::input(
                dto.as_ref().map(|d| d.name.as_str()).unwrap_or(""),
                false,
                w,
                cx,
            ),
            host: f::input(
                dto.as_ref().map(|d| d.host.as_str()).unwrap_or(""),
                false,
                w,
                cx,
            ),
            port: f::input(
                dto.as_ref().map(|d| d.port).unwrap_or(22).to_string(),
                false,
                w,
                cx,
            ),
            user: f::input(
                dto.as_ref().map(|d| d.username.as_str()).unwrap_or(""),
                false,
                w,
                cx,
            ),
            known: f::input(
                dto.as_ref()
                    .and_then(|d| d.known_hosts_path.as_deref())
                    .unwrap_or(""),
                false,
                w,
                cx,
            ),
            policy: dto.as_ref().map(|d| d.host_key_policy).unwrap_or_default(),
            auth,
            routing,
            options,
            expanded: false,
            busy,
            error: None,
            parent,
        }
    }
    pub fn payload(&self, cx: &App) -> crate::backend::Result<CreateSshConnectionRequest> {
        let auth = self.auth.read(cx);
        let factor = auth.factor_request(cx);
        let routing = self.routing.read(cx);
        let options = self.options.read(cx);
        Ok(CreateSshConnectionRequest {
            name: f::value(&self.name, cx).trim().into(),
            host: f::value(&self.host, cx).trim().into(),
            port: f::number(&self.port, "端口", cx)?,
            username: f::value(&self.user, cx).trim().into(),
            auth_type: auth.auth,
            agent_fingerprint: Some(f::value(&auth.fingerprint, cx)),
            authentication_factors: auth.factor_requests(cx),
            proxy: Some(routing.proxy_request(cx)?),
            jump: Some(routing.jump_request(cx)?),
            timing: options.timing(cx)?,
            advanced: options.advanced(cx),
            key_path: factor.key_path,
            key_content: factor.key_content,
            certificate_path: factor.certificate_path,
            known_hosts_path: Some(f::value(&self.known, cx)),
            host_key_policy: self.policy,
            password: auth.password(cx),
        })
    }
    fn save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy.get() {
            return;
        }
        let request = match self.payload(cx) {
            Ok(r) => r,
            Err(e) => {
                self.error = Some(e);
                cx.notify();
                return;
            }
        };
        let id = self.id.clone();
        self.busy.set(true);
        crate::backend::run(
            w,
            cx,
            move |s| crate::backend::connections::save(s, id, request),
            |p, r, w, cx| {
                p.busy.set(false);
                match r {
                    Ok(_) => {
                        let _ = p.parent.update(cx, |p, cx| p.load(w, cx));
                        w.close_dialog(cx);
                        crate::feedback::success("SSH 连接已保存", w, cx);
                    }
                    Err(e) => p.error = Some(e),
                }
            },
        );
        cx.notify();
    }
}
pub(super) fn open_imported(
    import: SshConfigImportedConnection,
    parent: WeakEntity<ConnectionsPage>,
    w: &mut Window,
    cx: &mut App,
) {
    let editor = cx.new(|cx| {
        let mut p = ConnectionForm::new(None, parent, w, cx);
        for (field, value) in [
            (&p.name, import.alias.clone()),
            (&p.host, import.target.host.clone()),
            (&p.port, import.target.port.to_string()),
            (&p.user, import.target.username.clone()),
        ] {
            field.update(cx, |s, cx| s.set_value(value, w, cx));
        }
        p.auth
            .update(cx, |c, cx| apply_auth(c, &import.target, w, cx));
        if let Some(jump) = &import.jump {
            p.expanded = true;
            p.routing.update(cx, |r, cx| {
                r.jump_enabled = true;
                for (field, value) in [
                    (&r.jump_host, jump.host.clone()),
                    (&r.jump_port, jump.port.to_string()),
                    (&r.jump_user, jump.username.clone()),
                ] {
                    field.update(cx, |s, cx| s.set_value(value, w, cx));
                }
                r.jump_auth.update(cx, |c, cx| apply_auth(c, jump, w, cx));
            });
        }
        p
    });
    w.open_dialog(cx, move |dialog, _, cx| {
        crate::theme::dialog(dialog, cx)
            .title("新建 SSH 连接")
            .width(px(500.))
            .overlay_closable(false)
            .keyboard(!editor.read(cx).busy.get())
            .close_button(!editor.read(cx).busy.get())
            .footer(ConnectionForm::footer(&editor, cx))
            .child(editor.clone())
    });
}
fn apply_auth(
    c: &mut Credentials,
    endpoint: &SshConfigImportedEndpoint,
    w: &mut Window,
    cx: &mut Context<Credentials>,
) {
    let auth = match endpoint.identity_files.len() {
        0 => {
            if endpoint.default_identities {
                SshAuthType::AutoPublicKey
            } else {
                SshAuthType::Agent
            }
        }
        1 => SshAuthType::KeyFile,
        _ => SshAuthType::Chain,
    };
    c.change_auth(auth, w, cx);
    if auth == SshAuthType::KeyFile {
        c.key.update(cx, |s, cx| {
            s.set_value(endpoint.identity_files[0].clone(), w, cx)
        });
    } else if auth == SshAuthType::Chain {
        c.factors.clear();
        for path in &endpoint.identity_files {
            let lock = c.lock.clone();
            let path = path.clone();
            c.factors.push(cx.new(|cx| {
                let mut f = Credentials::new(SshAuthType::KeyFile, lock, w, cx);
                f.factor = true;
                f.key.update(cx, |s, cx| s.set_value(path, w, cx));
                f
            }));
        }
    }
}
impl ConnectionForm {
    fn footer(editor: &Entity<Self>, cx: &App) -> Div {
        let p = editor.read(cx);
        let disabled = p.busy.get();
        let ready = !disabled
            && [&p.name, &p.host, &p.user]
                .iter()
                .all(|s| !f::value(s, cx).trim().is_empty());
        let owner = editor.downgrade();
        div()
            .flex()
            .justify_end()
            .gap_2()
            .child(
                Button::new("ssh-editor-cancel")
                    .outline()
                    .label("取消")
                    .disabled(disabled)
                    .on_click(|_, w, cx| w.close_dialog(cx)),
            )
            .child(
                Button::new("ssh-editor-save")
                    .primary()
                    .label(if disabled { "保存中…" } else { "保存" })
                    .disabled(!ready)
                    .on_click(move |_, w, cx| {
                        let _ = owner.update(cx, |p, cx| p.save(w, cx));
                    }),
            )
    }
}
impl Render for ConnectionForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let disabled = self.busy.get();
        div()
            .id("ssh-editor-fields")
            .test_support()
            .w_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(f::field("主机显示名称", &self.name, disabled))
            .child(f::field("主机地址", &self.host, disabled))
            .child(f::field("端口", &self.port, disabled))
            .child(f::field("用户名", &self.user, disabled))
            .child(self.auth.clone())
            .child(
                Button::new("ssh-advanced-toggle")
                    .ghost()
                    .label(if self.expanded {
                        "⌄ 收起高级设置"
                    } else {
                        "› 高级设置"
                    })
                    .disabled(disabled)
                    .on_click(cx.listener(|p, _, _, cx| {
                        p.expanded = !p.expanded;
                        cx.notify();
                    })),
            )
            .when(self.expanded, |d| {
                d.child(f::path("known_hosts 文件", &self.known, disabled, cx))
                    .child(policy(
                        "ssh-host-policy",
                        self.policy,
                        disabled,
                        cx,
                        |p, v, _, cx| {
                            p.policy = v;
                            cx.notify();
                        },
                    ))
                    .child(self.routing.clone())
                    .child(self.options.clone())
            })
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_color(cx.theme().danger).child(e))
            })
    }
}
