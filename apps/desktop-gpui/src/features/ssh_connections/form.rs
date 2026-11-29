use super::{
    credentials::Credentials,
    fields as f,
    options::OptionsForm,
    routing::{policy, Routing},
    view::ConnectionManager,
};
use arc_controls::{Button, ButtonVariant};
use deepagent_ssh::*;
use gpui_kit::{
    component::{input::InputState, ActiveTheme},
    prelude::*,
    *,
};
use std::{cell::Cell, rc::Rc};
pub(super) struct ConnectionForm {
    pub(super) id: Option<String>,
    dialogs: Entity<super::dialogs::Dialogs>,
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
    inspection: Option<((String, u16, String), SshHostTrustInspection)>,
    inspecting: bool,
    pub busy: Rc<Cell<bool>>,
    error: Option<String>,
    parent: WeakEntity<ConnectionManager>,
}
pub(super) fn open(
    dto: Option<SshConnectionDto>,
    parent: WeakEntity<ConnectionManager>,
    dialogs: Entity<super::dialogs::Dialogs>,
    w: &mut Window,
    cx: &mut App,
) {
    let editing = dto.is_some();
    let stack = dialogs.clone();
    let editor = cx.new(|cx| ConnectionForm::new(dto, parent, dialogs, w, cx));
    show(editor, editing, stack, w, cx);
}
fn show(
    editor: Entity<ConnectionForm>,
    editing: bool,
    dialogs: Entity<super::dialogs::Dialogs>,
    w: &mut Window,
    cx: &mut App,
) {
    let footer = editor.clone();
    let guard = editor.clone();
    let mut spec = super::dialogs::Spec::new(
        if editing {
            "编辑 SSH 连接"
        } else {
            "新建 SSH 连接"
        },
        460.,
    );
    spec.footer = Some(Rc::new(move |cx| {
        ConnectionForm::footer(&footer, cx).into_any_element()
    }));
    spec.busy = Rc::new(move |cx| guard.read(cx).busy.get());
    let initial = editor.read(cx).name.clone();
    dialogs.update(cx, |p, cx| p.push(editor, spec, w, cx));
    initial.read(cx).focus_handle(cx).focus(w, cx);
}

impl ConnectionForm {
    fn trust_scope(&self, cx: &App) -> Option<(String, u16, String)> {
        let host = f::value(&self.host, cx).trim().to_string();
        let port = f::number::<u16>(&self.port, "端口", cx).ok()?;
        (!host.is_empty() && port > 0).then(|| (host, port, f::value(&self.known, cx)))
    }
    fn inspect(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.inspecting {
            return;
        }
        let Some(scope) = self.trust_scope(cx) else {
            return;
        };
        self.inspecting = true;
        self.inspection = None;
        let expected = scope.clone();
        crate::backend::run(
            w,
            cx,
            move |s| {
                s.async_runtime
                    .block_on(
                        s.ext
                            .ssh()
                            .inspect_host_trust(&scope.0, scope.1, Some(&scope.2)),
                    )
                    .map_err(|e| e.to_string())
            },
            move |p, r, w, cx| {
                p.inspecting = false;
                if p.trust_scope(cx).as_ref() != Some(&expected) {
                    return;
                }
                match r {
                    Ok(v) => p.inspection = Some((expected.clone(), v)),
                    Err(e) => crate::feedback::error(e, w, cx),
                }
            },
        );
        cx.notify();
    }
    pub fn new(
        dto: Option<SshConnectionDto>,
        parent: WeakEntity<ConnectionManager>,
        dialogs: Entity<super::dialogs::Dialogs>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let busy = Rc::new(Cell::new(false));
        let auth = cx.new(|cx| match &dto {
            Some(dto) => Credentials::from_connection(dto, busy.clone(), w, cx),
            None => Credentials::new(SshAuthType::Password, busy.clone(), w, cx),
        });
        let user = f::input(
            dto.as_ref().map(|d| d.username.as_str()).unwrap_or(""),
            false,
            w,
            cx,
        );
        auth.update(cx, |a, _| {
            a.leading = Some(user.clone());
            a.show_certificate = false;
        });
        cx.observe(&auth, |_, _, cx| cx.notify()).detach();
        let routing = cx.new(|cx| Routing::new(dto.as_ref(), busy.clone(), w, cx));
        let options = cx.new(|cx| OptionsForm::new(dto.as_ref(), busy.clone(), w, cx));
        let page = Self {
            dialogs,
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
            user,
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
            inspection: None,
            inspecting: false,
            busy,
            error: None,
            parent,
        };
        let mut inputs = vec![
            page.name.clone(),
            page.host.clone(),
            page.port.clone(),
            page.user.clone(),
            page.known.clone(),
        ];
        let auth = page.auth.read(cx);
        inputs.extend([
            auth.password.clone(),
            auth.key.clone(),
            auth.certificate.clone(),
        ]);
        for input in inputs {
            cx.subscribe_in(&input, w, |p, _, event, w, cx| {
                if matches!(
                    event,
                    gpui_kit::component::input::InputEvent::PressEnter { .. }
                ) {
                    p.save(w, cx);
                }
            })
            .detach();
        }
        page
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
        if self.busy.get() || !self.ready(cx) {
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
                    Ok(connection) => {
                        let created = p.id.is_none();
                        p.dialogs.update(cx, |d, cx| d.dismiss(w, cx));
                        let _ = p
                            .parent
                            .update(cx, |p, cx| p.saved(connection, created, w, cx));
                        crate::feedback::success("SSH 连接已保存", w, cx);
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
impl Render for ConnectionForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let disabled = self.busy.get();
        let mut advanced = div().flex().flex_col().gap(px(16.));
        let certificate = self
            .auth
            .read(cx)
            .private_key()
            .then(|| self.auth.read(cx).certificate.clone());
        if let Some(certificate) = certificate {
            advanced = advanced.child(f::path("用户证书", &certificate, disabled, cx));
        }
        advanced = advanced
            .child(f::field(
                "主机密钥信任文件（known_hosts）",
                &self.known,
                disabled,
            ))
            .child(
                Button::new("ssh-inspect-trust")
                    .variant(ButtonVariant::Secondary)
                    .label(if self.inspecting {
                        "检查中…"
                    } else {
                        "检查已信任密钥"
                    })
                    .disabled(disabled || self.inspecting || self.trust_scope(cx).is_none())
                    .on_click(cx.listener(|p, _, w, cx| p.inspect(w, cx))),
            );
        if let Some((scope, result)) = &self.inspection {
            if self.trust_scope(cx).as_ref() == Some(scope) {
                let mut keys = f::card(cx).p(px(12.)).gap(px(6.)).child(format!(
                    "{}:{} · {}",
                    result.host, result.port, result.known_hosts_path
                ));
                for key in &result.keys {
                    keys = keys.child(format!(
                        "{} · {} · 行 {}",
                        key.algorithm, key.fingerprint, key.line_number
                    ));
                }
                if result.keys.is_empty() {
                    keys = keys.child("未找到已信任密钥");
                }
                advanced = advanced.child(keys);
            }
        }
        advanced = advanced
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child("主机密钥策略")
                    .child(policy(
                        "ssh-host-policy",
                        self.policy,
                        disabled,
                        cx,
                        |p, v, _, cx| {
                            p.policy = v;
                            cx.notify();
                        },
                    )),
            )
            .child(self.routing.clone())
            .child(self.options.clone());
        div()
            .id("ssh-editor-fields")
            .test_support()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(f::field("主机显示名称", &self.name, disabled))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(12.))
                    .child(div().flex_1().min_w_0().child(f::field(
                        "主机地址",
                        &self.host,
                        disabled,
                    )))
                    .child(
                        div()
                            .w(px(88.))
                            .flex_shrink_0()
                            .child(f::field("端口", &self.port, disabled)),
                    ),
            )
            .child(self.auth.clone())
            .child(
                arc_gpui::ui::Accordion::new("ssh-advanced-toggle")
                    .default_open(None)
                    .open_index(self.expanded.then_some(0))
                    .item("高级设置", advanced)
                    .on_change(cx.listener(|p, v: &Option<usize>, _, cx| {
                        if !p.busy.get() {
                            p.expanded = v.is_some();
                            cx.notify();
                        }
                    })),
            )
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_color(cx.theme().danger).child(e))
            })
    }
}
pub(super) fn open_imported(
    import: SshConfigImportedConnection,
    parent: WeakEntity<ConnectionManager>,
    dialogs: Entity<super::dialogs::Dialogs>,
    w: &mut Window,
    cx: &mut App,
) {
    let editor = cx.new(|cx| {
        let mut p = ConnectionForm::new(None, parent, dialogs.clone(), w, cx);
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
    show(editor, false, dialogs, w, cx);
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
    fn ready(&self, cx: &App) -> bool {
        self.auth.read(cx).ready(cx)
            && self.payload(cx).is_ok()
            && [&self.name, &self.host, &self.user]
                .iter()
                .all(|s| !f::value(s, cx).trim().is_empty())
    }
    fn footer(editor: &Entity<Self>, cx: &App) -> Div {
        let p = editor.read(cx);
        let disabled = p.busy.get();
        let ready = !disabled && p.ready(cx);
        let owner = editor.downgrade();
        let dialogs = p.dialogs.clone();
        div()
            .flex()
            .justify_end()
            .gap_2()
            .child(
                Button::new("ssh-editor-cancel")
                    .variant(ButtonVariant::Secondary)
                    .label("取消")
                    .disabled(disabled)
                    .on_click(move |_, w, cx| dialogs.update(cx, |d, cx| d.dismiss(w, cx))),
            )
            .child(
                Button::new("ssh-editor-save")
                    .variant(ButtonVariant::Primary)
                    .label(if disabled { "保存中…" } else { "保存" })
                    .disabled(!ready)
                    .on_click(move |_, w, cx| {
                        let _ = owner.update(cx, |p, cx| p.save(w, cx));
                    }),
            )
    }
}
