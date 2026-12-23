//! Frame budget before async-lsp allocates Content-Length bytes. JSON-RPC
//! parsing, request IDs and dispatch remain exclusively in the protocol SDK.
use std::io;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub(super) async fn forward(
    input: impl AsyncRead + Unpin,
    mut output: impl AsyncWrite + Unpin,
) -> io::Result<()> {
    let mut input = tokio::io::BufReader::new(input);
    let mut total = 0usize;
    loop {
        let mut header = Vec::new();
        while !header.ends_with(b"\r\n\r\n") {
            match input.read_u8().await {
                Ok(byte) => header.push(byte),
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof && header.is_empty() => {
                    return Ok(())
                }
                Err(e) => return Err(e),
            }
            if header.len() > 8192 {
                return Err(io::Error::other("LSP header exceeds 8 KiB"));
            }
        }
        let text =
            std::str::from_utf8(&header).map_err(|_| io::Error::other("invalid LSP header"))?;
        let mut sizes = text
            .lines()
            .filter_map(|line| line.split_once(':'))
            .filter(|(key, _)| key.eq_ignore_ascii_case("Content-Length"))
            .map(|(_, value)| value.trim().parse::<usize>());
        let size = sizes
            .next()
            .ok_or_else(|| io::Error::other("missing LSP Content-Length"))?
            .map_err(|_| io::Error::other("invalid LSP Content-Length"))?;
        if sizes.next().is_some() || size > 1024 * 1024 {
            return Err(io::Error::other(
                "ambiguous or excessive LSP Content-Length",
            ));
        }
        total += size + header.len();
        if total > 32 * 1024 * 1024 {
            return Err(io::Error::other("LSP stream exceeds 32 MiB"));
        }
        let mut body = vec![0; size];
        input.read_exact(&mut body).await?;
        output.write_all(&header).await?;
        output.write_all(&body).await?;
        output.flush().await?;
    }
}
