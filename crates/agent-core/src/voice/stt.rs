use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::process::Command;

use super::VoiceError;

pub const MAX_STT_AUDIO_BYTES: usize = 10 * 1024 * 1024;
const MIN_WAV_HEADER_BYTES: usize = 44;
const STT_TIMEOUT_SECS: u64 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SttProviderKind {
    WhisperCli,
    WindowsNative,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SttResult {
    pub text: String,
    pub provider_used: SttProviderKind,
}

#[derive(Debug, Clone, Default)]
pub struct SpeechToTextEngine {
    whisper_cli: Option<PathBuf>,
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
            .map(PathBuf::from)
            .or_else(detect_whisper_cli_on_path);
        Self { whisper_cli }
    }

    pub fn with_whisper_cli(whisper_cli: Option<PathBuf>) -> Self {
        Self { whisper_cli }
    }

    pub fn active_provider_summary(&self) -> (SttProviderKind, String) {
        if let Some(bin) = &self.whisper_cli {
            let name = bin.file_name().map_or_else(
                || "whisper-cli".to_owned(),
                |n| n.to_string_lossy().into_owned(),
            );
            return (SttProviderKind::WhisperCli, format!("Local {name} ($0)"));
        }
        (
            SttProviderKind::WindowsNative,
            "Windows Native Speech ($0 Offline)".to_owned(),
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

        if let Some(bin) = &self.whisper_cli
            && let Ok(text) = transcribe_with_whisper_cli(bin, &tmp_path).await
        {
            return Ok(SttResult {
                text,
                provider_used: SttProviderKind::WhisperCli,
            });
        }

        let text = transcribe_with_os_native(&tmp_path).await?;
        Ok(SttResult {
            text,
            provider_used: SttProviderKind::WindowsNative,
        })
    }
}

fn detect_whisper_cli_on_path() -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let candidates: &[&str] = if cfg!(windows) {
        &["whisper-cli.exe", "whisper.exe"]
    } else {
        &["whisper-cli", "whisper"]
    };
    for dir in std::env::split_paths(&path_var) {
        for bin in candidates {
            let full = dir.join(bin);
            if full.is_file() {
                return Some(full);
            }
        }
    }
    None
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

async fn transcribe_with_whisper_cli(bin: &Path, wav_path: &Path) -> Result<String, VoiceError> {
    let mut cmd = Command::new(bin);
    cmd.arg(wav_path).arg("--output_format").arg("txt");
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
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if !stdout.is_empty() {
        return Ok(stdout);
    }
    let txt_path = wav_path.with_extension("txt");
    if txt_path.is_file() {
        let text = fs::read_to_string(&txt_path)?.trim().to_owned();
        let _ = fs::remove_file(&txt_path);
        return Ok(text);
    }
    Ok(String::new())
}

#[cfg(windows)]
async fn transcribe_with_os_native(wav_path: &Path) -> Result<String, VoiceError> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = r"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech
$wav = $env:DARKHORSE_STT_WAV
$engine = New-Object System.Speech.Recognition.SpeechRecognitionEngine
try {
    $engine.LoadGrammar((New-Object System.Speech.Recognition.DictationGrammar))
    $engine.SetInputToWaveFile($wav)
    $parts = @()
    for ($i = 0; $i -lt 32; $i++) {
        try {
            $res = $engine.Recognize()
            if ($null -eq $res) { break }
            if ($res.Text) { $parts += $res.Text }
        } catch {
            break
        }
    }
    [Console]::Out.Write(($parts -join ' ').Trim())
} finally {
    $engine.Dispose()
}
";
    let mut cmd = Command::new("powershell");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        script,
    ])
    .env("DARKHORSE_STT_WAV", wav_path)
    .creation_flags(CREATE_NO_WINDOW);

    let output = tokio::time::timeout(Duration::from_secs(STT_TIMEOUT_SECS), cmd.output())
        .await
        .map_err(|_| VoiceError::TranscriptionFailed {
            provider: "windows_native",
            message: "Windows speech recognition timed out".to_owned(),
        })?
        .map_err(|err| VoiceError::TranscriptionFailed {
            provider: "windows_native",
            message: err.to_string(),
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(VoiceError::TranscriptionFailed {
            provider: "windows_native",
            message: if stderr.is_empty() {
                format!("speech recognition exited with {}", output.status)
            } else {
                stderr
            },
        });
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

#[cfg(not(windows))]
async fn transcribe_with_os_native(_wav_path: &Path) -> Result<String, VoiceError> {
    Err(VoiceError::TranscriptionFailed {
        provider: "os_native",
        message: "configure DARKHORSE_WHISPER_CLI for local speech-to-text on this platform"
            .to_owned(),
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
            provider_used: SttProviderKind::WindowsNative,
        };
        let raw = serde_json::to_string(&res)?;
        let parsed: SttResult = serde_json::from_str(&raw)?;
        assert_eq!(parsed, res);
        Ok(())
    }
}
