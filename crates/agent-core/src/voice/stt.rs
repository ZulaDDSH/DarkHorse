use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::process::Command;

use super::VoiceError;
use super::local_pack::{default_voice_pack_dir, resolve_whisper_paths};

pub const MAX_STT_AUDIO_BYTES: usize = 10 * 1024 * 1024;
const MIN_WAV_HEADER_BYTES: usize = 44;
const STT_TIMEOUT_SECS: u64 = 25;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SttProviderKind {
    WhisperLocal,
    WhisperCli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SttResult {
    pub text: String,
    pub provider_used: SttProviderKind,
}

#[derive(Debug, Clone)]
pub struct SpeechToTextEngine {
    pack_root: PathBuf,
    whisper_cli: Option<PathBuf>,
}

impl Default for SpeechToTextEngine {
    fn default() -> Self {
        Self::new()
    }
}

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

impl SpeechToTextEngine {
    pub fn new() -> Self {
        let whisper_cli = std::env::var_os("DARKHORSE_WHISPER_CLI")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        Self {
            pack_root: default_voice_pack_dir(),
            whisper_cli,
        }
    }

    pub fn with_root(pack_root: PathBuf, whisper_cli: Option<PathBuf>) -> Self {
        Self {
            pack_root,
            whisper_cli,
        }
    }

    pub fn active_provider_summary(&self) -> (SttProviderKind, String) {
        if resolve_whisper_paths(&self.pack_root).is_some() {
            return (
                SttProviderKind::WhisperLocal,
                "Whisper.cpp base.en (100% Local)".to_owned(),
            );
        }
        if let Some(bin) = &self.whisper_cli {
            let name = bin.file_name().map_or_else(
                || "whisper-cli".to_owned(),
                |n| n.to_string_lossy().into_owned(),
            );
            return (SttProviderKind::WhisperCli, format!("Local {name} ($0)"));
        }
        (
            SttProviderKind::WhisperLocal,
            "Not Installed (Click Install Local Voice Pack)".to_owned(),
        )
    }

    pub async fn transcribe_wav_bytes(&self, wav_bytes: &[u8]) -> Result<SttResult, VoiceError> {
        validate_wav_bytes(wav_bytes)?;

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let tmp_path = std::env::temp_dir().join(format!(
            "darkhorse_sparky_stt_{}_{}.wav",
            std::process::id(),
            stamp
        ));
        fs::write(&tmp_path, wav_bytes)?;
        let _guard = TempFileGuard(tmp_path.clone());

        if let Some(paths) = resolve_whisper_paths(&self.pack_root) {
            let text =
                transcribe_with_whisper_cpp(&paths.binary, &paths.model_bin, &tmp_path).await?;
            return Ok(SttResult {
                text,
                provider_used: SttProviderKind::WhisperLocal,
            });
        }

        if let Some(bin) = &self.whisper_cli {
            let text = transcribe_with_custom_whisper_cli(bin, &tmp_path).await?;
            return Ok(SttResult {
                text,
                provider_used: SttProviderKind::WhisperCli,
            });
        }

        Err(VoiceError::TranscriptionFailed {
            provider: "whisper_local",
            message: "Local Voice Pack is not installed yet — click 'Install Local Voice Pack' in Sparky Voice Settings.".to_owned(),
        })
    }
}

pub fn validate_wav_bytes(bytes: &[u8]) -> Result<(), VoiceError> {
    if bytes.is_empty() {
        return Err(VoiceError::EmptyInput);
    }
    if bytes.len() > MAX_STT_AUDIO_BYTES {
        return Err(VoiceError::TranscriptionFailed {
            provider: "stt",
            message: format!("audio clip exceeds maximum size of {MAX_STT_AUDIO_BYTES} bytes"),
        });
    }
    if bytes.len() < MIN_WAV_HEADER_BYTES || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(VoiceError::TranscriptionFailed {
            provider: "stt",
            message: "expected a valid RIFF/WAVE audio recording".to_owned(),
        });
    }
    Ok(())
}

async fn transcribe_with_whisper_cpp(
    bin: &Path,
    model_bin: &Path,
    wav_path: &Path,
) -> Result<String, VoiceError> {
    let mut cmd = Command::new(bin);
    cmd.arg("-m")
        .arg(model_bin)
        .arg("-f")
        .arg(wav_path)
        .arg("--no-timestamps")
        .arg("-np")
        .arg("-l")
        .arg("en")
        .arg("-t")
        .arg("4")
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = tokio::time::timeout(Duration::from_secs(STT_TIMEOUT_SECS), cmd.output())
        .await
        .map_err(|_| VoiceError::TranscriptionFailed {
            provider: "whisper_local",
            message: "local Whisper transcription timed out".to_owned(),
        })?
        .map_err(|err| VoiceError::TranscriptionFailed {
            provider: "whisper_local",
            message: err.to_string(),
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(VoiceError::TranscriptionFailed {
            provider: "whisper_local",
            message: if stderr.is_empty() {
                format!("whisper-cli exited with {}", output.status)
            } else {
                stderr
            },
        });
    }
    let raw = String::from_utf8_lossy(&output.stdout);
    let cleaned = raw
        .lines()
        .map(str::trim)
        .filter(|line| {
            let is_bracketed = line.starts_with('[') && line.ends_with(']');
            let is_paren = line.starts_with('(') && line.ends_with(')');
            !line.is_empty() && !is_bracketed && !is_paren
        })
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_owned();
    Ok(cleaned)
}

async fn transcribe_with_custom_whisper_cli(
    bin: &Path,
    wav_path: &Path,
) -> Result<String, VoiceError> {
    let bin_name = bin
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let is_whisper_cpp = bin_name.contains("whisper-cli")
        || bin_name.contains("whisper-cpp")
        || bin_name.starts_with("main");

    let mut cmd = Command::new(bin);
    if is_whisper_cpp {
        cmd.arg("-f")
            .arg(wav_path)
            .arg("--output-txt")
            .arg("--no-timestamps")
            .arg("-np")
            .kill_on_drop(true);
    } else {
        cmd.arg(wav_path)
            .arg("--output_format")
            .arg("txt")
            .kill_on_drop(true);
    }
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = tokio::time::timeout(Duration::from_secs(STT_TIMEOUT_SECS), cmd.output())
        .await
        .map_err(|_| VoiceError::TranscriptionFailed {
            provider: "whisper_cli",
            message: "whisper CLI timed out".to_owned(),
        })?
        .map_err(|err| VoiceError::TranscriptionFailed {
            provider: "whisper_cli",
            message: err.to_string(),
        })?;
    if !output.status.success() {
        return Err(VoiceError::TranscriptionFailed {
            provider: "whisper_cli",
            message: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    let txt_candidates = [
        wav_path.with_extension("txt"),
        PathBuf::from(format!("{}.txt", wav_path.display())),
    ];
    for txt_path in txt_candidates {
        if txt_path.is_file() {
            let text = fs::read_to_string(&txt_path)?.trim().to_owned();
            let _ = fs::remove_file(&txt_path);
            return Ok(text);
        }
    }
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if !stdout.is_empty() {
        return Ok(stdout);
    }
    Err(VoiceError::TranscriptionFailed {
        provider: "whisper_cli",
        message: "whisper CLI exited successfully without producing a transcript".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_wav(sample_count: u32) -> Vec<u8> {
        let data_bytes = sample_count * 2;
        let mut buf = Vec::with_capacity(44 + data_bytes as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        buf.extend_from_slice(b"WAVE");
        buf.extend_from_slice(b"fmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&16000u32.to_le_bytes());
        buf.extend_from_slice(&32000u32.to_le_bytes());
        buf.extend_from_slice(&2u16.to_le_bytes());
        buf.extend_from_slice(&16u16.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_bytes.to_le_bytes());
        buf.resize(44 + data_bytes as usize, 0);
        buf
    }

    #[test]
    fn validate_wav_rejects_empty_and_non_wav_and_accepts_valid_header() {
        assert!(matches!(
            validate_wav_bytes(&[]),
            Err(VoiceError::EmptyInput)
        ));
        assert!(matches!(
            validate_wav_bytes(b"not a wav"),
            Err(VoiceError::TranscriptionFailed { .. })
        ));
        let wav = minimal_wav(160);
        assert!(validate_wav_bytes(&wav).is_ok());
    }

    #[test]
    fn stt_result_round_trips_json() -> Result<(), serde_json::Error> {
        let res = SttResult {
            text: "check build status".to_owned(),
            provider_used: SttProviderKind::WhisperLocal,
        };
        let raw = serde_json::to_string(&res)?;
        let parsed: SttResult = serde_json::from_str(&raw)?;
        assert_eq!(parsed, res);
        Ok(())
    }
}
