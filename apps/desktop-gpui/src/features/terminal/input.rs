//! Legacy xterm input encoding, separate from text commit (IME) and session policy.
use alacritty_terminal::term::TermMode;
use gpui_kit::Keystroke;
pub(super) const INPUT_LIMIT: usize = 64 * 1024;

pub fn key_bytes(key: &Keystroke, mode: TermMode) -> Option<Vec<u8>> {
    let m = key.modifiers;
    if m.platform || (m.control && m.shift && matches!(key.key.as_str(), "c" | "v")) {
        return None;
    }
    let modifier = 1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.control);
    let final_byte = match key.key.as_str() {
        "up" => Some('A'),
        "down" => Some('B'),
        "right" => Some('C'),
        "left" => Some('D'),
        "home" => Some('H'),
        "end" => Some('F'),
        _ => None,
    };
    if let Some(final_byte) = final_byte {
        return Some(
            if modifier != 1 {
                format!("\x1b[1;{modifier}{final_byte}")
            } else if mode.contains(TermMode::APP_CURSOR) {
                format!("\x1bO{final_byte}")
            } else {
                format!("\x1b[{final_byte}")
            }
            .into_bytes(),
        );
    }
    let function = match key.key.as_str() {
        "f1" => Some('P'),
        "f2" => Some('Q'),
        "f3" => Some('R'),
        "f4" => Some('S'),
        _ => None,
    };
    if let Some(f) = function {
        return Some(
            if modifier == 1 {
                format!("\x1bO{f}")
            } else {
                format!("\x1b[1;{modifier}{f}")
            }
            .into_bytes(),
        );
    }
    let tilde = match key.key.as_str() {
        "insert" => 2,
        "delete" => 3,
        "pageup" => 5,
        "pagedown" => 6,
        "f5" => 15,
        "f6" => 17,
        "f7" => 18,
        "f8" => 19,
        "f9" => 20,
        "f10" => 21,
        "f11" => 23,
        "f12" => 24,
        _ => 0,
    };
    if tilde != 0 {
        return Some(
            if modifier == 1 {
                format!("\x1b[{tilde}~")
            } else {
                format!("\x1b[{tilde};{modifier}~")
            }
            .into_bytes(),
        );
    }
    let mut bytes = match key.key.as_str() {
        "enter" => vec![b'\r'],
        "backspace" => vec![0x7f],
        "escape" => vec![0x1b],
        "tab" if m.shift => b"\x1b[Z".to_vec(),
        "tab" => vec![b'\t'],
        _ if m.control => {
            let code = match key.key.as_str() {
                "space" | "@" | "2" => 0,
                "[" | "3" => 27,
                "\\" | "4" => 28,
                "]" | "5" => 29,
                "^" | "6" => 30,
                "_" | "7" | "/" => 31,
                "?" | "8" => 127,
                s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphabetic() => {
                    s.as_bytes()[0].to_ascii_uppercase() - b'@'
                }
                _ => return None,
            };
            vec![code]
        }
        _ if m.alt => key
            .key_char
            .as_deref()
            .filter(|c| !c.is_empty())
            .or_else(|| (key.key.chars().count() == 1).then_some(key.key.as_str()))?
            .as_bytes()
            .to_vec(),
        // Plain printable input MUST come from EntityInputHandler, never both routes.
        _ => return None,
    };
    if m.alt {
        bytes.insert(0, 0x1b);
    }
    Some(bytes)
}

/// Encoding only. Live-session paste inspection/approval belongs to the existing
/// input-policy seam in P4; this probe has no live input sink or clipboard reader.
pub fn paste_bytes(text: &str, mode: TermMode) -> Vec<u8> {
    let clean = text.replace("\r\n", "\n").replace('\r', "\n");
    let clean: String = clean
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect();
    if mode.contains(TermMode::BRACKETED_PASTE) {
        format!("\x1b[200~{clean}\x1b[201~").into_bytes()
    } else {
        clean.replace('\n', "\r").into_bytes()
    }
}
