use std::io::{BufRead, Write};

use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};

use crate::error::ProtocolError;

pub const DEFAULT_MAX_LINE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StdioCodec {
    max_line_bytes: usize,
}

impl Default for StdioCodec {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_LINE_BYTES)
    }
}

impl StdioCodec {
    pub const fn new(max_line_bytes: usize) -> Self {
        Self { max_line_bytes }
    }

    pub const fn max_line_bytes(&self) -> usize {
        self.max_line_bytes
    }

    pub fn encode_line<T: Serialize>(&self, value: &T) -> Result<String, ProtocolError> {
        let mut encoded = serde_json::to_string(value)?;
        if encoded.len() > self.max_line_bytes {
            return Err(ProtocolError::LineTooLong {
                max_bytes: self.max_line_bytes,
                actual_bytes: encoded.len(),
            });
        }
        if encoded.contains('\n') || encoded.contains('\r') {
            return Err(ProtocolError::EmbeddedNewline);
        }
        encoded.push('\n');
        Ok(encoded)
    }

    pub fn decode_line<T: DeserializeOwned>(&self, line: &str) -> Result<T, ProtocolError> {
        let trimmed = strip_line_ending(line);
        if trimmed.len() > self.max_line_bytes {
            return Err(ProtocolError::LineTooLong {
                max_bytes: self.max_line_bytes,
                actual_bytes: trimmed.len(),
            });
        }
        if trimmed.trim().is_empty() {
            return Err(ProtocolError::EmptyFrame);
        }
        let value = serde_json::from_str(trimmed)?;
        Ok(value)
    }

    pub fn write_message<W: Write, T: Serialize>(
        &self,
        writer: &mut W,
        value: &T,
    ) -> Result<(), ProtocolError> {
        let line = self.encode_line(value)?;
        writer.write_all(line.as_bytes())?;
        writer.flush()?;
        Ok(())
    }

    pub fn read_message<R: BufRead, T: DeserializeOwned>(
        &self,
        reader: &mut R,
    ) -> Result<Option<T>, ProtocolError> {
        let Some(raw) = read_bounded_line_sync(reader, self.max_line_bytes)? else {
            return Ok(None);
        };
        let text = String::from_utf8(raw)?;
        self.decode_line(&text).map(Some)
    }

    pub async fn write_message_async<W: AsyncWrite + Unpin, T: Serialize>(
        &self,
        writer: &mut W,
        value: &T,
    ) -> Result<(), ProtocolError> {
        let line = self.encode_line(value)?;
        writer.write_all(line.as_bytes()).await?;
        writer.flush().await?;
        Ok(())
    }

    pub async fn read_message_async<R: AsyncBufRead + Unpin, T: DeserializeOwned>(
        &self,
        reader: &mut R,
    ) -> Result<Option<T>, ProtocolError> {
        let Some(raw) = read_bounded_line_async(reader, self.max_line_bytes).await? else {
            return Ok(None);
        };
        let text = String::from_utf8(raw)?;
        self.decode_line(&text).map(Some)
    }
}

fn strip_line_ending(line: &str) -> &str {
    let without_lf = line.strip_suffix('\n').unwrap_or(line);
    without_lf.strip_suffix('\r').unwrap_or(without_lf)
}

fn read_bounded_line_sync<R: BufRead>(
    reader: &mut R,
    max_line_bytes: usize,
) -> Result<Option<Vec<u8>>, ProtocolError> {
    let hard_cap = max_line_bytes.saturating_add(2);
    let mut buf = Vec::new();

    loop {
        let available = reader.fill_buf()?;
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
            let actual = buf.len().saturating_add(chunk_len);
            reader.consume(chunk_len);
            return Err(ProtocolError::LineTooLong {
                max_bytes: max_line_bytes,
                actual_bytes: actual,
            });
        }
        buf.extend_from_slice(available);
        reader.consume(chunk_len);
    }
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
            let actual = buf.len().saturating_add(chunk_len);
            reader.consume(chunk_len);
            return Err(ProtocolError::LineTooLong {
                max_bytes: max_line_bytes,
                actual_bytes: actual,
            });
        }
        buf.extend_from_slice(available);
        reader.consume(chunk_len);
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
