use super::*;
use arc_controls::{Button, ButtonVariant};
impl Workspace {
    pub(super) fn open_prompt(&mut self, prompt: Prompt, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.retired || self.prompt.is_some() {
            return;
        }
        self.prompt_revision += 1;
        self.prompt = Some(prompt);
        self.prompt_open = true;
        self.prompt_focus.focus(w, cx);
        cx.notify();
    }
    pub fn close_prompt(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.prompt_open {
            return;
        }
        self.prompt_open = false;
        if self.visible {
            if let Some(view) = self.tabs.get(&self.focused) {
                view.read(cx).focus_handle(cx).focus(w, cx);
            }
        }
        use arc_gpui::tokens::ActiveArcTheme as _;
        let delay = cx.arc_theme().motion.duration.fast;
        let revision = self.prompt_revision;
        cx.spawn_in(w, async move |p, cx| {
            cx.background_executor().timer(delay).await;
            let _ = p.update(cx, |p, cx| {
                if p.prompt_revision == revision && !p.prompt_open {
                    p.prompt = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }
    pub fn dialog(&self, cx: &Context<Self>) -> AnyElement {
        let Some(prompt) = &self.prompt else {
            return div().into_any_element();
        };
        let (title, message) = match prompt {
            Prompt::Close(id) => (
                "关闭终端",
                format!(
                    "关闭 {} 的 Shell 会话？",
                    self.specs
                        .iter()
                        .find(|s| &s.id == id)
                        .map(|s| s.name.as_str())
                        .unwrap_or("此终端")
                ),
            ),
            Prompt::Restore => (
                "恢复终端布局",
                "将关闭当前终端，并使用已保存的布局重新打开会话。不会恢复上次会话的进程。".into(),
            ),
        };
        let weak = cx.entity().downgrade();
        arc_controls::Dialog::new(
            "terminal-workspace-dialog",
            title,
            div().text_sm().child(message),
            self.prompt_focus.clone(),
            move |w, cx| {
                let _ = weak.update(cx, |p, cx| p.close_prompt(w, cx));
            },
        )
        .open(self.prompt_open)
        .width(480.)
        .busy(self.busy)
        .footer(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("terminal-workspace-cancel")
                        .variant(ButtonVariant::Secondary)
                        .label("取消")
                        .disabled(self.busy || !self.prompt_open)
                        .on_click(cx.listener(|p, _, w, cx| p.close_prompt(w, cx))),
                )
                .child(
                    Button::new("terminal-workspace-confirm")
                        .label("确认")
                        .disabled(self.busy || !self.prompt_open)
                        .on_click(cx.listener(|p, _, w, cx| match p.prompt.clone() {
                            Some(Prompt::Close(id)) => {
                                p.confirm_close(&id, w, cx);
                                p.close_prompt(w, cx);
                            }
                            Some(Prompt::Restore) => p.restore(w, cx),
                            None => {}
                        })),
                ),
        )
        .into_any_element()
    }
}
