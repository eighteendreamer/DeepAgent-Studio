use super::{live::LiveTerminal, policy};
use crate::backend::terminal::{Command, State};
use arc_controls::{Button, ButtonVariant, Dialog};
use gpui_kit::{prelude::*, *};
pub(super) enum Prompt {
    Paste(policy::Paste),
    Lock,
    Unlock,
    Takeover,
}

pub(super) fn toolbar(p: &LiveTerminal, cx: &mut Context<LiveTerminal>) -> impl IntoElement {
    let running = p.state == State::Running;
    div()
        .flex()
        .items_center()
        .gap_1()
        .px_2()
        .h(px(34.))
        .flex_shrink_0()
        .child(
            Button::new("terminal-lock")
                .variant(ButtonVariant::Ghost)
                .label(if p.state == State::Locked {
                    "解锁"
                } else {
                    "锁定"
                })
                .disabled(!running && p.state != State::Locked)
                .on_click(cx.listener(|p, _, w, cx| {
                    p.password.update(cx, |s, cx| s.set_value("", w, cx));
                    p.dialog = Some(if p.state == State::Locked {
                        Prompt::Unlock
                    } else {
                        Prompt::Lock
                    });
                    p.dialog_focus.focus(w, cx);
                    p.password.read(cx).focus_handle(cx).focus(w, cx);
                    cx.notify();
                })),
        )
        .when(p.state == State::ControlLost, |d| {
            d.child(
                Button::new("terminal-takeover")
                    .variant(ButtonVariant::Secondary)
                    .label("接管输入")
                    .on_click(cx.listener(|p, _, w, cx| {
                        p.dialog = Some(Prompt::Takeover);
                        p.dialog_focus.focus(w, cx);
                        cx.notify();
                    })),
            )
        })
        .child(div().flex_1())
        .child(
            Button::new("terminal-close")
                .variant(ButtonVariant::Ghost)
                .label("关闭终端")
                .disabled(p.state == State::Closed)
                .on_click(cx.listener(|p, _, w, cx| {
                    p.password.update(cx, |s, cx| s.set_value("", w, cx));
                    p.close(w, cx);
                })),
        )
}
impl LiveTerminal {
    pub(super) fn dismiss_prompt(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.dialog = None;
        self.password.update(cx, |s, cx| s.set_value("", w, cx));
        self.terminal.read(cx).focus.clone().focus(w, cx);
        cx.notify();
    }
    pub(super) fn submit_prompt(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let prompt = self.dialog.take();
        match prompt {
            Some(Prompt::Paste(paste)) => self.send_paste(&paste.text, w, cx),
            Some(Prompt::Lock) => {
                let password = self.password.read(cx).value().to_string();
                self.command(Command::Lock(password), w, cx);
            }
            Some(Prompt::Unlock) => {
                let password = self.password.read(cx).value().to_string();
                self.command(Command::Unlock(password), w, cx);
            }
            Some(Prompt::Takeover) => self.command(Command::Takeover, w, cx),
            None => {}
        }
        self.dismiss_prompt(w, cx);
    }
}
pub(super) fn render(p: &LiveTerminal, cx: &mut Context<LiveTerminal>) -> AnyElement {
    let Some(prompt) = &p.dialog else {
        return div().into_any_element();
    };
    let title = match prompt {
        Prompt::Paste(_) => "确认粘贴",
        Prompt::Lock => "锁定终端",
        Prompt::Unlock => "解锁终端",
        Prompt::Takeover => "接管终端输入",
    };
    let mut body = div().flex().flex_col().gap_3();
    match prompt {
        Prompt::Paste(paste) => {
            body = body.child(paste.reasons.join("、")).child(
                div()
                    .max_h(px(160.))
                    .overflow_hidden()
                    .text_sm()
                    .child(paste.text.chars().take(2000).collect::<String>()),
            )
        }
        Prompt::Takeover => body = body.child("接管后，原输入租约失效。确认接管此终端的输入？"),
        _ => {
            body = body.child(arc_gpui::ui::Input::new(
                "terminal-lock-password",
                "终端锁密码",
                &p.password,
            ))
        }
    }
    let weak = cx.entity().downgrade();
    let dialog = Dialog::new(
        "terminal-prompt",
        title,
        body,
        p.dialog_focus.clone(),
        move |w, cx| {
            let _ = weak.update(cx, |p, cx| p.dismiss_prompt(w, cx));
        },
    )
    .width(460.)
    .footer(
        div()
            .flex()
            .justify_end()
            .gap_2()
            .child(
                Button::new("terminal-prompt-cancel")
                    .variant(ButtonVariant::Secondary)
                    .label("取消")
                    .on_click(cx.listener(|p, _, w, cx| p.dismiss_prompt(w, cx))),
            )
            .child(
                Button::new("terminal-prompt-submit")
                    .label("确认")
                    .on_click(cx.listener(|p, _, w, cx| p.submit_prompt(w, cx))),
            ),
    );
    deferred(div().absolute().inset_0().child(dialog))
        .with_priority(30)
        .into_any_element()
}
