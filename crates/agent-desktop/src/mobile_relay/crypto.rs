use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use rand::RngCore as _;
use serde_json::Value;
use sha2::{Digest as _, Sha256};

const FRAME_AAD: &[u8] = b"darkhorse-mobile-v1";
const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;

#[derive(Debug, thiserror::Error)]
pub enum RelayCryptoError {
    #[error("invalid base64url key: {0}")]
    InvalidKeyEncoding(String),
    #[error("encryption key must be 32 bytes, got {0}")]
    InvalidKeyLength(usize),
    #[error("invalid base64 frame: {0}")]
    InvalidFrameEncoding(String),
    #[error("encrypted frame too short")]
    FrameTooShort,
    #[error("encryption failed")]
    EncryptFailed,
    #[error("decryption failed")]
    DecryptFailed,
    #[error("invalid JSON payload: {0}")]
    InvalidJson(String),
    #[error("replayed or out-of-order frame sequence {got} <= {last}")]
    ReplayDetected { got: u64, last: u64 },
}

pub fn generate_random_token(byte_len: usize) -> String {
    let mut buf = vec![0u8; byte_len];
    rand::rng().fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

pub fn generate_e2ee_key() -> String {
    generate_random_token(KEY_LEN)
}

pub fn sha256_hex(input: &str) -> String {
    let digest = Sha256::digest(input.as_bytes());
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

pub fn decode_key(b64u_key: &str) -> Result<[u8; KEY_LEN], RelayCryptoError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(b64u_key.trim())
        .map_err(|e| RelayCryptoError::InvalidKeyEncoding(e.to_string()))?;
    if bytes.len() != KEY_LEN {
        return Err(RelayCryptoError::InvalidKeyLength(bytes.len()));
    }
    let mut key = [0u8; KEY_LEN];
    key.copy_from_slice(&bytes);
    Ok(key)
}

pub fn seal_json(
    key: &[u8; KEY_LEN],
    seq: u64,
    mut payload: Value,
) -> Result<String, RelayCryptoError> {
    if let Some(map) = payload.as_object_mut() {
        map.insert("v".to_owned(), Value::from(1u64));
        map.insert("seq".to_owned(), Value::from(seq));
    }
    let plaintext =
        serde_json::to_vec(&payload).map_err(|e| RelayCryptoError::InvalidJson(e.to_string()))?;
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| RelayCryptoError::EncryptFailed)?;
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rand::rng().fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(
            nonce,
            Payload {
                msg: &plaintext,
                aad: FRAME_AAD,
            },
        )
        .map_err(|_| RelayCryptoError::EncryptFailed)?;
    let mut frame = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    frame.extend_from_slice(&nonce_bytes);
    frame.extend_from_slice(&ciphertext);
    Ok(STANDARD.encode(frame))
}

pub fn open_json(
    key: &[u8; KEY_LEN],
    b64_frame: &str,
    last_recv_seq: &mut u64,
) -> Result<Value, RelayCryptoError> {
    let raw = STANDARD
        .decode(b64_frame.trim())
        .map_err(|e| RelayCryptoError::InvalidFrameEncoding(e.to_string()))?;
    if raw.len() < NONCE_LEN + 16 {
        return Err(RelayCryptoError::FrameTooShort);
    }
    let (nonce_bytes, ciphertext) = raw.split_at(NONCE_LEN);
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| RelayCryptoError::DecryptFailed)?;
    let plaintext = cipher
        .decrypt(
            Nonce::from_slice(nonce_bytes),
            Payload {
                msg: ciphertext,
                aad: FRAME_AAD,
            },
        )
        .map_err(|_| RelayCryptoError::DecryptFailed)?;
    let value: Value = serde_json::from_slice(&plaintext)
        .map_err(|e| RelayCryptoError::InvalidJson(e.to_string()))?;
    if let Some(seq) = value.get("seq").and_then(Value::as_u64) {
        if seq <= *last_recv_seq {
            return Err(RelayCryptoError::ReplayDetected {
                got: seq,
                last: *last_recv_seq,
            });
        }
        *last_recv_seq = seq;
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn seal_and_open_round_trip_and_reject_replay() -> Result<(), RelayCryptoError> {
        let key_str = generate_e2ee_key();
        let key = decode_key(&key_str)?;
        let frame = seal_json(&key, 1, json!({ "kind": "ping", "hello": "world" }))?;

        let mut last_seq = 0;
        let opened = open_json(&key, &frame, &mut last_seq)?;
        assert_eq!(opened["kind"], "ping");
        assert_eq!(opened["hello"], "world");
        assert_eq!(last_seq, 1);

        let replay = open_json(&key, &frame, &mut last_seq);
        assert!(matches!(
            replay,
            Err(RelayCryptoError::ReplayDetected { got: 1, last: 1 })
        ));
        Ok(())
    }

    #[test]
    fn wrong_key_fails_decryption() -> Result<(), RelayCryptoError> {
        let key_a = decode_key(&generate_e2ee_key())?;
        let key_b = decode_key(&generate_e2ee_key())?;
        let frame = seal_json(&key_a, 1, json!({ "kind": "secret" }))?;
        let mut last_seq = 0;
        let err = open_json(&key_b, &frame, &mut last_seq);
        assert!(matches!(err, Err(RelayCryptoError::DecryptFailed)));
        Ok(())
    }
}
