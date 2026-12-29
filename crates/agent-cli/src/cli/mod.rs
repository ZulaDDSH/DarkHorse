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

    #[arg(long, global = true, env = "DARKHORSE_PROFILE")]
    pub profile: Option<String>,

    #[arg(short = 'p', long = "prompt")]
    pub prompt: Option<String>,

    #[arg(long)]
    pub project: Option<PathBuf>,

    #[arg(long)]
    pub model: Option<String>,

    #[arg(long, value_enum)]
    pub provider: Option<ProviderArg>,

    #[arg(long, global = true, value_enum, default_value_t = OutputFormatArg::Text)]
    pub output_format: OutputFormatArg,

    #[arg(long)]
    pub max_turns: Option<usize>,

    #[arg(long, value_enum, default_value_t = ApprovalModeArg::Fail)]
    pub approval_mode: ApprovalModeArg,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OutputFormatArg {
    Text,
    Json,
    #[value(name = "stream-json")]
    StreamJson,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ApprovalModeArg {
    Fail,
    #[value(name = "auto-read-only")]
    AutoReadOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ScheduleTargetArg {
    Thread,
    #[value(name = "auto-kanban")]
    AutoKanban,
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
    Memory {
        #[command(subcommand)]
        command: MemoryCommands,
    },
    Profile {
        #[command(subcommand)]
        command: ProfileCommands,
    },
    Setup(SetupArgs),
    Schedule {
        #[command(subcommand)]
        command: ScheduleCommands,
    },
    Skill {
        #[command(subcommand)]
        command: SkillCommands,
    },
    Sparky {
        #[command(subcommand)]
        command: SparkyCommands,
    },
}

#[derive(Debug, Subcommand)]
pub enum ProfileCommands {
    List,
    Create { name: String },
    Use { name: String },
    Delete { name: String },
}

#[derive(Debug, Clone, Args)]
pub struct SetupArgs {
    #[arg(long)]
    pub profile: Option<String>,
    #[arg(long, default_value_t = false)]
    pub non_interactive: bool,
    #[arg(long)]
    pub provider: Option<String>,
    #[arg(long)]
    pub api_key: Option<String>,
    #[arg(long)]
    pub base_url: Option<String>,
    #[arg(long)]
    pub default_model: Option<String>,
    #[arg(long)]
    pub fast_model: Option<String>,
    #[arg(long)]
    pub daily_max_tokens: Option<u64>,
    #[arg(long)]
    pub daily_max_usd: Option<f64>,
    #[arg(long, default_value_t = false)]
    pub skip_smoke_check: bool,
}

#[derive(Debug, Subcommand)]
pub enum ScheduleCommands {
    List {
        #[arg(long)]
        project: Option<String>,
    },
    Add {
        name: String,
        #[arg(long)]
        cron: String,
        #[arg(long)]
        prompt: String,
        #[arg(long)]
        project: Option<String>,
        #[arg(long, value_enum, default_value_t = ScheduleTargetArg::Thread)]
        target: ScheduleTargetArg,
    },
    Enable {
        id: String,
    },
    Disable {
        id: String,
    },
    Remove {
        id: String,
    },
    Run {
        id: String,
        #[command(flatten)]
        flags: ProviderFlags,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SparkyPriorityArg {
    Normal,
    Urgent,
}

#[derive(Debug, Clone, Args)]
pub struct SparkySayArgs {
    pub message: String,

    #[arg(long, default_value = "external")]
    pub source: String,

    #[arg(long)]
    pub session: Option<String>,

    #[arg(long)]
    pub title: Option<String>,

    #[arg(long, value_enum, default_value_t = SparkyPriorityArg::Normal)]
    pub priority: SparkyPriorityArg,

    #[arg(long, default_value_t = false)]
    pub speak_if_closed: bool,

    #[arg(long)]
    pub voice: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum SparkyCommands {
    Say(SparkySayArgs),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SkillScopeArg {
    Global,
    Project,
}

#[derive(Debug, Subcommand)]
pub enum SkillCommands {
    List {
        #[arg(long, default_value = ".")]
        workspace: PathBuf,
        #[arg(long, default_value_t = false)]
        include_disabled: bool,
    },
    Draft {
        thread: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long, default_value = ".")]
        workspace: PathBuf,
    },
    Save {
        name: String,
        #[arg(long, value_enum, default_value_t = SkillScopeArg::Project)]
        scope: SkillScopeArg,
        #[arg(long)]
        file: PathBuf,
        #[arg(long, default_value = ".")]
        workspace: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
pub enum MemoryCommands {
    Ask {
        question: String,
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        limit: Option<usize>,
        #[command(flatten)]
        flags: ProviderFlags,
    },
    Organize {
        #[arg(long, default_value_t = false)]
        apply: bool,
        #[arg(long)]
        undo: Option<String>,
        #[arg(long)]
        project: Option<String>,
        #[arg(long, default_value = ".")]
        workspace: PathBuf,
    },
    Commitments {
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        done: Option<String>,
        #[arg(long)]
        snooze: Option<String>,
        #[arg(long, default_value_t = 3)]
        snooze_days: u32,
        #[arg(long, default_value_t = false)]
        include_snoozed: bool,
        #[arg(long, default_value = ".")]
        workspace: PathBuf,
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

    /// Context window of the model, when the server's cannot be discovered.
    #[arg(long, value_name = "TOKENS", value_parser = clap::value_parser!(u64).range(1..))]
    pub context_window: Option<u64>,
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

    /// Use the plain line prompt even when stdin and stdout are terminals.
    #[arg(long, default_value_t = false)]
    pub no_tui: bool,

    #[command(flatten)]
    pub common: ProviderFlags,
}

#[derive(Debug, Clone, Args)]
pub struct ServeArgs {
    #[arg(long, default_value_t = false)]
    pub stdio: bool,

    #[arg(long, default_value = "127.0.0.1:7878")]
    pub ws: String,

    #[arg(long, default_value_t = false)]
    pub allow_remote: bool,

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
        #[arg(long, action = clap::ArgAction::Set)]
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

    #[arg(long)]
    pub max_tokens_per_agent: Option<u64>,

    #[arg(long)]
    pub max_total_steps: Option<usize>,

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
}

#[derive(Debug, Subcommand)]
pub enum ControlCommands {
    Plan(ControlPlanArgs),
    Run(ControlRunArgs),
    Status { session_id: String },
    Cancel { session_id: String },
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
