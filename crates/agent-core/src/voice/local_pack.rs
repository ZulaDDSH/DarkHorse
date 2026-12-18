use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use directories::ProjectDirs;
use futures_util::StreamExt as _;
use serde::{Deserialize, Serialize};
use tokio::process::Command;
use uuid::Uuid;

use super::{
    AudioFormat, TtsProvider, VoiceDescriptor, VoiceError, VoiceProviderKind, VoiceSynthesisOutput,
    VoiceSynthesisRequest,
};

pub const DEFAULT_LOCAL_VOICE_ID: &str = "kokoro:am_michael";

pub const SHERPA_WIN_X64_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/v1.13.8/sherpa-onnx-v1.13.8-win-x64-shared-MT-Release.tar.bz2";
pub const KOKORO_EN_MODEL_URL: &str =
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kokoro-en-v0_19.tar.bz2";
pub const WHISPER_WIN_X64_URL: &str =
    "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip";
pub const WHISPER_BASE_EN_URL: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin";

pub const PIPER_RYAN_HIGH_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/vits-piper-en_US-ryan-high.tar.bz2";
pub const PIPER_JOE_MEDIUM_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/vits-piper-en_US-joe-medium.tar.bz2";
pub const PIPER_LESSAC_HIGH_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/vits-piper-en_US-lessac-high.tar.bz2";
pub const PIPER_NORTHERN_MALE_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/vits-piper-en_GB-northern_english_male-medium.tar.bz2";

const KOKORO_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_LOCAL_WAV_BYTES: usize = 16 * 1024 * 1024;
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalVoicePackStatus {
    pub installed: bool,
    pub tts_installed: bool,
    pub stt_installed: bool,
    pub install_dir: String,
    pub tts_engine: String,
    pub stt_engine: String,
    #[serde(default)]
    pub installed_piper_voices: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalVoicePackProgress {
    pub stage: String,
    pub message: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: u8,
}

#[derive(Debug, Clone)]
pub struct KokoroPaths {
    pub binary: PathBuf,
    pub model_onnx: PathBuf,
    pub voices_bin: PathBuf,
    pub tokens_txt: PathBuf,
    pub data_dir: PathBuf,
}

#[derive(Debug, Clone)]
pub struct WhisperPaths {
    pub binary: PathBuf,
    pub model_bin: PathBuf,
}

#[derive(Debug, Clone)]
pub struct PiperPaths {
    pub binary: PathBuf,
    pub model_onnx: PathBuf,
    pub tokens_txt: PathBuf,
    pub data_dir: PathBuf,
}

pub fn default_voice_pack_dir() -> PathBuf {
    if let Some(dirs) = ProjectDirs::from("dev", "darkhorse", "DarkHorse") {
        return dirs.data_local_dir().join("voice-pack");
    }
    PathBuf::from(".darkhorse").join("voice-pack")
}

#[allow(clippy::too_many_lines)]
pub fn curated_local_kokoro_voices() -> Vec<VoiceDescriptor> {
    vec![
        VoiceDescriptor {
            id: "kokoro:am_michael".to_owned(),
            name: "Michael (Deep, Calm American)".to_owned(),
            locale: "en-US".to_owned(),
            gender: "Male".to_owned(),
            style: "Natural".to_owned(),
            provider: VoiceProviderKind::KokoroLocal,
        },
        VoiceDescriptor {
            id: "kokoro:am_adam".to_owned(),
            name: "Adam (Low, Measured American)".to_owned(),
            locale: "en-US".to_owned(),
            gender: "Male".to_owned(),
            style: "Measured".to_owned(),
            provider: VoiceProviderKind::KokoroLocal,
        },
        VoiceDescriptor {
            id: "kokoro:am_fenrir".to_owned(),
            name: "Fenrir (Heavy Bass American)".to_owned(),
            locale: "en-US".to_owned(),
            gender: "Male".to_owned(),
            style: "Deep".to_owned(),
            provider: VoiceProviderKind::KokoroLocal,
        },
        VoiceDescriptor {
            id: "kokoro:am_echo".to_owned(),
            name: "Echo (Crisp, Neutral American)".to_owned(),
            locale: "en-US".to_owned(),
            gender: "Male".to_owned(),
            style: "Neutral".to_owned(),
            provider: VoiceProviderKind::KokoroLocal,
        },
        VoiceDescriptor {
            id: "kokoro:am_eric".to_owned(),
            name: "Eric (Relaxed American)".to_owned(),
            locale: "en-US".to_owned(),
            gender: "Male".to_owned(),
            style: "Conversational".to_owned(),
            provider: VoiceProviderKind::KokoroLocal,
        },
        VoiceDescriptor {
            id: "kokoro:af_heart".to_owned(),
            name: "Heart (Warm, Natural American)".to_owned(),
            locale: "en-US".to_owned(),
            gender: "Female".to_owned(),
            style: "Natural".to_owned(),
            provider: VoiceProviderKind::KokoroLocal,
        },
        VoiceDescriptor {
            id: "kokoro:af_sarah".to_owned(),
            name: "Sarah (Clear, Calm American)".to_owned(),
            locale: "en-US".to_owned(),
            gender: "Female".to_owned(),
            style: "Clear".to_owned(),
            provider: VoiceProviderKind::KokoroLocal,
        },
        VoiceDescriptor {
            id: "kokoro:af_bella".to_owned(),
            name: "Bella (Smooth American)".to_owned(),
            locale: "en-US".to_owned(),
            gender: "Female".to_owned(),
            style: "Smooth".to_owned(),
            provider: VoiceProviderKind::KokoroLocal,
        },
        VoiceDescriptor {
            id: "kokoro:af_nicole".to_owned(),
            name: "Nicole (Soft, Understated American)".to_owned(),
            locale: "en-US".to_owned(),
            gender: "Female".to_owned(),
            style: "Soft".to_owned(),
            provider: VoiceProviderKind::KokoroLocal,
        },
        VoiceDescriptor {
            id: "kokoro:bm_lewis".to_owned(),
            name: "Lewis (Low British)".to_owned(),
            locale: "en-GB".to_owned(),
            gender: "Male".to_owned(),
            style: "British".to_owned(),
            provider: VoiceProviderKind::KokoroLocal,
        },
        VoiceDescriptor {
            id: "kokoro:bm_george".to_owned(),
            name: "George (Formal British)".to_owned(),
            locale: "en-GB".to_owned(),
            gender: "Male".to_owned(),
            style: "British".to_owned(),
            provider: VoiceProviderKind::KokoroLocal,
        },
        VoiceDescriptor {
            id: "piper:en_US-ryan-high".to_owned(),
            name: "Ryan High (Piper — Deep Studio American)".to_owned(),
            locale: "en-US".to_owned(),
            gender: "Male".to_owned(),
            style: "Piper HD".to_owned(),
            provider: VoiceProviderKind::KokoroLocal,
        },
        VoiceDescriptor {
            id: "piper:en_US-joe-medium".to_owned(),
            name: "Joe (Piper — Calm, Grounded American)".to_owned(),
            locale: "en-US".to_owned(),
            gender: "Male".to_owned(),
            style: "Piper".to_owned(),
            provider: VoiceProviderKind::KokoroLocal,
        },
        VoiceDescriptor {
            id: "piper:en_US-lessac-high".to_owned(),
            name: "Lessac High (Piper — Crisp Studio American)".to_owned(),
            locale: "en-US".to_owned(),
            gender: "Female".to_owned(),
            style: "Piper HD".to_owned(),
            provider: VoiceProviderKind::KokoroLocal,
        },
        VoiceDescriptor {
            id: "piper:en_GB-northern_english_male-medium".to_owned(),
            name: "Northern Male (Piper — Deep Understated UK)".to_owned(),
            locale: "en-GB".to_owned(),
            gender: "Male".to_owned(),
            style: "Piper".to_owned(),
            provider: VoiceProviderKind::KokoroLocal,
        },
    ]
}

pub fn kokoro_speaker_id(voice_id: &str) -> u32 {
    match voice_id.trim() {
        "kokoro:af_heart" => 0,
        "kokoro:af_bella" => 1,
        "kokoro:af_nicole" => 2,
        "kokoro:af_sarah" => 3,
        "kokoro:am_adam" => 4,
        "kokoro:am_fenrir" => 5,
        "kokoro:am_echo" => 7,
        "kokoro:am_eric" => 8,
        "kokoro:bm_george" => 9,
        "kokoro:bm_lewis" => 10,
        _ => 6,
    }
}

fn piper_download_spec(voice_id: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match voice_id.trim() {
        "piper:en_US-ryan-high" => {
            Some(("en_US-ryan-high", "Ryan High (115 MB)", PIPER_RYAN_HIGH_URL))
        }
        "piper:en_US-joe-medium" => Some(("en_US-joe-medium", "Joe (67 MB)", PIPER_JOE_MEDIUM_URL)),
        "piper:en_US-lessac-high" => Some((
            "en_US-lessac-high",
            "Lessac High (115 MB)",
            PIPER_LESSAC_HIGH_URL,
        )),
        "piper:en_GB-northern_english_male-medium" => Some((
            "en_GB-northern_english_male-medium",
            "Northern Male (67 MB)",
            PIPER_NORTHERN_MALE_URL,
        )),
        _ => None,
    }
}

pub fn resolve_piper_paths(root: &Path, voice_id: &str) -> Option<PiperPaths> {
    let (slug, _, _) = piper_download_spec(voice_id)?;
    let kokoro_dir = root.join("kokoro");
    let exe_name = if cfg!(windows) {
        "sherpa-onnx-offline-tts.exe"
    } else {
        "sherpa-onnx-offline-tts"
    };
    let binary = find_file_recursive(&kokoro_dir, exe_name, 4)?;
    let piper_dir = root.join("piper").join(slug);
    let onnx_name = format!("{slug}.onnx");
    let model_onnx = find_file_recursive(&piper_dir, &onnx_name, 4)?;
    let model_dir = model_onnx.parent()?;
    let tokens_txt = model_dir.join("tokens.txt");
    let data_dir = model_dir.join("espeak-ng-data");
    if tokens_txt.is_file() && data_dir.is_dir() {
        Some(PiperPaths {
            binary,
            model_onnx,
            tokens_txt,
            data_dir,
        })
    } else {
        None
    }
}

pub fn installed_piper_voice_ids(root: &Path) -> Vec<String> {
    [
        "piper:en_US-ryan-high",
        "piper:en_US-joe-medium",
        "piper:en_US-lessac-high",
        "piper:en_GB-northern_english_male-medium",
    ]
    .into_iter()
    .filter(|id| resolve_piper_paths(root, id).is_some())
    .map(str::to_owned)
    .collect()
}

pub fn resolve_kokoro_paths(root: &Path) -> Option<KokoroPaths> {
    let kokoro_dir = root.join("kokoro");
    let exe_name = if cfg!(windows) {
        "sherpa-onnx-offline-tts.exe"
    } else {
        "sherpa-onnx-offline-tts"
    };
    let binary = find_file_recursive(&kokoro_dir, exe_name, 4)?;
    let model_onnx = find_file_recursive(&kokoro_dir, "model.onnx", 4)?;
    let model_dir = model_onnx.parent()?;
    let voices_bin = model_dir.join("voices.bin");
    let tokens_txt = model_dir.join("tokens.txt");
    let data_dir = model_dir.join("espeak-ng-data");
    if voices_bin.is_file() && tokens_txt.is_file() && data_dir.is_dir() {
        Some(KokoroPaths {
            binary,
            model_onnx,
            voices_bin,
            tokens_txt,
            data_dir,
        })
    } else {
        None
    }
}

pub fn resolve_whisper_paths(root: &Path) -> Option<WhisperPaths> {
    let whisper_dir = root.join("whisper");
    let exe_name = if cfg!(windows) {
        "whisper-cli.exe"
    } else {
        "whisper-cli"
    };
    let binary = find_file_recursive(&whisper_dir, exe_name, 4)?;
    let model_bin = whisper_dir.join("ggml-base.en.bin");
    if model_bin.is_file() {
        Some(WhisperPaths { binary, model_bin })
    } else {
        None
    }
}

pub fn inspect_local_voice_pack(root: &Path) -> LocalVoicePackStatus {
    let tts_installed = resolve_kokoro_paths(root).is_some();
    let stt_installed = resolve_whisper_paths(root).is_some();
    let installed_piper_voices = installed_piper_voice_ids(root);
    LocalVoicePackStatus {
        installed: tts_installed && stt_installed,
        tts_installed,
        stt_installed,
        install_dir: root.display().to_string(),
        tts_engine: if tts_installed {
            "Kokoro-82M + Piper Neural (100% Local)".to_owned()
        } else {
            "Not Installed (Click Install Local Voice Pack)".to_owned()
        },
        stt_engine: if stt_installed {
            "Whisper.cpp base.en (100% Local)".to_owned()
        } else {
            "Not Installed (Click Install Local Voice Pack)".to_owned()
        },
        installed_piper_voices,
    }
}

fn find_file_recursive(dir: &Path, filename: &str, max_depth: usize) -> Option<PathBuf> {
    if !dir.is_dir() {
        return None;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return None;
    };
    let mut subdirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && path.file_name().is_some_and(|n| n == filename) {
            return Some(path);
        }
        if max_depth > 0 && path.is_dir() {
            subdirs.push(path);
        }
    }
    for sub in subdirs {
        if let Some(found) = find_file_recursive(&sub, filename, max_depth - 1) {
            return Some(found);
        }
    }
    None
}

struct TempWavGuard(PathBuf);

impl Drop for TempWavGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[derive(Debug, Clone)]
pub struct KokoroLocalTtsProvider {
    pack_root: PathBuf,
}

impl Default for KokoroLocalTtsProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl KokoroLocalTtsProvider {
    pub fn new() -> Self {
        Self {
            pack_root: default_voice_pack_dir(),
        }
    }

    pub fn with_root(pack_root: PathBuf) -> Self {
        Self { pack_root }
    }
}

#[async_trait]
impl TtsProvider for KokoroLocalTtsProvider {
    fn kind(&self) -> VoiceProviderKind {
        VoiceProviderKind::KokoroLocal
    }

    fn name(&self) -> &'static str {
        "kokoro-local"
    }

    async fn synthesize(
        &self,
        request: &VoiceSynthesisRequest,
    ) -> Result<VoiceSynthesisOutput, VoiceError> {
        let text = request.text.trim();
        if text.is_empty() {
            return Err(VoiceError::EmptyInput);
        }

        let out_wav =
            std::env::temp_dir().join(format!("darkhorse-local-tts-{}.wav", Uuid::new_v4()));
        let _guard = TempWavGuard(out_wav.clone());
        let length_scale =
            (1.0_f32 - (f32::from(request.rate_percent) / 150.0_f32)).clamp(0.65, 1.45);

        let mut cmd = if request.voice_id.trim().starts_with("piper:") {
            let Some(piper) = resolve_piper_paths(&self.pack_root, &request.voice_id) else {
                return Err(VoiceError::SynthesisFailed {
                    provider: self.name(),
                    message: format!(
                        "Local Piper voice `{}` is not downloaded yet — click Download in Settings -> Sparky.",
                        request.voice_id
                    ),
                });
            };
            let mut c = Command::new(&piper.binary);
            c.arg(format!("--vits-model={}", piper.model_onnx.display()))
                .arg(format!("--vits-tokens={}", piper.tokens_txt.display()))
                .arg(format!("--vits-data-dir={}", piper.data_dir.display()))
                .arg(format!("--vits-length-scale={length_scale:.2}"))
                .arg("--num-threads=4")
                .arg(format!("--output-filename={}", out_wav.display()))
                .arg(text);
            c
        } else {
            let Some(paths) = resolve_kokoro_paths(&self.pack_root) else {
                return Err(VoiceError::SynthesisFailed {
                    provider: self.name(),
                    message: "Local Voice Pack is not installed yet — click 'Install Local Voice Pack' in Settings -> Sparky.".to_owned(),
                });
            };
            let sid = kokoro_speaker_id(&request.voice_id);
            let mut c = Command::new(&paths.binary);
            c.arg(format!("--kokoro-model={}", paths.model_onnx.display()))
                .arg(format!("--kokoro-voices={}", paths.voices_bin.display()))
                .arg(format!("--kokoro-tokens={}", paths.tokens_txt.display()))
                .arg(format!("--kokoro-data-dir={}", paths.data_dir.display()))
                .arg(format!("--sid={sid}"))
                .arg(format!("--kokoro-length-scale={length_scale:.2}"))
                .arg("--num-threads=4")
                .arg(format!("--output-filename={}", out_wav.display()))
                .arg(text);
            c
        };
        cmd.stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let output = tokio::time::timeout(KOKORO_TIMEOUT, cmd.output())
            .await
            .map_err(|_| VoiceError::SynthesisFailed {
                provider: self.name(),
                message: "Kokoro local synthesis timed out".to_owned(),
            })??;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(VoiceError::SynthesisFailed {
                provider: self.name(),
                message: if stderr.is_empty() {
                    format!("Kokoro exited with {}", output.status)
                } else {
                    stderr
                },
            });
        }

        let audio_bytes = fs::read(&out_wav)?;
        if audio_bytes.is_empty() || audio_bytes.len() > MAX_LOCAL_WAV_BYTES {
            return Err(VoiceError::SynthesisFailed {
                provider: self.name(),
                message: "Kokoro produced invalid WAV output".to_owned(),
            });
        }

        Ok(VoiceSynthesisOutput {
            audio_bytes,
            format: AudioFormat::Wav,
            provider_used: VoiceProviderKind::KokoroLocal,
            cleaned_text: text.to_owned(),
        })
    }
}

pub async fn install_piper_voice<F>(
    root: &Path,
    voice_id: &str,
    mut on_progress: F,
) -> Result<LocalVoicePackStatus, VoiceError>
where
    F: FnMut(LocalVoicePackProgress) + Send,
{
    let Some((slug, label, url)) = piper_download_spec(voice_id) else {
        return Err(VoiceError::InvalidEntry(format!(
            "unsupported local Piper voice `{voice_id}`"
        )));
    };
    if resolve_kokoro_paths(root).is_none() {
        return Err(VoiceError::SynthesisFailed {
            provider: "local-pack",
            message: "Install the base Local Voice Pack first before adding Piper voices."
                .to_owned(),
        });
    }
    let piper_dir = root.join("piper").join(slug);
    let downloads_dir = root.join(".downloads");
    fs::create_dir_all(&piper_dir)?;
    fs::create_dir_all(&downloads_dir)?;

    let client = reqwest::Client::builder()
        .timeout(DOWNLOAD_TIMEOUT)
        .https_only(true)
        .build()
        .map_err(|err| VoiceError::Network(err.to_string()))?;

    let archive = downloads_dir.join(format!("{slug}.tar.bz2"));
    download_file_with_progress(
        &client,
        url,
        &archive,
        "piper_voice",
        &format!("Downloading local Piper voice {label}..."),
        5,
        90,
        &mut on_progress,
    )
    .await?;
    on_progress(LocalVoicePackProgress {
        stage: "extracting".to_owned(),
        message: format!("Extracting {label} locally..."),
        downloaded_bytes: 0,
        total_bytes: 0,
        percent: 94,
    });
    extract_archive(&archive, &piper_dir).await?;
    let _ = fs::remove_file(&archive);
    let _ = fs::remove_dir_all(&downloads_dir);

    let status = inspect_local_voice_pack(root);
    on_progress(LocalVoicePackProgress {
        stage: "ready".to_owned(),
        message: format!("{label} ready offline."),
        downloaded_bytes: 0,
        total_bytes: 0,
        percent: 100,
    });
    Ok(status)
}

#[allow(clippy::too_many_lines)]
pub async fn install_local_voice_pack<F>(
    root: &Path,
    mut on_progress: F,
) -> Result<LocalVoicePackStatus, VoiceError>
where
    F: FnMut(LocalVoicePackProgress) + Send,
{
    if !cfg!(windows) {
        return Err(VoiceError::SynthesisFailed {
            provider: "local-pack",
            message: "Automatic Local Voice Pack installer currently supports Windows x64."
                .to_owned(),
        });
    }

    let kokoro_dir = root.join("kokoro");
    let whisper_dir = root.join("whisper");
    let downloads_dir = root.join(".downloads");
    fs::create_dir_all(&kokoro_dir)?;
    fs::create_dir_all(&whisper_dir)?;
    fs::create_dir_all(&downloads_dir)?;

    let client = reqwest::Client::builder()
        .timeout(DOWNLOAD_TIMEOUT)
        .https_only(true)
        .build()
        .map_err(|err| VoiceError::Network(err.to_string()))?;

    if resolve_whisper_paths(root).is_none() {
        let whisper_zip = downloads_dir.join("whisper-bin-x64.zip");
        download_file_with_progress(
            &client,
            WHISPER_WIN_X64_URL,
            &whisper_zip,
            "whisper_bin",
            "Downloading Whisper.cpp local engine (9 MB)...",
            0,
            10,
            &mut on_progress,
        )
        .await?;
        extract_archive(&whisper_zip, &whisper_dir).await?;
        let _ = fs::remove_file(&whisper_zip);

        let whisper_model = whisper_dir.join("ggml-base.en.bin");
        if !whisper_model.is_file() {
            download_file_with_progress(
                &client,
                WHISPER_BASE_EN_URL,
                &whisper_model,
                "whisper_model",
                "Downloading Whisper base.en model (142 MB)...",
                10,
                38,
                &mut on_progress,
            )
            .await?;
        }
    }

    if resolve_kokoro_paths(root).is_none() {
        let sherpa_tar = downloads_dir.join("sherpa-onnx-win-x64.tar.bz2");
        download_file_with_progress(
            &client,
            SHERPA_WIN_X64_URL,
            &sherpa_tar,
            "kokoro_bin",
            "Downloading Kokoro local runtime (25 MB)...",
            38,
            48,
            &mut on_progress,
        )
        .await?;
        extract_archive(&sherpa_tar, &kokoro_dir).await?;
        let _ = fs::remove_file(&sherpa_tar);

        let kokoro_tar = downloads_dir.join("kokoro-en-v0_19.tar.bz2");
        download_file_with_progress(
            &client,
            KOKORO_EN_MODEL_URL,
            &kokoro_tar,
            "kokoro_model",
            "Downloading Kokoro-82M neural voice pack (319 MB)...",
            48,
            95,
            &mut on_progress,
        )
        .await?;
        on_progress(LocalVoicePackProgress {
            stage: "extracting".to_owned(),
            message: "Extracting Kokoro-82M neural voices locally...".to_owned(),
            downloaded_bytes: 0,
            total_bytes: 0,
            percent: 96,
        });
        extract_archive(&kokoro_tar, &kokoro_dir).await?;
        let _ = fs::remove_file(&kokoro_tar);
    }

    let _ = fs::remove_dir_all(&downloads_dir);
    let status = inspect_local_voice_pack(root);
    on_progress(LocalVoicePackProgress {
        stage: "ready".to_owned(),
        message: if status.installed {
            "Local Voice Pack installed (100% offline & isolated).".to_owned()
        } else {
            "Installation incomplete — check local voice-pack directory.".to_owned()
        },
        downloaded_bytes: 0,
        total_bytes: 0,
        percent: 100,
    });
    if !status.installed {
        return Err(VoiceError::SynthesisFailed {
            provider: "local-pack",
            message: "Voice pack extracted but required binaries or models were not found."
                .to_owned(),
        });
    }
    Ok(status)
}

#[allow(clippy::too_many_arguments)]
async fn download_file_with_progress<F>(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    stage: &str,
    label: &str,
    pct_start: u8,
    pct_end: u8,
    on_progress: &mut F,
) -> Result<(), VoiceError>
where
    F: FnMut(LocalVoicePackProgress),
{
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|err| VoiceError::Network(err.to_string()))?;
    if !resp.status().is_success() {
        return Err(VoiceError::Network(format!(
            "download failed ({}) for {url}",
            resp.status()
        )));
    }
    let total = resp.content_length().unwrap_or(0);
    let part_path = partial_download_path(dest);
    let result = stream_to_file(
        resp,
        &part_path,
        stage,
        label,
        total,
        pct_start,
        pct_end,
        on_progress,
    )
    .await
    .and_then(|()| {
        fs::rename(&part_path, dest)?;
        Ok(())
    });
    if result.is_err() {
        let _ = fs::remove_file(&part_path);
    }
    result
}

fn partial_download_path(dest: &Path) -> PathBuf {
    let mut name = dest
        .file_name()
        .map(std::ffi::OsStr::to_os_string)
        .unwrap_or_default();
    name.push(".part");
    dest.with_file_name(name)
}

#[allow(clippy::too_many_arguments)]
async fn stream_to_file<F>(
    resp: reqwest::Response,
    part_path: &Path,
    stage: &str,
    label: &str,
    total: u64,
    pct_start: u8,
    pct_end: u8,
    on_progress: &mut F,
) -> Result<(), VoiceError>
where
    F: FnMut(LocalVoicePackProgress),
{
    let mut file = fs::File::create(part_path)?;
    let mut stream = resp.bytes_stream();
    let mut downloaded: u64 = 0;
    let mut last_pct: u8 = pct_start;

    on_progress(LocalVoicePackProgress {
        stage: stage.to_owned(),
        message: label.to_owned(),
        downloaded_bytes: 0,
        total_bytes: total,
        percent: pct_start,
    });

    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|err| VoiceError::Network(err.to_string()))?;
        file.write_all(&bytes)?;
        downloaded = downloaded.saturating_add(bytes.len() as u64);
        if let Some(frac) = downloaded
            .saturating_mul(u64::from(pct_end.saturating_sub(pct_start)))
            .checked_div(total)
        {
            let pct = pct_start
                .saturating_add(u8::try_from(frac).unwrap_or(0))
                .min(pct_end);
            if pct != last_pct {
                last_pct = pct;
                on_progress(LocalVoicePackProgress {
                    stage: stage.to_owned(),
                    message: label.to_owned(),
                    downloaded_bytes: downloaded,
                    total_bytes: total,
                    percent: pct,
                });
            }
        }
    }
    if total > 0 && downloaded != total {
        return Err(VoiceError::Network(format!(
            "download incomplete: received {downloaded} of {total} bytes"
        )));
    }
    file.flush()?;
    file.sync_all()?;
    Ok(())
}

async fn extract_archive(archive: &Path, dest: &Path) -> Result<(), VoiceError> {
    let mut cmd = Command::new("tar");
    cmd.arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(dest)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = tokio::time::timeout(Duration::from_secs(120), cmd.output())
        .await
        .map_err(|_| VoiceError::Playback("archive extraction timed out".to_owned()))??;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(VoiceError::Playback(format!(
            "tar extraction failed: {stderr}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kokoro_speaker_ids_map_cleanly() {
        assert_eq!(kokoro_speaker_id("kokoro:am_michael"), 6);
        assert_eq!(kokoro_speaker_id("kokoro:am_adam"), 4);
        assert_eq!(kokoro_speaker_id("kokoro:am_fenrir"), 5);
        assert_eq!(kokoro_speaker_id("unknown"), 6);
    }

    #[test]
    fn inspect_empty_dir_reports_not_installed() -> Result<(), std::io::Error> {
        let dir = tempfile::tempdir()?;
        let status = inspect_local_voice_pack(dir.path());
        assert!(!status.installed);
        assert!(!status.tts_installed);
        assert!(!status.stt_installed);
        Ok(())
    }

    async fn serve_once(response: Vec<u8>) -> Result<u16, std::io::Error> {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf).await;
                let _ = stream.write_all(&response).await;
                let _ = stream.shutdown().await;
            }
        });
        Ok(port)
    }

    #[tokio::test]
    async fn interrupted_download_leaves_no_installed_file()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let dest = dir.path().join("ggml-base.en.bin");
        let port =
            serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nshort".to_vec()).await?;
        let client = reqwest::Client::builder().no_proxy().build()?;
        let result = download_file_with_progress(
            &client,
            &format!("http://127.0.0.1:{port}/model"),
            &dest,
            "whisper_model",
            "test",
            0,
            100,
            &mut |_| {},
        )
        .await;
        assert!(result.is_err());
        assert!(!dest.exists());
        assert!(!partial_download_path(&dest).exists());

        let port =
            serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nmodel".to_vec()).await?;
        download_file_with_progress(
            &client,
            &format!("http://127.0.0.1:{port}/model"),
            &dest,
            "whisper_model",
            "test",
            0,
            100,
            &mut |_| {},
        )
        .await?;
        assert_eq!(fs::read(&dest)?, b"model");
        assert!(!partial_download_path(&dest).exists());
        Ok(())
    }
}
