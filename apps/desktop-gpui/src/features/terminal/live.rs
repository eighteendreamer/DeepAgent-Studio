//! One retained native terminal, scoped to one authenticated transport generation.
use super::{live_dialog, policy, TerminalEvent, TerminalView};
use crate::backend::{
    self,
    terminal::{Client, Command, Event, State},
};
use deepagent_terminal::TerminalSession;
use gpui_kit::{component::ActiveTheme, prelude::*, *};

pub struct LiveTerminal {
    pub(super) terminal: Entity<TerminalView>,
    pub(super) state: State,
    pub(super) error: Option<String>,
    pub(super) client: Option<Client>,
    pub(super) session: Option<TerminalSession>,
    pub(super) dialog: Option<live_dialog::Prompt>,
    pub(super) dialog_focus: FocusHandle,
    pub(super) password: Entity<gpui_kit::component::input::InputState>,
    visible: bool,
    managed: bool,
    autofocus: bool,
}
impl LiveTerminal {
    pub fn new(id: String, generation: u64, w: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new_at(id, generation, String::new(), w, cx)
    }
    pub fn new_at(
        id: String,
        generation: u64,
        cwd: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let terminal = cx.new(TerminalView::new);
        terminal.update(cx, |p, _| {
            p.live = true;
            p.enabled = false;
        });
        cx.subscribe_in(&terminal, w, |p, _, event, w, cx| p.input(event, w, cx))
            .detach();
        cx.observe(&terminal, |p, _, cx| {
            if p.visible {
                cx.notify();
            }
        })
        .detach();
        let password = cx.new(|cx| gpui_kit::component::input::InputState::new(w, cx).masked(true));
        let p = Self {
            terminal,
            state: State::Starting,
            error: None,
            client: None,
            session: None,
            dialog: None,
            dialog_focus: cx.focus_handle(),
            password,
            visible: true,
            managed: false,
            autofocus: true,
        };
        backend::run(
            w,
            cx,
            move |s| {
                let terminals = s.ext.terminals()?;
                Ok(if cwd.is_empty() {
                    terminals.start(&s.async_runtime, id, generation, 100, 30)
                } else {
                    terminals.start_at(&s.async_runtime, id, generation, cwd, (100, 30))
                })
            },
            |p, result, w, cx| match result {
                Ok((client, events)) => {
                    if p.state == State::Closed {
                        drop(client);
                        return;
                    }
                    p.client = Some(client);
                    if let Some(g) = p.terminal.read(cx).geometry {
                        p.command(
                            Command::Resize(g.grid.cols as u16, g.grid.rows as u16),
                            w,
                            cx,
                        );
                    }
                    cx.spawn_in(w, async move |view, cx| {
                        while let Ok(event) = events.recv().await {
                            if view
                                .update_in(cx, |p, w, cx| p.apply(event, w, cx))
                                .is_err()
                            {
                                break;
                            }
                        }
                    })
                    .detach();
                }
                Err(error) => {
                    p.state = State::Failed;
                    p.report(error, w, cx);
                }
            },
        );
        p.password.update(cx, |s, cx| s.set_value("", w, cx));
        p
    }
    pub fn visible(&mut self, visible: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.visible = visible;
        self.terminal.update(cx, |p, cx| {
            p.visible = visible;
            if visible {
                cx.notify();
            }
        });
        if !visible {
            self.dialog = None;
            self.password.update(cx, |s, cx| s.set_value("", w, cx));
        }
        if visible {
            cx.notify();
        }
    }
    pub(crate) fn input(&mut self, event: &TerminalEvent, w: &mut Window, cx: &mut Context<Self>) {
        match event {
            TerminalEvent::Input(bytes) => {
                if self.state == State::Running && self.dialog.is_none() {
                    if let Some(client) = &self.client {
                        if let Err(e) = client.write(bytes.clone()) {
                            self.report(e, w, cx);
                        }
                    }
                }
            }
            TerminalEvent::Reply(bytes) => {
                if self.state == State::Running {
                    if let Some(client) = &self.client {
                        if let Err(e) = client.write(bytes.clone()) {
                            self.report(e, w, cx);
                        }
                    }
                }
            }
            TerminalEvent::Resize(c, r) => self.command(Command::Resize(*c, *r), w, cx),
            TerminalEvent::Paste(text) => self.paste(text, w, cx),
        }
    }
    pub(super) fn command(&mut self, command: Command, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(client) = &self.client {
            if let Err(e) = client.command(command) {
                self.report(e, w, cx);
            }
        }
    }
    pub(super) fn report(&mut self, error: String, w: &mut Window, cx: &mut Context<Self>) {
        self.error = Some(error.clone());
        if self.visible {
            crate::feedback::error(error, w, cx);
            cx.notify();
        }
    }
    fn apply(&mut self, event: Event, w: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Started(session) => {
                self.session = Some(session);
            }
            Event::Output(chunk, ack) => {
                let result = if self.state == State::Closed {
                    Err("终端已关闭".into())
                } else {
                    self.terminal.update(cx, |p, cx| {
                        if chunk.truncated {
                            let size = p.screen.size;
                            p.screen = super::screen::Screen::new(size);
                        }
                        p.feed_checked(&chunk.data, chunk.eof, cx)
                    })
                };
                if chunk.truncated {
                    self.error = Some("输出历史已截断，已重新同步终端画面".into());
                }
                if result.is_err() {
                    if let Err(e) = &result {
                        self.report(e.clone(), w, cx);
                    }
                    if let Some(client) = &self.client {
                        client.close();
                    }
                }
                let _ = ack.try_send(result);
            }
            Event::State(state, error) => {
                if self.state != State::Closed || state == State::Closed {
                    self.state = state;
                    self.error = error.clone();
                    self.terminal.update(cx, |p, _| {
                        p.enabled = state == State::Running;
                        p.composition.clear();
                        p.composition_selection = 0..0;
                    });
                    if state == State::Running
                        && self.visible
                        && self.autofocus
                        && self.dialog.is_none()
                    {
                        self.terminal.read(cx).focus.clone().focus(w, cx);
                    }
                    if let Some(e) = error {
                        self.report(e, w, cx);
                    }
                } else if let Some(error) = error {
                    // A local close disables input immediately, but the scoped
                    // backend cleanup can still fail (for example after takeover).
                    self.report(error, w, cx);
                }
            }
        }
        if self.visible {
            cx.notify();
        }
    }
    pub fn close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.password.update(cx, |s, cx| s.set_value("", w, cx));
        if let Some(client) = self.client.take() {
            client.close();
        }
        self.dialog = None;
        self.state = State::Closed;
        self.terminal.update(cx, |p, _| {
            p.enabled = false;
            p.composition.clear();
        });
        cx.notify();
    }
    pub fn stopped(&self) -> bool {
        matches!(self.state, State::Closed | State::Exited | State::Failed)
    }
    pub fn state(&self) -> State {
        self.state
    }
    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.terminal.read(cx).focus.clone()
    }
    pub fn workspace_visibility(
        &mut self,
        visible: bool,
        focused: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.managed = true;
        self.autofocus = focused;
        self.visible(visible, w, cx);
        if visible && focused && self.dialog.is_none() {
            self.focus_handle(cx).focus(w, cx);
        }
    }
    pub fn request_lock(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.state, State::Running | State::Locked) {
            return;
        }
        self.password.update(cx, |s, cx| s.set_value("", w, cx));
        self.dialog = Some(if self.state == State::Locked {
            live_dialog::Prompt::Unlock
        } else {
            live_dialog::Prompt::Lock
        });
        self.dialog_focus.focus(w, cx);
        self.password.read(cx).focus_handle(cx).focus(w, cx);
        cx.notify();
    }
    pub fn request_takeover(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.state != State::ControlLost {
            return;
        }
        self.dialog = Some(live_dialog::Prompt::Takeover);
        self.dialog_focus.focus(w, cx);
        cx.notify();
    }
    fn paste(&mut self, text: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.state != State::Running {
            return;
        }
        match policy::inspect(text) {
            Err(e) => self.report(e, w, cx),
            Ok(paste) if !paste.reasons.is_empty() => {
                self.dialog = Some(live_dialog::Prompt::Paste(paste));
                self.dialog_focus.focus(w, cx);
                cx.notify();
            }
            Ok(paste) => self.send_paste(&paste.text, w, cx),
        }
    }
    pub(super) fn send_paste(&mut self, text: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.state != State::Running {
            return;
        }
        let bytes = super::input::paste_bytes(text, self.terminal.read(cx).screen.mode());
        // Reserve the whole paste before enqueueing it; no partial oversized paste.
        if let Some(client) = &self.client {
            if let Err(e) = client.paste(bytes) {
                self.report(e, w, cx);
            }
        }
    }
}
impl Render for LiveTerminal {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = match self.state {
            State::Starting => "正在打开终端…",
            State::Running => "",
            State::Locked => "终端已锁定",
            State::ControlLost => "输入所有权已失效，请显式接管",
            State::Exited => "Shell 已退出",
            State::Failed => "终端连接中断或打开失败",
            State::Closed => "终端已关闭",
        };
        div()
            .id("live-terminal")
            .test_support()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .when(!self.managed, |d| d.child(live_dialog::toolbar(self, cx)))
            .when(!label.is_empty(), |d| {
                d.child(
                    div()
                        .id("terminal-state")
                        .test_support()
                        .aria_label(label)
                        .px_3()
                        .py_2()
                        .text_sm()
                        .child(label),
                )
            })
            .when_some(self.error.clone(), |d, e| {
                d.child(
                    div()
                        .px_3()
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(e),
                )
            })
            .child(div().flex_1().min_h_0().child(self.terminal.clone()))
            .child(live_dialog::render(self, cx))
    }
}
