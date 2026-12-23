//! Narrow adapters for the installed CLI protocols. JSONL fields are verified
//! against the local official Codex schema and Claude SDK control schemas.
use super::*;
use serde_json::{json, Value};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};

#[path = "protocols/acp.rs"]
mod acp;
#[path = "protocols/claude.rs"]
mod claude;
#[path = "protocols/codex.rs"]
mod codex;
#[path = "protocols/lines.rs"]
mod lines;
pub(super) use acp::run as run_acp;
pub(super) use claude::run as run_claude;
pub(super) use codex::run as run_codex;

pub(super) async fn verify<R, W>(
    protocol: launch::CliProtocol,
    reader: R,
    writer: W,
    callbacks: &dyn AgentCliCallbacks,
) -> Result<()>
where
    R: AsyncBufRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    if protocol == launch::CliProtocol::Acp {
        use agent_client_protocol::schema::ProtocolVersion;
        use agent_client_protocol::v1::{schema::*, ConnectionTo};
        use agent_client_protocol::{Agent, Client, Error};
        return Client
            .v1()
            .connect_with(
                lines::acp_transport(reader, writer),
                async move |cx: ConnectionTo<Agent>| {
                    let init = cx
                        .send_request(
                            InitializeRequest::new(ProtocolVersion::V1)
                                .client_capabilities(ClientCapabilities::new()),
                        )
                        .block_task()
                        .await?;
                    if init.protocol_version != ProtocolVersion::V1 {
                        return Err(Error::invalid_params().data("stable v1 required"));
                    }
                    Ok(())
                },
            )
            .await
            .map_err(|e| CoreError::other(format!("ACP initialize: {e}")));
    }
    let mut wire = Wire::new(reader, writer);
    match protocol {
        launch::CliProtocol::Codex => codex::initialize(&mut wire, callbacks).await,
        launch::CliProtocol::Claude => claude::initialize(&mut wire, callbacks).await,
        launch::CliProtocol::Acp => unreachable!(),
    }
}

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
        let line = lines::read(&mut self.reader)
            .await
            .map_err(io_error)?
            .ok_or_else(|| CoreError::other("CLI closed before a terminal protocol result"))?;
        self.frames += 1;
        if self.frames > 100_000 {
            return Err(CoreError::other("CLI protocol event budget exceeded"));
        }
        serde_json::from_str(&line)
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
#[path = "protocols/acp_tests.rs"]
mod acp_tests;
#[cfg(all(windows, test))]
#[path = "protocols/release_tests.rs"]
mod release_tests;
#[cfg(test)]
#[path = "protocols/tests.rs"]
mod tests;
