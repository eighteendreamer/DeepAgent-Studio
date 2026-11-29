//! Rust port of the existing terminalInputPolicy.ts; confirmations remain in the UI.
use std::sync::LazyLock;
pub struct Paste {
    pub text: String,
    pub reasons: Vec<&'static str>,
}
pub fn inspect(text: &str) -> Result<Paste, String> {
    if text.len() > 256 * 1024 {
        return Err("粘贴超过 256 KiB 上限".into());
    }
    let mut reasons = Vec::new();
    if text.contains(['\r', '\n', '\u{2028}', '\u{2029}']) {
        reasons.push("多行文本");
    }
    let forbidden =
        |c: char| matches!(c,'\0'..='\u{8}'|'\u{b}'|'\u{c}'|'\u{e}'..='\u{1f}'|'\u{7f}'..='\u{9f}');
    if text.chars().any(forbidden) {
        reasons.push("控制字符");
    }
    static DANGEROUS: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)(?:\brm\s+[^\r\n]*-[^\s]*[rf]|\b(?:sudo|mkfs|dd|shutdown|reboot|format|diskpart)\b|\b(?:curl|wget)\b[^\r\n]*\|[^\r\n]*\b(?:sh|bash|zsh)\b|\b(?:remove-item|invoke-expression|iex)\b|:\(\)\s*\{)").expect("existing paste policy regex")
    });
    if DANGEROUS.is_match(text) {
        reasons.push("高风险命令");
    }
    if text.encode_utf16().count() > 32 * 1024 {
        reasons.push("大段文本");
    }
    let text = text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .filter(|c| !forbidden(*c))
        .collect();
    Ok(Paste { text, reasons })
}
