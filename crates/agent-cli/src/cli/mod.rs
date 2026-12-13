use std::path::PathBuf;

use agent_protocol::AuthMode;
use clap::{Args, Parser, Subcommand, ValueEnum};

#[derive(Debug, Parser)]
#[command(
    name = "darkhorse",
    version,
    about = "DarkHorse — Rust multi-agent coding harness CLI"
)]
pub struct Cli {
    #[arg(long, global = true, env = "DARKHORSE_CONFIG_DIR")]
    pub config_dir: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ProviderArg {
    Anthropic,
    #[value(name = "openai")]
    OpenAi,
    #[value(name = "openai-compatible")]
    OpenAiCompatible,
    Mock,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum AuthModeArg {
    #[value(name = "oauth")]
    OAuth,
    #[value(name = "api-key")]
    ApiKey,
    #[value(name = "cli")]
    Cli,
}

impl From<AuthModeArg> for AuthMode {
    fn from(value: AuthModeArg) -> Self {
        match value {
            AuthModeArg::OAuth => Self::OAuth,
            AuthModeArg::ApiKey => Self::ApiKey,
            AuthModeArg::Cli => Self::Cli,
        }
    }
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    Run(RunArgs),
    Chat(ChatArgs),
    Serve(ServeArgs),
    Auth {
        #[command(subcommand)]
        command: AuthCommands,
    },
    Mcp {
        #[command(subcommand)]
        command: McpCommands,
    },
    Swarm {
        #[command(subcommand)]
        command: SwarmCommands,
    },
    Threads {
        #[command(subcommand)]
        command: ThreadsCommands,
    },
    Project {
        #[command(subcommand)]
        command: ProjectCommands,
    },
    Session {
        #[command(subcommand)]
        command: SessionCommands,
    },
    Thread {
        #[command(subcommand)]
        command: ThreadCommands,
    },
    Control {
        #[command(subcommand)]
        command: ControlCommands,
    },
    Plugin {
        #[command(subcommand)]
        command: PluginCommands,
    },
    Memory {
        #[command(subcommand)]
        command: MemoryCommands,
    },
}

#[derive(Debug, Clone, Args)]
pub struct ProviderFlags {
    #[arg(long, default_value = ".")]
    pub workspace: PathBuf,

    #[arg(long, value_enum, default_value_t = ProviderArg::Anthropic)]
    pub provider: ProviderArg,

    #[arg(long)]
    pub model: Option<String>,

    #[arg(long, value_enum)]
    pub auth_mode: Option<AuthModeArg>,

    #[arg(long, env = "DARKHORSE_API_KEY")]
    pub api_key: Option<String>,

    #[arg(long)]
    pub base_url: Option<String>,

    #[arg(long, default_value_t = false)]
    pub allow_network: bool,
}

#[derive(Debug, Clone, Args)]
pub struct RunArgs {
    pub prompt: String,

    #[arg(long)]
    pub thread: Option<String>,

    #[arg(long, default_value_t = false)]
    pub auto_approve: bool,

    #[command(flatten)]
    pub common: ProviderFlags,
}

#[derive(Debug, Clone, Args)]
pub struct ChatArgs {
    #[arg(long)]
    pub thread: Option<String>,

    #[arg(long, default_value_t = false)]
    pub auto_approve: bool,

    #[command(flatten)]
    pub common: ProviderFlags,
}

#[derive(Debug, Clone, Args)]
pub struct ServeArgs {
    #[arg(long, default_value_t = false)]
    pub stdio: bool,

    #[arg(long, default_value = "127.0.0.1:7878")]
    pub ws: String,

    #[command(flatten)]
    pub common: ProviderFlags,
}

#[derive(Debug, Subcommand)]
pub enum AuthCommands {
    Login(AuthLoginArgs),
    Status,
    Logout { provider: String },
}

#[derive(Debug, Clone, Args)]
pub struct AuthLoginArgs {
    pub provider: String,

    #[arg(long, value_enum, default_value_t = AuthModeArg::OAuth)]
    pub mode: AuthModeArg,

    #[arg(long)]
    pub client_id: Option<String>,

    #[arg(long)]
    pub auth_url: Option<String>,

    #[arg(long)]
    pub token_url: Option<String>,

    #[arg(long)]
    pub device_auth_url: Option<String>,

    #[arg(long, value_delimiter = ',')]
    pub scopes: Vec<String>,

    #[arg(long)]
    pub api_key: Option<String>,

    #[arg(long)]
    pub cli_binary: Option<String>,

    #[arg(long, default_value_t = false)]
    pub device_code: bool,

    #[arg(long)]
    pub account_label: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum McpCommands {
    List,
    Add(McpAddArgs),
    Remove {
        name: String,
    },
    Toggle {
        name: String,
        #[arg(long)]
        enabled: bool,
    },
    Test {
        name: String,
    },
}

#[derive(Debug, Clone, Args)]
pub struct McpAddArgs {
    pub name: String,

    #[arg(long, conflicts_with = "http")]
    pub stdio: Option<String>,

    #[arg(long = "arg")]
    pub args: Vec<String>,

    #[arg(long, conflicts_with = "stdio")]
    pub http: Option<String>,

    #[arg(long)]
    pub oauth_provider: Option<String>,

    #[arg(long = "header")]
    pub headers: Vec<String>,

    #[arg(long, default_value_t = false)]
    pub disabled: bool,
}

#[derive(Debug, Subcommand)]
pub enum SwarmCommands {
    Run(SwarmRunArgs),
}

#[derive(Debug, Clone, Args)]
pub struct SwarmRunArgs {
    pub goal: String,

    #[arg(long, default_value_t = 4)]
    pub max_concurrency: usize,

    #[arg(long, default_value_t = 8)]
    pub max_steps: usize,

    #[arg(long, default_value_t = 120_000)]
    pub max_tokens: u64,

    #[arg(long, default_value_t = 120_000)]
    pub timeout_ms: u64,

    #[arg(long, default_value_t = false)]
    pub auto_approve: bool,

    #[command(flatten)]
    pub common: ProviderFlags,
}

#[derive(Debug, Subcommand)]
pub enum ThreadsCommands {
    List {
        #[arg(long, default_value = ".")]
        workspace: PathBuf,
        #[arg(long)]
        limit: Option<usize>,
    },
}

#[derive(Debug, Subcommand)]
pub enum ProjectCommands {
    Create(ProjectCreateArgs),
    List {
        #[arg(long)]
        limit: Option<usize>,
    },
}

#[derive(Debug, Clone, Args)]
pub struct ProjectCreateArgs {
    pub name: String,

    #[arg(long, default_value = ".")]
    pub workspace: PathBuf,
}

#[derive(Debug, Subcommand)]
pub enum SessionCommands {
    Create(SessionCreateArgs),
    List {
        project_id: String,
        #[arg(long)]
        limit: Option<usize>,
    },
}

#[derive(Debug, Clone, Args)]
pub struct SessionCreateArgs {
    pub project_id: String,
    pub title: String,
}

#[derive(Debug, Subcommand)]
pub enum ThreadCommands {
    List {
        session_id: String,
        #[arg(long)]
        limit: Option<usize>,
    },
    Fork(ThreadForkArgs),
    Rewind(ThreadRewindArgs),
}

#[derive(Debug, Clone, Args)]
pub struct ThreadForkArgs {
    pub thread_id: String,

    #[arg(long = "from-frame")]
    pub from_frame: Option<String>,

    #[arg(long)]
    pub title: Option<String>,

    #[arg(long, default_value = ".")]
    pub workspace: PathBuf,
}

#[derive(Debug, Clone, Args)]
pub struct ThreadRewindArgs {
    pub thread_id: String,

    #[arg(long = "to-frame")]
    pub to_frame: String,

    #[arg(long, default_value_t = false)]
    pub force: bool,

    #[arg(long, default_value = ".")]
    pub workspace: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum MemoryScopeArg {
    Global,
    Project,
}

impl From<MemoryScopeArg> for agent_protocol::MemoryScope {
    fn from(value: MemoryScopeArg) -> Self {
        match value {
            MemoryScopeArg::Global => Self::Global,
            MemoryScopeArg::Project => Self::Project,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum PluginKindArg {
    #[value(name = "skill_pack")]
    SkillPack,
    #[value(name = "mcp_bundle")]
    McpBundle,
    #[value(name = "wasm_tool")]
    WasmTool,
}

impl From<PluginKindArg> for agent_protocol::PluginKind {
    fn from(value: PluginKindArg) -> Self {
        match value {
            PluginKindArg::SkillPack => Self::SkillPack,
            PluginKindArg::McpBundle => Self::McpBundle,
            PluginKindArg::WasmTool => Self::WasmTool,
        }
    }
}

#[derive(Debug, Subcommand)]
pub enum PluginCommands {
    Search(PluginSearchArgs),
    Install(PluginInstallArgs),
    Update(PluginInstallArgs),
    Remove { id: String },
    Enable { id: String },
    Disable { id: String },
    List(PluginListArgs),
    Validate { path: PathBuf },
}

#[derive(Debug, Clone, Args)]
pub struct PluginSearchArgs {
    pub query: Option<String>,

    #[arg(long, value_enum)]
    pub kind: Option<PluginKindArg>,

    #[arg(long)]
    pub registry_url: Option<String>,

    #[arg(long, env = "DARKHORSE_OFFLINE_REGISTRY", default_value_t = false)]
    pub offline: bool,
}

#[derive(Debug, Clone, Args)]
pub struct PluginInstallArgs {
    pub id: String,

    #[arg(long)]
    pub registry_url: Option<String>,

    #[arg(long, env = "DARKHORSE_OFFLINE_REGISTRY", default_value_t = false)]
    pub offline: bool,
}

#[derive(Debug, Clone, Args)]
pub struct PluginListArgs {
    #[arg(long)]
    pub available: bool,

    #[arg(long, value_enum)]
    pub kind: Option<PluginKindArg>,

    #[arg(long)]
    pub query: Option<String>,

    #[arg(long, default_value_t = false)]
    pub include_disabled: bool,
}

#[derive(Debug, Subcommand)]
pub enum MemoryCommands {
    List(MemoryListArgs),
    Search(MemorySearchArgs),
    Add(MemoryAddArgs),
    Pin(MemoryPinArgs),
    Unpin(MemoryPinArgs),
    Delete(MemoryDeleteArgs),
}

#[derive(Debug, Clone, Args)]
pub struct MemoryListArgs {
    #[arg(long, value_enum)]
    pub scope: Option<MemoryScopeArg>,

    #[arg(long, default_value = ".")]
    pub workspace: PathBuf,

    #[arg(long)]
    pub tag: Option<String>,

    #[arg(long)]
    pub pinned_only: bool,

    #[arg(long)]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Args)]
pub struct MemorySearchArgs {
    pub query: String,

    #[arg(long, value_enum)]
    pub scope: Option<MemoryScopeArg>,

    #[arg(long, default_value = ".")]
    pub workspace: PathBuf,

    #[arg(long)]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Args)]
pub struct MemoryAddArgs {
    pub title: String,
    pub content: String,

    #[arg(long, value_enum, default_value_t = MemoryScopeArg::Global)]
    pub scope: MemoryScopeArg,

    #[arg(long, default_value = ".")]
    pub workspace: PathBuf,

    #[arg(long)]
    pub id: Option<String>,

    #[arg(long = "tag", value_delimiter = ',')]
    pub tags: Vec<String>,

    #[arg(long, default_value_t = false)]
    pub pinned: bool,
}

#[derive(Debug, Clone, Args)]
pub struct MemoryPinArgs {
    pub id: String,

    #[arg(long, value_enum)]
    pub scope: Option<MemoryScopeArg>,

    #[arg(long, default_value = ".")]
    pub workspace: PathBuf,
}

#[derive(Debug, Clone, Args)]
pub struct MemoryDeleteArgs {
    pub id: String,

    #[arg(long, value_enum)]
    pub scope: Option<MemoryScopeArg>,

    #[arg(long, default_value = ".")]
    pub workspace: PathBuf,
}

#[derive(Debug, Subcommand)]
pub enum ControlCommands {
    Plan(ControlPlanArgs),
    Run(ControlRunArgs),
    Status { session_id: String },
}

#[derive(Debug, Clone, Args)]
pub struct ControlPlanArgs {
    pub session_id: String,
    pub prompt: String,
}

#[derive(Debug, Clone, Args)]
pub struct ControlRunArgs {
    pub session_id: String,

    #[arg(long)]
    pub prompt: Option<String>,

    #[arg(long, default_value_t = false)]
    pub auto_approve: bool,

    #[arg(long, default_value_t = false)]
    pub skip_gate: bool,

    #[arg(long, default_value_t = false)]
    pub use_worktrees: bool,

    #[command(flatten)]
    pub common: ProviderFlags,
}
