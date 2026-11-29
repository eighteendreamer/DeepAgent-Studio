use super::*;
use crate::plugins::settings::connections::fields as f;
use arc_gpui::ui::{Checkbox, CheckboxState};
use gpui_kit::component::ActiveTheme;

pub(super) fn time(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .map(|t| {
            t.to_zoned(jiff::tz::TimeZone::system())
                .strftime("%Y/%m/%d %H:%M:%S")
                .to_string()
        })
        .unwrap_or_else(|_| "时间不可用".into())
}
impl TrustPanel {
    pub(super) fn acknowledgement(&self, cx: &mut Context<Self>) -> impl IntoElement {
        Checkbox::new("ssh-trust-management-ack")
            .label("我已通过可信渠道核验目标、路由及报告中的全部指纹")
            .checked(self.ack)
            .disabled(self.busy)
            .on_checked_change(cx.listener(|p, on: &CheckboxState, _, cx| {
                p.ack = *on == CheckboxState::Checked;
                cx.notify();
            }))
    }
    pub(super) fn back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.cancel_rotation(w, cx);
        self.audit = None;
        self.rotation_view = false;
        self.inspection = None;
        self.file = None;
        self.ack = false;
        self.dialogs.update(cx, |d, cx| d.title("主机信任", cx));
        self.run(Action::Load, w, cx);
    }
}
impl Render for TrustPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .id("ssh-trust-content")
            .test_support()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(cx.theme().muted_foreground)
                    .child(format!(
                        "{}:{} · {}",
                        self.connection.host,
                        self.connection.port,
                        if self.connection.jump.is_some() {
                            "SSH 跳板"
                        } else if self.connection.proxy.is_some() {
                            "代理"
                        } else {
                            "直连"
                        }
                    )),
            );
        if self.busy {
            body = body.child("处理中…");
        }
        if let Some(e) = &self.error {
            body = body.child(div().text_color(cx.theme().danger).child(e.clone()));
        }
        if let Some(r) = &self.receipt {
            body = body.child(r.clone());
        }
        let subview = self.rotation_view || self.audit.is_some();
        if !subview {
            for (i, r) in self.records.iter().enumerate() {
                let fp = r.fingerprint.clone();
                body = body.child(
                    f::card(cx)
                        .p(px(12.))
                        .gap(px(6.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(format!(
                                    "{} · {}",
                                    r.algorithm,
                                    if r.revoked { "已撤销" } else { "已信任" }
                                ))
                                .child(
                                    Button::new(("ssh-revoke", i))
                                        .variant(ButtonVariant::Ghost)
                                        .label("撤销")
                                        .disabled(self.busy || r.revoked)
                                        .on_click(cx.listener(move |p, _, _, cx| {
                                            p.revoking = Some(fp.clone());
                                            p.inspection = None;
                                            p.file = None;
                                            p.ack = false;
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(div().text_size(px(12.)).child(r.fingerprint.clone()))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(cx.theme().muted_foreground)
                                .child(r.source.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(cx.theme().muted_foreground)
                                .child(time(r.trusted_at_ms)),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(cx.theme().muted_foreground)
                                .child(format!(
                                    "最近成功认证：{}",
                                    r.last_used_at_ms
                                        .map(time)
                                        .unwrap_or_else(|| "暂无可用记录（不代表从未连接）".into())
                                )),
                        ),
                );
            }
            if self.records.is_empty() && !self.busy {
                body = body.child("此目标尚无应用信任记录；连接仍需通过严格校验。");
            }
        }
        body = body.child(self.reports(cx));
        if let Some(fp) = self.revoking.clone() {
            body = body.child(
                f::card(cx)
                    .p(px(12.))
                    .gap(px(12.))
                    .child("撤销会关闭此配置的当前连接；旧公钥不能通过普通导入恢复。")
                    .child(fp.clone())
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(
                                Button::new("ssh-revoke-confirm")
                                    .variant(ButtonVariant::Danger)
                                    .label("确认撤销")
                                    .disabled(self.busy)
                                    .on_click(cx.listener(move |p, _, w, cx| {
                                        p.run(Action::Revoke(fp.clone()), w, cx)
                                    })),
                            )
                            .child(
                                Button::new("ssh-revoke-cancel")
                                    .variant(ButtonVariant::Secondary)
                                    .label("取消")
                                    .disabled(self.busy)
                                    .on_click(cx.listener(|p, _, _, cx| {
                                        p.revoking = None;
                                        cx.notify();
                                    })),
                            ),
                    ),
            );
        }
        if subview {
            return body.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(
                        Button::new("ssh-trust-back")
                            .variant(ButtonVariant::Secondary)
                            .label("返回信任列表")
                            .disabled(self.busy)
                            .on_click(cx.listener(|p, _, w, cx| p.back(w, cx))),
                    )
                    .when(self.audit.is_some(), |d| {
                        d.child(
                            Button::new("ssh-audit-refresh")
                                .variant(ButtonVariant::Secondary)
                                .label("刷新审计")
                                .disabled(self.busy)
                                .on_click(cx.listener(|p, _, w, cx| p.run(Action::Audit, w, cx))),
                        )
                    })
                    .when(self.rotation_view, |d| {
                        d.child(
                            Button::new("ssh-trust-probe-rotation")
                                .variant(ButtonVariant::Secondary)
                                .label("探测当前主机密钥")
                                .disabled(self.busy)
                                .on_click(cx.listener(|p, _, w, cx| p.run(Action::Rotate, w, cx))),
                        )
                    }),
            );
        }
        body.child(div().flex().flex_wrap().gap(px(8.))
            .child(Button::new("ssh-trust-rotation").variant(ButtonVariant::Secondary).label("管理主机密钥轮换").disabled(self.busy).on_click(cx.listener(|p,_,_,cx|{
                p.rotation_view=true;p.inspection=None;p.file=None;p.audit=None;p.ack=false;p.receipt=None;
                p.dialogs.update(cx,|d,cx|d.title("主机密钥轮换",cx));cx.notify();
            })))
            .child(Button::new("ssh-trust-audit").variant(ButtonVariant::Secondary).label("查看主机信任审计").disabled(self.busy).on_click(cx.listener(|p,_,w,cx|p.run(Action::Audit,w,cx))))
            .child(Button::new("ssh-trust-inspect").variant(ButtonVariant::Secondary).label("预览 known_hosts 导入").disabled(self.busy).on_click(cx.listener(|p,_,w,cx|p.run(Action::Inspect,w,cx))))
            .child(Button::new("ssh-trust-file-preview").variant(ButtonVariant::Secondary).label("批量预览整个 known_hosts 文件").disabled(self.busy).on_click(cx.listener(|p,_,w,cx|p.run(Action::PreviewFile,w,cx))))
            .child(Button::new("ssh-trust-reload").variant(ButtonVariant::Ghost).label("刷新").disabled(self.busy).on_click(cx.listener(|p,_,w,cx|p.run(Action::Load,w,cx)))))
            .child(div().text_size(px(12.)).text_color(cx.theme().muted_foreground).child("导入或撤销成功后会关闭此配置的当前 SSH/Terminal 会话，请确认后重新连接。已提交的写入不会因关闭窗口而自动取消。"))
    }
}
