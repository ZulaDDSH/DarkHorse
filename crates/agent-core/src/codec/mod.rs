use agent_protocol::{ProtocolError, StdioCodec};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};

pub async fn write_message_async<W, T>(
    codec: &StdioCodec,
    writer: &mut W,
    value: &T,
) -> Result<(), ProtocolError>
where
    W: AsyncWrite + Unpin,
    T: Serialize,
{
    let line = codec.encode_line(value)?;
    writer.write_all(line.as_bytes()).await?;
    writer.flush().await?;
    Ok(())
}

pub async fn read_message_async<R, T>(
    codec: &StdioCodec,
    reader: &mut R,
) -> Result<Option<T>, ProtocolError>
where
    R: AsyncBufRead + Unpin,
    T: DeserializeOwned,
{
    let Some(raw) = read_bounded_line_async(reader, codec.max_line_bytes()).await? else {
        return Ok(None);
    };
    let text = String::from_utf8(raw)?;
    codec.decode_line(&text).map(Some)
}

async fn read_bounded_line_async<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    max_line_bytes: usize,
) -> Result<Option<Vec<u8>>, ProtocolError> {
    let hard_cap = max_line_bytes.saturating_add(2);
    let mut buf = Vec::new();

    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            if buf.is_empty() {
                return Ok(None);
            }
            return check_payload_limit(buf, max_line_bytes).map(Some);
        }

        if let Some(newline_pos) = available.iter().position(|&b| b == b'\n') {
            let take = newline_pos + 1;
            if buf.len().saturating_add(take) > hard_cap {
                let actual = buf.len().saturating_add(newline_pos);
                reader.consume(take);
                return Err(ProtocolError::LineTooLong {
                    max_bytes: max_line_bytes,
                    actual_bytes: actual,
                });
            }
            buf.extend_from_slice(&available[..take]);
            reader.consume(take);
            return check_payload_limit(buf, max_line_bytes).map(Some);
        }

        let chunk_len = available.len();
        if buf.len().saturating_add(chunk_len) > hard_cap {
            reader.consume(chunk_len);
            let rest = discard_through_newline_async(reader).await?;
            let actual = buf.len().saturating_add(chunk_len).saturating_add(rest);
            return Err(ProtocolError::LineTooLong {
                max_bytes: max_line_bytes,
                actual_bytes: actual,
            });
        }
        buf.extend_from_slice(available);
        reader.consume(chunk_len);
    }
}

/// Drops the remainder of an oversized line, through its `\n`, so the next
/// read starts on a frame boundary. Returns the number of payload bytes
/// dropped. Memory use stays bounded by the reader's buffer.
async fn discard_through_newline_async<R: AsyncBufRead + Unpin>(
    reader: &mut R,
) -> Result<usize, ProtocolError> {
    let mut dropped = 0usize;
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            return Ok(dropped);
        }
        if let Some(newline_pos) = available.iter().position(|&b| b == b'\n') {
            reader.consume(newline_pos + 1);
            return Ok(dropped.saturating_add(newline_pos));
        }
        let chunk_len = available.len();
        reader.consume(chunk_len);
        dropped = dropped.saturating_add(chunk_len);
    }
}

fn check_payload_limit(buf: Vec<u8>, max_line_bytes: usize) -> Result<Vec<u8>, ProtocolError> {
    let mut payload_len = buf.len();
    if buf.ends_with(b"\n") {
        payload_len = payload_len.saturating_sub(1);
        if payload_len > 0 && buf[payload_len - 1] == b'\r' {
            payload_len = payload_len.saturating_sub(1);
        }
    }
    if payload_len > max_line_bytes {
        return Err(ProtocolError::LineTooLong {
            max_bytes: max_line_bytes,
            actual_bytes: payload_len,
        });
    }
    Ok(buf)
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn oversized_line_is_dropped_whole_and_next_frame_still_parses() {
        let codec = StdioCodec::new(16);
        let wire = format!("\"{}\"\n{{\"ok\":true}}\n", "x".repeat(40));
        let mut reader = tokio::io::BufReader::with_capacity(8, wire.as_bytes());
        let first: Result<Option<serde_json::Value>, _> =
            read_message_async(&codec, &mut reader).await;
        assert!(matches!(
            first,
            Err(ProtocolError::LineTooLong {
                actual_bytes: 42,
                ..
            })
        ));
        let next: Option<serde_json::Value> =
            read_message_async(&codec, &mut reader).await.expect("next");
        assert_eq!(next, Some(serde_json::json!({"ok": true})));
    }
}
