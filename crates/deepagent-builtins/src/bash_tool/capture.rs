//! Local capture boundary: fixed-size head/tail in memory, complete bytes on disk.
use std::collections::VecDeque;
use std::io::{Read, Seek, SeekFrom, Write};

pub(super) const CAPTURE_BYTES: usize = 64 * 1024;

pub(super) struct CapturedStream {
    file: tempfile::NamedTempFile,
    head: Vec<u8>,
    tail: VecDeque<u8>,
    bytes: u64,
    error: Option<std::io::Error>,
}

impl CapturedStream {
    pub(super) fn new() -> std::io::Result<Self> {
        Ok(Self {
            file: tempfile::NamedTempFile::new()?,
            head: Vec::new(),
            tail: VecDeque::new(),
            bytes: 0,
            error: None,
        })
    }

    pub(super) fn push(&mut self, bytes: &[u8]) {
        if self.error.is_none() {
            if let Err(error) = self.file.write_all(bytes) {
                self.error = Some(error);
            }
        }
        self.bytes += bytes.len() as u64;
        let head = bytes
            .len()
            .min((CAPTURE_BYTES / 2).saturating_sub(self.head.len()));
        self.head.extend_from_slice(&bytes[..head]);
        for byte in &bytes[head..] {
            if self.tail.len() == CAPTURE_BYTES / 2 {
                self.tail.pop_front();
            }
            self.tail.push_back(*byte);
        }
    }

    pub(super) fn preview(&self) -> String {
        if self.bytes <= CAPTURE_BYTES as u64 {
            let bytes = self
                .head
                .iter()
                .chain(self.tail.iter())
                .copied()
                .collect::<Vec<_>>();
            return decode_output(&bytes);
        }
        let mut text = decode_output(&self.head);
        let omitted = self
            .bytes
            .saturating_sub((self.head.len() + self.tail.len()) as u64);
        if omitted > 0 {
            text.push_str(&format!("\n... [{omitted} bytes omitted] ...\n"));
        }
        text.push_str(&decode_output(
            &self.tail.iter().copied().collect::<Vec<_>>(),
        ));
        text
    }

    pub(super) fn len(&self) -> usize {
        self.bytes as usize
    }

    pub(super) fn read_error(&mut self, error: std::io::Error) {
        self.error.get_or_insert(error);
    }

    pub(super) fn check(&mut self) -> std::io::Result<()> {
        self.error.take().map_or(Ok(()), Err)
    }

    pub(super) fn write_json(&mut self, writer: &mut impl Write) -> std::io::Result<()> {
        if let Some(error) = self.error.take() {
            return Err(error);
        }
        self.file.as_file_mut().seek(SeekFrom::Start(0))?;
        writer.write_all(b"\"")?;
        let mut pending = Vec::with_capacity(8196);
        let mut chunk = [0; 8192];
        loop {
            let read = self.file.read(&mut chunk)?;
            pending.extend_from_slice(&chunk[..read]);
            let mut start = 0;
            while start < pending.len() {
                match std::str::from_utf8(&pending[start..]) {
                    Ok(text) => {
                        write_escaped(writer, text)?;
                        start = pending.len();
                    }
                    Err(error) => {
                        let end = start + error.valid_up_to();
                        write_escaped(writer, std::str::from_utf8(&pending[start..end]).unwrap())?;
                        match error.error_len() {
                            Some(length) => {
                                write_escaped(writer, "\u{fffd}")?;
                                start = end + length;
                            }
                            None if read == 0 => {
                                write_escaped(writer, "\u{fffd}")?;
                                start = pending.len();
                            }
                            None => {
                                start = end;
                                break;
                            }
                        }
                    }
                }
            }
            pending.drain(..start);
            if read == 0 {
                break;
            }
        }
        writer.write_all(b"\"")
    }
}

/// Most Windows programs launched through a `.cmd` shim inherit the active
/// system code page even when the parent process is UTF-8 aware. Preserve valid
/// UTF-8 exactly, then use GBK for the common Simplified Chinese Windows code
/// page when UTF-8 decoding would produce replacement characters. Unix output
/// keeps the existing lossy UTF-8 behavior for arbitrary bytes.
fn decode_output(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_owned();
    }
    #[cfg(windows)]
    {
        let utf8_lossy = String::from_utf8_lossy(bytes);
        let (gbk, _, _) = encoding_rs::GBK.decode(bytes);
        if gbk.matches('\u{fffd}').count() < utf8_lossy.matches('\u{fffd}').count() {
            return gbk.into_owned();
        }
    }
    String::from_utf8_lossy(bytes).into_owned()
}

fn write_escaped(writer: &mut impl Write, text: &str) -> std::io::Result<()> {
    let encoded = serde_json::to_vec(text).map_err(std::io::Error::other)?;
    writer.write_all(&encoded[1..encoded.len() - 1])
}

pub(super) fn stage(
    stdout: &mut CapturedStream,
    stderr: &mut CapturedStream,
    exit_code: Option<i32>,
    timed_out: bool,
    cancelled: bool,
) -> std::io::Result<deepagent_tools::StagedToolOutput> {
    let mut file = tempfile::NamedTempFile::new()?;
    let mut writer = std::io::BufWriter::new(file.as_file_mut());
    // Preserve multiline JSON: line-range reads can inspect execution facts
    // without retrieving a potentially huge stream field.
    write!(
        writer,
        "{{\n  \"cancelled\": {cancelled},\n  \"exit_code\": {},\n  \"stderr\": ",
        serde_json::to_string(&exit_code).map_err(std::io::Error::other)?
    )?;
    stderr.write_json(&mut writer)?;
    writer.write_all(b",\n  \"stdout\": ")?;
    stdout.write_json(&mut writer)?;
    write!(writer, ",\n  \"timed_out\": {timed_out}\n}}")?;
    writer.flush()?;
    drop(writer);
    deepagent_tools::StagedToolOutput::new(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_bounds_storage_and_stages_all_bytes() {
        let mut stream = CapturedStream::new().unwrap();
        stream.push(b"HEAD");
        for _ in 0..1024 {
            stream.push(&[b'x'; 8192]);
        }
        stream.push(b"TAIL");
        assert!(stream.head.len() + stream.tail.len() <= CAPTURE_BYTES);
        assert_eq!(stream.bytes, 8 * 1024 * 1024 + 8);
        assert!(stream.preview().starts_with("HEAD"));
        assert!(stream.preview().ends_with("TAIL"));
        let mut json = Vec::new();
        stream.write_json(&mut json).unwrap();
        let text: String = serde_json::from_slice(&json).unwrap();
        assert_eq!(text.len(), stream.bytes as usize);
        assert!(text.starts_with("HEAD") && text.ends_with("TAIL"));
    }

    #[test]
    fn streaming_json_keeps_utf8_boundaries_and_lossy_byte_semantics() {
        let mut stream = CapturedStream::new().unwrap();
        let mut bytes = vec![b'x'; 8191];
        bytes.extend_from_slice("你好\n\"\\".as_bytes());
        bytes.extend_from_slice(&[0xff, 0xf0, 0x9f]);
        stream.push(&bytes);
        let mut json = Vec::new();
        stream.write_json(&mut json).unwrap();
        let text: String = serde_json::from_slice(&json).unwrap();
        assert_eq!(text, String::from_utf8_lossy(&bytes));
    }

    #[test]
    fn untruncated_preview_does_not_split_utf8_at_head_boundary() {
        let mut stream = CapturedStream::new().unwrap();
        let text = format!("{}你好", "x".repeat(CAPTURE_BYTES / 2 - 1));
        stream.push(text.as_bytes());
        assert_eq!(stream.preview(), text);
    }

    #[cfg(windows)]
    #[test]
    fn windows_preview_decodes_gbk_when_child_uses_the_system_code_page() {
        let mut stream = CapturedStream::new().unwrap();
        let (encoded, _, _) = encoding_rs::GBK.encode("安装完成");
        stream.push(&encoded);
        assert_eq!(stream.preview(), "安装完成");
    }
}
