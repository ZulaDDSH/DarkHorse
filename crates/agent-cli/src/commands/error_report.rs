use std::io::Write;

use anyhow::Result;
use serde::Serialize;

use crate::cli::OutputFormatArg;

/// Machine-readable failure written when `--output-format` is `json` or `stream-json`.
#[derive(Debug, Serialize)]
pub struct StructuredError {
    pub status: &'static str,
    pub exit_code: i32,
    pub error: ErrorDetail,
}

#[derive(Debug, Serialize)]
pub struct ErrorDetail {
    pub kind: &'static str,
    pub message: String,
}

impl StructuredError {
    pub fn runtime(err: &anyhow::Error, exit_code: i32) -> Self {
        Self {
            status: "failed",
            exit_code,
            error: ErrorDetail {
                kind: "runtime",
                message: format!("{err:#}"),
            },
        }
    }
}

/// Writes one object: pretty-printed for `json`, a single line for `stream-json`.
pub fn write_structured_error<W: Write>(
    out: &mut W,
    err: &anyhow::Error,
    exit_code: i32,
    format: OutputFormatArg,
) -> Result<()> {
    let report = StructuredError::runtime(err, exit_code);
    let line = match format {
        OutputFormatArg::StreamJson => serde_json::to_string(&report)?,
        OutputFormatArg::Text | OutputFormatArg::Json => serde_json::to_string_pretty(&report)?,
    };
    writeln!(out, "{line}")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::write_structured_error;
    use crate::cli::OutputFormatArg;

    #[test]
    fn stream_json_error_is_one_parseable_line() -> anyhow::Result<()> {
        let mut out = Vec::new();
        let err = anyhow::anyhow!("boom");
        write_structured_error(&mut out, &err, 1, OutputFormatArg::StreamJson)?;

        let text = String::from_utf8(out)?;
        assert_eq!(text.lines().count(), 1);
        let value: serde_json::Value = serde_json::from_str(text.trim())?;
        assert_eq!(value["status"].as_str(), Some("failed"));
        assert_eq!(value["exit_code"].as_i64(), Some(1));
        assert_eq!(value["error"]["kind"].as_str(), Some("runtime"));
        assert_eq!(value["error"]["message"].as_str(), Some("boom"));
        Ok(())
    }

    #[test]
    fn json_error_is_pretty_printed_and_keeps_the_error_chain() -> anyhow::Result<()> {
        let mut out = Vec::new();
        let err = anyhow::anyhow!("root cause").context("while logging in");
        write_structured_error(&mut out, &err, 1, OutputFormatArg::Json)?;

        let text = String::from_utf8(out)?;
        assert!(text.lines().count() > 1, "{text}");
        let value: serde_json::Value = serde_json::from_str(&text)?;
        let message = value["error"]["message"].as_str().unwrap_or_default();
        assert!(message.contains("while logging in"), "{message}");
        assert!(message.contains("root cause"), "{message}");
        Ok(())
    }
}
