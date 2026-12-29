use super::{
    element::{Geometry, TerminalElement},
    input,
    screen::{GridSize, Screen},
};
use alacritty_terminal::{index::Side, selection::SelectionType};
use gpui_kit::{prelude::*, *};

pub struct TerminalView {
    pub(super) screen: Screen,
    pub(super) focus: FocusHandle,
    pub(super) geometry: Option<Geometry>,
    pub(super) composition: String,
    pub(super) composition_selection: std::ops::Range<usize>,
    pub(super) last_input: Vec<u8>,
    pub(super) input_bytes_total: u64,
    pub(super) last_reply: Vec<u8>,
    pub(super) error: Option<String>,
    pub(super) live: bool,
    pub(super) enabled: bool,
    pub(super) visible: bool,
    wheel: f32,
    sync_timer: Option<std::time::Instant>,
}
impl TerminalView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            screen: Screen::new(GridSize::new(100, 30)),
            focus: cx.focus_handle(),
            geometry: None,
            composition: String::new(),
            composition_selection: 0..0,
            last_input: Vec::new(),
            input_bytes_total: 0,
            last_reply: Vec::new(),
            error: None,
            live: false,
            enabled: true,
            visible: true,
            wheel: 0.,
            sync_timer: None,
        }
    }
    pub fn feed(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        let _ = self.feed_checked(bytes, false, cx);
    }
    pub(super) fn feed_checked(
        &mut self,
        bytes: &[u8],
        eof: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.error = None;
        match self.screen.feed(bytes) {
            Ok(reply) => {
                if !reply.is_empty() {
                    if self.live {
                        cx.emit(super::TerminalEvent::Reply(reply));
                    } else {
                        self.last_reply = reply;
                    }
                }
            }
            Err(error) => self.error = Some(error.into()),
        }
        if eof {
            match self.screen.finish() {
                Ok(reply) if !reply.is_empty() => {
                    if self.live {
                        cx.emit(super::TerminalEvent::Reply(reply));
                    } else {
                        self.last_reply = reply;
                    }
                }
                Err(e) => self.error = Some(e.into()),
                _ => {}
            }
        }
        if let Some(deadline) = self
            .screen
            .sync_deadline()
            .filter(|d| Some(*d) != self.sync_timer)
        {
            self.sync_timer = Some(deadline);
            cx.spawn(async move |view, cx| {
                cx.background_executor()
                    .timer(deadline.saturating_duration_since(std::time::Instant::now()))
                    .await;
                let _ = view.update(cx, |p, cx| {
                    if p.sync_timer == Some(deadline) {
                        p.sync_timer = None;
                        if p.screen.expire_sync(std::time::Instant::now()) {
                            p.feed(&[], cx);
                        }
                    }
                });
            })
            .detach();
        }
        if self.visible {
            cx.notify();
        }
        self.error.clone().map_or(Ok(()), Err)
    }
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.screen = Screen::new(self.screen.size);
        self.last_input.clear();
        self.input_bytes_total = 0;
        self.last_reply.clear();
        self.composition.clear();
        self.composition_selection = 0..0;
        self.error = None;
        self.wheel = 0.;
        self.sync_timer = None;
        cx.notify();
    }
    pub(super) fn record_input(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        if self.live {
            if self.enabled {
                cx.emit(super::TerminalEvent::Input(bytes));
            }
            return;
        }
        // Probe collector only. Never echo input as ANSI or forward it to any service.
        if bytes.len() > input::INPUT_LIMIT {
            self.error = Some("终端单次输入超过 64 KiB 上限".into());
            cx.notify();
            return;
        }
        self.input_bytes_total += bytes.len() as u64;
        self.last_input = bytes;
        cx.notify();
    }
    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if !self.composition.is_empty() {
            return;
        }
        let k = &event.keystroke;
        if k.modifiers.control && k.key == "v" {
            if self.live && self.enabled {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    cx.emit(super::TerminalEvent::Paste(text));
                }
            }
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if k.modifiers.control && k.modifiers.shift && k.key == "c" {
            if let Some(text) = self.screen.selected_text() {
                crate::feedback::copy_with_notice(&text, "选区已复制", w, cx);
            }
            cx.stop_propagation();
            return;
        }
        if k.modifiers.shift && matches!(k.key.as_str(), "pageup" | "pagedown") {
            self.screen
                .scroll(self.screen.size.rows as i32 * if k.key == "pageup" { 1 } else { -1 });
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if let Some(bytes) = input::key_bytes(k, self.screen.mode()) {
            self.record_input(bytes, cx);
            cx.stop_propagation();
            w.prevent_default();
        }
    }
    fn mouse_cell(&self, p: Point<Pixels>) -> Option<(usize, usize, Side)> {
        self.geometry.map(|g| g.cell(p))
    }
}
impl EventEmitter<super::TerminalEvent> for TerminalView {}
impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Render for TerminalView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("terminal-surface")
            .test_support()
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .track_focus(&self.focus)
            .key_context("NativeTerminal")
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|p, e: &MouseDownEvent, w, cx| {
                    p.focus.focus(w, cx);
                    if let Some((row, col, side)) = p.mouse_cell(e.position) {
                        let kind = if e.click_count >= 3 {
                            SelectionType::Lines
                        } else if e.click_count == 2 {
                            SelectionType::Semantic
                        } else if e.modifiers.alt {
                            SelectionType::Block
                        } else {
                            SelectionType::Simple
                        };
                        p.screen.select(row, col, side, kind);
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(|p, e: &MouseMoveEvent, _, cx| {
                if e.dragging() {
                    if let Some((r, c, s)) = p.mouse_cell(e.position) {
                        p.screen.extend(r, c, s);
                        cx.notify();
                    }
                }
            }))
            .on_scroll(cx.listener(|p, e: &ScrollEvent, _, cx| {
                if e.modifiers.shift {
                    return;
                }
                if let Some(g) = p.geometry {
                    p.wheel += f32::from(e.delta.pixel_delta(px(g.line_h)).y) / g.line_h;
                    let lines = p.wheel.trunc() as i32;
                    p.wheel -= lines as f32;
                    if lines != 0 {
                        p.screen.scroll(lines);
                        cx.notify();
                    }
                }
                cx.stop_propagation();
            }))
            .child(TerminalElement(cx.entity()))
    }
}
