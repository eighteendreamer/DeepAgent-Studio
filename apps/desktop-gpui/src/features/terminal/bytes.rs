//! Preserve raw bytes and keep incomplete UTF-8 codepoints out of vte 0.15's
//! `advance_partial_utf8`: that branch can consume following ASCII while only
//! printing the first character (e.g. split `· 中文` after the first byte of `·`).
//! This is framing, not decoding: invalid bytes/control sequences pass unchanged.
#[derive(Default)]
pub(super) struct ByteBoundary {
    tail: Vec<u8>,
}
impl ByteBoundary {
    pub fn finish(&mut self) -> bool {
        !std::mem::take(&mut self.tail).is_empty()
    }
    pub fn push(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut ready = std::mem::take(&mut self.tail);
        ready.extend_from_slice(bytes);
        // A valid incomplete UTF-8 suffix occupies at most three bytes. Inspect
        // only the last four bytes, not every character or the ANSI grammar.
        if let Some(start) = (ready.len().saturating_sub(4)..ready.len())
            .rev()
            .find(|&i| ready[i] & 0xc0 != 0x80)
        {
            if std::str::from_utf8(&ready[start..]).is_err_and(|e| e.error_len().is_none()) {
                self.tail = ready.split_off(start);
            }
        }
        ready
    }
}
