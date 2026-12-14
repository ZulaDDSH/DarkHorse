use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use futures_util::{SinkExt, StreamExt};
use sha2::{Digest, Sha256};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use uuid::Uuid;

use super::{
    AudioFormat, TtsProvider, VoiceError, VoiceProviderKind, VoiceSynthesisOutput,
    VoiceSynthesisRequest,
};

const TRUSTED_CLIENT_TOKEN: &str = "6A5AA1D4EAFF4E9FB37E23D68491D6F4";
const SEC_MS_GEC_VERSION: &str = "1-130.0.2849.68";
const EDGE_WSS_ORIGIN: &str = "chrome-extension://jdiccldimpdaibmpdkjnbmckianbfold";
const EDGE_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36 Edg/130.0.0.0";
const WIN_EPOCH_OFFSET_SECS: u64 = 11_644_473_600;
const TICKS_PER_SECOND: u64 = 10_000_000;
const FIVE_MINUTES_TICKS: u64 = 3_000_000_000;
const SYNTHESIS_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_AUDIO_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Default, Clone)]
pub struct EdgeNeuralTtsProvider;

impl EdgeNeuralTtsProvider {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl TtsProvider for EdgeNeuralTtsProvider {
    fn kind(&self) -> VoiceProviderKind {
        VoiceProviderKind::EdgeNeural
    }

    fn name(&self) -> &'static str {
        "edge-neural"
    }

    async fn synthesize(
        &self,
        request: &VoiceSynthesisRequest,
    ) -> Result<VoiceSynthesisOutput, VoiceError> {
        let text = request.text.trim();
        if text.is_empty() {
            return Err(VoiceError::EmptyInput);
        }

        let fut = synthesize_edge_ws(text, &request.voice_id, request.rate_percent);
        let audio_bytes = tokio::time::timeout(SYNTHESIS_TIMEOUT, fut)
            .await
            .map_err(|_| VoiceError::SynthesisFailed {
                provider: self.name(),
                message: "synthesis timed out".to_owned(),
            })??;

        if audio_bytes.is_empty() {
            return Err(VoiceError::SynthesisFailed {
                provider: self.name(),
                message: "provider returned empty audio stream".to_owned(),
            });
        }

        Ok(VoiceSynthesisOutput {
            audio_bytes,
            format: AudioFormat::Mp3,
            provider_used: VoiceProviderKind::EdgeNeural,
            cleaned_text: text.to_owned(),
        })
    }
}

pub(crate) fn compute_sec_ms_gec(unix_secs: u64) -> String {
    let win_ticks = unix_secs
        .saturating_add(WIN_EPOCH_OFFSET_SECS)
        .saturating_mul(TICKS_PER_SECOND);
    let rounded_ticks = win_ticks - (win_ticks % FIVE_MINUTES_TICKS);
    let input = format!("{rounded_ticks}{TRUSTED_CLIENT_TOKEN}");
    let digest = Sha256::digest(input.as_bytes());
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02X}");
    }
    hex
}

fn escape_ssml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn format_rate(rate_percent: i16) -> String {
    let clamped = rate_percent.clamp(-50, 100);
    if clamped >= 0 {
        format!("+{clamped}%")
    } else {
        format!("{clamped}%")
    }
}

fn build_ssml_message(request_id: &str, voice_id: &str, rate_percent: i16, text: &str) -> String {
    let rate = format_rate(rate_percent);
    let pitch = if voice_id.contains("Steffan") {
        "-4Hz"
    } else {
        "+0Hz"
    };
    let escaped_text = escape_ssml(text);
    let escaped_voice = escape_ssml(voice_id);
    format!(
        "X-RequestId:{request_id}\r\n\
         Content-Type:application/ssml+xml\r\n\
         Path:ssml\r\n\r\n\
         <speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='en-US'>\
         <voice name='{escaped_voice}'>\
         <prosody pitch='{pitch}' rate='{rate}' volume='+0%'>{escaped_text}</prosody>\
         </voice></speak>"
    )
}

async fn synthesize_edge_ws(
    text: &str,
    voice_id: &str,
    rate_percent: i16,
) -> Result<Vec<u8>, VoiceError> {
    let unix_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let sec_ms_gec = compute_sec_ms_gec(unix_secs);
    let connection_id = Uuid::new_v4().simple().to_string();
    let url = format!(
        "wss://speech.platform.bing.com/consumer/speech/synthesize/readaloud/edge/v1\
         ?TrustedClientToken={TRUSTED_CLIENT_TOKEN}\
         &ConnectionId={connection_id}\
         &Sec-MS-GEC={sec_ms_gec}\
         &Sec-MS-GEC-Version={SEC_MS_GEC_VERSION}"
    );

    let mut req = url
        .into_client_request()
        .map_err(|err| VoiceError::Network(err.to_string()))?;
    req.headers_mut()
        .insert("Origin", HeaderValue::from_static(EDGE_WSS_ORIGIN));
    req.headers_mut()
        .insert("User-Agent", HeaderValue::from_static(EDGE_USER_AGENT));

    let (mut ws, _) = connect_async(req)
        .await
        .map_err(|err| VoiceError::Network(err.to_string()))?;

    let config_msg = concat!(
        "Content-Type:application/json; charset=utf-8\r\n",
        "Path:speech.config\r\n\r\n",
        "{\"context\":{\"synthesis\":{\"audio\":{",
        "\"metadataoptions\":{\"sentenceBoundaryEnabled\":\"false\",\"wordBoundaryEnabled\":\"false\"},",
        "\"outputFormat\":\"audio-24khz-48kbitrate-mono-mp3\"",
        "}}}}"
    );
    ws.send(Message::Text(config_msg.into()))
        .await
        .map_err(|err| VoiceError::Network(err.to_string()))?;

    let request_id = Uuid::new_v4().simple().to_string();
    let ssml_msg = build_ssml_message(&request_id, voice_id, rate_percent, text);
    ws.send(Message::Text(ssml_msg.into()))
        .await
        .map_err(|err| VoiceError::Network(err.to_string()))?;

    let mut audio = Vec::new();
    while let Some(frame) = ws.next().await {
        let msg = frame.map_err(|err| VoiceError::Network(err.to_string()))?;
        match msg {
            Message::Binary(bin) => {
                if let Some(chunk) = extract_audio_payload(&bin) {
                    if audio.len().saturating_add(chunk.len()) > MAX_AUDIO_BYTES {
                        return Err(VoiceError::SynthesisFailed {
                            provider: "edge-neural",
                            message: "audio payload exceeded 4 MiB safety bound".to_owned(),
                        });
                    }
                    audio.extend_from_slice(chunk);
                }
            }
            Message::Text(frame_text) => {
                if frame_text.contains("Path:turn.end") {
                    break;
                }
            }
            Message::Close(_) => break,
            Message::Ping(payload) => {
                let _ = ws.send(Message::Pong(payload)).await;
            }
            Message::Pong(_) | Message::Frame(_) => {}
        }
    }

    let _ = ws.close(None).await;
    Ok(audio)
}

fn extract_audio_payload(frame: &[u8]) -> Option<&[u8]> {
    if frame.len() < 2 {
        return None;
    }
    let header_len = usize::from(u16::from_be_bytes([frame[0], frame[1]]));
    let data_start = 2usize.checked_add(header_len)?;
    if data_start > frame.len() {
        return None;
    }
    let header = &frame[2..data_start];
    if header.windows(10).any(|w| w == b"Path:audio") {
        Some(&frame[data_start..])
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{build_ssml_message, compute_sec_ms_gec, extract_audio_payload, format_rate};

    #[test]
    fn sec_ms_gec_produces_64_char_uppercase_hex() {
        let token = compute_sec_ms_gec(1_734_170_000);
        assert_eq!(token.len(), 64);
        assert!(
            token
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase())
        );
    }

    #[test]
    fn ssml_escapes_xml_and_clamps_rate() {
        assert_eq!(format_rate(15), "+15%");
        assert_eq!(format_rate(-20), "-20%");
        assert_eq!(format_rate(250), "+100%");
        let msg = build_ssml_message("req1", "en-US-AvaMultilingualNeural", 10, "A & B < C");
        assert!(msg.contains("A &amp; B &lt; C"));
        assert!(msg.contains("rate='+10%'"));
    }

    #[test]
    fn extracts_binary_audio_chunk_after_header() {
        let header = b"X-RequestId:abc\r\nPath:audio\r\n";
        let payload = b"MP3BYTES";
        let mut frame = Vec::new();
        let len = u16::try_from(header.len()).unwrap_or(0);
        frame.extend_from_slice(&len.to_be_bytes());
        frame.extend_from_slice(header);
        frame.extend_from_slice(payload);
        assert_eq!(extract_audio_payload(&frame), Some(&payload[..]));
    }
}
