//! Narrow adapters for the installed CLI protocols. JSONL fields are verified
//! against the local official Codex schema and Claude SDK control schemas.
use super::*;
use serde_json::{json, Value};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};

mod claude;
mod codex;
pub(super) use claude::run as run_claude;
pub(super) use codex::run as run_codex;

const MAX_FRAME: usize = 1024 * 1024;
const MAX_RESULT: usize = 256 * 1024;

pub(super) struct Wire<R, W> {
    reader: R,
    writer: W,
    frames: usize,
}

impl<R: AsyncBufRead + Unpin, W: AsyncWrite + Unpin> Wire<R, W> {
    pub(super) fn new(reader: R, writer: W) -> Self {
        Self {
            reader,
            writer,
            frames: 0,
        }
    }
    async fn send(&mut self, value: Value) -> Result<()> {
        let mut bytes = serde_json::to_vec(&value)?;
        if bytes.len() > MAX_FRAME {
            return Err(CoreError::invalid("CLI outbound frame too large"));
        }
        bytes.push(b'\n');
        self.writer.write_all(&bytes).await.map_err(io_error)?;
        self.writer.flush().await.map_err(io_error)
    }
    async fn recv(&mut self) -> Result<Value> {
        let mut line = Vec::new();
        loop {
            let bytes = self.reader.fill_buf().await.map_err(io_error)?;
            if bytes.is_empty() {
                return Err(CoreError::other(
                    "CLI closed before a terminal protocol result",
                ));
            }
            let count = bytes
                .iter()
                .position(|b| *b == b'\n')
                .map_or(bytes.len(), |i| i + 1);
            if line.len() + count > MAX_FRAME {
                return Err(CoreError::other("CLI protocol frame exceeds 1 MiB"));
            }
            let done = bytes[count - 1] == b'\n';
            line.extend_from_slice(&bytes[..count]);
            self.reader.consume(count);
            if done {
                break;
            }
        }
        self.frames += 1;
        if self.frames > 100_000 {
            return Err(CoreError::other("CLI protocol event budget exceeded"));
        }
        serde_json::from_slice(&line)
            .map_err(|error| CoreError::other(format!("invalid CLI JSONL frame: {error}")))
    }
}

fn io_error(error: std::io::Error) -> CoreError {
    CoreError::other(format!("CLI stdio: {error}"))
}

fn bounded_append(output: &mut String, text: &str) -> Result<()> {
    if output.len() + text.len() > MAX_RESULT {
        return Err(CoreError::other("CLI result exceeds 256 KiB"));
    }
    output.push_str(text);
    Ok(())
}

fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CoreError::other(format!("CLI protocol missing {key}")))
}

#[cfg(test)]
mod tests;
