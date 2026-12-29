use agent_core::auth::StoredToken;

/// The `Authorization` value for a stored MCP credential, or `None` when nothing may be sent.
pub(crate) fn authorization_value(token: &StoredToken) -> Option<String> {
    let access = token.access_token.trim();
    if token.token_type.trim().eq_ignore_ascii_case("cli") || is_cli_placeholder(access) {
        return None;
    }
    Some(format!("Bearer {access}"))
}

// A CLI login stores the binary name in place of a secret; never send it.
fn is_cli_placeholder(access: &str) -> bool {
    access.is_empty()
        || access.eq_ignore_ascii_case("cli")
        || access.eq_ignore_ascii_case("cli-authenticated")
        || access.starts_with("cli:")
}

#[cfg(test)]
mod tests {
    use agent_core::auth::StoredToken;

    use super::authorization_value;

    fn token(token_type: &str, access_token: &str) -> StoredToken {
        StoredToken {
            access_token: access_token.to_owned(),
            refresh_token: None,
            expires_at: None,
            token_type: token_type.to_owned(),
            scope: None,
            account_label: None,
            model: None,
        }
    }

    #[test]
    fn api_key_tokens_are_sent_as_bearer() {
        assert_eq!(
            authorization_value(&token("ApiKey", "key-123")),
            Some("Bearer key-123".to_owned())
        );
    }

    #[test]
    fn bearer_tokens_are_normalised_and_trimmed() {
        assert_eq!(
            authorization_value(&token("bearer", "  tok-9 ")),
            Some("Bearer tok-9".to_owned())
        );
    }

    #[test]
    fn cli_connector_tokens_are_never_sent() {
        assert_eq!(authorization_value(&token("Cli", "claude")), None);
        assert_eq!(authorization_value(&token(" cli ", "gh")), None);
    }

    #[test]
    fn cli_placeholders_are_never_sent_even_with_another_type() {
        assert_eq!(authorization_value(&token("Bearer", "cli")), None);
        assert_eq!(
            authorization_value(&token("Bearer", "CLI-authenticated")),
            None
        );
        assert_eq!(authorization_value(&token("ApiKey", "cli:gh")), None);
        assert_eq!(authorization_value(&token("ApiKey", "   ")), None);
    }
}
