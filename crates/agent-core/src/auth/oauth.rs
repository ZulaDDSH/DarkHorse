use std::collections::BTreeMap;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::Utc;
use rand::RngCore as _;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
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
            let accepted = tokio::time::timeout(timeout, listener.accept())
                .await
                .map_err(|_| CoreError::Timeout("oauth loopback callback timed out".to_owned()))?;
            let (mut stream, _) = accepted?;

            let mut reader = BufReader::new(&mut stream);
            let mut request_line = String::new();
            let bytes_read = reader.read_line(&mut request_line).await?;
            if bytes_read == 0 {
                return Err(CoreError::OAuth(
                    "empty loopback callback request".to_owned(),
                ));
            }

            let target = request_line
                .split_whitespace()
                .nth(1)
                .ok_or_else(|| CoreError::OAuth("malformed HTTP request line".to_owned()))?;

            let parsed = Url::parse(&format!("http://127.0.0.1:{port}{target}"))?;
            if parsed.path() != "/callback" {
                let _ = write_http_response(
                    &mut stream,
                    "404 Not Found",
                    "<html><body>Invalid callback path.</body></html>",
                )
                .await;
                return Err(CoreError::OAuth(format!(
                    "unexpected callback path: {}",
                    parsed.path()
                )));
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

            if let Some(err_code) = error {
                let _ = write_http_response(
                    &mut stream,
                    "400 Bad Request",
                    "<html><body>Authentication failed. You may close this window.</body></html>",
                )
                .await;
                return Err(CoreError::OAuth(format!("provider error: {err_code}")));
            }

            if state.as_deref() != Some(expected_state.as_str()) {
                let _ = write_http_response(
                    &mut stream,
                    "400 Bad Request",
                    "<html><body>State mismatch.</body></html>",
                )
                .await;
                return Err(CoreError::OAuth("oauth state mismatch".to_owned()));
            }

            let auth_code = code.ok_or_else(|| {
                CoreError::OAuth("missing `code` parameter in callback".to_owned())
            })?;

            write_http_response(
                &mut stream,
                "200 OK",
                "<html><body>DarkHorse authentication complete. You may close this window.</body></html>",
            )
            .await?;

            Ok(auth_code)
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

        let endpoint_url = validate_oauth_endpoint(endpoint)?;
        let resp = self.http.post(endpoint_url).form(&form).send().await?;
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

    pub async fn exchange_device_code(&self, device_code: &str) -> Result<StoredToken, CoreError> {
        let form = [
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("client_id", self.config.client_id.as_str()),
            ("device_code", device_code),
        ];
        self.post_token_form(&form).await
    }

    async fn post_token_form(&self, form: &[(&str, &str)]) -> Result<StoredToken, CoreError> {
        let token_url = validate_oauth_endpoint(&self.config.token_url)?;
        let resp = self.http.post(token_url).form(form).send().await?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(CoreError::OAuth(format!(
                "token endpoint returned HTTP {}: {body}",
                status.as_u16()
            )));
        }

        let parsed: TokenEndpointResponse = resp.json().await?;
        let expires_at = parsed
            .expires_in
            .map(|secs| Utc::now() + chrono::Duration::seconds(secs));

        Ok(StoredToken {
            access_token: parsed.access_token,
            refresh_token: parsed.refresh_token,
            expires_at,
            token_type: parsed.token_type.unwrap_or_else(default_token_type),
            scope: parsed.scope,
            account_label: None,
            model: None,
        })
    }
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

fn validate_oauth_endpoint(raw: &str) -> Result<Url, CoreError> {
    let parsed = Url::parse(raw.trim())
        .map_err(|err| CoreError::OAuth(format!("invalid OAuth endpoint URL `{raw}`: {err}")))?;
    match parsed.scheme() {
        "https" => Ok(parsed),
        "http" if is_loopback_host(parsed.host_str()) => Ok(parsed),
        scheme => Err(CoreError::OAuth(format!(
            "refusing insecure `{scheme}` OAuth endpoint `{raw}`; HTTPS is required"
        ))),
    }
}

fn is_loopback_host(host: Option<&str>) -> bool {
    matches!(host, Some("127.0.0.1" | "localhost" | "::1" | "[::1]"))
}

#[cfg(test)]
mod tests {
    use super::validate_oauth_endpoint;

    #[test]
    fn oauth_endpoint_requires_https_for_remote_hosts() {
        assert!(validate_oauth_endpoint("https://auth.example.com/oauth/token").is_ok());
        assert!(validate_oauth_endpoint("http://127.0.0.1:8080/token").is_ok());
        assert!(validate_oauth_endpoint("http://localhost:8080/token").is_ok());
        assert!(validate_oauth_endpoint("http://auth.example.com/oauth/token").is_err());
        assert!(validate_oauth_endpoint("ftp://auth.example.com/oauth/token").is_err());
    }
}
