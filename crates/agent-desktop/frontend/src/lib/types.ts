export type HarnessConnectionState = "connecting" | "connected" | "disconnected";

export type StudioViewId =
  | "chat"
  | "sparky"
  | "swarm"
  | "diffs"
  | "approvals"
  | "connectors"
  | "settings"
  | "memory"
  | "browser"
  | "plugins";

export type FrameStatus =
  | "completed"
  | "streaming"
  | "interrupted"
  | "interrupted_by_restart";

export interface ThreadRecoveryState {
  rehydrated_approvals: number;
  auto_resumed_turns: number;
  interrupted_tools: number;
  summary?: string | null;
}

export type AutoContextLevel = "compact" | "balanced" | "deep" | "max";

export interface AppSettingsState {
  default_model: string;
  auto_context_level: AutoContextLevel;
  auto_compact_threshold_pct: number;
  allow_mid_turn_model_switch: boolean;
  prompt_cache_static_pinned_only: boolean;
  auto_resume_mid_stream_turns: boolean;
  block_auto_rerun_mutating_tools: boolean;
  restore_workspace_on_launch: boolean;
  git_commit_user_only: boolean;
  fork_copy_full_prefix: boolean;
  fork_show_tree_in_sidebar: boolean;
  mcp_auto_connect_on_startup: boolean;
  chat_virtualize_threshold: number;
  chat_show_jump_pills: boolean;
  mute: boolean;
  harness_ws_url: string;
  swarm_max_concurrency: number;
  swarm_max_steps_per_agent: number;
  swarm_max_total_tokens: number;
  swarm_timeout_seconds: number;
  swarm_auto_submodels: boolean;
  swarm_default_team_mode: boolean;
}

export type MemoryScope = "global" | "project";

export type MemoryKind = "note" | "decision" | "voice" | "session_distill" | "commitment";

export type MemoryEdgeKind = "explicit" | "semantic" | "same_project" | "supersedes";

export type CommitmentStatus = "open" | "done" | "snoozed" | "dismissed";

export type CommitmentAction = "done" | "snooze" | "dismiss";

export interface MemoryEntry {
  id: string;
  scope: MemoryScope;
  title: string;
  content: string;
  tags: string[];
  pinned: boolean;
  kind?: MemoryKind;
  project_id?: string | null;
  topic?: string | null;
  links?: string[];
  supersedes?: string | null;
  source_thread_id?: string | null;
  created_at: string;
  updated_at: string;
}

export interface MemoryNote {
  id: string;
  title: string;
  project_id?: string | null;
  topic?: string | null;
  kind: MemoryKind;
  tags: string[];
  links: string[];
  supersedes?: string | null;
  source_thread_id?: string | null;
  pinned: boolean;
  created_at: string;
  updated_at: string;
  body: string;
}

export interface MemorySearchHit {
  entry: MemoryEntry;
  score: number;
  snippet: string;
}

export interface MemoryEdge {
  src_id: string;
  dst_id: string;
  kind: MemoryEdgeKind;
  weight: number;
}

export interface GraphNode {
  id: string;
  title: string;
  project_id?: string | null;
  project_name?: string | null;
  topic?: string | null;
  kind: MemoryKind;
  created_at: string;
  link_count: number;
  pinned: boolean;
}

export interface GraphProject {
  id: string;
  name: string;
  note_count: number;
}

export interface GraphSnapshot {
  nodes: GraphNode[];
  edges: MemoryEdge[];
  projects: GraphProject[];
}

export interface MemoryCitation {
  note_id: string;
  title: string;
  project_name?: string | null;
  created_at: string;
  excerpt: string;
}

export interface MemoryAskResult {
  answer: string;
  citations: MemoryCitation[];
}

export interface OrganizeSuggestion {
  note_id: string;
  title: string;
  current_project_id?: string | null;
  suggested_project_id?: string | null;
  suggested_project_name?: string | null;
  suggested_topic?: string | null;
  suggested_links: string[];
  suggested_supersedes?: string | null;
  reason: string;
}

export interface MemoryOrganizeResult {
  applied: boolean;
  suggestions: OrganizeSuggestion[];
  rollback_snapshot_id?: string | null;
  undone_notes: number;
}

export interface Commitment {
  id: string;
  note_id: string;
  project_id?: string | null;
  text: string;
  due_at?: string | null;
  status: CommitmentStatus;
  snoozed_until?: string | null;
  last_nudged_at?: string | null;
}

export interface MemoryVoiceIngestResult {
  note: MemoryNote;
  transcript: string;
  commitments: Commitment[];
}

export interface BrowserTab {
  id: string;
  title: string;
  url: string;
  is_muted: boolean;
  is_playing_audio: boolean;
}

export interface BrowserTabList {
  tabs: BrowserTab[];
  active_tab_id: string | null;
}

export interface BrowserViewportBounds {
  x: number;
  y: number;
  width: number;
  height: number;
}


export interface DesktopConfig {
  harness_url: string;
  workspace?: string | null;
  spawn_harness: boolean;
}

export interface GoalSummary {
  title: string;
  subtitle: string;
}

export type TaskStatus = "running" | "waiting" | "done" | "failed";

export interface SwarmTaskItem {
  id: string;
  thread_id: string;
  title: string;
  current_action: string;
  agent: string;
  role: string;
  status: TaskStatus;
  updated_at: string;
}

export interface BoardMessage {
  seq: number;
  timestamp: string;
  agent: string;
  role: string;
  text: string;
}

export interface TeamMember {
  id: string;
  name: string;
  role: string;
  thread_id?: string | null;
  model: string;
  state: string;
  current_action: string;
  steps_used: number;
  steps_budget: number;
  tokens_used: number;
  tokens_budget: number;
}

export interface ToolOutputEnvelope {
  exit_code?: number | null;
  duration_ms: number;
  truncated: boolean;
  total_bytes: number;
  total_lines: number;
  stdout: string;
  stderr: string;
}

export type ThreadItem =
  | {
      kind: "user_message";
      item_id: string;
      text: string;
      timestamp: string;
      frame_id?: number | null;
      status?: FrameStatus | string | null;
    }
  | {
      kind: "assistant_text";
      item_id: string;
      turn_id: string;
      text: string;
      timestamp: string;
      frame_id?: number | null;
      status?: FrameStatus | string | null;
    }
  | {
      kind: "tool_call";
      item_id: string;
      turn_id: string;
      tool_name: string;
      arguments: unknown;
      output?: ToolOutputEnvelope | null;
      is_error: boolean;
      completed: boolean;
      timestamp: string;
      frame_id?: number | null;
      status?: FrameStatus | string | null;
    }
  | {
      kind: "system_note";
      item_id: string;
      text: string;
      timestamp: string;
      frame_id?: number | null;
      status?: FrameStatus | string | null;
    };

export interface ThreadSummary {
  thread_id: string;
  title?: string | null;
  workspace_dir?: string | null;
  created_at: string;
  updated_at: string;
  turn_count: number;
  parent_thread_id?: string | null;
  fork_from_frame_id?: string | null;
  active_model?: string | null;
  pending_model?: string | null;
}

export interface ThreadTelemetry {
  context_tokens: number;
  max_context_tokens: number;
  input_tokens: number;
  output_tokens: number;
  cached_input_tokens: number;
  cost_micro_usd?: number | null;
  tool_calls: number;
  total_tool_duration_ms: number;
  context_window?: number | null;
  context_overflowed?: boolean;
}

export interface ActiveGoalState {
  goal_id: string;
  goal: string;
  status: "running" | "reviewing" | "completed" | "stopped" | string;
  iteration: number;
  max_iterations: number;
  last_summary?: string | null;
}

export interface ThreadView {
  summary: ThreadSummary;
  status_label: string;
  active_turn_id?: string | null;
  active_model?: string | null;
  pending_model?: string | null;
  recovery?: ThreadRecoveryState | null;
  active_goal?: ActiveGoalState | null;
  team_mode?: boolean;
  telemetry?: ThreadTelemetry | null;
  items: ThreadItem[];
}

export interface WorkspaceDiffFile {
  path: string;
  status: string;
  staged: boolean;
  untracked: boolean;
  additions: number;
  deletions: number;
  unified_diff: string;
}

export interface ThreadRewindResult {
  thread_id: string;
  frame_id: number;
  restored_files: number;
  truncated_frames: number;
}

export interface DiffEntry {
  id: string;
  path: string;
  status: string;
  unified_diff: string;
  updated_at: string;
}

export type ApprovalKind =
  | "file_write"
  | "shell_command"
  | "network_access"
  | "mcp_tool";

export interface ApprovalRequest {
  id: string;
  kind: ApprovalKind;
  summary: string;
  details: unknown;
  created_at: string;
}

export interface PendingApproval {
  thread_id: string;
  turn_id: string;
  request: ApprovalRequest;
}

export type ApprovalDecision =
  | { decision: "approve_once" }
  | { decision: "approve_for_session" }
  | { decision: "deny"; reason?: string | null };

export type AuthMode = "o_auth" | "api_key" | "cli";

export type ProviderKind =
  | { kind: "anthropic" }
  | { kind: "open_ai" }
  | { kind: "open_ai_compatible" }
  | { kind: "custom"; name: string };

export interface ConnectorAccountSummary { id: string; label: string; auth_mode: AuthMode; active: boolean; model?: string | null; }

export interface ConnectorUsageSummary {
  daily_left_label?: string | null;
  daily_limit_hours?: number | null;
  daily_reset_at?: string | null;
  monthly_left_hours?: number | null;
  monthly_limit_hours?: number | null;
  active_sessions?: number | null;
  active_mins_left?: number | null;
  plan_status?: string | null;
  summary_text?: string | null;
}

export interface ConnectorCliPackageStatus {
  package_name: string;
  binary: string;
  installed_version?: string | null;
  latest_version?: string | null;
  update_available: boolean;
}

export interface ConnectorStatus {
  provider: ProviderKind;
  auth_mode: AuthMode;
  connected: boolean;
  account_label?: string | null;
  model?: string | null;
  error?: string | null;
  accounts?: ConnectorAccountSummary[];
  active_account_id?: string | null;
  usage?: ConnectorUsageSummary | null;
  available_models?: string[];
  cli_package?: ConnectorCliPackageStatus | null;
}

export type McpTransport =
  | {
      transport: "stdio";
      command: string;
      args: string[];
      env: Record<string, string>;
    }
  | {
      transport: "streamable_http";
      url: string;
      headers: Record<string, string>;
    };

export interface McpServerConfig {
  name: string;
  enabled: boolean;
  transport: McpTransport;
}

export type ThreadRole = "master" | "worker";
export type SessionStatus =
  | "planning"
  | "running"
  | "verifying"
  | "completed"
  | "failed"
  | "cancelled";
export type WorkerRole = "scout" | "coder" | "verifier";
export type DagTaskStatus = "pending" | "running" | "succeeded" | "failed" | "skipped";

export type TaskScope =
  | { scope: "read_only"; allowed_paths: string[] }
  | { scope: "workspace"; root: string }
  | { scope: "worktree"; path: string; branch: string };

export interface TaskNode {
  id: string;
  title: string;
  objective: string;
  role: WorkerRole;
  scope: TaskScope;
  depends_on: string[];
  target?: string | null;
  token_budget: number;
  status: DagTaskStatus;
}

export interface TaskDag {
  nodes: TaskNode[];
}

export interface SessionBudget {
  max_total_tokens: number;
  tokens_used: number;
  max_steps: number;
  steps_used: number;
  max_concurrency: number;
}

export interface WorkerMapping {
  task_id: string;
  path: string;
  branch: string;
}

export interface BaselineSandbox {
  workspace_root: string;
  read_only: boolean;
  allow_network: boolean;
  allowed_commands: string[];
  denied_commands: string[];
}

export interface Project {
  id: string;
  name: string;
  workspace_root: string;
  rules_files: string[];
  mcp_servers: McpServerConfig[];
  sandbox: BaselineSandbox;
  created_at: string;
  updated_at: string;
}

export interface Session {
  id: string;
  project_id: string;
  title: string;
  workstream: string;
  status: SessionStatus;
  task_dag: TaskDag;
  worktrees: WorkerMapping[];
  budget: SessionBudget;
  created_at: string;
  updated_at: string;
}

export interface ThreadInfo {
  id: string;
  project_id: string;
  session_id: string;
  role: ThreadRole;
  title: string;
  task_id?: string | null;
  parent_thread_id?: string | null;
  fork_from_frame_id?: string | null;
  active_model?: string | null;
  pending_model?: string | null;
  created_at: string;
  updated_at: string;
  turn_count: number;
}

export interface SessionView {
  session: Session;
  threads: ThreadInfo[];
}

export interface ProjectView {
  project: Project;
  sessions: SessionView[];
}

export interface HierarchySnapshotResult {
  projects: ProjectView[];
}

export interface HealthResponse {
  status: string;
  version: string;
  harness_url: string;
  harness_connected: boolean;
  harness_status: HarnessConnectionState;
  last_error?: string | null;
  workspace?: string | null;
  uptime_secs: number;
}

export type AccessMode = "read_only" | "workspace_write" | "full_access";

export interface ModelUsageEntry {
  model: string;
  input_tokens: number;
  output_tokens: number;
  cached_input_tokens: number;
  requests: number;
  cost_micro_usd: number;
  last_used_at: string;
}

export interface StudioSnapshot {
  harness_url: string;
  harness_connected: boolean;
  harness_status: HarnessConnectionState;
  last_error?: string | null;
  workspace?: string | null;
  goal: GoalSummary;
  threads: ThreadView[];
  tasks: SwarmTaskItem[];
  board_messages: BoardMessage[];
  members: TeamMember[];
  pending_approvals: PendingApproval[];
  connectors: ConnectorStatus[];
  mcp_servers: McpServerConfig[];
  diffs: DiffEntry[];
  plan_markdown: string;
  hierarchy: HierarchySnapshotResult;
  recovery_summary?: ThreadRecoveryState | null;
  access_mode?: AccessMode;
  model_usage?: ModelUsageEntry[];
}

export interface JsonRpcError {
  code: number;
  message: string;
  data?: unknown;
}

export interface JsonRpcResponse {
  jsonrpc: string;
  id?: string | null;
  result?: unknown;
  error?: JsonRpcError | null;
}

export type PluginKind = "skill_pack" | "mcp_bundle" | "wasm_tool";

export type PluginMcpTransport = "stdio" | "http";

export interface PluginCapabilities {
  fs_read: string[];
  fs_write: string[];
  network_hosts: string[];
  shell: boolean;
  env_vars: string[];
}

export interface SkillPackSpec {
  instructions: string[];
  templates: string[];
}

export interface McpBundleSpec {
  command: string;
  args: string[];
  transport: PluginMcpTransport;
}

export interface PluginManifest {
  schema_version: number;
  id: string;
  name: string;
  version: string;
  kind: PluginKind;
  description: string;
  author: string;
  license: string;
  homepage?: string | null;
  min_darkhorse_version: string;
  tags: string[];
  capabilities: PluginCapabilities;
  skill_pack?: SkillPackSpec | null;
  mcp_bundle?: McpBundleSpec | null;
}

export interface RegistryPluginEntry {
  manifest: PluginManifest;
  relative_path: string;
  installed: boolean;
  enabled: boolean;
}

export interface InstalledPluginInfo {
  manifest: PluginManifest;
  enabled: boolean;
  install_dir: string;
  installed_at: string;
  source_registry?: string | null;
}

export interface PluginRegistrySyncResult {
  registry_url: string;
  plugin_count: number;
  synced_at: string;
}

export interface PluginListAvailableResult {
  plugins: RegistryPluginEntry[];
}

export interface PluginListInstalledResult {
  plugins: InstalledPluginInfo[];
}

export interface PluginInstallResult {
  plugin: InstalledPluginInfo;
}

export interface PluginUninstallResult {
  plugin_id: string;
  removed: boolean;
}

export interface PluginSetEnabledResult {
  plugin: InstalledPluginInfo;
}

export interface HookConfig {
  id: string;
  name: string;
  event: string;
  matcher?: string | null;
  command: string;
  enabled: boolean;
  source: string;
  source_path?: string | null;
  description?: string | null;
}

export type ScheduleTarget = "thread" | "auto_kanban";

export interface ScheduledJob {
  id: string;
  name: string;
  project_id: string;
  cron: string;
  prompt: string;
  target: ScheduleTarget;
  enabled: boolean;
  last_run_at?: string | null;
  next_run_at?: string | null;
}

export type ExecutionBackendConfig =
  | { kind: "local" }
  | { kind: "container"; runtime: string; image: string; allow_network: boolean }
  | {
      kind: "ssh";
      host: string;
      user?: string | null;
      port?: number | null;
      identity_file?: string | null;
      remote_workspace: string;
    };

export interface ProfileStatusSummary {
  active: string;
  profiles: string[];
  execution_backend: ExecutionBackendConfig;
}

export type SkillScope = "global" | "project" | "plugin";

export interface SkillSummary {
  name: string;
  description: string;
  scope: SkillScope;
  triggers: string[];
  tags: string[];
  allowed_tools: string[];
  enabled: boolean;
  path: string;
}

export interface SkillDraft {
  name: string;
  description: string;
  triggers: string[];
  tags: string[];
  allowed_tools: string[];
  markdown: string;
}

export type BoardColumn = "pending" | "auto" | "in_progress" | "in_testing" | "completed";

export interface VerificationGateResult {
  label: string;
  passed: boolean;
  exit_code?: number | null;
  duration_ms: number;
  output?: string | null;
}

export interface ImplementationSummary {
  summary: string;
  files_touched: string[];
  verification_results: VerificationGateResult[];
}

export interface BoardCard {
  id: string;
  project_id: string;
  parent_card_id?: string | null;
  title: string;
  description: string;
  column: BoardColumn;
  plan?: string | null;
  implementation_summary?: ImplementationSummary | null;
  assigned_thread_id?: string | null;
  worktree_branch?: string | null;
  worktree_diff?: string | null;
  rejection_reason?: string | null;
  created_at: string;
  updated_at: string;
}

export type BudgetEnforcementMode = "notify" | "pause" | "stop";

export interface ProviderBudgetLimit {
  provider: string;
  max_tokens?: number | null;
  max_usd?: number | null;
  warn_pct: number;
  mode: BudgetEnforcementMode;
}

export interface ProviderQuotaSnapshot {
  provider: string;
  date_utc: string;
  used_tokens: number;
  used_micro_usd: number;
  max_tokens?: number | null;
  max_usd?: number | null;
  warn_pct: number;
  mode: BudgetEnforcementMode;
  pct_used: number;
  warning_emitted: boolean;
  paused: boolean;
  paused_acknowledged: boolean;
}

export interface NotificationPreferences {
  enabled: boolean;
  on_approval_needed: boolean;
  on_card_in_testing: boolean;
  on_quota_or_stall: boolean;
}
