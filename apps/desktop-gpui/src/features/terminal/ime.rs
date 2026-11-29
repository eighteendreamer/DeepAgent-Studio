//! Only the uncommitted preedit is editable. Terminal output is not an editor buffer.
use super::view::TerminalView;
use gpui_kit::*;
use std::ops::Range;

fn byte_at(text: &str, utf16: usize, ceil: bool) -> usize {
    let mut units = 0;
    for (byte, c) in text.char_indices() {
        if units >= utf16 {
            return byte;
        }
        if units + c.len_utf16() > utf16 {
            return if ceil { byte + c.len_utf8() } else { byte };
        }
        units += c.len_utf16();
    }
    text.len()
}
pub(super) fn byte_range(text: &str, r: Range<usize>) -> Range<usize> {
    let start = byte_at(text, r.start, false);
    start..byte_at(text, r.end.max(r.start), true).max(start)
}
impl EntityInputHandler for TerminalView {
    fn paste(&mut self, item: ClipboardItem, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = item.text() {
            if self.live && self.enabled {
                cx.emit(super::TerminalEvent::Paste(text));
            }
        }
    }
    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        self.enabled
    }
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let b = byte_range(&self.composition, r);
        *actual = Some(
            self.composition[..b.start].encode_utf16().count()
                ..self.composition[..b.end].encode_utf16().count(),
        );
        Some(self.composition[b].to_string())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.composition_selection.clone(),
            reversed: false,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        (!self.composition.is_empty()).then(|| 0..self.composition.encode_utf16().count())
    }
    fn unmark_text(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.composition.clear();
        self.composition_selection = 0..0;
        w.notify_text_input_changed(&self.focus);
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composition.clear();
        self.composition_selection = 0..0;
        self.screen.bottom();
        self.record_input(text.as_bytes().to_vec(), cx);
        w.notify_text_input_changed(&self.focus);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let bytes = r
            .map(|r| byte_range(&self.composition, r))
            .unwrap_or(0..self.composition.len());
        if self.composition.len() - bytes.len() + text.len() > super::input::INPUT_LIMIT {
            self.error = Some("输入法组合文本超过 64 KiB 上限".into());
            cx.notify();
            return;
        }
        let start = self.composition[..bytes.start].encode_utf16().count();
        self.composition.replace_range(bytes, text);
        let len = text.encode_utf16().count();
        let s = selection.unwrap_or(len..len);
        self.composition_selection = start + s.start.min(len)..start + s.end.max(s.start).min(len);
        self.screen.bottom();
        w.notify_text_input_changed(&self.focus);
        cx.notify();
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        _: Bounds<Pixels>,
        w: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let g = self.geometry?;
        let frame = self.screen.term.renderable_content();
        let row = frame.cursor.point.line.0.max(0) as usize;
        let origin = g.bounds(row, frame.cursor.point.column.0, 1).origin;
        let b = byte_range(&self.composition, r);
        let line = w.text_system().shape_line(
            self.composition.clone().into(),
            px(14.),
            &[TextRun {
                len: self.composition.len(),
                font: font(crate::theme::fonts::family("cascadia-mono", true)),
                color: white(),
                ..Default::default()
            }],
            None,
        );
        Some(Bounds::new(
            origin + point(line.x_for_index(b.start), px(0.)),
            size(
                (line.x_for_index(b.end) - line.x_for_index(b.start)).max(px(1.)),
                px(g.line_h),
            ),
        ))
    }
    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.composition_selection.end)
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.composition.encode_utf16().count())
    }
    fn set_selected_text_range(&mut self, r: Range<usize>, w: &mut Window, cx: &mut Context<Self>) {
        let len = self.composition.encode_utf16().count();
        self.composition_selection = r.start.min(len)..r.end.max(r.start).min(len);
        w.notify_text_selection_changed(&self.focus);
        cx.notify();
    }
}
