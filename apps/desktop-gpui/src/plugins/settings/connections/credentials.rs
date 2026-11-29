use super::fields::{input, optional, value};
use deepagent_ssh::*;
use gpui_kit::{
    component::input::{InputEvent, InputState, TextareaState},
    *,
};
use std::{cell::Cell, rc::Rc};
pub(super) struct Credentials {
    pub leading: Option<Entity<InputState>>,
    pub show_certificate: bool,
    pub auth: SshAuthType,
    pub key: Entity<InputState>,
    pub content: Entity<TextareaState>,
    pub certificate: Entity<InputState>,
    pub password: Entity<InputState>,
    pub fingerprint: Entity<InputState>,
    pub id: Option<String>,
    pub saved_key: bool,
    pub saved_password: bool,
    pub saved_passphrase: bool,
    pub clear_passphrase: bool,
    pub factors: Vec<Entity<Credentials>>,
    pub factor: bool,
    pub lock: Rc<Cell<bool>>,
    pub probes: Vec<SshAgentProbe>,
    pub defaults: Vec<SshDefaultIdentity>,
    pub probing: bool,
    pub error: Option<String>,
}
impl Credentials {
    pub fn ready(&self, cx: &App) -> bool {
        match self.auth {
            SshAuthType::KeyFile => !value(&self.key, cx).trim().is_empty(),
            SshAuthType::KeyContent => {
                self.saved_key || !self.content.read(cx).value().trim().is_empty()
            }
            SshAuthType::Chain => {
                !self.factors.is_empty()
                    && self.factors.iter().all(|f| {
                        let f = f.read(cx);
                        if f.auth == SshAuthType::Password {
                            f.saved_password || !value(&f.password, cx).is_empty()
                        } else {
                            f.ready(cx)
                        }
                    })
            }
            _ => true,
        }
    }
    pub fn new(
        auth: SshAuthType,
        lock: Rc<Cell<bool>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let content = cx.new(|cx| TextareaState::new(w, cx));
        cx.observe(&content, |_, _, cx| cx.notify()).detach();
        let page = Self {
            leading: None,
            show_certificate: true,
            auth,
            key: input("", false, w, cx),
            content,
            certificate: input("", false, w, cx),
            password: input("", true, w, cx),
            fingerprint: input("", false, w, cx),
            id: None,
            saved_key: false,
            saved_password: false,
            saved_passphrase: false,
            clear_passphrase: false,
            factors: Vec::new(),
            factor: false,
            lock,
            probes: Vec::new(),
            defaults: Vec::new(),
            probing: false,
            error: None,
        };
        cx.subscribe_in(&page.key, w, |p, _, event, w, cx| {
            if p.factor && matches!(event, InputEvent::Change) {
                p.clear_identity_secrets(w, cx);
            }
        })
        .detach();
        cx.subscribe_in(&page.content, w, |p, _, event, w, cx| {
            if p.factor && matches!(event, InputEvent::Change) {
                p.clear_identity_secrets(w, cx);
            }
        })
        .detach();
        cx.subscribe(&page.password, |p, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                p.clear_passphrase = false;
                cx.notify();
            }
        })
        .detach();
        page
    }
    fn clear_identity_secrets(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.password.update(cx, |s, cx| s.set_value("", w, cx));
        self.certificate.update(cx, |s, cx| s.set_value("", w, cx));
        self.saved_passphrase = false;
        self.clear_passphrase = false;
        cx.notify();
    }
    pub fn clear_endpoint_secrets(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.clear_identity_secrets(w, cx);
        self.content.update(cx, |s, cx| s.set_value("", w, cx));
        self.saved_key = false;
        self.saved_password = false;
        for factor in &self.factors {
            factor.update(cx, |p, cx| {
                p.id = None;
                p.clear_endpoint_secrets(w, cx);
            });
        }
    }
    pub fn from_connection(
        dto: &SshConnectionDto,
        lock: Rc<Cell<bool>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut c = Self::new(dto.auth_type, lock, w, cx);
        c.restore(
            dto.key_path.as_deref(),
            dto.certificate_path.as_deref(),
            dto.agent_fingerprint.as_deref(),
            dto.has_key_content,
            w,
            cx,
        );
        c.factors = Self::factors(&dto.authentication_factors, c.lock.clone(), w, cx);
        if matches!(
            c.auth,
            SshAuthType::Agent | SshAuthType::OpenSshAgent | SshAuthType::Pageant
        ) {
            c.probe(w, cx);
        }
        c
    }
    pub fn restore(
        &mut self,
        key: Option<&str>,
        cert: Option<&str>,
        fp: Option<&str>,
        has_key: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.key
            .update(cx, |s, cx| s.set_value(key.unwrap_or(""), w, cx));
        self.certificate
            .update(cx, |s, cx| s.set_value(cert.unwrap_or(""), w, cx));
        self.fingerprint
            .update(cx, |s, cx| s.set_value(fp.unwrap_or(""), w, cx));
        self.saved_key = has_key;
    }
    pub fn factors(
        dtos: &[SshAuthenticationFactorDto],
        lock: Rc<Cell<bool>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Entity<Self>> {
        dtos.iter()
            .map(|dto| {
                cx.new(|cx| {
                    let mut c = Self::new(dto.auth_type, lock.clone(), w, cx);
                    c.factor = true;
                    c.id = Some(dto.id.clone());
                    c.saved_password = dto.has_password;
                    c.saved_passphrase = dto.has_passphrase;
                    c.restore(
                        dto.key_path.as_deref(),
                        dto.certificate_path.as_deref(),
                        None,
                        dto.has_key_content,
                        w,
                        cx,
                    );
                    c
                })
            })
            .collect()
    }
    pub fn factor_request(&self, cx: &App) -> SshAuthenticationFactorRequest {
        SshAuthenticationFactorRequest {
            id: self.id.clone(),
            auth_type: self.auth,
            key_path: (self.auth == SshAuthType::KeyFile).then(|| value(&self.key, cx)),
            key_content: (self.auth == SshAuthType::KeyContent)
                .then(|| self.content.read(cx).value().to_string())
                .filter(|v| !v.is_empty()),
            certificate_path: Some(value(&self.certificate, cx)),
            password: if self.auth == SshAuthType::Password {
                optional(&self.password, cx)
            } else {
                None
            },
            passphrase: if self.auth != SshAuthType::Password {
                if self.clear_passphrase {
                    Some(String::new())
                } else {
                    optional(&self.password, cx)
                }
            } else {
                None
            },
        }
    }
    pub fn factor_requests(&self, cx: &App) -> Option<Vec<SshAuthenticationFactorRequest>> {
        (self.auth == SshAuthType::Chain).then(|| {
            self.factors
                .iter()
                .map(|f| f.read(cx).factor_request(cx))
                .collect()
        })
    }
    pub fn private_key(&self) -> bool {
        matches!(self.auth, SshAuthType::KeyFile | SshAuthType::KeyContent)
    }
    pub fn password(&self, cx: &App) -> Option<String> {
        (self.private_key() || self.auth == SshAuthType::Password)
            .then(|| value(&self.password, cx))
    }
    pub fn change_auth(&mut self, auth: SshAuthType, w: &mut Window, cx: &mut Context<Self>) {
        self.auth = auth;
        self.saved_key = false;
        self.saved_password = false;
        self.saved_passphrase = false;
        self.clear_passphrase = false;
        self.probes.clear();
        self.defaults.clear();
        self.factors.clear();
        self.content.update(cx, |s, cx| s.set_value("", w, cx));
        for field in [
            &self.key,
            &self.certificate,
            &self.password,
            &self.fingerprint,
        ] {
            field.update(cx, |s, cx| s.set_value("", w, cx));
        }
        if auth == SshAuthType::Chain {
            self.add_factor(w, cx);
        }
        if matches!(
            auth,
            SshAuthType::Agent | SshAuthType::OpenSshAgent | SshAuthType::Pageant
        ) {
            self.probe(w, cx);
        }
        cx.notify();
    }
    pub fn add_factor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.factors.len() >= MAX_AUTHENTICATION_FACTORS {
            return;
        }
        let lock = self.lock.clone();
        self.factors.push(cx.new(|cx| {
            let mut c = Self::new(SshAuthType::Password, lock, w, cx);
            c.factor = true;
            c
        }));
        cx.notify();
    }
    pub fn provider(&self) -> SshAgentProvider {
        match self.auth {
            SshAuthType::OpenSshAgent => SshAgentProvider::OpenSsh,
            SshAuthType::Pageant => SshAgentProvider::Pageant,
            _ => SshAgentProvider::Auto,
        }
    }
    pub fn probe(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let provider = self.provider();
        self.probing = true;
        crate::backend::run(
            w,
            cx,
            move |s| Ok(s.async_runtime.block_on(probe_ssh_agent(provider))),
            |p, r, _, _| {
                p.probing = false;
                match r {
                    Ok(v) => {
                        p.probes = v;
                        p.error = None;
                    }
                    Err(e) => p.error = Some(e),
                }
            },
        );
        cx.notify();
    }
    pub fn discover(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.probing = true;
        crate::backend::run(
            w,
            cx,
            |s| {
                s.async_runtime
                    .block_on(discover_default_ssh_identities())
                    .map_err(|e| e.to_string())
            },
            |p, r, _, _| {
                p.probing = false;
                match r {
                    Ok(v) => {
                        p.defaults = v;
                        p.error = None;
                    }
                    Err(e) => p.error = Some(e),
                }
            },
        );
        cx.notify();
    }
}
pub(super) fn methods(factor: bool) -> Vec<(String, String)> {
    let mut methods = vec![
        ("password", "密码"),
        ("key_file", "密钥文件"),
        ("key_content", "私钥内容"),
    ];
    if !factor {
        methods.extend([
            ("agent", "SSH Agent"),
            ("auto_public_key", "自动公钥（Agent 与默认密钥）"),
            ("chain", "多凭据认证"),
        ]);
    }
    methods
        .into_iter()
        .map(|(k, v)| (k.into(), v.into()))
        .collect()
}
pub(super) fn auth_key(auth: SshAuthType) -> String {
    if matches!(auth, SshAuthType::OpenSshAgent | SshAuthType::Pageant) {
        return "agent".into();
    }
    serde_json::to_value(auth)
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}
#[cfg(test)]
mod tests {
    use super::Credentials;
    use gpui_kit::ParentElement;
    use gpui_kit::{component::WindowExt, test::TestWindowExt, AppContext, TestAppContext};
    #[gpui_kit::test]
    fn changing_a_factor_identity_clears_stale_passphrase_and_certificate(cx: &mut TestAppContext) {
        let h = crate::host::tests::open_with_height(cx, 1200.);
        let owner = cx
            .update_window(h, |_, w, cx| {
                let owner = cx.new(|cx| {
                    let mut p = Credentials::new(
                        deepagent_ssh::SshAuthType::KeyFile,
                        std::rc::Rc::new(std::cell::Cell::new(false)),
                        w,
                        cx,
                    );
                    p.factor = true;
                    p.saved_passphrase = true;
                    p.password
                        .update(cx, |s, cx| s.set_value("fixture-passphrase", w, cx));
                    p.certificate
                        .update(cx, |s, cx| s.set_value("fixture-cert", w, cx));
                    p
                });
                let child = owner.clone();
                w.open_dialog(cx, move |d, _, cx| {
                    crate::theme::dialog(d, cx)
                        .title("离线认证因素")
                        .child(child.clone())
                });
                owner
            })
            .unwrap();
        cx.update_window(h, |_, w, cx| {
            w.render_frame(cx);
            w.click("ssh-path-身份文件路径", cx);
            w.input("fixture-new-key", cx);
            w.render_frame(cx);
        })
        .unwrap();
        cx.update_window(h, |_, w, cx| {
            let p = owner.read(cx);
            assert!(p.password.read(cx).value().is_empty());
            assert!(p.certificate.read(cx).value().is_empty());
            assert!(!p.saved_passphrase);
            owner.update(cx, |p, _| p.clear_passphrase = true);
            w.click("ssh-field-私钥口令", cx);
            w.input("fixture-new-passphrase", cx);
            w.render_frame(cx);
        })
        .unwrap();
        cx.update_window(h, |_, w, cx| {
            assert!(!owner.read(cx).clear_passphrase);
            assert_eq!(
                owner.read(cx).factor_request(cx).passphrase.as_deref(),
                Some("fixture-new-passphrase")
            );
            w.close_dialog(cx);
        })
        .unwrap();
    }
}
