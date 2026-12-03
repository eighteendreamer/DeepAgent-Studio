//! A finite stdio boundary shared by native CLI adapters and the ACP SDK.
use super::*;
use std::io;

pub(super) async fn read<R: AsyncBufRead + Unpin>(reader: &mut R) -> io::Result<Option<String>> {
    let mut line = Vec::new();
    loop {
        let bytes = reader.fill_buf().await?;
        if bytes.is_empty() {
            return if line.is_empty() {
                Ok(None)
            } else {
                Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "CLI closed in a partial JSONL frame",
                ))
            };
        }
        let count = bytes
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(bytes.len(), |index| index + 1);
        if line.len() + count > MAX_FRAME {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "CLI protocol frame exceeds 1 MiB",
            ));
        }
        let complete = bytes[count - 1] == b'\n';
        line.extend_from_slice(&bytes[..count]);
        reader.consume(count);
        if complete {
            break;
        }
    }
    String::from_utf8(line)
        .map(Some)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "CLI JSONL frame is not UTF-8"))
}

pub(super) fn acp_transport<R, W>(
    reader: R,
    writer: W,
) -> impl agent_client_protocol::ConnectTo<agent_client_protocol::Client>
where
    R: AsyncBufRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let incoming =
        futures::stream::try_unfold((reader, 0usize), |(mut reader, count)| async move {
            if count >= 100_000 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "ACP event budget exceeded",
                ));
            }
            let Some(line) = read(&mut reader).await? else {
                return Ok(None);
            };
            // Syntax validation keeps corrupt input fatal instead of allowing a
            // malformed-output loop to wait until the whole task deadline.
            serde_json::from_str::<Value>(&line)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
            Ok(Some((line, (reader, count + 1))))
        });
    let outgoing = futures::sink::unfold(writer, |mut writer, line: String| async move {
        if line.len() > MAX_FRAME {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "ACP outbound frame exceeds 1 MiB",
            ));
        }
        writer.write_all(line.as_bytes()).await?;
        writer.write_all(b"\n").await?;
        writer.flush().await?;
        Ok::<_, io::Error>(writer)
    });
    agent_client_protocol::Lines::new(outgoing, incoming)
}
