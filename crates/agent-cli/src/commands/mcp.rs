use std::collections::BTreeMap;
use std::io::Write;

use agent_protocol::{McpServerConfig, McpTransport};
use agent_tools::McpManager;
use anyhow::{Context, Result, bail};

use crate::cli::{McpAddArgs, McpCommands};
use crate::config::CliPaths;

pub async fn execute_mcp<W: Write>(cmd: &McpCommands, paths: &CliPaths, out: &mut W) -> Result<()> {
    match cmd {
        McpCommands::List => {
            let servers = paths.load_mcp_servers()?;
            if servers.is_empty() {
                writeln!(out, "No MCP servers configured.")?;
                return Ok(());
            }
            writeln!(out, "{:<20} {:<10} TRANSPORT", "NAME", "ENABLED")?;
            for srv in servers {
                let transport = match srv.transport {
                    McpTransport::Stdio { command, .. } => format!("stdio:{command}"),
                    McpTransport::StreamableHttp { url, .. } => format!("http:{url}"),
                    _ => "unknown".to_owned(),
                };
                writeln!(
                    out,
                    "{:<20} {:<10} {}",
                    srv.name,
                    if srv.enabled { "yes" } else { "no" },
                    transport
                )?;
            }
            Ok(())
        }
        McpCommands::Add(args) => execute_mcp_add(args, paths, out),
        McpCommands::Remove { name } => {
            let mut servers = paths.load_mcp_servers()?;
            let before = servers.len();
            servers.retain(|s| s.name != *name);
            if servers.len() == before {
                bail!("MCP server `{name}` not found");
            }
            paths.save_mcp_servers(&servers)?;
            writeln!(out, "Removed MCP server `{name}`.")?;
            Ok(())
        }
        McpCommands::Toggle { name, enabled } => {
            let mut servers = paths.load_mcp_servers()?;
            let srv = servers
                .iter_mut()
                .find(|s| s.name == *name)
                .ok_or_else(|| anyhow::anyhow!("MCP server `{name}` not found"))?;
            srv.enabled = *enabled;
            paths.save_mcp_servers(&servers)?;
            writeln!(out, "Set MCP server `{name}` enabled={enabled}.")?;
            Ok(())
        }
        McpCommands::Test { name } => {
            let servers = paths.load_mcp_servers()?;
            let mut manager = McpManager::new().with_credential_store(paths.credential_store());
            for srv in servers {
                manager.add_server(srv);
            }
            let client = manager.client_for(name)?;
            let _ = client.initialize().await?;
            let tools = client.list_tools().await?;
            writeln!(out, "MCP server `{name}` OK — {} tool(s):", tools.len())?;
            for tool in tools {
                writeln!(out, "  - {}: {}", tool.name, tool.description)?;
            }
            Ok(())
        }
    }
}

fn execute_mcp_add<W: Write>(args: &McpAddArgs, paths: &CliPaths, out: &mut W) -> Result<()> {
    let transport = if let Some(ref cmd) = args.stdio {
        McpTransport::Stdio {
            command: cmd.clone(),
            args: args.args.clone(),
            env: BTreeMap::new(),
        }
    } else if let Some(ref url) = args.http {
        let mut headers = parse_headers(&args.headers)?;
        if let Some(ref oauth_provider) = args.oauth_provider {
            headers.insert(
                "X-DarkHorse-OAuth-Provider".to_owned(),
                oauth_provider.clone(),
            );
        }
        McpTransport::StreamableHttp {
            url: url.clone(),
            headers,
        }
    } else {
        bail!("either --stdio <cmd> or --http <url> must be provided");
    };

    let config = McpServerConfig {
        name: args.name.clone(),
        enabled: !args.disabled,
        transport,
    };

    let mut servers = paths.load_mcp_servers()?;
    servers.retain(|s| s.name != config.name);
    servers.push(config);
    paths.save_mcp_servers(&servers)?;
    writeln!(out, "Saved MCP server `{}`.", args.name)?;
    Ok(())
}

fn parse_headers(raw_headers: &[String]) -> Result<BTreeMap<String, String>> {
    let mut map = BTreeMap::new();
    for item in raw_headers {
        let pair = item
            .split_once('=')
            .or_else(|| item.split_once(':'))
            .with_context(|| {
                format!("invalid header `{item}`; expected KEY=VALUE or KEY: VALUE")
            })?;
        let key = pair.0.trim();
        let val = pair.1.trim();
        if key.is_empty() {
            bail!("header name cannot be empty in `{item}`");
        }
        map.insert(key.to_owned(), val.to_owned());
    }
    Ok(map)
}
