use std::collections::BTreeMap;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::Utc;
use rand::Rng as _;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use url::Url;

use crate::auth::store::{StoredToken, default_token_type};
use crate::error::CoreError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthConfig {
    pub client_id: String,
    pub auth_url: String,
    pub token_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_auth_url: Option<String>,
    pub redirect_uri: String,
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default)]
    pub extra_params: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PkceChallenge {
    pub verifier: String,
    pub challenge: String,
    pub method: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceCodeResponse {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification_uri_complete: Option<String>,
    pub expires_in: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct TokenEndpointResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
    #[serde(default)]
    token_type: Option<String>,
    #[serde(default)]
    scope: Option<String>,
}

#[derive(Debug, Clone)]
pub struct OAuthFlow {
    config: OAuthConfig,
    http: Client,
}

pub(crate) fn no_redirect_http_client() -> Client {
    Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap_or_else(|_| Client::new())
}

impl OAuthFlow {
    pub fn new(config: OAuthConfig) -> Self {
        Self {
            config,
            http: no_redirect_http_client(),
        }
    }

    pub fn with_client(config: OAuthConfig, http: Client) -> Self {
        Self { config, http }
    }

    pub fn config(&self) -> &OAuthConfig {
        &self.config
    }

    pub fn generate_pkce() -> PkceChallenge {
        let mut raw = [0u8; 32];
        rand::rng().fill_bytes(&mut raw);
        let verifier = URL_SAFE_NO_PAD.encode(raw);
        let digest = Sha256::digest(verifier.as_bytes());
        let challenge = URL_SAFE_NO_PAD.encode(digest);
        PkceChallenge {
            verifier,
            challenge,
            method: "S256",
        }
    }

    pub fn generate_state() -> String {
        let mut raw = [0u8; 24];
        rand::rng().fill_bytes(&mut raw);
        URL_SAFE_NO_PAD.encode(raw)
    }

    pub fn build_authorize_url(&self, state: &str, pkce: &PkceChallenge) -> Result<Url, CoreError> {
        let mut url = Url::parse(&self.config.auth_url)?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("response_type", "code");
            pairs.append_pair("client_id", &self.config.client_id);
            pairs.append_pair("redirect_uri", &self.config.redirect_uri);
            pairs.append_pair("state", state);
            pairs.append_pair("code_challenge", &pkce.challenge);
            pairs.append_pair("code_challenge_method", pkce.method);
            if !self.config.scopes.is_empty() {
                pairs.append_pair("scope", &self.config.scopes.join(" "));
            }
            for (k, v) in &self.config.extra_params {
                pairs.append_pair(k, v);
            }
        }
        Ok(url)
    }

    pub async fn listen_loopback_callback(
        expected_state: String,
        timeout: Duration,
    ) -> Result<(u16, JoinHandle<Result<String, CoreError>>), CoreError> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();

        let handle = tokio::spawn(async move {
            let deadline = tokio::time::Instant::now() + timeout;
            let mut pending = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    accepted = listener.accept() => {
                        let Ok((mut stream, _)) = accepted else {
                            continue;
                        };
                        if pending.len() >= LOOPBACK_MAX_PENDING {
                            continue;
                        }
                        let expected = expected_state.clone();
                        pending.spawn(async move {
                            tokio::time::timeout(
                                LOOPBACK_READ_TIMEOUT,
                                handle_loopback_connection(&mut stream, port, &expected),
                            )
                            .await
                        });
                    }
                    Some(joined) = pending.join_next(), if !pending.is_empty() => {
                        match joined {
                            Ok(Ok(Ok(Some(code)))) => return Ok(code),
                            Ok(Ok(Err(err))) => return Err(err),
                            _ => {}
                        }
                    }
                    () = tokio::time::sleep_until(deadline) => {
                        return Err(CoreError::Timeout(
                            "oauth loopback callback timed out".to_owned(),
                        ));
                    }
                }
            }
        });

        Ok((port, handle))
    }

    pub async fn exchange_code(
        &self,
        code: &str,
        pkce_verifier: &str,
    ) -> Result<StoredToken, CoreError> {
        let form = [
            ("grant_type", "authorization_code"),
            ("client_id", self.config.client_id.as_str()),
            ("code", code),
            ("redirect_uri", self.config.redirect_uri.as_str()),
            ("code_verifier", pkce_verifier),
        ];
        self.post_token_form(&form).await
    }

    pub async fn refresh_token(&self, refresh_token: &str) -> Result<StoredToken, CoreError> {
        let form = [
            ("grant_type", "refresh_token"),
            ("client_id", self.config.client_id.as_str()),
            ("refresh_token", refresh_token),
        ];
        let mut token = self.post_token_form(&form).await?;
        if token.refresh_token.is_none() {
            token.refresh_token = Some(refresh_token.to_owned());
        }
        Ok(token)
    }

    pub async fn request_device_code(&self) -> Result<DeviceCodeResponse, CoreError> {
        let endpoint = self.config.device_auth_url.as_deref().ok_or_else(|| {
            CoreError::OAuth("device_auth_url is not configured for this provider".to_owned())
        })?;
        let scope = self.config.scopes.join(" ");
        let mut form = vec![("client_id", self.config.client_id.as_str())];
        if !scope.is_empty() {
            form.push(("scope", scope.as_str()));
        }

        let target = parse_endpoint_url(endpoint)?;
        let resp = self.http.post(target).form(&form).send().await?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(CoreError::OAuth(format!(
                "device code request failed with HTTP {}: {body}",
                status.as_u16()
            )));
        }
        let parsed: DeviceCodeResponse = resp.json().await?;
        Ok(parsed)
    }

    /// Polls the token endpoint until the user approves, denies, or the device code expires.
    pub async fn poll_device_token(
        &self,
        device: &DeviceCodeResponse,
    ) -> Result<StoredToken, CoreError> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(device.expires_in);
        let mut interval = device_poll_interval(device.interval);
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                return Err(device_code_expired());
            }
            tokio::time::sleep(interval.min(remaining)).await;
            if tokio::time::Instant::now() >= deadline {
                return Err(device_code_expired());
            }
            match self.poll_device_token_once(&device.device_code).await? {
                DevicePoll::Authorized(token) => return Ok(token),
                DevicePoll::Pending => {}
                DevicePoll::SlowDown => interval += DEVICE_POLL_SLOW_DOWN_STEP,
            }
        }
    }

    async fn poll_device_token_once(&self, device_code: &str) -> Result<DevicePoll, CoreError> {
        let form = [
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("client_id", self.config.client_id.as_str()),
            ("device_code", device_code),
        ];
        let target = parse_endpoint_url(&self.config.token_url)?;
        let resp = self.http.post(target).form(&form[..]).send().await?;
        let status = resp.status();
        let body = resp.text().await?;
        if status.is_success() {
            let parsed: TokenEndpointResponse = serde_json::from_str(&body).map_err(|err| {
                CoreError::OAuth(format!(
                    "token endpoint returned an unreadable token: {err}"
                ))
            })?;
            return Ok(DevicePoll::Authorized(stored_token_from_response(parsed)));
        }
        let code = serde_json::from_str::<DeviceTokenError>(&body)
            .map(|err| err.error)
            .unwrap_or_default();
        match code.as_str() {
            "authorization_pending" => Ok(DevicePoll::Pending),
            "slow_down" => Ok(DevicePoll::SlowDown),
            "expired_token" => Err(device_code_expired()),
            "access_denied" => Err(CoreError::OAuth(
                "the device authorization was denied".to_owned(),
            )),
            _ => Err(CoreError::OAuth(format!(
                "token endpoint returned HTTP {}: {body}",
                status.as_u16()
            ))),
        }
    }

    async fn post_token_form(&self, form: &[(&str, &str)]) -> Result<StoredToken, CoreError> {
        let target = parse_endpoint_url(&self.config.token_url)?;
        let resp = self.http.post(target).form(form).send().await?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(CoreError::OAuth(format!(
                "token endpoint returned HTTP {}: {body}",
                status.as_u16()
            )));
        }

        let parsed: TokenEndpointResponse = resp.json().await?;
        Ok(stored_token_from_response(parsed))
    }
}

fn stored_token_from_response(parsed: TokenEndpointResponse) -> StoredToken {
    let expires_at = parsed
        .expires_in
        .map(|secs| Utc::now() + chrono::Duration::seconds(secs));
    StoredToken {
        access_token: parsed.access_token,
        refresh_token: parsed.refresh_token,
        expires_at,
        token_type: parsed.token_type.unwrap_or_else(default_token_type),
        scope: parsed.scope,
        account_label: None,
        model: None,
    }
}

/// Interval used when the device authorization response omits one (RFC 8628 section 3.2).
const DEVICE_POLL_DEFAULT_INTERVAL: Duration = Duration::from_secs(5);

/// Added to the polling interval after each `slow_down` answer (RFC 8628 section 3.5).
const DEVICE_POLL_SLOW_DOWN_STEP: Duration = Duration::from_secs(5);

#[derive(Debug, Deserialize)]
struct DeviceTokenError {
    error: String,
}

#[derive(Debug)]
enum DevicePoll {
    Authorized(StoredToken),
    Pending,
    SlowDown,
}

fn device_poll_interval(server: Option<u64>) -> Duration {
    server.map_or(DEVICE_POLL_DEFAULT_INTERVAL, |secs| {
        Duration::from_secs(secs.max(1))
    })
}

fn device_code_expired() -> CoreError {
    CoreError::Timeout("the device code expired before it was approved".to_owned())
}

/// Upper bound on how long a single loopback connection may take to send its
/// request line.
const LOOPBACK_READ_TIMEOUT: Duration = Duration::from_secs(10);

/// Connections handled at once; stray idle connections (e.g. browser
/// preconnects) are served concurrently so they cannot stall the callback.
const LOOPBACK_MAX_PENDING: usize = 16;

const LOOPBACK_MAX_REQUEST_LINE: u64 = 8 * 1024;

/// Handles one loopback connection. Returns `Ok(Some(code))` for a valid
/// callback, `Ok(None)` for unrelated or malformed requests (the listener
/// keeps waiting), and `Err` when the provider reported a failure.
async fn handle_loopback_connection(
    stream: &mut tokio::net::TcpStream,
    port: u16,
    expected_state: &str,
) -> Result<Option<String>, CoreError> {
    let mut reader = BufReader::new((&mut *stream).take(LOOPBACK_MAX_REQUEST_LINE));
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).await.is_err() || !request_line.ends_with('\n') {
        return Ok(None);
    }

    let Some(target) = request_line.split_whitespace().nth(1) else {
        return Ok(None);
    };
    let Ok(parsed) = Url::parse(&format!("http://127.0.0.1:{port}{target}")) else {
        return Ok(None);
    };
    if parsed.path() != "/callback" {
        let _ = write_http_response(
            stream,
            "404 Not Found",
            "<html><body>Invalid callback path.</body></html>",
        )
        .await;
        return Ok(None);
    }

    let mut code = None;
    let mut state = None;
    let mut error = None;
    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "code" => code = Some(v.into_owned()),
            "state" => state = Some(v.into_owned()),
            "error" => error = Some(v.into_owned()),
            _ => {}
        }
    }

    if state.as_deref() != Some(expected_state) {
        let _ = write_http_response(
            stream,
            "400 Bad Request",
            "<html><body>State mismatch.</body></html>",
        )
        .await;
        return Ok(None);
    }

    if let Some(err_code) = error {
        let _ = write_http_response(
            stream,
            "400 Bad Request",
            "<html><body>Authentication failed. You may close this window.</body></html>",
        )
        .await;
        return Err(CoreError::OAuth(format!("provider error: {err_code}")));
    }

    let auth_code =
        code.ok_or_else(|| CoreError::OAuth("missing `code` parameter in callback".to_owned()))?;

    write_http_response(
        stream,
        "200 OK",
        "<html><body>DarkHorse authentication complete. You may close this window.</body></html>",
    )
    .await?;

    Ok(Some(auth_code))
}

async fn write_http_response(
    stream: &mut tokio::net::TcpStream,
    status: &str,
    body: &str,
) -> Result<(), CoreError> {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).await?;
    stream.flush().await?;
    Ok(())
}

fn parse_endpoint_url(raw: &str) -> Result<Url, CoreError> {
    let parsed = Url::parse(raw.trim())
        .map_err(|err| CoreError::OAuth(format!("invalid endpoint URL `{raw}`: {err}")))?;
    match parsed.scheme() {
        "https" => Ok(parsed),
        "http" if is_loopback_host(parsed.host_str()) => Ok(parsed),
        scheme => Err(CoreError::OAuth(format!(
            "refusing insecure `{scheme}` endpoint `{raw}`; HTTPS is required"
        ))),
    }
}

fn is_loopback_host(host: Option<&str>) -> bool {
    matches!(host, Some("127.0.0.1" | "localhost" | "::1" | "[::1]"))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{device_poll_interval, parse_endpoint_url};

    #[test]
    fn device_poll_interval_defaults_and_never_drops_below_one_second() {
        assert_eq!(device_poll_interval(None), Duration::from_secs(5));
        assert_eq!(device_poll_interval(Some(0)), Duration::from_secs(1));
        assert_eq!(device_poll_interval(Some(10)), Duration::from_secs(10));
    }

    #[test]
    fn oauth_endpoint_requires_https_for_remote_hosts() {
        assert!(parse_endpoint_url("https://auth.example.com/oauth/token").is_ok());
        assert!(parse_endpoint_url("http://127.0.0.1:8080/token").is_ok());
        assert!(parse_endpoint_url("http://localhost:8080/token").is_ok());
        assert!(parse_endpoint_url("http://auth.example.com/oauth/token").is_err());
        assert!(parse_endpoint_url("ftp://auth.example.com/oauth/token").is_err());
    }
}
