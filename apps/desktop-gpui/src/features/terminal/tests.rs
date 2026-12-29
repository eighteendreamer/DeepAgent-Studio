use super::{
    element::Geometry,
    glyph, ime, input, probe,
    screen::{GridSize, Screen, HISTORY},
};
use alacritty_terminal::{
    grid::Dimensions,
    index::Side,
    selection::SelectionType,
    term::{cell::Flags, TermMode},
    vte::ansi::{Color, CursorShape, Rgb},
};
use gpui_kit::{
    point, px, size, test::TestWindowExt, AnyWindowHandle, AppContext, Bounds, EntityInputHandler,
    Keystroke, ScrollDelta, TestAppContext, WindowBounds, WindowOptions,
};

fn row(s: &mut Screen, n: usize) -> String {
    s.frame().lines[n]
        .iter()
        .filter(|c| {
            !c.flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        })
        .map(|c| c.c)
        .collect::<String>()
        .trim_end()
        .to_string()
}
#[test]
fn utf8_and_ansi_are_invariant_at_every_byte_boundary() {
    let mut reference = Screen::new(GridSize::new(100, 30));
    reference.feed(probe::SAMPLE.as_bytes()).unwrap();
    let frame = reference.frame();
    for split in 0..probe::SAMPLE.len() {
        let mut s = Screen::new(reference.size);
        s.feed(&probe::SAMPLE.as_bytes()[..split]).unwrap();
        s.feed(&probe::SAMPLE.as_bytes()[split..]).unwrap();
        let actual = s.frame();
        for (r, (a, b)) in actual.lines.iter().zip(&frame.lines).enumerate() {
            for (c, (a, b)) in a.iter().zip(b).enumerate() {
                assert_eq!(a, b, "split={split}, row={r}, col={c}");
            }
        }
        assert_eq!(s.frame().cursor.point, frame.cursor.point);
    }
    let mut bytewise = Screen::new(reference.size);
    for b in probe::SAMPLE.as_bytes() {
        bytewise.feed(&[*b]).unwrap();
    }
    assert_eq!(bytewise.frame().lines, frame.lines);
}
#[test]
fn unicode_width_combining_color_cursor_and_alternate_screen() {
    let mut s = Screen::new(GridSize::new(20, 5));
    s.feed("中😀e\u{301}\x1b[38;2;1;2;3mX\x1b[0m\x1b[4 q".as_bytes())
        .unwrap();
    let f = s.frame();
    assert!(f.lines[0][0].flags.contains(Flags::WIDE_CHAR));
    assert!(f.lines[0][1].flags.contains(Flags::WIDE_CHAR_SPACER));
    assert_eq!(f.lines[0][2].c, '😀');
    assert_eq!(f.lines[0][4].zerowidth(), Some(['\u{301}'].as_slice()));
    assert_eq!(f.lines[0][5].fg, Color::Spec(Rgb { r: 1, g: 2, b: 3 }));
    assert_eq!(f.cursor.shape, CursorShape::Underline);
    s.feed(b"\x1b[?1049h\x1b[Halternate").unwrap();
    assert_eq!(row(&mut s, 0), "alternate");
    s.feed(b"\x1b[?1049l").unwrap();
    assert_eq!(s.frame().lines, f.lines);
}
#[test]
fn query_replies_are_separate_bytes_and_osc52_is_never_forwarded() {
    let mut s = Screen::new(GridSize::new(80, 24));
    let reply = s.feed(b"\x1b[3;5H\x1b[6n\x1b[18t\x1b]10;?\x07").unwrap();
    let reply = String::from_utf8(reply).unwrap();
    assert!(reply.starts_with("\x1b[3;5R\x1b[8;24;80t"), "{reply:?}");
    assert!(reply.contains("rgb:d8d8/dede/e9e9"), "{reply:?}");
    assert!(s
        .feed(b"\x1b]52;c;Zml4dHVyZQ==\x07\x1b]52;c;?\x07")
        .unwrap()
        .is_empty());
    assert_eq!(row(&mut s, 0), "");
}
#[test]
fn resizing_reflows_and_selection_uses_scrolled_grid_coordinates() {
    let mut s = Screen::new(GridSize::new(12, 3));
    s.feed(b"abcdefghijklmnopqrst").unwrap();
    s.resize(GridSize::new(24, 3));
    assert_eq!(row(&mut s, 0), "abcdefghijklmnopqrst");
    s.select(0, 0, Side::Left, SelectionType::Simple);
    s.extend(0, 19, Side::Right);
    assert_eq!(s.selected_text().as_deref(), Some("abcdefghijklmnopqrst"));
    for i in 0..12 {
        s.feed(format!("\r\nrow {i}").as_bytes()).unwrap();
    }
    s.scroll(3);
    let f = s.frame();
    assert_eq!(f.offset, 3);
    let expected = row(&mut s, 0);
    s.select(0, 0, Side::Left, SelectionType::Lines);
    assert_eq!(s.selected_text().unwrap().trim(), expected);
    s.bottom();
    assert_eq!(s.frame().offset, 0);
}
#[test]
fn history_and_visible_snapshots_are_bounded_and_reused() {
    let mut s = Screen::new(GridSize::new(80, 24));
    for _ in 0..HISTORY + 100 {
        s.feed(b"\r\nbounded history").unwrap();
    }
    assert!(s.term.grid().history_size() <= HISTORY);
    let f = s.frame();
    assert_eq!(f.lines.len(), 24);
    assert_eq!(f.lines[0].len(), 80);
    assert!(std::rc::Rc::ptr_eq(&f, &s.frame()));
    s.feed(b"x").unwrap();
    assert!(!std::rc::Rc::ptr_eq(&f, &s.frame()));
}
#[test]
fn protocol_response_flood_fails_with_a_bounded_result() {
    let mut s = Screen::new(GridSize::new(80, 24));
    assert!(s.feed(&b"\x1b[6n".repeat(20000)).is_err());
    assert!(s.feed(b"ok").is_ok());
}
#[test]
fn synchronized_output_flushes_at_end_or_timeout_including_query_replies() {
    let mut s = Screen::new(GridSize::new(80, 24));
    s.feed(b"before\x1b[?2026h after\x1b[6n").unwrap();
    assert_eq!(row(&mut s, 0), "before");
    let deadline = s.sync_deadline().expect("sync update timer");
    assert!(s.expire_sync(deadline));
    assert_eq!(row(&mut s, 0), "before after");
    assert_eq!(s.feed(&[]).unwrap(), b"\x1b[1;13R");
    s.feed(b"\x1b[?2026h done\x1b[?2026l").unwrap();
    assert_eq!(row(&mut s, 0), "before after done");
    assert!(s.sync_deadline().is_none());
}
#[test]
fn xterm_keys_modes_modifiers_and_paste_are_encoded_without_printable_duplication() {
    let key =
        |k: &'static str, mode| input::key_bytes(&Keystroke::parse(k).unwrap(), mode).unwrap();
    assert_eq!(key("ctrl-c", TermMode::empty()), b"\x03");
    assert_eq!(key("up", TermMode::APP_CURSOR), b"\x1bOA");
    assert_eq!(key("ctrl-shift-right", TermMode::empty()), b"\x1b[1;6C");
    assert_eq!(key("f5", TermMode::empty()), b"\x1b[15~");
    assert_eq!(key("shift-tab", TermMode::empty()), b"\x1b[Z");
    assert_eq!(key("alt-x", TermMode::empty()), b"\x1bx");
    assert!(input::key_bytes(&Keystroke::parse("x").unwrap(), TermMode::empty()).is_none());
    assert_eq!(
        input::paste_bytes("a\r\n中\x1b", TermMode::BRACKETED_PASTE),
        "\x1b[200~a\n中\x1b[201~".as_bytes()
    );
}
#[test]
fn fractional_dpi_hit_testing_and_qr_quadrants_share_the_same_grid() {
    for scale in [1., 1.25, 1.5, 2.] {
        let g = Geometry::measure(
            Bounds::new(point(px(0.3), px(0.7)), size(px(900.), px(600.))),
            8.4,
            scale,
        );
        assert!(
            (f32::from(g.origin.x) * scale - (f32::from(g.origin.x) * scale).round()).abs() < 0.001
        );
        let b = g.bounds(4, 7, 1);
        assert_eq!(
            g.cell(b.origin + point(px(g.cell_w * 0.8), px(g.line_h * 0.5))),
            (4, 7, Side::Right)
        );
    }
    assert_eq!(glyph::blocks('█').unwrap(), vec![[0., 0., 1., 1.]]);
    let upper = glyph::blocks('▀').unwrap();
    let lower = glyph::blocks('▄').unwrap();
    assert_eq!(upper[0][3] + lower[0][3], 1.);
    assert_eq!(ime::byte_range("a😀中", 2..3), 1..5);
}

fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, gpui_kit::Entity<probe::TerminalProbe>) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::theme::init(cx);
        cx.set_reduce_motion(true);
        let (window, entity) = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1100.), px(740.)),
                    cx,
                ))),
                ..gpui_kit::component::TitleBar::window_options()
            },
            cx,
            |w, cx| cx.new(|cx| probe::TerminalProbe::new(w, cx)),
        )
        .unwrap();
        (window, entity)
    })
}
#[gpui_kit::test]
fn native_probe_controls_scroll_selection_and_ime_use_real_view(cx: &mut TestAppContext) {
    let (h, probe) = open(cx);
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        let terminal = probe.read(cx).terminal.clone();
        w.click("probe-query", cx);
        w.render_frame(cx);
        assert!(!terminal.read(cx).last_reply.is_empty());
        w.click("probe-paste", cx);
        assert!(terminal.read(cx).last_input.starts_with(b"\x1b[200~"));
        w.click("probe-alternate", cx);
        assert!(terminal
            .read(cx)
            .screen
            .mode()
            .contains(TermMode::ALT_SCREEN));
        w.click("probe-alternate", cx);
        assert!(!terminal
            .read(cx)
            .screen
            .mode()
            .contains(TermMode::ALT_SCREEN));
        w.click("probe-history", cx);
        w.render_frame(cx);
        w.scroll("terminal-surface", ScrollDelta::Lines(point(0., 4.)), cx);
        w.render_frame(cx);
        assert!(terminal.read(cx).screen.term.grid().display_offset() > 0);
        let g = terminal.read(cx).geometry.unwrap();
        let from = g.bounds(0, 0, 1).origin;
        let to = g.bounds(0, 6, 1).origin;
        w.drag(from + point(px(1.), px(5.)), to + point(px(1.), px(5.)), cx);
        assert!(!terminal.read(cx).screen.selected_text().unwrap().is_empty());
        w.press("ctrl-shift-c", cx);
        assert_eq!(
            cx.read_from_clipboard().unwrap().text(),
            terminal.read(cx).screen.selected_text()
        );
        w.render_frame(cx);
        let toast = w.find("copy-notification").bounds();
        assert!((toast.center().x - w.viewport_size().width / 2.).abs() <= px(1.));
        assert_eq!(w.viewport_size().height - toast.bottom(), px(24.));
        w.click("probe-reset", cx);
        w.render_frame(cx);
        w.click("terminal-surface", cx);
        w.render_frame(cx);
        w.input("中文😀", cx);
        assert_eq!(terminal.read(cx).last_input, "😀".as_bytes());
        assert_eq!(terminal.read(cx).input_bytes_total, "中文😀".len() as u64);
        terminal.update(cx, |t, cx| {
            t.replace_and_mark_text_in_range(None, "拼音😀", Some(2..4), w, cx);
            assert_eq!(t.composition_selection, 2..4);
            assert_eq!(t.last_input, "😀".as_bytes(), "preedit must not submit");
            assert_eq!(t.input_bytes_total, "中文😀".len() as u64);
            t.replace_and_mark_text_in_range(Some(0..2), "中文", Some(2..2), w, cx);
            assert_eq!(t.composition, "中文😀");
            let viewport = Bounds::new(point(px(0.), px(0.)), w.viewport_size());
            let caret = t.bounds_for_range(0..2, viewport, w, cx).unwrap();
            assert!(viewport.contains(&caret.origin));
            t.replace_text_in_range(None, "中文😀", w, cx);
            assert!(t.composition.is_empty());
            assert_eq!(t.last_input, "中文😀".as_bytes());
        });
        w.press("ctrl-c", cx);
        assert_eq!(terminal.read(cx).last_input, b"\x03");
    })
    .unwrap();
    for (elapsed, visible) in [(1799, true), (2, false)] {
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(elapsed));
        cx.run_until_parked();
        cx.update_window(h, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.try_find("copy-notification").is_some(), visible);
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn native_probe_resize_dpi_and_composition_limits(cx: &mut TestAppContext) {
    let (h, probe) = open(cx);
    for (width, scale) in [(1100., 1.), (600., 1.25), (800., 1.5), (1100., 2.)] {
        cx.simulate_window_resize(h, size(px(width), px(740.)));
        cx.simulate_window_scale_factor_change(h, scale);
        cx.update_window(h, |_, w, cx| {
            w.render_frame(cx);
            let terminal = probe.read(cx).terminal.clone();
            let t = terminal.read(cx);
            let g = t.geometry.unwrap();
            assert_eq!(t.screen.size, g.grid);
            assert!(g.grid.cols >= 40 && g.grid.rows >= 10);
            assert!(
                g.bounds(g.grid.rows - 1, g.grid.cols - 1, 1).right() <= w.viewport_size().width
            );
            terminal.update(cx, |t, cx| {
                let oversized = "x".repeat(64 * 1024 + 1);
                t.record_input(oversized.as_bytes().to_vec(), cx);
                assert_eq!(t.input_bytes_total, 0);
                t.replace_and_mark_text_in_range(None, "😀", Some(0..2), w, cx);
                t.replace_and_mark_text_in_range(Some(2..2), &oversized, None, w, cx);
                assert_eq!(t.composition, "😀");
                t.unmark_text(w, cx);
                assert_eq!(
                    t.input_bytes_total, 0,
                    "cancelled composition must not commit"
                );
                assert!(t.composition.is_empty());
                t.reset(cx);
            });
        })
        .unwrap();
    }
}

#[test]
fn offline_parser_throughput_probe() {
    let chunk = "\x1b[32mThroughput fixture 中文\x1b[0m\r\n"
        .repeat(1600)
        .into_bytes();
    let mut s = Screen::new(GridSize::new(120, 40));
    let start = std::time::Instant::now();
    for _ in 0..32 {
        s.feed(&chunk).unwrap();
    }
    let elapsed = start.elapsed();
    let snap = std::time::Instant::now();
    let f = s.frame();
    eprintln!(
        "TERMINAL_PROBE bytes={} parse_ms={:.3} snapshot_ms={:.3} visible_cells={}",
        chunk.len() * 32,
        elapsed.as_secs_f64() * 1000.,
        snap.elapsed().as_secs_f64() * 1000.,
        f.lines.len() * s.size.cols
    );
    assert_eq!(f.lines.len(), 40);
}

#[gpui_kit::test]
fn wide_block_cursor_covers_the_whole_character(cx: &mut TestAppContext) {
    let (h, probe) = open(cx);
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        let terminal = probe.read(cx).terminal.clone();
        let (frame, g) = terminal.update(cx, |t, cx| {
            t.reset(cx);
            t.feed("中x\x1b[H".as_bytes(), cx);
            (t.screen.frame(), t.geometry.unwrap())
        });
        let font = gpui_kit::font(crate::theme::fonts::family("cascadia-mono", true));
        let paint = super::element::prepare(frame, g, &font, true, w);
        assert_eq!(paint.quads[0].bounds.origin, g.origin);
        assert_eq!(paint.quads[0].bounds.size.width, px(2. * g.cell_w));
    })
    .unwrap();
}
