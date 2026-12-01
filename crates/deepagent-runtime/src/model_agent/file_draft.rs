//! Incremental display-only extraction; never supplies executable arguments.

use crate::events::ModelFileDraft;
use std::collections::VecDeque;

const PREVIEW_BYTES: usize = 8 * 1024;

#[derive(Default)]
struct Tail {
    text: VecDeque<char>,
    bytes: usize,
    dropped_lines: usize,
    truncated: bool,
}

impl Tail {
    fn push(&mut self, ch: char) {
        self.text.push_back(ch);
        self.bytes += ch.len_utf8();
        while self.bytes > PREVIEW_BYTES {
            let old = self.text.pop_front().unwrap();
            self.bytes -= old.len_utf8();
            self.dropped_lines += usize::from(old == '\n');
            self.truncated = true;
        }
    }
}

#[derive(Clone, Copy)]
enum Field {
    Key,
    Path,
    Before,
    After,
    Skip,
}

#[derive(Default)]
enum Mode {
    #[default]
    Normal,
    String {
        field: Field,
        escape: bool,
        unicode: Option<(u32, u8)>,
        high: Option<u16>,
    },
}

struct Frame {
    object: bool,
    key: String,
    expecting_key: bool,
}

/// Local projection of the existing path/content and old/new schemas. This
/// scanner consumes each character once, even when strings span many chunks.
pub(super) struct FileDraft {
    tool: String,
    frames: Vec<Frame>,
    mode: Mode,
    key: String,
    path: String,
    before: Tail,
    after: Tail,
    edit_index: usize,
    invalid: bool,
}

impl FileDraft {
    pub(super) fn new(tool: &str) -> Option<Self> {
        matches!(tool, "write_file" | "edit_file" | "multi_edit").then(|| Self {
            tool: tool.into(),
            frames: Vec::new(),
            mode: Mode::Normal,
            key: String::new(),
            path: String::new(),
            before: Tail::default(),
            after: Tail::default(),
            edit_index: 0,
            invalid: false,
        })
    }

    pub(super) fn snapshot(&self) -> ModelFileDraft {
        ModelFileDraft {
            path: (!self.path.is_empty()).then(|| self.path.clone()),
            before: self.before.text.iter().collect(),
            after: self.after.text.iter().collect(),
            before_start_line: self.before.dropped_lines + 1,
            after_start_line: self.after.dropped_lines + 1,
            edit_index: self.edit_index,
            truncated: self.before.truncated || self.after.truncated,
        }
    }

    fn field(&self) -> Field {
        let Some(frame) = self.frames.last() else {
            return Field::Skip;
        };
        if frame.object && frame.expecting_key {
            return Field::Key;
        }
        let root = self.frames.len() == 1;
        if root && frame.key == "path" {
            return Field::Path;
        }
        if root && self.tool == "write_file" && frame.key == "content" {
            return Field::After;
        }
        let edit = root && self.tool == "edit_file"
            || self.tool == "multi_edit"
                && self.frames.len() == 3
                && self.frames[0].key == "edits"
                && !self.frames[1].object;
        if edit {
            match frame.key.as_str() {
                "old" => Field::Before,
                "new" => Field::After,
                _ => Field::Skip,
            }
        } else {
            Field::Skip
        }
    }

    fn append(&mut self, field: Field, ch: char) {
        match field {
            Field::Key if self.key.len() < 64 => self.key.push(ch),
            Field::Key => self.invalid = true,
            Field::Path if self.path.len() + ch.len_utf8() <= 2048 => self.path.push(ch),
            Field::Path => self.invalid = true,
            Field::Before => self.before.push(ch),
            Field::After => self.after.push(ch),
            Field::Skip => {}
        }
    }

    pub(super) fn push(&mut self, text: &str) {
        for ch in text.chars() {
            if self.invalid {
                break;
            }
            match std::mem::take(&mut self.mode) {
                Mode::Normal => self.structural(ch),
                Mode::String {
                    field,
                    escape,
                    unicode,
                    high,
                } => self.string_char(ch, field, escape, unicode, high),
            }
        }
    }

    fn structural(&mut self, ch: char) {
        match ch {
            '"' => {
                let field = self.field();
                if matches!(field, Field::Key) {
                    self.key.clear();
                }
                if matches!(field, Field::Path) {
                    self.path.clear();
                }
                if matches!(field, Field::Before) {
                    self.before = Tail::default();
                }
                if matches!(field, Field::After) {
                    self.after = Tail::default();
                }
                self.mode = Mode::String {
                    field,
                    escape: false,
                    unicode: None,
                    high: None,
                };
            }
            '{' | '[' => {
                if self.frames.len() >= 16 {
                    self.invalid = true;
                    return;
                }
                if self.tool == "multi_edit"
                    && ch == '{'
                    && self.frames.len() == 2
                    && self.frames[0].key == "edits"
                    && !self.frames[1].object
                {
                    self.edit_index += 1;
                    self.before = Tail::default();
                    self.after = Tail::default();
                }
                self.frames.push(Frame {
                    object: ch == '{',
                    key: String::new(),
                    expecting_key: ch == '{',
                });
            }
            '}' | ']' => {
                if !self
                    .frames
                    .pop()
                    .is_some_and(|frame| frame.object == (ch == '}'))
                {
                    self.invalid = true;
                }
            }
            ':' => {
                if let Some(frame) = self.frames.last_mut() {
                    frame.expecting_key = false;
                }
            }
            ',' => {
                if let Some(frame) = self.frames.last_mut() {
                    frame.expecting_key = frame.object;
                    frame.key.clear();
                }
            }
            _ => {}
        }
    }

    fn string_char(
        &mut self,
        ch: char,
        field: Field,
        mut escape: bool,
        mut unicode: Option<(u32, u8)>,
        mut high: Option<u16>,
    ) {
        let mut decoded = None;
        if let Some((value, count)) = unicode {
            let Some(digit) = ch.to_digit(16) else {
                self.invalid = true;
                return;
            };
            let value = value * 16 + digit;
            unicode = (count < 3).then_some((value, count + 1));
            if count == 3 {
                if let Some(first) = high.take() {
                    if !(0xdc00..=0xdfff).contains(&value) {
                        self.invalid = true;
                        return;
                    }
                    decoded = char::from_u32(
                        0x10000 + ((u32::from(first) - 0xd800) << 10) + value - 0xdc00,
                    );
                } else if (0xd800..=0xdbff).contains(&value) {
                    high = Some(value as u16);
                } else {
                    decoded = char::from_u32(value);
                    if decoded.is_none() {
                        self.invalid = true;
                    }
                }
            }
        } else if escape {
            if high.is_some() && ch != 'u' {
                self.invalid = true;
                return;
            }
            escape = false;
            decoded = match ch {
                'u' => {
                    unicode = Some((0, 0));
                    None
                }
                '"' => Some('"'),
                '\\' => Some('\\'),
                '/' => Some('/'),
                'n' => Some('\n'),
                'r' => Some('\r'),
                't' => Some('\t'),
                'b' => Some('\u{8}'),
                'f' => Some('\u{c}'),
                _ => {
                    self.invalid = true;
                    None
                }
            };
        } else if ch == '\\' {
            escape = true;
        } else if ch == '"' {
            if high.is_some() {
                self.invalid = true;
            }
            if matches!(field, Field::Key) {
                if let Some(frame) = self.frames.last_mut() {
                    frame.key = std::mem::take(&mut self.key);
                }
            }
            return;
        } else if ch < ' ' || high.is_some() {
            self.invalid = true;
        } else {
            decoded = Some(ch);
        }
        if let Some(decoded) = decoded {
            self.append(field, decoded);
        }
        self.mode = Mode::String {
            field,
            escape,
            unicode,
            high,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfinished_json_stream_decodes_split_escapes_and_emits_before_closing_arguments() {
        let mut draft = FileDraft::new("write_file").unwrap();
        draft.push(r#"{"path":"src/a.html","content":"first\n\"title\"\uD83D"#);
        assert_eq!(draft.snapshot().path.as_deref(), Some("src/a.html"));
        assert_eq!(draft.snapshot().after, "first\n\"title\"");
        draft.push(r#"\uDE42\tlast"#);
        assert_eq!(draft.snapshot().after, "first\n\"title\"🙂\tlast");
        draft.push("\"}");
        assert_eq!(draft.snapshot().after_start_line, 1);
    }

    #[test]
    fn edit_and_multi_edit_expose_only_actual_mutation_fields() {
        let mut edit = FileDraft::new("edit_file").unwrap();
        edit.push(r#"{"new":"after","irrelevant":{"content":"no"},"old":"before","path":"a.rs"}"#);
        assert_eq!(edit.snapshot().before, "before");
        assert_eq!(edit.snapshot().after, "after");
        let mut multi = FileDraft::new("multi_edit").unwrap();
        multi.push(
            r#"{"path":"a.rs","edits":[{"old":"one","new":"two"},{"old":"three","new":"four"#,
        );
        assert_eq!(multi.snapshot().edit_index, 2);
        assert_eq!(multi.snapshot().before, "three");
        assert_eq!(multi.snapshot().after, "four");
        assert!(FileDraft::new("bash").is_none());
        assert!(FileDraft::new("read_file").is_none());
    }

    #[test]
    fn huge_stream_retains_bounded_unicode_tail_and_real_line_offset() {
        let mut draft = FileDraft::new("write_file").unwrap();
        draft.push(r#"{"content":""#);
        for _ in 0..20_000 {
            draft.push("中🙂\\n");
        }
        let snapshot = draft.snapshot();
        assert!(snapshot.after.len() <= PREVIEW_BYTES);
        assert!(snapshot.after_start_line > 1);
        assert!(snapshot.truncated);
        assert!(snapshot.after.ends_with("中🙂\n"));
        draft.push(r#"","path":"last.html"}"#);
        assert_eq!(draft.snapshot().path.as_deref(), Some("last.html"));
    }

    #[test]
    fn every_chunk_boundary_preserves_quotes_unicode_and_ignores_fake_fields_in_content() {
        let expected = "line\n\"path\":\"fake\" \\ tab\t🙂中文";
        let input = serde_json::json!({"path":"real.html","content":expected}).to_string();
        for split in input.char_indices().map(|(i, _)| i) {
            let mut draft = FileDraft::new("write_file").unwrap();
            draft.push(&input[..split]);
            draft.push(&input[split..]);
            assert_eq!(draft.snapshot().after, expected);
            assert_eq!(draft.snapshot().path.as_deref(), Some("real.html"));
        }
        let mut draft = FileDraft::new("write_file").unwrap();
        for ch in input.chars() {
            draft.push(&ch.to_string());
        }
        assert_eq!(draft.snapshot().after, expected);
    }

    #[test]
    fn malformed_escape_freezes_display_without_reinterpreting_following_keys() {
        for input in [
            r#"{"content":"ok\qbad"#,
            r#"{"content":"ok\uD800\n"#,
            r#"{"content":"ok\uDE00"#,
        ] {
            let mut draft = FileDraft::new("write_file").unwrap();
            draft.push(input);
            draft.push(r#"","path":"do-not-reinterpret.html"}"#);
            assert!(draft.invalid);
            assert_eq!(draft.snapshot().after, "ok");
            assert_eq!(draft.snapshot().path, None);
        }
    }
}
