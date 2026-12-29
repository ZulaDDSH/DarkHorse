use std::collections::BTreeMap;
use std::io::Write;
use std::time::Duration;

use agent_core::{AuthOverrides, AuthResolver, OAuthConfig, OAuthFlow, StoredToken};
use anyhow::Result;

use crate::cli::{AuthCommands, AuthLoginArgs, AuthModeArg};
use crate::config::{CliPaths, parse_provider_kind};

pub async fn execute_auth<W: Write>(
    cmd: &AuthCommands,
    paths: &CliPaths,
    out: &mut W,
) -> Result<()> {
    match cmd {
        AuthCommands::Login(args) => execute_auth_login(args, paths, out).await,
        AuthCommands::Status => execute_auth_status(paths, out),
        AuthCommands::Logout { provider } => {
            let store = paths.credential_store();
            let kind = parse_provider_kind(provider);
            let removed = store.remove(&kind)?;
            if removed {
                writeln!(out, "Removed stored credentials for `{provider}`.")?;
            } else {
                writeln!(out, "No stored credentials found for `{provider}`.")?;
            }
            Ok(())
        }
    }
}

#[allow(clippy::too_many_lines)]
async fn execute_auth_login<W: Write>(
    args: &AuthLoginArgs,
    paths: &CliPaths,
    out: &mut W,
) -> Result<()> {
    let store = paths.credential_store();
    let kind = parse_provider_kind(&args.provider);

    match args.mode {
        AuthModeArg::ApiKey => {
            let api_key = args
                .api_key
                .as_deref()
                .filter(|k| !k.trim().is_empty())
                .ok_or_else(|| anyhow::anyhow!("--api-key is required for --mode api-key"))?;
            let token = StoredToken {
                access_token: api_key.to_owned(),
                refresh_token: None,
                expires_at: None,
                token_type: "ApiKey".to_owned(),
                scope: None,
                account_label: args
                    .account_label
                    .clone()
                    .or_else(|| Some("api-key".to_owned())),
                model: None,
            };
            store.set(&kind, token)?;
            writeln!(out, "Stored API key credential for `{}`.", args.provider)?;
        }
        AuthModeArg::Cli => {
            let binary = args
                .cli_binary
                .as_deref()
                .filter(|b| !b.trim().is_empty())
                .ok_or_else(|| anyhow::anyhow!("--cli-binary is required for --mode cli"))?;
            let token = StoredToken {
                access_token: binary.to_owned(),
                refresh_token: None,
                expires_at: None,
                token_type: "Cli".to_owned(),
                scope: None,
                account_label: args
                    .account_label
                    .clone()
                    .or_else(|| Some(binary.to_owned())),
                model: None,
            };
            store.set(&kind, token)?;
            writeln!(
                out,
                "Registered CLI connector `{binary}` for `{}`.",
                args.provider
            )?;
        }
        AuthModeArg::OAuth => {
            let client_id = args
                .client_id
                .clone()
                .ok_or_else(|| anyhow::anyhow!("--client-id is required for OAuth login"))?;
            let token_url = args
                .token_url
                .clone()
                .ok_or_else(|| anyhow::anyhow!("--token-url is required for OAuth login"))?;

            if args.device_code {
                let cfg = OAuthConfig {
                    client_id,
                    // The device flow never opens the authorize URL, so it is optional here.
                    auth_url: args.auth_url.clone().unwrap_or_default(),
                    token_url,
                    device_auth_url: args.device_auth_url.clone(),
                    redirect_uri: "http://127.0.0.1/callback".to_owned(),
                    scopes: args.scopes.clone(),
                    extra_params: BTreeMap::new(),
                };
                let flow = OAuthFlow::new(cfg);
                let device = flow.request_device_code().await?;
                writeln!(
                    out,
                    "Open {} and enter code: {}",
                    device.verification_uri, device.user_code
                )?;
                writeln!(
                    out,
                    "Waiting for approval; the code expires in {} seconds.",
                    device.expires_in
                )?;
                out.flush()?;
                let mut token = flow.poll_device_token(&device).await?;
                token.account_label.clone_from(&args.account_label);
                store.set_oauth_login(&kind, token, flow.config())?;
                writeln!(out, "OAuth device login complete for `{}`.", args.provider)?;
            } else {
                let auth_url = args
                    .auth_url
                    .clone()
                    .ok_or_else(|| anyhow::anyhow!("--auth-url is required for OAuth login"))?;
                let pkce = OAuthFlow::generate_pkce();
                let state = OAuthFlow::generate_state();
                let (port, callback_handle) =
                    OAuthFlow::listen_loopback_callback(state.clone(), Duration::from_secs(180))
                        .await?;
                let redirect_uri = format!("http://127.0.0.1:{port}/callback");
                let cfg = OAuthConfig {
                    client_id,
                    auth_url,
                    token_url,
                    device_auth_url: args.device_auth_url.clone(),
                    redirect_uri,
                    scopes: args.scopes.clone(),
                    extra_params: BTreeMap::new(),
                };
                let flow = OAuthFlow::new(cfg);
                let url = flow.build_authorize_url(&state, &pkce)?;
                writeln!(out, "Open this URL to sign in:\n  {url}")?;
                out.flush()?;

                let code = callback_handle.await??;
                let mut token = flow.exchange_code(&code, &pkce.verifier).await?;
                token.account_label.clone_from(&args.account_label);
                store.set_oauth_login(&kind, token, flow.config())?;
                writeln!(out, "OAuth login complete for `{}`.", args.provider)?;
            }
        }
    }

    Ok(())
}

fn execute_auth_status<W: Write>(paths: &CliPaths, out: &mut W) -> Result<()> {
    let store = paths.credential_store();
    let resolver = AuthResolver::new(store.clone(), AuthOverrides::default());
    let statuses = resolver.connector_statuses();

    writeln!(
        out,
        "{:<20} {:<10} {:<14} DETAILS",
        "PROVIDER", "MODE", "AUTHENTICATED"
    )?;
    for status in statuses {
        let detail = status
            .account_label
            .or(status.error)
            .unwrap_or_else(|| "-".to_owned());
        writeln!(
            out,
            "{:<20} {:<10} {:<14} {}",
            format!("{:?}", status.provider),
            format!("{:?}", status.auth_mode),
            if status.connected { "yes" } else { "no" },
            detail
        )?;
    }

    let stored = store.list()?;
    for (key, token) in stored {
        if key.starts_with("custom:") {
            let expiry = token
                .expires_at
                .map_or_else(|| "no-expiry".to_owned(), |dt| dt.to_rfc3339());
            writeln!(
                out,
                "{:<20} {:<10} {:<14} {} ({})",
                key,
                token.token_type,
                if store.is_usable(&token) {
                    "yes"
                } else {
                    "expired"
                },
                token.account_label.unwrap_or_else(|| "-".to_owned()),
                expiry
            )?;
        }
    }

    Ok(())
}
