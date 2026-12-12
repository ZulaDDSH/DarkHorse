export type HarnessConnectionState = "connecting" | "connected" | "disconnected";

export type StudioViewId = "chat" | "swarm" | "diffs" | "approvals" | "connectors";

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
    }
  | {
      kind: "assistant_text";
      item_id: string;
      turn_id: string;
      text: string;
      timestamp: string;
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
    }
  | {
      kind: "system_note";
      item_id: string;
      text: string;
      timestamp: string;
    };

export interface ThreadSummary {
  thread_id: string;
  title?: string | null;
  workspace_dir?: string | null;
  created_at: string;
  updated_at: string;
  turn_count: number;
}

export interface ThreadView {
  summary: ThreadSummary;
  status_label: string;
  active_turn_id?: string | null;
  items: ThreadItem[];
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

export interface ConnectorStatus {
  provider: ProviderKind;
  auth_mode: AuthMode;
  connected: boolean;
  account_label?: string | null;
  model?: string | null;
  error?: string | null;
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
