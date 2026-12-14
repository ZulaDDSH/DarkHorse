use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use uuid::Uuid;

use super::{
    AudioFormat, TtsProvider, VoiceError, VoiceProviderKind, VoiceSynthesisOutput,
    VoiceSynthesisRequest,
};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const MAX_FALLBACK_AUDIO_BYTES: usize = 8 * 1024 * 1024;
const FALLBACK_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Default, Clone)]
pub struct LocalFallbackTtsProvider;

impl LocalFallbackTtsProvider {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl TtsProvider for LocalFallbackTtsProvider {
    fn kind(&self) -> VoiceProviderKind {
        VoiceProviderKind::LocalFallback
    }

    fn name(&self) -> &'static str {
        "local-fallback"
    }

    async fn synthesize(
        &self,
        request: &VoiceSynthesisRequest,
    ) -> Result<VoiceSynthesisOutput, VoiceError> {
        let text = request.text.trim();
        if text.is_empty() {
            return Err(VoiceError::EmptyInput);
        }
        synthesize_local_offline(text, request.rate_percent).await
    }
}

#[derive(Debug, Clone)]
pub struct ExternalCommandTtsProvider {
    program: PathBuf,
    args: Vec<String>,
    output_format: AudioFormat,
}

impl ExternalCommandTtsProvider {
    pub fn new(program: PathBuf, args: Vec<String>, output_format: AudioFormat) -> Self {
        Self {
            program,
            args,
            output_format,
        }
    }
}

#[async_trait]
impl TtsProvider for ExternalCommandTtsProvider {
    fn kind(&self) -> VoiceProviderKind {
        VoiceProviderKind::ExternalCommand
    }

    fn name(&self) -> &'static str {
        "external-command"
    }

    async fn synthesize(
        &self,
        request: &VoiceSynthesisRequest,
    ) -> Result<VoiceSynthesisOutput, VoiceError> {
        let text = request.text.trim();
        if text.is_empty() {
            return Err(VoiceError::EmptyInput);
        }

        let mut cmd = tokio::process::Command::new(&self.program);
        cmd.args(&self.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        {
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd.spawn().map_err(|err| VoiceError::SynthesisFailed {
            provider: self.name(),
            message: format!("failed to launch `{}`: {err}", self.program.display()),
        })?;

        if let Some(mut stdin) = child.stdin.take() {
            use tokio::io::AsyncWriteExt as _;
            stdin.write_all(text.as_bytes()).await?;
            stdin.shutdown().await?;
        }

        let output = tokio::time::timeout(FALLBACK_TIMEOUT, child.wait_with_output())
            .await
            .map_err(|_| VoiceError::SynthesisFailed {
                provider: self.name(),
                message: "external TTS command timed out".to_owned(),
            })??;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(VoiceError::SynthesisFailed {
                provider: self.name(),
                message: stderr.trim().to_owned(),
            });
        }
        if output.stdout.is_empty() || output.stdout.len() > MAX_FALLBACK_AUDIO_BYTES {
            return Err(VoiceError::SynthesisFailed {
                provider: self.name(),
                message: "external TTS returned invalid audio size".to_owned(),
            });
        }

        Ok(VoiceSynthesisOutput {
            audio_bytes: output.stdout,
            format: self.output_format,
            provider_used: VoiceProviderKind::ExternalCommand,
            cleaned_text: text.to_owned(),
        })
    }
}

#[cfg(windows)]
async fn synthesize_local_offline(
    text: &str,
    rate_percent: i16,
) -> Result<VoiceSynthesisOutput, VoiceError> {
    let temp_wav = std::env::temp_dir().join(format!("darkhorse-tts-{}.wav", Uuid::new_v4()));
    let script = concat!(
        "$ErrorActionPreference = 'Stop'; ",
        "$text = $env:DH_TTS_TEXT; ",
        "$outPath = $env:DH_TTS_OUT; ",
        "$rateVal = [double]$env:DH_TTS_RATE; ",
        "try { ",
        "  Add-Type -AssemblyName System.Runtime.WindowsRuntime; ",
        "  $null = [Windows.Media.SpeechSynthesis.SpeechSynthesizer, Windows.Media.SpeechSynthesis, ContentType=WindowsRuntime]; ",
        "  $synth = New-Object Windows.Media.SpeechSynthesis.SpeechSynthesizer; ",
        "  $preferred = [Windows.Media.SpeechSynthesis.SpeechSynthesizer]::AllVoices | ",
        "    Where-Object { $_.Language -like 'en*' -and $_.DisplayName -notmatch 'David|Zira' } | ",
        "    Select-Object -First 1; ",
        "  if ($preferred) { $synth.Voice = $preferred } ",
        "  $asTaskGeneric = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]; ",
        "  $op = $synth.SynthesizeTextToStreamAsync($text); ",
        "  $task = $asTaskGeneric.MakeGenericMethod([Windows.Media.SpeechSynthesis.SpeechSynthesisStream]).Invoke($null, @($op)); ",
        "  $stream = $task.GetAwaiter().GetResult(); ",
        "  $reader = New-Object Windows.Storage.Streams.DataReader($stream.GetInputStreamAt(0)); ",
        "  $loadOp = $reader.LoadAsync([uint32]$stream.Size); ",
        "  $loadTask = $asTaskGeneric.MakeGenericMethod([uint32]).Invoke($null, @($loadOp)); ",
        "  $len = $loadTask.GetAwaiter().GetResult(); ",
        "  $bytes = New-Object byte[] $len; ",
        "  $reader.ReadBytes($bytes); ",
        "  [System.IO.File]::WriteAllBytes($outPath, $bytes); ",
        "} catch { ",
        "  Add-Type -AssemblyName System.Speech; ",
        "  $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; ",
        "  $s.Rate = [Math]::Max(-5, [Math]::Min(5, [int]([Math]::Round($rateVal / 20.0)))); ",
        "  $s.SetOutputToWaveFile($outPath); ",
        "  $s.Speak($text); ",
        "  $s.Dispose(); ",
        "}"
    );

    let mut cmd = tokio::process::Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("DH_TTS_TEXT", text)
        .env("DH_TTS_OUT", &temp_wav)
        .env("DH_TTS_RATE", rate_percent.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .creation_flags(CREATE_NO_WINDOW);

    let output = tokio::time::timeout(FALLBACK_TIMEOUT, cmd.output())
        .await
        .map_err(|_| VoiceError::SynthesisFailed {
            provider: "local-fallback",
            message: "offline synthesis timed out".to_owned(),
        })??;

    let read_res = std::fs::read(&temp_wav);
    let _ = std::fs::remove_file(&temp_wav);

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(VoiceError::SynthesisFailed {
            provider: "local-fallback",
            message: stderr.trim().to_owned(),
        });
    }

    let bytes = read_res?;
    if bytes.is_empty() || bytes.len() > MAX_FALLBACK_AUDIO_BYTES {
        return Err(VoiceError::SynthesisFailed {
            provider: "local-fallback",
            message: "offline synthesis produced empty audio".to_owned(),
        });
    }

    Ok(VoiceSynthesisOutput {
        audio_bytes: bytes,
        format: AudioFormat::Wav,
        provider_used: VoiceProviderKind::LocalFallback,
        cleaned_text: text.to_owned(),
    })
}

#[cfg(not(windows))]
#[allow(clippy::unused_async)]
async fn synthesize_local_offline(
    _text: &str,
    _rate_percent: i16,
) -> Result<VoiceSynthesisOutput, VoiceError> {
    Err(VoiceError::SynthesisFailed {
        provider: "local-fallback",
        message: "offline synthesis requires Edge Neural connectivity or a configured Piper/Kokoro binary on this OS".to_owned(),
    })
}

pub fn play_audio_bytes_blocking(bytes: &[u8], format: AudioFormat) -> Result<(), VoiceError> {
    if bytes.is_empty() {
        return Err(VoiceError::Playback("empty audio buffer".to_owned()));
    }
    let temp_path = std::env::temp_dir().join(format!(
        "darkhorse-play-{}.{}",
        Uuid::new_v4(),
        format.extension()
    ));
    std::fs::write(&temp_path, bytes)?;
    let result = play_temp_file_blocking(&temp_path, format);
    let _ = std::fs::remove_file(&temp_path);
    result
}

#[cfg(windows)]
fn play_temp_file_blocking(path: &std::path::Path, format: AudioFormat) -> Result<(), VoiceError> {
    use std::os::windows::process::CommandExt as _;
    let script = match format {
        AudioFormat::Wav => concat!(
            "$p = New-Object System.Media.SoundPlayer($env:DH_PLAY_PATH); ",
            "$p.PlaySync(); ",
            "$p.Dispose();"
        ),
        AudioFormat::Mp3 => concat!(
            "Add-Type -AssemblyName presentationCore; ",
            "$player = New-Object System.Windows.Media.MediaPlayer; ",
            "$uri = New-Object System.Uri($env:DH_PLAY_PATH); ",
            "$player.Open($uri); ",
            "$deadline = (Get-Date).AddSeconds(5); ",
            "while (-not $player.NaturalDuration.HasTimeSpan -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 50 } ",
            "$player.Play(); ",
            "$ms = if ($player.NaturalDuration.HasTimeSpan) { [int]$player.NaturalDuration.TimeSpan.TotalMilliseconds + 250 } else { 4000 }; ",
            "$ms = [Math]::Min(60000, [Math]::Max(300, $ms)); ",
            "Start-Sleep -Milliseconds $ms; ",
            "$player.Close();"
        ),
    };

    let status = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("DH_PLAY_PATH", path)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|err| VoiceError::Playback(err.to_string()))?;

    if !status.success() {
        return Err(VoiceError::Playback(format!(
            "audio player exited with status {status}"
        )));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn play_temp_file_blocking(path: &std::path::Path, _format: AudioFormat) -> Result<(), VoiceError> {
    let status = std::process::Command::new("afplay")
        .arg(path)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|err| VoiceError::Playback(err.to_string()))?;
    if !status.success() {
        return Err(VoiceError::Playback(format!(
            "afplay exited with status {status}"
        )));
    }
    Ok(())
}

#[cfg(all(not(windows), not(target_os = "macos")))]
fn play_temp_file_blocking(path: &std::path::Path, _format: AudioFormat) -> Result<(), VoiceError> {
    let status = std::process::Command::new("ffplay")
        .args(["-nodisp", "-autoexit", "-loglevel", "quiet"])
        .arg(path)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|err| VoiceError::Playback(err.to_string()))?;
    if !status.success() {
        return Err(VoiceError::Playback(format!(
            "ffplay exited with status {status}"
        )));
    }
    Ok(())
}
