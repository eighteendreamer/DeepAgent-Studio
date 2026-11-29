//! One GPUI Element paints only the visible grid; no entity per cell/history line.
use super::{
    glyph, palette,
    screen::{Frame, GridSize},
    view::TerminalView,
};
use alacritty_terminal::{index::Side, term::cell::Flags, vte::ansi::CursorShape};
use gpui_kit::*;
use std::rc::Rc;

#[derive(Clone, Copy, Debug)]
pub(super) struct Geometry {
    pub origin: Point<Pixels>,
    pub cell_w: f32,
    pub line_h: f32,
    pub grid: GridSize,
}
impl Geometry {
    pub fn measure(bounds: Bounds<Pixels>, advance: f32, scale: f32) -> Self {
        let snap = |v: Pixels| px((f32::from(v) * scale).round() / scale);
        let origin = point(snap(bounds.left() + px(8.)), snap(bounds.top() + px(8.)));
        let line_h = (20. * scale).round() / scale;
        Self {
            origin,
            cell_w: advance.max(1.),
            line_h,
            grid: GridSize::new(
                ((f32::from(bounds.right() - origin.x) - 8.) / advance.max(1.))
                    .floor()
                    .max(2.) as usize,
                ((f32::from(bounds.bottom() - origin.y) - 8.) / line_h)
                    .floor()
                    .max(1.) as usize,
            ),
        }
    }
    pub fn cell(self, point: Point<Pixels>) -> (usize, usize, Side) {
        let x = (f32::from(point.x - self.origin.x) / self.cell_w).max(0.);
        let y = (f32::from(point.y - self.origin.y) / self.line_h).max(0.);
        (
            (y as usize).min(self.grid.rows - 1),
            (x as usize).min(self.grid.cols - 1),
            if x.fract() < 0.5 {
                Side::Left
            } else {
                Side::Right
            },
        )
    }
    pub fn bounds(self, row: usize, col: usize, width: usize) -> Bounds<Pixels> {
        Bounds::new(
            self.origin + point(px(col as f32 * self.cell_w), px(row as f32 * self.line_h)),
            size(px(width as f32 * self.cell_w), px(self.line_h)),
        )
    }
}
pub(super) struct TerminalElement(pub Entity<TerminalView>);
pub(super) struct PaintState {
    geometry: Geometry,
    pub(super) quads: Vec<PaintQuad>,
    text: Vec<(Point<Pixels>, ShapedLine)>,
    overlay: Vec<PaintQuad>,
}
impl Element for TerminalElement {
    type RequestLayoutState = ();
    type PrepaintState = PaintState;
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        w: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (w.request_layout(style, [], cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) -> PaintState {
        let mut mono = font(crate::theme::fonts::family("cascadia-mono", true));
        mono.features = FontFeatures(std::sync::Arc::new(vec![
            ("liga".into(), 0),
            ("calt".into(), 0),
            ("dlig".into(), 0),
        ]));
        let probe = w.text_system().shape_line(
            "M".into(),
            px(14.),
            &[TextRun {
                len: 1,
                font: mono.clone(),
                color: white(),
                ..Default::default()
            }],
            None,
        );
        let g = Geometry::measure(bounds, f32::from(probe.width), w.scale_factor());
        let (frame, focused, composition) = self.0.update(cx, |p, cx| {
            p.geometry = Some(g);
            let changed = p.screen.size != g.grid;
            p.screen.resize(g.grid);
            if changed && p.live {
                cx.emit(super::TerminalEvent::Resize(
                    g.grid.cols as u16,
                    g.grid.rows as u16,
                ));
            }
            p.screen.cell_pixels = (
                (g.cell_w * w.scale_factor()).round() as u16,
                (g.line_h * w.scale_factor()).round() as u16,
            );
            (
                p.screen.frame(),
                p.focus.is_focused(w),
                p.composition.clone(),
            )
        });
        let mut paint = prepare(frame, g, &mono, focused, w);
        if !composition.is_empty() {
            let p = self.0.read(cx);
            let frame = p.screen.term.renderable_content();
            let at = g
                .bounds(
                    frame.cursor.point.line.0.max(0) as usize,
                    frame.cursor.point.column.0,
                    1,
                )
                .origin;
            let line = w.text_system().shape_line(
                composition.clone().into(),
                px(14.),
                &[TextRun {
                    len: composition.len(),
                    font: mono,
                    color: white(),
                    underline: Some(UnderlineStyle {
                        color: Some(white()),
                        thickness: px(1.),
                        wavy: false,
                    }),
                    ..Default::default()
                }],
                None,
            );
            paint.overlay.push(fill(
                Bounds::new(at, size(line.width, px(g.line_h))),
                rgb(0x34383e),
            ));
            paint.text.push((at, line));
        }
        paint
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        state: &mut PaintState,
        w: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.0.read(cx).focus.clone();
        w.handle_input(&focus, ElementInputHandler::new(bounds, self.0.clone()), cx);
        w.with_content_mask(Some(ContentMask { bounds }), |w| {
            w.paint_quad(fill(bounds, rgb(0x101114)));
            for quad in state.quads.drain(..) {
                w.paint_quad(quad);
            }
            for quad in state.overlay.drain(..) {
                w.paint_quad(quad);
            }
            for (at, line) in &state.text {
                if let Err(e) =
                    line.paint(*at, px(state.geometry.line_h), TextAlign::Left, None, w, cx)
                {
                    self.0.update(cx, |p, cx| {
                        if p.error.is_none() {
                            p.error = Some(format!("终端绘制失败：{e}"));
                            cx.notify();
                        }
                    });
                }
            }
        });
    }
}

pub(super) fn prepare(
    frame: Rc<Frame>,
    g: Geometry,
    mono: &Font,
    focused: bool,
    w: &Window,
) -> PaintState {
    let mut out = PaintState {
        geometry: g,
        quads: Vec::new(),
        text: Vec::new(),
        overlay: Vec::new(),
    };
    let cursor_row = frame.cursor.point.line.0 + frame.offset as i32;
    for (row, cells) in frame.lines.iter().enumerate() {
        let cursor_col = frame.cursor.point.column.0;
        let cursor_width = if cells
            .get(cursor_col)
            .is_some_and(|c| c.flags.contains(Flags::WIDE_CHAR))
        {
            2
        } else {
            1
        };
        let mut text = String::new();
        let mut runs = Vec::<TextRun>::new();
        let mut start = 0;
        let mut background: Option<(usize, Hsla)> = None;
        for (col, cell) in cells.iter().enumerate() {
            let (mut fg, mut bg) = (
                palette::resolve(cell.fg, &frame.colors),
                palette::resolve(cell.bg, &frame.colors),
            );
            if cell.flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            if frame.selected[row][col] {
                bg = rgb(0x394b61).into();
            }
            let cursor = cursor_row == row as i32 && cursor_col == col;
            let covered =
                cursor_row == row as i32 && (cursor_col..cursor_col + cursor_width).contains(&col);
            let block = covered && focused && frame.cursor.shape == CursorShape::Block;
            if block {
                bg = rgb(0xd8dee9).into();
                fg = rgb(0x101114).into();
            }
            if let Some((from, color)) = background {
                if color != bg {
                    out.quads.push(fill(g.bounds(row, from, col - from), color));
                    background = Some((col, bg));
                }
            } else {
                background = Some((col, bg));
            }
            if cursor && !block && frame.cursor.shape != CursorShape::Hidden {
                let b = g.bounds(row, col, cursor_width);
                out.overlay
                    .push(if !focused && frame.cursor.shape == CursorShape::Block {
                        outline(b, rgb(0xd8dee9), BorderStyle::Solid)
                    } else {
                        let b = match frame.cursor.shape {
                            CursorShape::Underline => Bounds::new(
                                point(b.left(), b.bottom() - px(2.)),
                                size(b.size.width, px(2.)),
                            ),
                            _ => Bounds::new(b.origin, size(px(2.), b.size.height)),
                        };
                        fill(b, rgb(0xd8dee9))
                    });
            }
            if cell
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }
            let mut ink = fg;
            if cell.flags.contains(Flags::DIM) {
                ink.a *= 0.6;
            }
            let blocks = if cell.flags.contains(Flags::HIDDEN) {
                None
            } else {
                glyph::blocks(cell.c)
            };
            if let Some(blocks) = &blocks {
                let b = g.bounds(row, col, 1);
                let scale = w.scale_factor();
                let snap = |p: Pixels| px((f32::from(p) * scale).round() / scale);
                for [x, y, width, height] in blocks {
                    let left = snap(b.left() + b.size.width * *x);
                    let top = snap(b.top() + b.size.height * *y);
                    let right = snap(b.left() + b.size.width * (*x + *width));
                    let bottom = snap(b.top() + b.size.height * (*y + *height));
                    out.overlay.push(fill(
                        Bounds::from_corners(point(left, top), point(right, bottom)),
                        ink,
                    ));
                }
            }
            let mut glyph =
                if cell.flags.contains(Flags::HIDDEN) || cell.c == '\t' || blocks.is_some() {
                    " ".to_owned()
                } else {
                    cell.c.to_string()
                };
            if let Some(zero) = cell.zerowidth() {
                glyph.extend(zero);
            }
            let pinned = !glyph.is_ascii() || cell.flags.contains(Flags::WIDE_CHAR);
            if pinned {
                flush(
                    &mut out,
                    &mut text,
                    &mut runs,
                    g.bounds(row, start, 1).origin,
                    w,
                );
            }
            if text.is_empty() {
                start = col;
            }
            let mut f = mono.clone();
            if cell.flags.contains(Flags::BOLD) {
                f.weight = FontWeight::BOLD;
            }
            if cell.flags.contains(Flags::ITALIC) {
                f.style = FontStyle::Italic;
            }
            let run = TextRun {
                len: glyph.len(),
                font: f,
                color: ink,
                underline: cell
                    .flags
                    .intersects(Flags::ALL_UNDERLINES)
                    .then_some(UnderlineStyle {
                        color: Some(ink),
                        thickness: px(1.),
                        wavy: cell.flags.contains(Flags::UNDERCURL),
                    }),
                ..Default::default()
            };
            if let Some(last) = runs.last_mut().filter(|r| {
                r.font == run.font && r.color == run.color && r.underline == run.underline
            }) {
                last.len += run.len;
            } else {
                runs.push(run);
            }
            text.push_str(&glyph);
            if pinned {
                flush(
                    &mut out,
                    &mut text,
                    &mut runs,
                    g.bounds(row, start, 1).origin,
                    w,
                );
            }
        }
        if let Some((start, color)) = background {
            out.quads
                .push(fill(g.bounds(row, start, cells.len() - start), color));
        }
        flush(
            &mut out,
            &mut text,
            &mut runs,
            g.bounds(row, start, 1).origin,
            w,
        );
    }
    out
}
fn flush(
    out: &mut PaintState,
    text: &mut String,
    runs: &mut Vec<TextRun>,
    at: Point<Pixels>,
    w: &Window,
) {
    if !text.is_empty() {
        let line = w
            .text_system()
            .shape_line(std::mem::take(text).into(), px(14.), runs, None);
        out.text.push((at, line));
        runs.clear();
    }
}
