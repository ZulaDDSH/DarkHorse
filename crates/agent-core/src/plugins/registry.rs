use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
#[cfg(windows)]
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use agent_protocol::{
    McpBundleSpec, PLUGIN_SCHEMA_VERSION_V1, PluginCapabilities, PluginKind, PluginManifest,
    PluginMcpTransport, SkillPackSpec,
};
use futures_util::StreamExt as _;
use serde_json::Value;

use crate::plugins::PluginError;
use crate::plugins::manifest::{
    parse_manifest_catalog, validate_manifest_catalog, validate_plugin_id,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredPlugin {
    pub manifest: PluginManifest,
    pub relative_path: String,
    pub source_dir: PathBuf,
    pub registry_name: String,
    pub manifest_toml: Option<String>,
    pub extra_files: Vec<(String, String)>,
}

pub const CURATED_REGISTRY_NAME: &str = "darkhorse-curated";
pub const LIVE_REGISTRY_NAME: &str = "mcp-registry-live";
pub const SKILLS_SH_REGISTRY_NAME: &str = "skills.sh";
pub const MCP_REGISTRY_URL: &str = "https://registry.modelcontextprotocol.io/v0/servers?limit=30";
pub const MCP_REGISTRY_OFFLINE_ENV: &str = "DARKHORSE_OFFLINE_REGISTRY";
const LIVE_FETCH_TIMEOUT: Duration = Duration::from_secs(5);
const LIVE_BODY_CAP: usize = 512 * 1024;
const LIVE_CACHE_TTL: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRegistry {
    registry_dir: PathBuf,
}

impl GitRegistry {
    pub fn new(registry_dir: PathBuf) -> Self {
        Self { registry_dir }
    }

    pub fn registry_dir(&self) -> &Path {
        &self.registry_dir
    }

    pub fn sync(&self, registry_url: &str) -> Result<Vec<DiscoveredPlugin>, PluginError> {
        let url = registry_url.trim();
        if url.is_empty() || url.starts_with('-') {
            return Err(PluginError::InvalidManifest(
                "registry_url must be non-empty and must not start with `-`".to_string(),
            ));
        }

        let git_dir = self.registry_dir.join(".git");
        if git_dir.exists() {
            let current_origin = read_git_origin(&self.registry_dir).unwrap_or_default();
            if current_origin == url {
                run_git(Some(&self.registry_dir), &["fetch", "--prune", "origin"])?;
                run_git(Some(&self.registry_dir), &["pull", "--ff-only"])?;
            } else {
                fs::remove_dir_all(&self.registry_dir)?;
                clone_repo(url, &self.registry_dir)?;
            }
        } else {
            if self.registry_dir.exists() {
                fs::remove_dir_all(&self.registry_dir)?;
            }
            clone_repo(url, &self.registry_dir)?;
        }

        self.scan()
    }

    pub fn scan(&self) -> Result<Vec<DiscoveredPlugin>, PluginError> {
        scan_registry_dir(&self.registry_dir)
    }
}

pub fn scan_registry_dir(registry_dir: &Path) -> Result<Vec<DiscoveredPlugin>, PluginError> {
    if !registry_dir.exists() {
        return Err(PluginError::RegistryNotSynced);
    }

    let plugins_root = registry_dir.join("plugins");
    if !plugins_root.is_dir() {
        return Ok(Vec::new());
    }

    let mut entries: Vec<PathBuf> = fs::read_dir(&plugins_root)?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    entries.sort();

    let mut discovered = Vec::new();
    let mut seen_ids = BTreeSet::new();

    for plugin_dir in entries {
        let manifest_path = plugin_dir.join("plugin.toml");
        if !manifest_path.is_file() {
            continue;
        }
        let raw = fs::read_to_string(&manifest_path)?;
        let manifest = parse_manifest_catalog(&raw)?;
        if !seen_ids.insert(manifest.id.clone()) {
            return Err(PluginError::InvalidManifest(format!(
                "duplicate plugin id `{}` in registry",
                manifest.id
            )));
        }

        let dir_name = plugin_dir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        let relative_path = format!("plugins/{dir_name}");
        discovered.push(DiscoveredPlugin {
            manifest,
            relative_path,
            source_dir: plugin_dir,
            registry_name: String::new(),
            manifest_toml: None,
            extra_files: Vec::new(),
        });
    }

    discovered.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    Ok(discovered)
}

fn clone_repo(url: &str, target_dir: &Path) -> Result<(), PluginError> {
    if let Some(parent) = target_dir.parent() {
        fs::create_dir_all(parent)?;
    }
    let target = target_dir.to_string_lossy().into_owned();
    run_git(None, &["clone", "--", url, &target])
}

fn read_git_origin(repo_dir: &Path) -> Option<String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(repo_dir)
        .args(["remote", "get-url", "origin"]);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn run_git(cwd: Option<&Path>, args: &[&str]) -> Result<(), PluginError> {
    let mut cmd = Command::new("git");
    cmd.env("GIT_TERMINAL_PROMPT", "0");
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    cmd.args(args);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let output = cmd.output()?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(PluginError::GitFailed {
        command: format!("git {}", args.join(" ")),
        stderr,
    })
}

pub fn default_curated_plugins() -> Vec<DiscoveredPlugin> {
    let mut plugins = curated_mcp_plugins();
    plugins.extend(curated_skill_plugins());
    plugins
}

#[allow(clippy::too_many_lines)]
fn curated_mcp_plugins() -> Vec<DiscoveredPlugin> {
    vec![
        curated_mcp(CuratedMcp {
            id: "github-mcp",
            name: "GitHub MCP Server",
            version: "1.0.0",
            description: "Access GitHub repositories, issues, pull requests, and code search via the official GitHub MCP server.",
            homepage: "https://github.com/modelcontextprotocol/servers/tree/main/src/github",
            tags: &["mcp", "github", "git", "curated"],
            env_vars: &["GITHUB_PERSONAL_ACCESS_TOKEN"],
            fs_read: &[],
            command: "npx",
            args: &["-y", "@modelcontextprotocol/server-github"],
        }),
        curated_mcp(CuratedMcp {
            id: "filesystem-mcp",
            name: "Filesystem MCP Server",
            version: "1.0.0",
            description: "Read, write, and manage local files through the official Filesystem MCP server.",
            homepage: "https://github.com/modelcontextprotocol/servers/tree/main/src/filesystem",
            tags: &["mcp", "filesystem", "files", "curated"],
            env_vars: &[],
            fs_read: &["."],
            command: "npx",
            args: &["-y", "@modelcontextprotocol/server-filesystem", "."],
        }),
        curated_mcp(CuratedMcp {
            id: "playwright-mcp",
            name: "Playwright Browser Automation MCP",
            version: "1.0.0",
            description: "Drive a real browser for web automation, screenshots, and page interaction via Playwright MCP.",
            homepage: "https://github.com/microsoft/playwright-mcp",
            tags: &["mcp", "browser", "playwright", "automation", "curated"],
            env_vars: &[],
            fs_read: &[],
            command: "npx",
            args: &["-y", "@playwright/mcp@latest"],
        }),
        curated_mcp(CuratedMcp {
            id: "postgres-mcp",
            name: "PostgreSQL MCP Server",
            version: "1.0.0",
            description: "Inspect PostgreSQL schemas, run read-only queries, and analyze query plans.",
            homepage: "https://github.com/modelcontextprotocol/servers/tree/main/src/postgres",
            tags: &["mcp", "postgres", "database", "sql", "curated"],
            env_vars: &["DATABASE_URL"],
            fs_read: &[],
            command: "npx",
            args: &["-y", "@modelcontextprotocol/server-postgres"],
        }),
        curated_mcp(CuratedMcp {
            id: "context7-mcp",
            name: "Context7 Up-to-Date Docs MCP",
            version: "1.0.0",
            description: "Fetch current library and framework documentation so generated code uses up-to-date APIs.",
            homepage: "https://github.com/upstash/context7",
            tags: &["mcp", "docs", "documentation", "context7", "curated"],
            env_vars: &["CONTEXT7_API_KEY"],
            fs_read: &[],
            command: "npx",
            args: &["-y", "@upstash/context7-mcp"],
        }),
        curated_mcp(CuratedMcp {
            id: "linear-mcp",
            name: "Linear Issue Tracker MCP",
            version: "1.0.0",
            description: "Create, read, and update Linear issues directly from DarkHorse via the Linear MCP server.",
            homepage: "https://linear.app/docs/mcp",
            tags: &["mcp", "linear", "issues", "tracker", "curated"],
            env_vars: &["LINEAR_API_KEY"],
            fs_read: &[],
            command: "npx",
            args: &["-y", "mcp-remote", "https://mcp.linear.app/sse"],
        }),
        curated_mcp(CuratedMcp {
            id: "supabase-mcp",
            name: "Supabase MCP Server",
            version: "1.0.0",
            description: "Manage Supabase projects, Postgres schemas, migrations, auth, edge functions, and logs.",
            homepage: "https://supabase.com/docs/guides/getting-started/mcp",
            tags: &["mcp", "supabase", "postgres", "database", "curated"],
            env_vars: &["SUPABASE_ACCESS_TOKEN"],
            fs_read: &[],
            command: "npx",
            args: &["-y", "@supabase/mcp-server-supabase@latest"],
        }),
        curated_mcp(CuratedMcp {
            id: "cloudflare-mcp",
            name: "Cloudflare MCP Server",
            version: "1.0.0",
            description: "Inspect and manage Cloudflare Workers, D1, KV, R2, and observability logs.",
            homepage: "https://github.com/cloudflare/mcp-server-cloudflare",
            tags: &["mcp", "cloudflare", "workers", "cloud", "curated"],
            env_vars: &["CLOUDFLARE_API_TOKEN"],
            fs_read: &[],
            command: "npx",
            args: &["-y", "mcp-remote", "https://docs.mcp.cloudflare.com/sse"],
        }),
        curated_mcp(CuratedMcp {
            id: "stripe-mcp",
            name: "Stripe MCP Server",
            version: "1.0.0",
            description: "Inspect Stripe customers, payments, subscriptions, invoices, and API docs.",
            homepage: "https://docs.stripe.com/mcp",
            tags: &["mcp", "stripe", "payments", "billing", "curated"],
            env_vars: &["STRIPE_SECRET_KEY"],
            fs_read: &[],
            command: "npx",
            args: &["-y", "@stripe/mcp@latest", "--tools=all"],
        }),
        curated_mcp(CuratedMcp {
            id: "notion-mcp",
            name: "Notion MCP Server",
            version: "1.0.0",
            description: "Search, read, create, and update Notion pages, databases, and specs.",
            homepage: "https://developers.notion.com/docs/mcp",
            tags: &["mcp", "notion", "docs", "workspace", "curated"],
            env_vars: &["NOTION_API_KEY"],
            fs_read: &[],
            command: "npx",
            args: &["-y", "@notionhq/notion-mcp-server@latest"],
        }),
        curated_mcp(CuratedMcp {
            id: "figma-mcp",
            name: "Figma MCP Server",
            version: "1.0.0",
            description: "Inspect Figma frames, design tokens, variables, and component layouts.",
            homepage: "https://www.figma.com/developers",
            tags: &["mcp", "figma", "design", "ui", "curated"],
            env_vars: &["FIGMA_API_KEY"],
            fs_read: &[],
            command: "npx",
            args: &["-y", "figma-developer-mcp", "--stdio"],
        }),
        curated_mcp(CuratedMcp {
            id: "sentry-mcp",
            name: "Sentry MCP Server",
            version: "1.0.0",
            description: "Query Sentry issues, stack traces, releases, and production error telemetry.",
            homepage: "https://docs.sentry.io/product/sentry-mcp/",
            tags: &["mcp", "sentry", "errors", "observability", "curated"],
            env_vars: &["SENTRY_AUTH_TOKEN"],
            fs_read: &[],
            command: "npx",
            args: &["-y", "@sentry/mcp-server@latest"],
        }),
        curated_mcp(CuratedMcp {
            id: "brave-search-mcp",
            name: "Brave Search MCP",
            version: "1.0.0",
            description: "Web and local search powered by the Brave Search API.",
            homepage: "https://github.com/modelcontextprotocol/servers",
            tags: &["mcp", "search", "web", "brave", "curated"],
            env_vars: &["BRAVE_API_KEY"],
            fs_read: &[],
            command: "npx",
            args: &["-y", "@modelcontextprotocol/server-brave-search"],
        }),
        curated_mcp(CuratedMcp {
            id: "sequential-thinking-mcp",
            name: "Sequential Thinking MCP",
            version: "1.0.0",
            description: "Structured step-by-step reasoning and problem decomposition tool server.",
            homepage: "https://github.com/modelcontextprotocol/servers",
            tags: &["mcp", "reasoning", "planning", "official", "curated"],
            env_vars: &[],
            fs_read: &[],
            command: "npx",
            args: &["-y", "@modelcontextprotocol/server-sequential-thinking"],
        }),
        curated_mcp(CuratedMcp {
            id: "memory-graph-mcp",
            name: "Knowledge Graph Memory MCP",
            version: "1.0.0",
            description: "Persistent entity-relation knowledge graph memory server from Anthropic MCP.",
            homepage: "https://github.com/modelcontextprotocol/servers",
            tags: &["mcp", "memory", "graph", "official", "curated"],
            env_vars: &[],
            fs_read: &[],
            command: "npx",
            args: &["-y", "@modelcontextprotocol/server-memory"],
        }),
        curated_mcp(CuratedMcp {
            id: "slack-mcp",
            name: "Slack MCP Server",
            version: "1.0.0",
            description: "Read channels, search messages, and post updates to Slack workspaces.",
            homepage: "https://github.com/modelcontextprotocol/servers",
            tags: &["mcp", "slack", "chat", "team", "curated"],
            env_vars: &["SLACK_BOT_TOKEN", "SLACK_TEAM_ID"],
            fs_read: &[],
            command: "npx",
            args: &["-y", "@modelcontextprotocol/server-slack"],
        }),
        curated_mcp(CuratedMcp {
            id: "firecrawl-mcp",
            name: "Firecrawl Web Scraper MCP",
            version: "1.0.0",
            description: "Crawl, scrape, and extract structured markdown from web pages for AI workflows.",
            homepage: "https://github.com/mendableai/firecrawl-mcp-server",
            tags: &["mcp", "web", "scraping", "firecrawl", "curated"],
            env_vars: &["FIRECRAWL_API_KEY"],
            fs_read: &[],
            command: "npx",
            args: &["-y", "firecrawl-mcp"],
        }),
    ]
}

#[allow(clippy::too_many_lines)]
fn curated_skill_plugins() -> Vec<DiscoveredPlugin> {
    vec![
        curated_skill(
            "rust-hygiene-pack",
            "DarkHorse Rust Hygiene Skill Pack",
            "1.0.0",
            "Rust hygiene rules: forbid unsafe_code, clippy pedantic clean, and zero panics outside tests.",
            &["rust", "clippy", "safety", "skill-pack", "curated"],
            "\
# Rust Hygiene\n\
\n\
- Every crate declares `#![forbid(unsafe_code)]` and inherits workspace lints.\n\
- Zero unwrap/expect/panic outside `#[cfg(test)]`; return structured errors.\n\
- Run `cargo clippy --workspace --all-targets -- -D warnings` and fix pedantic lints.\n\
- Run `cargo fmt --all -- --check` before finishing.\n\
- Never hold a `std::sync::MutexGuard` across an `.await` point.\n\
- Bound all I/O: explicit byte and line limits on wire codecs and tool output.\n",
        ),
        curated_skill(
            "code-review-pack",
            "DarkHorse Senior Code Review Skill Pack",
            "1.0.0",
            "Senior code review checklist covering bugs, safety, scale, and lean design.",
            &["review", "quality", "checklist", "skill-pack", "curated"],
            "\
# Senior Code Review\n\
\n\
## Bugs\n\
- Trace error paths and empty/partial-input cases; check off-by-one and overflow.\n\
- Verify async cancellation, timeouts, and lock-poisoning handling.\n\
\n\
## Safety\n\
- Reject path traversal, shell injection, and unbounded I/O.\n\
- Require approval for network, shell, and filesystem writes outside scope.\n\
\n\
## Scale\n\
- Flag unbounded collections, N+1 queries, and work without budgets or limits.\n\
\n\
## Lean\n\
- Prefer deleting code over adding it; every line must earn its place.\n\
- No catch-all helper modules; keep domains cohesive and acyclic.\n",
        ),
        curated_skill(
            "security-audit-pack",
            "DarkHorse Security & Hardening Skill Pack",
            "1.0.0",
            "Security audit checklist based on OWASP guidance and strict input validation.",
            &["security", "owasp", "hardening", "skill-pack", "curated"],
            "\
# Security & Hardening Audit\n\
\n\
- Validate all external input at the boundary; never trust wire data.\n\
- Apply least privilege: scoped tokens, narrow capabilities, explicit network hosts.\n\
- OWASP checks: injection, broken access control, cryptographic failures, SSRF.\n\
- Secrets stay in the credential store; never log tokens or keys.\n\
- Symlinks and `../` traversal in plugin/file payloads are rejected.\n\
- Auth flows use PKCE S256, unpredictable state, and loopback-only redirects.\n",
        ),
        curated_skill(
            "cpp-systems-pack",
            "C / C++ Systems & CMake Skill Pack",
            "1.0.0",
            "Modern C++20/23, CMake, Clang/MSVC diagnostics, sanitizers (ASan/UBSan), and memory-safety workflow rules.",
            &[
                "c++",
                "cpp",
                "cxx",
                "c",
                "cmake",
                "clang",
                "msvc",
                "gdb",
                "lldb",
                "native",
                "skill-pack",
                "curated",
            ],
            "\
# C / C++ Systems Engineering\n\
\n\
- Prefer RAII, `std::unique_ptr`, `std::span`, and `std::string_view` over raw owning pointers.\n\
- Build with `-Wall -Wextra -Wpedantic` (or `/W4`) and run ASan/UBSan on test targets.\n\
- Keep headers minimal; forward-declare where possible and guard public ABI boundaries.\n\
- Verify CMake presets, Ninja builds, and `ctest --output-on-failure` before reporting done.\n",
        ),
        curated_skill(
            "rust-systems-pack",
            "Rust Cargo & Clippy Skill Pack",
            "1.0.0",
            "Zero-unsafe Rust patterns, workspace Clippy discipline, structured errors, and async safety checks.",
            &[
                "rust",
                "cargo",
                "clippy",
                "tokio",
                "systems",
                "skill-pack",
                "curated",
            ],
            "\
# Rust Systems Engineering\n\
\n\
- Avoid `unsafe` and `.unwrap()`/`.expect()` in non-test code; return typed errors.\n\
- Never hold a `std::sync::MutexGuard` across `.await`.\n\
- Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test`.\n",
        ),
        curated_skill(
            "python-dev-pack",
            "Python & Pytest Skill Pack",
            "1.0.0",
            "Typed Python 3.11+, Ruff/mypy hygiene, virtual environments, and fast pytest verification.",
            &[
                "python",
                "py",
                "pytest",
                "ruff",
                "mypy",
                "skill-pack",
                "curated",
            ],
            "\
# Python Development\n\
\n\
- Type-annotate public signatures and keep functions small and testable.\n\
- Verify with `ruff check`, `mypy`, and `pytest` inside the project's virtual environment.\n",
        ),
    ]
}

#[derive(Clone, Copy)]
struct CuratedMcp<'a> {
    id: &'a str,
    name: &'a str,
    version: &'a str,
    description: &'a str,
    homepage: &'a str,
    tags: &'a [&'a str],
    env_vars: &'a [&'a str],
    fs_read: &'a [&'a str],
    command: &'a str,
    args: &'a [&'a str],
}

fn to_strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|v| (*v).to_string()).collect()
}

fn curated_mcp(cfg: CuratedMcp<'_>) -> DiscoveredPlugin {
    let manifest = PluginManifest {
        schema_version: PLUGIN_SCHEMA_VERSION_V1,
        id: cfg.id.to_string(),
        name: cfg.name.to_string(),
        version: cfg.version.to_string(),
        kind: PluginKind::McpBundle,
        description: cfg.description.to_string(),
        author: "DarkHorse".to_string(),
        license: "MIT".to_string(),
        homepage: Some(cfg.homepage.to_string()),
        min_darkhorse_version: "0.1.0".to_string(),
        tags: to_strings(cfg.tags),
        capabilities: PluginCapabilities {
            fs_read: to_strings(cfg.fs_read),
            fs_write: Vec::new(),
            network_hosts: Vec::new(),
            shell: false,
            env_vars: to_strings(cfg.env_vars),
        },
        skill_pack: None,
        mcp_bundle: Some(McpBundleSpec {
            command: cfg.command.to_string(),
            args: to_strings(cfg.args),
            transport: PluginMcpTransport::Stdio,
        }),
    };
    let manifest_toml = render_manifest_toml(&manifest);
    DiscoveredPlugin {
        relative_path: format!("plugins/{}", manifest.id),
        manifest,
        source_dir: PathBuf::new(),
        registry_name: CURATED_REGISTRY_NAME.to_string(),
        manifest_toml: Some(manifest_toml),
        extra_files: Vec::new(),
    }
}

fn curated_skill(
    id: &str,
    name: &str,
    version: &str,
    description: &str,
    tags: &[&str],
    instructions: &str,
) -> DiscoveredPlugin {
    let manifest = PluginManifest {
        schema_version: PLUGIN_SCHEMA_VERSION_V1,
        id: id.to_string(),
        name: name.to_string(),
        version: version.to_string(),
        kind: PluginKind::SkillPack,
        description: description.to_string(),
        author: "DarkHorse".to_string(),
        license: "MIT".to_string(),
        homepage: None,
        min_darkhorse_version: "0.1.0".to_string(),
        tags: tags.iter().map(|t| (*t).to_string()).collect(),
        capabilities: PluginCapabilities::default(),
        skill_pack: Some(SkillPackSpec {
            instructions: vec!["instructions/skill.md".to_string()],
            templates: Vec::new(),
        }),
        mcp_bundle: None,
    };
    let manifest_toml = render_manifest_toml(&manifest);
    DiscoveredPlugin {
        manifest,
        relative_path: format!("plugins/{id}"),
        source_dir: PathBuf::new(),
        registry_name: CURATED_REGISTRY_NAME.to_string(),
        manifest_toml: Some(manifest_toml),
        extra_files: vec![(
            "instructions/skill.md".to_string(),
            instructions.to_string(),
        )],
    }
}

fn render_manifest_toml(manifest: &PluginManifest) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "schema_version = {}", manifest.schema_version);
    let _ = writeln!(out, "id = {}", toml_string(&manifest.id));
    let _ = writeln!(out, "name = {}", toml_string(&manifest.name));
    let _ = writeln!(out, "version = {}", toml_string(&manifest.version));
    let _ = writeln!(out, "kind = {}", toml_string(kind_str(manifest.kind)));
    let _ = writeln!(out, "description = {}", toml_string(&manifest.description));
    let _ = writeln!(out, "author = {}", toml_string(&manifest.author));
    let _ = writeln!(out, "license = {}", toml_string(&manifest.license));
    if let Some(homepage) = &manifest.homepage {
        let _ = writeln!(out, "homepage = {}", toml_string(homepage));
    }
    let _ = writeln!(
        out,
        "min_darkhorse_version = {}",
        toml_string(&manifest.min_darkhorse_version)
    );
    let _ = writeln!(out, "tags = {}", toml_array(&manifest.tags));
    let _ = writeln!(out, "\n[capabilities]");
    let _ = writeln!(
        out,
        "fs_read = {}",
        toml_array(&manifest.capabilities.fs_read)
    );
    let _ = writeln!(
        out,
        "fs_write = {}",
        toml_array(&manifest.capabilities.fs_write)
    );
    let _ = writeln!(
        out,
        "network_hosts = {}",
        toml_array(&manifest.capabilities.network_hosts)
    );
    let _ = writeln!(out, "shell = {}", manifest.capabilities.shell);
    let _ = writeln!(
        out,
        "env_vars = {}",
        toml_array(&manifest.capabilities.env_vars)
    );
    if let Some(spec) = &manifest.skill_pack {
        let _ = writeln!(out, "\n[skill_pack]");
        let _ = writeln!(out, "instructions = {}", toml_array(&spec.instructions));
        let _ = writeln!(out, "templates = {}", toml_array(&spec.templates));
    }
    if let Some(spec) = &manifest.mcp_bundle {
        let _ = writeln!(out, "\n[mcp_bundle]");
        let _ = writeln!(out, "command = {}", toml_string(&spec.command));
        let _ = writeln!(out, "args = {}", toml_array(&spec.args));
        let _ = writeln!(
            out,
            "transport = {}",
            toml_string(transport_str(spec.transport))
        );
    }
    out
}

fn kind_str(kind: PluginKind) -> &'static str {
    match kind {
        PluginKind::SkillPack => "skill_pack",
        PluginKind::McpBundle => "mcp_bundle",
        _ => "wasm_tool",
    }
}

fn transport_str(transport: PluginMcpTransport) -> &'static str {
    match transport {
        PluginMcpTransport::Http => "http",
        _ => "stdio",
    }
}

fn toml_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn toml_array(values: &[String]) -> String {
    let items: Vec<String> = values.iter().map(|v| toml_string(v)).collect();
    format!("[{}]", items.join(", "))
}

#[derive(Debug)]
struct LiveCache {
    fetched_at: Option<Instant>,
    plugins: Vec<DiscoveredPlugin>,
}

fn live_cache() -> &'static Mutex<LiveCache> {
    static CACHE: OnceLock<Mutex<LiveCache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(LiveCache {
            fetched_at: None,
            plugins: Vec::new(),
        })
    })
}

pub fn is_offline_registry() -> bool {
    std::env::var(MCP_REGISTRY_OFFLINE_ENV).is_ok_and(|v| v.trim() == "1")
}

fn cached_live_plugins(now: Instant) -> Option<Vec<DiscoveredPlugin>> {
    let guard = live_cache().lock().ok()?;
    let fetched_at = guard.fetched_at?;
    if now.duration_since(fetched_at) < LIVE_CACHE_TTL {
        Some(guard.plugins.clone())
    } else {
        None
    }
}

fn store_live_cache(now: Instant, plugins: &[DiscoveredPlugin]) {
    if let Ok(mut guard) = live_cache().lock() {
        guard.fetched_at = Some(now);
        guard.plugins = plugins.to_vec();
    }
}

pub fn parse_live_registry_json(raw: &str) -> Result<Vec<DiscoveredPlugin>, PluginError> {
    let root: Value = serde_json::from_str(raw)?;
    let Some(entries) = root.get("servers").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut discovered = Vec::new();
    let mut seen_ids = BTreeSet::new();
    for entry in entries {
        let server = entry.get("server").unwrap_or(entry);
        let Some(plugin) = live_server_to_plugin(server) else {
            continue;
        };
        if seen_ids.insert(plugin.manifest.id.clone()) {
            discovered.push(plugin);
        }
    }
    discovered.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    Ok(discovered)
}

fn non_empty_str<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn live_server_to_plugin(server: &Value) -> Option<DiscoveredPlugin> {
    let raw_name = server.get("name").and_then(Value::as_str)?.trim();
    if raw_name.is_empty() {
        return None;
    }
    let id = sanitize_live_id(raw_name);
    validate_plugin_id(&id).ok()?;
    let name = non_empty_str(server, "title")
        .unwrap_or(raw_name)
        .to_string();
    let description = non_empty_str(server, "description")
        .unwrap_or("MCP server from the official MCP Registry.")
        .to_string();
    let version = match server.get("version") {
        Some(Value::String(v)) if !v.trim().is_empty() => v.trim().to_string(),
        Some(Value::Number(v)) => v.to_string(),
        _ => "0.0.0".to_string(),
    };
    let bundle = live_bundle(server)?;
    let mut capabilities = PluginCapabilities {
        env_vars: live_env_vars(server),
        ..Default::default()
    };
    if bundle.transport == PluginMcpTransport::Http {
        capabilities.network_hosts.extend(url_host(&bundle.command));
    }
    let mut tags = vec![
        "mcp".to_string(),
        "live".to_string(),
        "registry".to_string(),
    ];
    if let Some(raw_tags) = server.get("tags").and_then(Value::as_array) {
        for tag in raw_tags {
            if let Some(tag) = tag.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                tags.push(tag.to_ascii_lowercase());
            }
        }
    }
    tags.sort();
    tags.dedup();
    let manifest = PluginManifest {
        schema_version: PLUGIN_SCHEMA_VERSION_V1,
        id,
        name,
        version,
        kind: PluginKind::McpBundle,
        description,
        author: "MCP Registry".to_string(),
        license: "MIT".to_string(),
        homepage: None,
        min_darkhorse_version: "0.1.0".to_string(),
        tags,
        capabilities,
        skill_pack: None,
        mcp_bundle: Some(bundle),
    };
    validate_manifest_catalog(&manifest).ok()?;
    let manifest_toml = render_manifest_toml(&manifest);
    parse_manifest_catalog(&manifest_toml).ok()?;
    Some(DiscoveredPlugin {
        relative_path: format!("plugins/{}", manifest.id),
        manifest,
        source_dir: PathBuf::new(),
        registry_name: LIVE_REGISTRY_NAME.to_string(),
        manifest_toml: Some(manifest_toml),
        extra_files: Vec::new(),
    })
}

fn live_bundle(server: &Value) -> Option<McpBundleSpec> {
    if let Some(pkg) = first_package_identifier(server) {
        return Some(McpBundleSpec {
            command: "npx".to_string(),
            args: vec!["-y".to_string(), pkg],
            transport: PluginMcpTransport::Stdio,
        });
    }
    let remote_url = first_remote_url(server)?;
    Some(McpBundleSpec {
        command: remote_url,
        args: Vec::new(),
        transport: PluginMcpTransport::Http,
    })
}

fn first_package_identifier(server: &Value) -> Option<String> {
    let packages = server.get("packages").and_then(Value::as_array)?;
    let mut fallback: Option<String> = None;
    for package in packages {
        let Some(identifier) = non_empty_str(package, "identifier") else {
            continue;
        };
        if fallback.is_none() {
            fallback = Some(identifier.to_string());
        }
        if non_empty_str(package, "registryType") == Some("npm") {
            return Some(identifier.to_string());
        }
    }
    fallback
}

fn first_remote_url(server: &Value) -> Option<String> {
    let remotes = server.get("remotes").and_then(Value::as_array)?;
    for remote in remotes {
        let Some(url) = non_empty_str(remote, "url") else {
            continue;
        };
        if url.starts_with("https://") || url.starts_with("http://") {
            return Some(url.to_string());
        }
    }
    None
}

fn live_env_vars(server: &Value) -> Vec<String> {
    let mut vars = Vec::new();
    if let Some(packages) = server.get("packages").and_then(Value::as_array) {
        for package in packages {
            let entries = package
                .get("environmentVariables")
                .and_then(Value::as_array);
            if let Some(entries) = entries {
                for entry in entries {
                    let env_name = non_empty_str(entry, "name").filter(|name| {
                        name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    });
                    if let Some(name) = env_name {
                        vars.push(name.to_string());
                    }
                }
            }
        }
    }
    vars.sort();
    vars.dedup();
    vars
}

fn sanitize_live_id(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev: Option<char> = None;
    for ch in raw.trim().chars() {
        let lowered = ch.to_ascii_lowercase();
        if lowered.is_ascii_alphanumeric() {
            out.push(lowered);
            prev = Some(lowered);
        } else if !out.is_empty() && !matches!(prev, Some('.' | '-')) {
            let sep = if matches!(lowered, '.' | '_') {
                lowered
            } else {
                '-'
            };
            out.push(sep);
            prev = Some(sep);
        }
    }
    let cleaned = out.trim_matches(['-', '.']);
    if cleaned.is_empty() {
        "mcp-server".to_string()
    } else {
        cleaned.to_string()
    }
}

fn url_host(raw_url: &str) -> Option<String> {
    let (_, rest) = raw_url.split_once("://")?;
    let host = rest.split(['/', '?', '#', ':']).next()?.trim();
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

async fn fetch_live_registry_body(url: &str) -> Result<String, PluginError> {
    let client = reqwest::Client::builder()
        .timeout(LIVE_FETCH_TIMEOUT)
        .user_agent("darkhorse-agent-core")
        .build()
        .map_err(|e| PluginError::InvalidManifest(format!("live registry client: {e}")))?;
    let response = client
        .get(url)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|e| PluginError::InvalidManifest(format!("live registry fetch: {e}")))?;
    if !response.status().is_success() {
        return Err(PluginError::InvalidManifest(format!(
            "live registry returned HTTP {}",
            response.status().as_u16()
        )));
    }
    let mut body = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk =
            chunk.map_err(|e| PluginError::InvalidManifest(format!("live registry read: {e}")))?;
        if body.len().saturating_add(chunk.len()) > LIVE_BODY_CAP {
            return Err(PluginError::InvalidManifest(format!(
                "live registry body exceeds {LIVE_BODY_CAP} bytes"
            )));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

pub async fn fetch_live_mcp_plugins_from(url: &str) -> Result<Vec<DiscoveredPlugin>, PluginError> {
    if is_offline_registry() {
        return Ok(Vec::new());
    }
    let now = Instant::now();
    if let Some(cached) = cached_live_plugins(now) {
        return Ok(cached);
    }
    let body = fetch_live_registry_body(url).await?;
    let plugins = parse_live_registry_json(&body)?;
    store_live_cache(now, &plugins);
    Ok(plugins)
}

pub async fn fetch_live_mcp_plugins() -> Result<Vec<DiscoveredPlugin>, PluginError> {
    fetch_live_mcp_plugins_from(MCP_REGISTRY_URL).await
}

fn normalize_live_search_query(query: &str) -> String {
    let lower = query.trim().to_ascii_lowercase();
    match lower.as_str() {
        "c++" | "cxx" => "cpp".to_owned(),
        "c#" => "csharp".to_owned(),
        "ts" => "typescript".to_owned(),
        "js" => "javascript".to_owned(),
        "py" => "python".to_owned(),
        "pg" => "postgres".to_owned(),
        "k8s" => "kubernetes".to_owned(),
        "node.js" => "node".to_owned(),
        "next.js" => "nextjs".to_owned(),
        _ => lower,
    }
}

pub async fn search_live_mcp_plugins(query: &str) -> Result<Vec<DiscoveredPlugin>, PluginError> {
    if is_offline_registry() {
        return Ok(Vec::new());
    }
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let remote_query = normalize_live_search_query(trimmed);
    let mut url = url::Url::parse("https://registry.modelcontextprotocol.io/v0/servers")
        .map_err(|e| PluginError::InvalidManifest(format!("live registry url: {e}")))?;
    url.query_pairs_mut()
        .append_pair("search", &remote_query)
        .append_pair("limit", "40");
    let body = fetch_live_registry_body(url.as_str()).await?;
    parse_live_registry_json(&body)
}

fn search_plugin_cache() -> &'static Mutex<BTreeMap<String, DiscoveredPlugin>> {
    static CACHE: OnceLock<Mutex<BTreeMap<String, DiscoveredPlugin>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BTreeMap::new()))
}

pub fn remember_search_plugins(plugins: &[DiscoveredPlugin]) {
    let Ok(mut guard) = search_plugin_cache().lock() else {
        return;
    };
    for plugin in plugins {
        if guard.len() >= 250 && !guard.contains_key(&plugin.manifest.id) {
            if let Some(first_key) = guard.keys().next().cloned() {
                guard.remove(&first_key);
            }
        }
        guard.insert(plugin.manifest.id.clone(), plugin.clone());
    }
}

pub fn lookup_search_plugin(plugin_id: &str) -> Option<DiscoveredPlugin> {
    search_plugin_cache()
        .lock()
        .ok()
        .and_then(|guard| guard.get(plugin_id).cloned())
}

fn sanitize_skill_slug(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_dash = false;
    for ch in raw.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            out.push(lower);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
        if out.len() >= 54 {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_owned();
    if trimmed.is_empty() {
        "agent-skill".to_owned()
    } else {
        trimmed
    }
}

pub fn parse_skills_sh_json(raw: &str) -> Result<Vec<DiscoveredPlugin>, PluginError> {
    let value: Value = serde_json::from_str(raw)
        .map_err(|e| PluginError::InvalidManifest(format!("invalid skills.sh JSON: {e}")))?;
    let Some(items) = value.get("skills").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for item in items {
        let Some(source) = item.get("source").and_then(Value::as_str).map(str::trim) else {
            continue;
        };
        let Some(skill_id) = item
            .get("skillId")
            .or_else(|| item.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
        else {
            continue;
        };
        if source.is_empty() || skill_id.is_empty() {
            continue;
        }
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(skill_id);
        let installs = item.get("installs").and_then(Value::as_u64).unwrap_or(0);
        let id = format!(
            "skill-{}",
            sanitize_skill_slug(&format!("{source}-{skill_id}"))
        );
        if validate_plugin_id(&id).is_err() || !seen.insert(id.clone()) {
            continue;
        }
        let author = source.split('/').next().unwrap_or("community").to_owned();
        let homepage = format!("https://github.com/{source}");
        let description = if installs > 0 {
            format!("Agent Skill from github.com/{source} ({installs} installs on skills.sh)")
        } else {
            format!("Agent Skill from github.com/{source}")
        };
        let mut tags = vec![
            "skill-pack".to_owned(),
            "skills.sh".to_owned(),
            name.to_ascii_lowercase(),
            skill_id.to_ascii_lowercase(),
            author.to_ascii_lowercase(),
        ];
        for seg in source.split('/') {
            let s = seg.trim().to_ascii_lowercase();
            if !s.is_empty() && !tags.contains(&s) {
                tags.push(s);
            }
        }
        let manifest = PluginManifest {
            schema_version: PLUGIN_SCHEMA_VERSION_V1,
            id: id.clone(),
            name: name.to_owned(),
            version: "1.0.0".to_owned(),
            kind: PluginKind::SkillPack,
            description,
            author,
            license: "MIT".to_owned(),
            homepage: Some(homepage.clone()),
            min_darkhorse_version: "0.1.0".to_owned(),
            tags,
            capabilities: PluginCapabilities::default(),
            skill_pack: Some(SkillPackSpec {
                instructions: vec!["instructions/skill.md".to_owned()],
                templates: Vec::new(),
            }),
            mcp_bundle: None,
        };
        let manifest_toml = render_manifest_toml(&manifest);
        let placeholder_md = format!(
            "# {name}\n\nSource: {homepage}\nSkill ID: {skill_id}\n\nInstalled from skills.sh.\n"
        );
        out.push(DiscoveredPlugin {
            relative_path: format!("skills.sh/{source}/{skill_id}"),
            manifest,
            source_dir: PathBuf::new(),
            registry_name: SKILLS_SH_REGISTRY_NAME.to_owned(),
            manifest_toml: Some(manifest_toml),
            extra_files: vec![("instructions/skill.md".to_owned(), placeholder_md)],
        });
    }
    Ok(out)
}

pub async fn search_live_skills_sh(query: &str) -> Result<Vec<DiscoveredPlugin>, PluginError> {
    if is_offline_registry() {
        return Ok(Vec::new());
    }
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let mut url = url::Url::parse("https://skills.sh/api/search")
        .map_err(|e| PluginError::InvalidManifest(format!("skills.sh url: {e}")))?;
    url.query_pairs_mut()
        .append_pair("q", trimmed)
        .append_pair("limit", "25");
    let body = fetch_live_registry_body(url.as_str()).await?;
    parse_skills_sh_json(&body)
}

pub async fn hydrate_skills_sh_plugin(mut plugin: DiscoveredPlugin) -> DiscoveredPlugin {
    if plugin.registry_name != SKILLS_SH_REGISTRY_NAME || is_offline_registry() {
        return plugin;
    }
    let Some(rest) = plugin.relative_path.strip_prefix("skills.sh/") else {
        return plugin;
    };
    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() < 3 {
        return plugin;
    }
    let source = format!("{}/{}", parts[0], parts[1]);
    let skill_id = parts[2];
    let candidates = [
        format!("https://raw.githubusercontent.com/{source}/HEAD/skills/{skill_id}/SKILL.md"),
        format!("https://raw.githubusercontent.com/{source}/HEAD/{skill_id}/SKILL.md"),
        format!("https://raw.githubusercontent.com/{source}/HEAD/SKILL.md"),
    ];
    for url in candidates {
        if let Ok(md) = fetch_live_registry_body(&url).await
            && !md.trim().is_empty()
        {
            plugin.extra_files = vec![("instructions/skill.md".to_owned(), md)];
            break;
        }
    }
    plugin
}

pub fn merge_curated_and_live(
    curated: Vec<DiscoveredPlugin>,
    live: Vec<DiscoveredPlugin>,
) -> Vec<DiscoveredPlugin> {
    let mut merged: BTreeMap<String, DiscoveredPlugin> = BTreeMap::new();
    for plugin in curated {
        merged.entry(plugin.manifest.id.clone()).or_insert(plugin);
    }
    for plugin in live {
        merged.insert(plugin.manifest.id.clone(), plugin);
    }
    merged.into_values().collect()
}

pub async fn fetch_live_mcp_registry() -> Vec<DiscoveredPlugin> {
    let curated = default_curated_plugins();
    if is_offline_registry() {
        return curated;
    }
    let live: Vec<DiscoveredPlugin> = fetch_live_mcp_plugins().await.unwrap_or_default();
    merge_curated_and_live(curated, live)
}

pub fn fetch_live_mcp_registry_blocking() -> Vec<DiscoveredPlugin> {
    let curated = default_curated_plugins();
    if is_offline_registry() {
        return curated;
    }
    if let Some(cached) = cached_live_plugins(Instant::now()) {
        return merge_curated_and_live(curated, cached);
    }
    if tokio::runtime::Handle::try_current().is_ok() {
        return curated;
    }
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return curated;
    };
    let live = runtime
        .block_on(fetch_live_mcp_plugins())
        .unwrap_or_default();
    merge_curated_and_live(curated, live)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use agent_protocol::PluginMcpTransport;

    use super::{
        LIVE_REGISTRY_NAME, fetch_live_mcp_plugins_from, is_offline_registry,
        merge_curated_and_live, parse_live_registry_json,
    };
    use crate::plugins::manifest::{parse_manifest, validate_manifest_catalog};
    use crate::plugins::registry::{CURATED_REGISTRY_NAME, default_curated_plugins};

    #[test]
    fn curated_catalog_has_expected_shape() {
        let plugins = default_curated_plugins();
        assert!(plugins.len() >= 15);
        let mut ids = BTreeSet::new();
        for plugin in &plugins {
            assert_eq!(plugin.registry_name, CURATED_REGISTRY_NAME);
            assert!(ids.insert(plugin.manifest.id.clone()));
            assert!(validate_manifest_catalog(&plugin.manifest).is_ok());
            assert!(plugin.manifest_toml.is_some());
            if let Some(raw) = &plugin.manifest_toml {
                assert!(parse_manifest(raw).is_ok());
            }
        }
        for expected in [
            "github-mcp",
            "filesystem-mcp",
            "playwright-mcp",
            "postgres-mcp",
            "context7-mcp",
            "linear-mcp",
            "rust-hygiene-pack",
            "code-review-pack",
            "security-audit-pack",
        ] {
            assert!(ids.contains(expected), "missing {expected}");
        }
    }

    #[test]
    fn parses_live_servers_array_with_packages() -> Result<(), crate::plugins::PluginError> {
        let raw = r#"{"servers":[{"server":{"name":"io.github.example/filesystem","title":"Filesystem","description":"Files","version":"1.2.3","packages":[{"registryType":"npm","identifier":"@example/fs-mcp","environmentVariables":[{"name":"FS_ROOT"}]}],"remotes":[{"type":"streamable-http","url":"https://example.com/mcp"}]}}]}"#;
        let plugins = parse_live_registry_json(raw)?;
        assert_eq!(plugins.len(), 1);
        let plugin = &plugins[0];
        assert_eq!(plugin.registry_name, LIVE_REGISTRY_NAME);
        assert_eq!(plugin.manifest.id, "io.github.example-filesystem");
        assert_eq!(plugin.manifest.version, "1.2.3");
        assert_eq!(plugin.manifest.capabilities.env_vars, vec!["FS_ROOT"]);
        let bundle =
            plugin.manifest.mcp_bundle.as_ref().ok_or_else(|| {
                crate::plugins::PluginError::InvalidManifest("missing bundle".into())
            })?;
        assert_eq!(bundle.command, "npx");
        assert_eq!(bundle.args, vec!["-y", "@example/fs-mcp"]);
        assert_eq!(bundle.transport, PluginMcpTransport::Stdio);
        assert!(plugin.manifest_toml.is_some());
        Ok(())
    }

    #[test]
    fn parses_live_bare_servers_with_remote_only() -> Result<(), crate::plugins::PluginError> {
        let raw = r#"{"servers":[{"name":"Example Remote MCP","description":"Remote only","version":"0.1.0","remotes":[{"url":"https://example.com/mcp"}]}]}"#;
        let plugins = parse_live_registry_json(raw)?;
        assert_eq!(plugins.len(), 1);
        let bundle =
            plugins[0].manifest.mcp_bundle.as_ref().ok_or_else(|| {
                crate::plugins::PluginError::InvalidManifest("missing bundle".into())
            })?;
        assert_eq!(bundle.command, "https://example.com/mcp");
        assert_eq!(bundle.transport, PluginMcpTransport::Http);
        assert_eq!(
            plugins[0].manifest.capabilities.network_hosts,
            vec!["example.com"]
        );
        Ok(())
    }

    #[test]
    fn merge_prefers_live_and_dedupes_by_id() {
        let curated = default_curated_plugins();
        let expected_len = curated.len();
        let mut live = curated.clone();
        for plugin in &mut live {
            plugin.registry_name = LIVE_REGISTRY_NAME.to_string();
        }
        let merged = merge_curated_and_live(curated, live);
        assert_eq!(merged.len(), expected_len);
        assert!(merged.iter().all(|p| p.registry_name == LIVE_REGISTRY_NAME));
    }

    #[tokio::test]
    async fn offline_gate_skips_network_fetch() {
        if !is_offline_registry() {
            return;
        }
        let plugins = fetch_live_mcp_plugins_from("https://invalid.invalid/servers").await;
        assert!(matches!(plugins, Ok(ref v) if v.is_empty()));
    }
}
