//! Explicit offline entry point. Does not initialize Services or open user storage.
use super::{input, TerminalView};
use arc_controls::{Button, ButtonVariant};
use gpui_kit::{component::ActiveTheme, prelude::*, *};

pub(super) const SAMPLE: &str = concat!(
    "\x1b[2J\x1b[H\x1b[1mDeepAgent · 原生终端离线探针\x1b[0m\r\n",
    "\r\n",
    "中文宽字符：你好，世界！  Emoji: 😀 🚀  Combining: e\u{301}\r\n",
    "网格对齐：|中文|ABCD| -> => != --\r\n",
    "\x1b[31m红色 \x1b[32m绿色 \x1b[34m蓝色 \x1b[38;2;255;160;60mTrueColor\x1b[0m\r\n",
    "\x1b[7m反色\x1b[0m  \x1b[4m下划线\x1b[0m  \x1b[3mItalic\x1b[0m  \x1b[2mDim\x1b[0m\r\n",
    "\r\n",
    "█▀▄▌▐▖▗▘▙▚▛▜▝▞▟█\r\n",
    "██  ██  ██████\r\n",
    "  ██  ██  ██  \r\n",
    "████  ████  ██\r\n",
    "\r\n",
    "鼠标拖选；双击选词；三击选行；Alt 拖选矩形。\r\n",
    "滚轮 / Shift+PageUp、PageDown：回滚；Ctrl+Shift+C：复制选区。\r\n",
    "点击终端输入；输入法只在提交后编码，字节在底栏显示，不执行。\r\n",
    "\r\n",
    "probe> ",
);

pub struct TerminalProbe {
    pub(super) terminal: Entity<TerminalView>,
    alternate: bool,
}
impl TerminalProbe {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let terminal = cx.new(TerminalView::new);
        terminal.update(cx, |p, cx| p.feed(SAMPLE.as_bytes(), cx));
        terminal.read(cx).focus.clone().focus(w, cx);
        cx.observe(&terminal, |_, _, cx| cx.notify()).detach();
        Self {
            terminal,
            alternate: false,
        }
    }
    fn sample(&mut self, cx: &mut Context<Self>) {
        self.alternate = false;
        self.terminal.update(cx, |p, cx| {
            p.reset(cx);
            p.feed(SAMPLE.as_bytes(), cx);
        });
    }
    fn history(&mut self, cx: &mut Context<Self>) {
        self.terminal.update(cx, |t, cx| {
            let bytes = (0..240)
                .map(|i| format!("\r\n回滚行 {i:03}  中文 / line {i}"))
                .collect::<String>();
            t.feed(bytes.as_bytes(), cx);
        });
    }
    fn toggle_alternate(&mut self, cx: &mut Context<Self>) {
        self.alternate = !self.alternate;
        let bytes = if self.alternate {
            b"\x1b[?1049h\x1b[HAlternate screen\r\n\x1b[32mTUI fixture\x1b[0m".as_slice()
        } else {
            b"\x1b[?1049l".as_slice()
        };
        self.terminal.update(cx, |t, cx| t.feed(bytes, cx));
        cx.notify();
    }
    fn query(&mut self, cx: &mut Context<Self>) {
        self.terminal
            .update(cx, |t, cx| t.feed(b"\x1b[6n\x1b[18t\x1b]10;?\x07", cx));
    }
    fn paste_sample(&mut self, cx: &mut Context<Self>) {
        self.terminal.update(cx, |t, cx| {
            t.feed(b"\x1b[?2004h", cx);
            t.record_input(input::paste_bytes("fixture\n中文", t.screen.mode()), cx);
        });
    }
}
fn hex(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return "—".into();
    }
    let mut s = bytes
        .iter()
        .take(48)
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ");
    if bytes.len() > 48 {
        s.push_str(&format!(" … ({} bytes)", bytes.len()));
    }
    s
}
impl Render for TerminalProbe {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.terminal.read(cx);
        let status = format!(
            "输入: {}    查询回复: {}",
            hex(&p.last_input),
            hex(&p.last_reply)
        );
        let error = p.error.clone();
        let controls = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .p_2()
            .child(
                Button::new("probe-reset")
                    .variant(ButtonVariant::Secondary)
                    .label("重播样本")
                    .on_click(cx.listener(|p, _, _, cx| p.sample(cx))),
            )
            .child(
                Button::new("probe-history")
                    .variant(ButtonVariant::Secondary)
                    .label("回滚样本")
                    .on_click(cx.listener(|p, _, _, cx| p.history(cx))),
            )
            .child(
                Button::new("probe-alternate")
                    .variant(ButtonVariant::Secondary)
                    .label(if self.alternate {
                        "返回主屏"
                    } else {
                        "交替屏"
                    })
                    .on_click(cx.listener(|p, _, _, cx| p.toggle_alternate(cx))),
            )
            .child(
                Button::new("probe-query")
                    .variant(ButtonVariant::Secondary)
                    .label("查询响应")
                    .on_click(cx.listener(|p, _, _, cx| p.query(cx))),
            )
            .child(
                Button::new("probe-paste")
                    .variant(ButtonVariant::Secondary)
                    .label("粘贴编码样本")
                    .on_click(cx.listener(|p, _, _, cx| p.paste_sample(cx))),
            )
            .child(
                div()
                    .text_sm()
                    .self_center()
                    .child("离线 · 无 Shell / 网络 / 数据库"),
            );
        let content = div()
            .id("terminal-probe")
            .test_support()
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .child(
                gpui_kit::component::TitleBar::new()
                    .child(div().text_sm().child("DeepAgent · 终端离线探针")),
            )
            .child(controls)
            .child(div().flex_1().min_h_0().child(self.terminal.clone()))
            .child(
                div()
                    .id("probe-byte-status")
                    .test_support()
                    .aria_label(status.clone())
                    .px_3()
                    .py_2()
                    .text_size(px(11.))
                    .child(status),
            )
            .when_some(error, |d, e| {
                d.child(div().text_color(cx.theme().danger).child(e))
            });
        crate::performance::frame(
            "terminal-probe",
            content.children(crate::feedback::copy_notification(window, cx)),
        )
    }
}
pub fn open(cx: &mut App) {
    gpui_kit::open_window(
        WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("DeepAgent · 终端离线探针".into()),
                ..gpui_kit::component::TitleBar::title_bar_options()
            }),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1100.), px(740.)),
                cx,
            ))),
            window_min_size: Some(size(px(520.), px(360.))),
            ..gpui_kit::component::TitleBar::window_options()
        },
        cx,
        |w, cx| cx.new(|cx| TerminalProbe::new(w, cx)),
    )
    .expect("open offline terminal probe");
}
