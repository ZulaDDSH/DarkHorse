use std::collections::BTreeMap;
use std::time::Duration;

use agent_core::{
    AuthOverrides, AuthResolver, CredentialStore, OAuthConfig, OAuthFlow, StoredToken,
};
use agent_protocol::{AuthMode, ProviderKind};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{Duration as ChronoDuration, Utc};
use serde_json::json;
use sha2::{Digest, Sha256};
use tempfile::tempdir;

use crate::common::{TestResult, dummy_val, spawn_one_shot_http_server};

#[tokio::test]
async fn oauth_pkce_loopback_and_token_exchange() -> TestResult {
    let pkce = OAuthFlow::generate_pkce();
    assert_eq!(pkce.method, "S256");
    let expected_challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(pkce.verifier.as_bytes()));
    assert_eq!(pkce.challenge, expected_challenge);

    let state = OAuthFlow::generate_state();
    let (cb_port, cb_handle) =
        OAuthFlow::listen_loopback_callback(state.clone(), Duration::from_secs(5)).await?;

    let expected_access = dummy_val("access");
    let expected_refresh = dummy_val("refresh");
    let token_body = json!({
        "access_token": expected_access,
        "refresh_token": expected_refresh,
        "expires_in": 3600,
        "token_type": "Bearer",
        "scope": "read write"
    })
    .to_string();
    let (token_port, token_server) =
        spawn_one_shot_http_server(token_body, "application/json").await?;

    let config = OAuthConfig {
        client_id: "darkhorse-cli".to_owned(),
        auth_url: "https://auth.example.com/authorize".to_owned(),
        token_url: format!("http://127.0.0.1:{token_port}/token"),
        device_auth_url: None,
        redirect_uri: format!("http://127.0.0.1:{cb_port}/callback"),
        scopes: vec!["openid".to_owned(), "offline_access".to_owned()],
        extra_params: BTreeMap::new(),
    };
    let flow = OAuthFlow::new(config);
    let auth_url = flow.build_authorize_url(&state, &pkce)?;
    let query: BTreeMap<String, String> = auth_url.query_pairs().into_owned().collect();
    assert_eq!(
        query.get("code_challenge_method").map(String::as_str),
        Some("S256")
    );
    assert_eq!(
        query.get("code_challenge").map(String::as_str),
        Some(pkce.challenge.as_str())
    );
    assert_eq!(query.get("state").map(String::as_str), Some(state.as_str()));

    let callback_url =
        format!("http://127.0.0.1:{cb_port}/callback?code=auth_code_999&state={state}");
    let resp = reqwest::get(&callback_url).await?;
    assert!(resp.status().is_success());

    let received_code = cb_handle.await??;
    assert_eq!(received_code, "auth_code_999");

    let exchanged = flow.exchange_code(&received_code, &pkce.verifier).await?;
    assert_eq!(exchanged.access_token, expected_access);
    assert_eq!(
        exchanged.refresh_token.as_deref(),
        Some(expected_refresh.as_str())
    );
    assert!(!exchanged.is_expired());

    let captured_req = token_server.await?;
    assert!(captured_req.contains("grant_type=authorization_code"));
    assert!(captured_req.contains("code=auth_code_999"));

    Ok(())
}

#[tokio::test]
async fn credential_store_and_auth_precedence() -> TestResult {
    let dir = tempdir()?;
    let store = CredentialStore::new(dir.path().join("creds.json"));

    let empty_resolver = AuthResolver::new(store.clone(), AuthOverrides::default())
        .with_env_override(BTreeMap::new());
    let unauth = empty_resolver.resolve(&ProviderKind::Anthropic).await;
    assert!(matches!(
        unauth,
        Err(agent_core::CoreError::Unauthenticated { .. })
    ));

    let mut env = BTreeMap::new();
    env.insert("DARKHORSE_CLI_BINARY".to_owned(), "claude".to_owned());
    let cli_resolver =
        AuthResolver::new(store.clone(), AuthOverrides::default()).with_env_override(env.clone());
    let cli_cred = cli_resolver.resolve(&ProviderKind::Anthropic).await?;
    assert_eq!(cli_cred.auth_mode, AuthMode::Cli);
    assert_eq!(cli_cred.secret, "claude");

    let env_val = dummy_val("env-credential");
    env.insert("ANTHROPIC_API_KEY".to_owned(), env_val.clone());
    let env_resolver =
        AuthResolver::new(store.clone(), AuthOverrides::default()).with_env_override(env.clone());
    let env_cred = env_resolver.resolve(&ProviderKind::Anthropic).await?;
    assert_eq!(env_cred.auth_mode, AuthMode::ApiKey);
    assert_eq!(env_cred.secret, env_val);

    let stored_val = dummy_val("stored-oauth");
    let stored_refresh = dummy_val("stored-refresh");
    store.set(
        &ProviderKind::Anthropic,
        StoredToken {
            access_token: stored_val.clone(),
            refresh_token: Some(stored_refresh),
            expires_at: Some(Utc::now() + ChronoDuration::hours(1)),
            token_type: "Bearer".to_owned(),
            scope: None,
            account_label: Some("personal".to_owned()),
            model: Some("claude-sonnet-4-6".to_owned()),
        },
    )?;
    let oauth_cred = env_resolver.resolve(&ProviderKind::Anthropic).await?;
    assert_eq!(oauth_cred.auth_mode, AuthMode::OAuth);
    assert_eq!(oauth_cred.secret, stored_val);

    let override_val = dummy_val("cli-override");
    let override_resolver = AuthResolver::new(
        store.clone(),
        AuthOverrides {
            api_key: Some(override_val.clone()),
            ..AuthOverrides::default()
        },
    )
    .with_env_override(env.clone());
    let override_cred = override_resolver.resolve(&ProviderKind::Anthropic).await?;
    assert_eq!(override_cred.auth_mode, AuthMode::ApiKey);
    assert_eq!(override_cred.secret, override_val);

    let statuses = env_resolver.connector_statuses();
    assert_eq!(statuses.len(), 3);
    assert!(
        statuses
            .iter()
            .any(|s| s.provider == ProviderKind::Anthropic && s.connected)
    );

    let refreshed_val = dummy_val("refreshed-oauth");
    let refresh_body = json!({
        "access_token": refreshed_val,
        "expires_in": 3600
    })
    .to_string();
    let (refresh_port, _refresh_srv) =
        spawn_one_shot_http_server(refresh_body, "application/json").await?;
    store.set(
        &ProviderKind::OpenAi,
        StoredToken {
            access_token: dummy_val("expired"),
            refresh_token: Some(dummy_val("refresh-me")),
            expires_at: Some(Utc::now() - ChronoDuration::minutes(5)),
            token_type: "Bearer".to_owned(),
            scope: None,
            account_label: Some("work".to_owned()),
            model: None,
        },
    )?;
    let refresh_resolver = AuthResolver::new(store.clone(), AuthOverrides::default())
        .with_env_override(BTreeMap::new())
        .with_oauth_config(
            &ProviderKind::OpenAi,
            OAuthConfig {
                client_id: "dh".to_owned(),
                auth_url: "https://example.com/auth".to_owned(),
                token_url: format!("http://127.0.0.1:{refresh_port}/token"),
                device_auth_url: None,
                redirect_uri: "http://127.0.0.1/callback".to_owned(),
                scopes: Vec::new(),
                extra_params: BTreeMap::new(),
            },
        );
    let refreshed_cred = refresh_resolver.resolve(&ProviderKind::OpenAi).await?;
    assert_eq!(refreshed_cred.auth_mode, AuthMode::OAuth);
    assert_eq!(refreshed_cred.secret, refreshed_val);
    assert!(store.remove(&ProviderKind::OpenAi)?);

    Ok(())
}
