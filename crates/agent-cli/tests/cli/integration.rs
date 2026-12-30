#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use agent_cli::commands::{execute_auth, execute_mcp, execute_run, execute_swarm, execute_threads};
use agent_cli::{
    AuthCommands, AuthModeArg, Cli, CliPaths, Commands, McpCommands, ProviderArg, SwarmCommands,
    ThreadsCommands,
};
use clap::Parser;
use tempfile::TempDir;

#[test]
#[allow(clippy::too_many_lines)]
fn clap_parses_all_subcommands_including_oauth_and_cli_connector_flags() {
    let cli = Cli::try_parse_from([
        "darkhorse",
        "run",
        "fix tests",
        "--workspace",
        "/tmp/ws",
        "--provider",
        "mock",
        "--model",
        "mock-v1",
        "--auth-mode",
        "oauth",
        "--allow-network",
        "--auto-approve",
    ])
    .unwrap();
    match cli.command.unwrap() {
        Commands::Run(args) => {
            assert_eq!(args.prompt, "fix tests");
            assert_eq!(args.common.provider, Some(ProviderArg::Mock));
            assert_eq!(args.common.auth_mode, Some(AuthModeArg::OAuth));
            assert!(args.common.allow_network);
            assert!(args.auto_approve);
        }
        other => panic!("unexpected command: {other:?}"),
    }

    let chat = Cli::try_parse_from([
        "darkhorse",
        "chat",
        "--provider",
        "openai",
        "--auth-mode",
        "cli",
    ])
    .unwrap();
    assert!(matches!(chat.command, Some(Commands::Chat(_))));

    let serve_stdio = Cli::try_parse_from(["darkhorse", "serve", "--stdio"]).unwrap();
    match serve_stdio.command.unwrap() {
        Commands::Serve(args) => assert!(args.stdio),
        other => panic!("unexpected command: {other:?}"),
    }

    let serve_ws = Cli::try_parse_from(["darkhorse", "serve", "--ws", "127.0.0.1:9000"]).unwrap();
    match serve_ws.command.unwrap() {
        Commands::Serve(args) => {
            assert!(!args.stdio);
            assert_eq!(args.ws, "127.0.0.1:9000");
        }
        other => panic!("unexpected command: {other:?}"),
    }

    let auth_oauth = Cli::try_parse_from([
        "darkhorse",
        "auth",
        "login",
        "anthropic",
        "--mode",
        "oauth",
        "--client-id",
        "cid-1",
        "--auth-url",
        "https://auth.example/authorize",
        "--token-url",
        "https://auth.example/token",
        "--scopes",
        "read,write",
        "--device-code",
    ])
    .unwrap();
    match auth_oauth.command.unwrap() {
        Commands::Auth {
            command: AuthCommands::Login(args),
        } => {
            assert_eq!(args.provider, "anthropic");
            assert_eq!(args.mode, AuthModeArg::OAuth);
            assert_eq!(args.client_id.as_deref(), Some("cid-1"));
            assert_eq!(args.scopes, vec!["read", "write"]);
            assert!(args.device_code);
        }
        other => panic!("unexpected command: {other:?}"),
    }

    let auth_cli = Cli::try_parse_from([
        "darkhorse",
        "auth",
        "login",
        "openai",
        "--mode",
        "cli",
        "--cli-binary",
        "codex",
    ])
    .unwrap();
    match auth_cli.command.unwrap() {
        Commands::Auth {
            command: AuthCommands::Login(args),
        } => {
            assert_eq!(args.mode, AuthModeArg::Cli);
            assert_eq!(args.cli_binary.as_deref(), Some("codex"));
        }
        other => panic!("unexpected command: {other:?}"),
    }

    let mcp_http = Cli::try_parse_from([
        "darkhorse",
        "mcp",
        "add",
        "github",
        "--http",
        "https://mcp.example/v1",
        "--oauth-provider",
        "mcp:github",
        "--header",
        "X-Env=prod",
    ])
    .unwrap();
    match mcp_http.command.unwrap() {
        Commands::Mcp {
            command: McpCommands::Add(args),
        } => {
            assert_eq!(args.name, "github");
            assert_eq!(args.http.as_deref(), Some("https://mcp.example/v1"));
            assert_eq!(args.oauth_provider.as_deref(), Some("mcp:github"));
            assert_eq!(args.headers, vec!["X-Env=prod"]);
        }
        other => panic!("unexpected command: {other:?}"),
    }

    let swarm = Cli::try_parse_from([
        "darkhorse",
        "swarm",
        "run",
        "audit workspace",
        "--max-concurrency",
        "2",
        "--max-steps",
        "4",
        "--max-tokens",
        "50000",
        "--timeout-ms",
        "30000",
        "--provider",
        "mock",
    ])
    .unwrap();
    match swarm.command.unwrap() {
        Commands::Swarm {
            command: SwarmCommands::Run(args),
        } => {
            assert_eq!(args.goal, "audit workspace");
            assert_eq!(args.max_concurrency, 2);
            assert_eq!(args.max_steps, 4);
            assert_eq!(args.max_tokens, 50_000);
            assert_eq!(args.timeout_ms, 30_000);
        }
        other => panic!("unexpected command: {other:?}"),
    }
}

#[tokio::test]
async fn end_to_end_run_mock_and_threads_list() {
    let tmp = TempDir::new().unwrap();
    let cfg_dir = tmp.path().join("cfg");
    let ws_dir = tmp.path().join("ws");
    std::fs::create_dir_all(&ws_dir).unwrap();

    let paths = CliPaths::resolve(Some(cfg_dir)).unwrap();
    let cli = Cli::try_parse_from([
        "darkhorse",
        "run",
        "summarize repo",
        "--workspace",
        ws_dir.to_str().unwrap(),
        "--provider",
        "mock",
        "--auto-approve",
    ])
    .unwrap();

    let Some(Commands::Run(run_args)) = cli.command else {
        panic!("expected Run command");
    };

    let mut out = Vec::new();
    let reply = execute_run(&run_args, &paths, None, &mut out)
        .await
        .unwrap();
    assert!(reply.contains("mock response #1"));
    assert!(String::from_utf8(out).unwrap().contains("mock response #1"));

    let mut threads_out = Vec::new();
    execute_threads(
        &ThreadsCommands::List {
            workspace: ws_dir,
            limit: Some(10),
        },
        &paths,
        &mut threads_out,
    )
    .unwrap();
    let threads_text = String::from_utf8(threads_out).unwrap();
    assert!(threads_text.contains("THREAD_ID"));
    assert!(threads_text.contains("summarize repo"));
}

#[tokio::test]
async fn end_to_end_auth_login_status_and_logout() {
    let tmp = TempDir::new().unwrap();
    let paths = CliPaths::resolve(Some(tmp.path().join("cfg"))).unwrap();

    let cli_login = Cli::try_parse_from([
        "darkhorse",
        "auth",
        "login",
        "openai",
        "--mode",
        "cli",
        "--cli-binary",
        "codex-cli",
        "--account-label",
        "work-codex",
    ])
    .unwrap();
    let Some(Commands::Auth { command }) = cli_login.command else {
        panic!("expected Auth command");
    };
    let mut out = Vec::new();
    execute_auth(&command, &paths, &mut out).await.unwrap();
    assert!(
        String::from_utf8(out)
            .unwrap()
            .contains("Registered CLI connector `codex-cli`")
    );

    let mut status_out = Vec::new();
    execute_auth(&AuthCommands::Status, &paths, &mut status_out)
        .await
        .unwrap();
    let status_text = String::from_utf8(status_out).unwrap();
    assert!(status_text.contains("PROVIDER"));
    assert!(status_text.contains("work-codex"));

    let mut logout_out = Vec::new();
    execute_auth(
        &AuthCommands::Logout {
            provider: "openai".to_owned(),
        },
        &paths,
        &mut logout_out,
    )
    .await
    .unwrap();
    assert!(
        String::from_utf8(logout_out)
            .unwrap()
            .contains("Removed stored credentials")
    );
}

#[tokio::test]
async fn end_to_end_mcp_add_list_toggle_and_remove() {
    let tmp = TempDir::new().unwrap();
    let paths = CliPaths::resolve(Some(tmp.path().join("cfg"))).unwrap();

    let add_http = Cli::try_parse_from([
        "darkhorse",
        "mcp",
        "add",
        "linear",
        "--http",
        "https://mcp.linear.app/mcp",
        "--oauth-provider",
        "mcp:linear",
        "--header",
        "X-Team=core",
    ])
    .unwrap();
    let Some(Commands::Mcp { command }) = add_http.command else {
        panic!("expected Mcp command");
    };
    let mut out = Vec::new();
    execute_mcp(&command, &paths, &mut out).await.unwrap();
    assert!(
        String::from_utf8(out)
            .unwrap()
            .contains("Saved MCP server `linear`")
    );

    let mut list_out = Vec::new();
    execute_mcp(&McpCommands::List, &paths, &mut list_out)
        .await
        .unwrap();
    let list_text = String::from_utf8(list_out).unwrap();
    assert!(list_text.contains("linear"));
    assert!(list_text.contains("yes"));
    assert!(list_text.contains("http:https://mcp.linear.app/mcp"));

    let mut toggle_out = Vec::new();
    execute_mcp(
        &McpCommands::Toggle {
            name: "linear".to_owned(),
            enabled: false,
        },
        &paths,
        &mut toggle_out,
    )
    .await
    .unwrap();
    assert!(
        String::from_utf8(toggle_out)
            .unwrap()
            .contains("enabled=false")
    );

    let mut remove_out = Vec::new();
    execute_mcp(
        &McpCommands::Remove {
            name: "linear".to_owned(),
        },
        &paths,
        &mut remove_out,
    )
    .await
    .unwrap();
    assert!(
        String::from_utf8(remove_out)
            .unwrap()
            .contains("Removed MCP server `linear`")
    );

    let mut empty_out = Vec::new();
    execute_mcp(&McpCommands::List, &paths, &mut empty_out)
        .await
        .unwrap();
    assert!(
        String::from_utf8(empty_out)
            .unwrap()
            .contains("No MCP servers configured")
    );
}

#[tokio::test]
async fn end_to_end_swarm_run_mock() {
    let tmp = TempDir::new().unwrap();
    let cfg_dir = tmp.path().join("cfg");
    let ws_dir = tmp.path().join("ws");
    std::fs::create_dir_all(&ws_dir).unwrap();
    let paths = CliPaths::resolve(Some(cfg_dir)).unwrap();

    let cli = Cli::try_parse_from([
        "darkhorse",
        "swarm",
        "run",
        "refactor parser",
        "--workspace",
        ws_dir.to_str().unwrap(),
        "--provider",
        "mock",
        "--max-concurrency",
        "2",
        "--max-steps",
        "4",
        "--max-tokens",
        "50000",
        "--timeout-ms",
        "30000",
        "--auto-approve",
    ])
    .unwrap();

    let Some(Commands::Swarm { command }) = cli.command else {
        panic!("expected Swarm command");
    };

    let mut out = Vec::new();
    execute_swarm(&command, &paths, &mut out).await.unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("[swarm:explorer]"));
    assert!(text.contains("[swarm:implementer]"));
    assert!(text.contains("[swarm:verifier]"));
    assert!(text.contains("Swarm Report — objective: refactor parser"));
    assert!(text.contains("succeeded=true"));
}

#[tokio::test]
async fn failed_swarm_run_still_prints_its_progress() {
    let tmp = TempDir::new().unwrap();
    let ws_dir = tmp.path().join("ws");
    std::fs::create_dir_all(&ws_dir).unwrap();
    let paths = CliPaths::resolve(Some(tmp.path().join("cfg"))).unwrap();

    let cli = Cli::try_parse_from([
        "darkhorse",
        "swarm",
        "run",
        "refactor parser",
        "--workspace",
        ws_dir.to_str().unwrap(),
        "--provider",
        "mock",
        "--max-total-steps",
        "2",
        "--auto-approve",
    ])
    .unwrap();
    let Some(Commands::Swarm { command }) = cli.command else {
        panic!("expected Swarm command");
    };

    let mut out = Vec::new();
    let err = execute_swarm(&command, &paths, &mut out).await.unwrap_err();
    let text = String::from_utf8(out).unwrap();
    assert!(err.to_string().contains("total_steps"), "{err}");
    assert!(text.contains("[swarm:implementer] completed"), "{text}");
    assert!(!text.contains("Swarm Report"));
}

#[test]
fn mcp_toggle_parses_an_explicit_enabled_value() {
    for (raw, expected) in [("true", true), ("false", false)] {
        let cli = Cli::try_parse_from(["darkhorse", "mcp", "toggle", "linear", "--enabled", raw])
            .unwrap();
        let Some(Commands::Mcp { command }) = cli.command else {
            panic!("expected Mcp command");
        };
        assert!(
            matches!(command, McpCommands::Toggle { enabled, .. } if enabled == expected),
            "--enabled {raw}"
        );
    }
}
