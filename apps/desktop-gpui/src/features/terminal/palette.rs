//! Fixed xterm palette for the isolated probe, not a second application theme store.
use alacritty_terminal::{
    term::color::Colors,
    vte::ansi::{Color, Rgb},
};

const ANSI: [u32; 16] = [
    0x1d1f21, 0xcc6666, 0xb5bd68, 0xf0c674, 0x81a2be, 0xb294bb, 0x8abeb7, 0xc5c8c6, 0x666666,
    0xd54e53, 0xb9ca4a, 0xe7c547, 0x7aa6da, 0xc397d8, 0x70c0b1, 0xeaeaea,
];
pub fn indexed(i: usize) -> Rgb {
    let value = match i {
        0..=15 => ANSI[i],
        16..=231 => {
            let n = i - 16;
            let level = |v| if v == 0 { 0 } else { 55 + 40 * v };
            (level(n / 36) << 16 | level(n / 6 % 6) << 8 | level(n % 6)) as u32
        }
        232..=255 => {
            let n = 8 + (i - 232) as u32 * 10;
            n << 16 | n << 8 | n
        }
        257 => 0x101114,
        _ => 0xd8dee9,
    };
    Rgb {
        r: (value >> 16) as u8,
        g: (value >> 8) as u8,
        b: value as u8,
    }
}
pub fn resolve(color: Color, colors: &Colors) -> gpui_kit::Hsla {
    let rgb = match color {
        Color::Spec(v) => v,
        Color::Indexed(i) => colors[i as usize].unwrap_or_else(|| indexed(i as usize)),
        Color::Named(n) => colors[n].unwrap_or_else(|| indexed(n as usize)),
    };
    gpui_kit::rgb((rgb.r as u32) << 16 | (rgb.g as u32) << 8 | rgb.b as u32).into()
}
