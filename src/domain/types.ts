export type RuntimeStatus = "online" | "offline" | "not_found";
export type RunMode = "auto" | "plan" | "agent";
export type PlanActionKind = "approve" | "refine" | "reject";
export type RunStatus = "queued" | "running" | "completed" | "failed" | "stopped";
export type ResourceKind = "skill" | "mcp";

export interface Project {
  id: string;
  name: string;
  note: string;
  workspaceCount: number;
  createdAt: string;
  openedAt: string;
  /** 归档时间；为空表示未归档。 */
  archivedAt?: string | null;
}

export interface Workspace {
  id: string;
  projectId: string;
  sessionId?: string | null;
  sourceWorkspaceId?: string | null;
  name: string;
  kind: "git" | "folder";
  sourcePath: string;
  workPath: string;
  branch: string | null;
  isolationMode: "worktree" | "copy" | "direct";
  createdAt: string;
}

export interface WorkspaceCandidate {
  path: string;
  name: string;
  kind: "git" | "folder";
  branches: string[];
  currentBranch: string | null;
}

export interface FileEntry {
  name: string;
  path: string;
  isDirectory: boolean;
  depth: number;
  symlinkTarget?: string;
  mtime?: number;
  size?: number;
  readonly?: boolean;
}

export interface FileContent {
  workspaceId: string;
  path: string;
  content: string;
  language: string;
  size: number;
  readOnly: boolean;
  media?: "" | "image" | "audio" | "video";
}

export interface GitFileStatus {
  path: string;
  indexStatus: string;
  worktreeStatus: string;
  staged: boolean;
}

export interface GitIndexFile {
  inRepo: boolean;
  tracked: boolean;
  binary: boolean;
  content: string;
}

export interface GitLineBlame {
  committed: boolean;
  hash: string;
  authorName: string;
  authorEmail: string;
  authorTime: number;
  subject: string;
  /** 这个提交之前最后一次改动该文件的提交；没有则为空串。 */
  previous: string;
}

export interface GitHistoryItem {
  hash: string;
  parents: string[];
  subject: string;
  author: string;
  committedAt: string;
  refs: string[];
}

export interface GitHistoryPage {
  items: GitHistoryItem[];
  hasMore: boolean;
}

export interface GitCompareRefs {
  ahead: number;
  behind: number;
  files: number;
}

export interface GitCommitFile {
  path: string;
  status: string;
}

export interface GitRepositoryStatus {
  workspaceId: string;
  name: string;
  path: string;
  branch: string;
  upstream: string | null;
  ahead: number;
  behind: number;
  hasRemote: boolean;
  merging: boolean;
  /** 合并或压合进行中时，git 准备好的提交说明；没有则为空字符串。 */
  commitMessage: string;
  changes: GitFileStatus[];
  branches: string[];
  remoteBranches: string[];
}

export interface GitCommitInput {
  workspaceId: string;
  message: string;
}

export interface Runtime {
  id: string;
  name: string;
  provider: string;
  command: string;
  args: string[];
  path: string | null;
  version: string | null;
  status: RuntimeStatus;
  maxConcurrent: number;
  protocol?: string;
  apiUrl?: string;
  models?: string[];
  kind?: "builtin" | "profile" | "gateway" | string;
  description?: string;
  /** 旧后端没有这一项时按「只支持 auto / agent」处理 */
  capabilities?: RuntimeCapabilities;
}

export interface RuntimeCapabilities {
  requestedModes: RunMode[];
  autoPlan?: boolean;
  observableModeChanges: boolean;
  interactiveModeSwitch: boolean;
  structuredPlan: boolean;
  nativeSubagents: boolean;
  nestedSubagents: boolean;
  /** i18n key（如 runtimeNoNativePlan / acpModesUnknown），也可能是后端给的中文短句 */
  planUnsupportedReason?: string;
}

export interface CustomRuntimeInput {
  id?: string;
  name: string;
  command: string;
  args: string[];
  maxConcurrent: number;
  provider?: string;
  protocol?: string;
  apiUrl?: string;
  apiKey?: string;
  models?: string[];
  env?: Record<string, string>;
  kind?: "profile" | "gateway" | string;
  description?: string;
  wireApi?: string;
  apiFormat?: string;
  keyStyle?: string;
  gatewayOptions?: GatewayOptions;
}

export interface GatewayOptions {
  compatibilityMode: "auto" | "generic" | "openai" | "codex_oauth" | "xai" | "moonshot" | "opencode" | "openrouter" | "gemini";
  fullUrl: boolean;
  customUserAgent: string;
  customHeaders: Record<string, string>;
  reasoningEffort: "auto" | "low" | "medium" | "high" | "xhigh" | "max";
  promptCache: boolean;
}

export interface CustomRuntimeForm {
  id: string;
  name: string;
  command: string;
  args: string[];
  maxConcurrent: number;
  provider: string;
  protocol: string;
  apiUrl: string;
  apiKey: string;
  models: string[];
  env: Record<string, string>;
  kind: string;
  description: string;
  wireApi: string;
  apiFormat: string;
  keyStyle: string;
  gatewayOptions: GatewayOptions;
  hasApiKey: boolean;
}

export interface Agent {
  id: string;
  name: string;
  avatar: string;
  description: string;
  instructions: string;
  runtimeId: string;
  model: string;
  maxConcurrentTasks: number;
  skillIds: string[];
  mcpIds: string[];
  systemKey?: string | null;
  systemInstructions?: string | null;
}

export function isMiku(agent: Pick<Agent, "id" | "systemKey">): boolean {
  return agent.systemKey === "miku";
}

export interface Squad {
  id: string;
  name: string;
  description: string;
  /** 处理分配给该小队的任务时，注入到队长 prompt。 */
  instructions: string;
  leaderAgentId: string;
  memberAgentIds: string[];
}

export interface ChatSession {
  id: string;
  projectId: string | null;
  /** 会话关联的全部需求；projectId 保留为首项兼容值。 */
  projectIds?: string[];
  title: string;
  targetType: "agent" | "squad";
  targetId: string;
  createdAt: string;
  updatedAt: string;
  defaultMode?: RunMode;
  /** 最近一次已结束 run 的执行者；需求列表空闲态用，不依赖内存 runStates */
  lastRunAgentId?: string | null;
  lastRunAt?: string | null;
  /** 由远程设备创建时的设备名 */
  originDevice?: string | null;
  /** 通过 CLI 创建的对话 */
  createdByCli?: boolean;
}

export type TaskStatus =
  | "backlog"
  | "todo"
  | "in_progress"
  | "done"
  | "blocked"
  | "cancelled";

export type TaskResultKind = "success" | "failed" | "stopped";

export type TaskReview = "pending" | "seen";

export interface TaskChangedFile {
  workspaceId: string;
  filePath: string;
}

export interface Task {
  id: string;
  sessionId: string;
  title: string;
  description: string;
  agentId: string;
  status: TaskStatus;
  createdAt: string;
  updatedAt: string;
  parentTaskId?: string | null;
  /** 派活来源会话。子任务的运行也算在这个会话上。 */
  originSessionId?: string | null;
  /** 创建这条任务的智能体。没有则是用户建的。 */
  originAgentId?: string | null;
  labels?: string[];
  defaultMode?: RunMode;
  resultRunId?: string | null;
  resultKind?: TaskResultKind | null;
  resultReason?: string;
  changedFileCount?: number;
  changedFiles?: TaskChangedFile[];
  review?: TaskReview | null;
  /** 归档时间。有值时任务列表不再展示。 */
  archivedAt?: string | null;
}

export interface TaskInput {
  title: string;
  description: string;
  agentId: string;
  projectId?: string | null;
  projectIds?: string[];
  status?: TaskStatus;
  sourceSessionId?: string | null;
  parentTaskId?: string | null;
  /** 第一轮的模式；创建入口只允许 auto / plan */
  requestedMode?: Extract<RunMode, "auto" | "plan">;
}

export interface TaskRunRecord {
  id: string;
  agentId: string;
  runtimeId: string;
  status: string;
  assignment: string;
  createdAt: string;
}

export interface EditorSelectionContext {
  id: string;
  workspaceId: string;
  path: string;
  startLine: number;
  endLine: number;
  text: string;
  isDirectory?: boolean;
  source?: "terminal";
}

export interface FeishuRecipientInput {
  installationId: string;
  openId: string;
}

export interface FeishuSendView {
  id: string;
  actorRunId: string;
  label: string;
  installationName: string;
  text: string;
  status: string;
  error?: string | null;
  inboxSessionId?: string | null;
  revoked: boolean;
  resendable: boolean;
}

export interface FeishuContact {
  installationId: string;
  installationName: string;
  openId: string;
  displayName?: string | null;
  note?: string | null;
  sessionId?: string | null;
  sessionTitle?: string | null;
  pairedAt: string;
  activeAt?: string | null;
}

export interface ChatMessage {
  id: string;
  sessionId: string;
  turnId?: string | null;
  role: "user" | "assistant" | "system";
  content: string;
  runId: string | null;
  agentId?: string | null;
  audienceType?: "user" | "agent" | null;
  audienceId?: string | null;
  targetType?: "agent" | "squad" | null;
  targetId?: string | null;
  failureReason: string | null;
  elapsedMs: number | null;
  messageKind: "message" | "no_response" | "assignment" | "channel_outbound" | "card_note" | "delegation";
  feishuSends?: FeishuSendView[];
  quickActions: QuickAction[];
  timeline: TimelineItem[];
  truncatedBefore?: number;
  attachments: MessageAttachment[];
  createdAt: string;
  feedback?: "up" | "down" | null;
  sourceType?: string | null;
  sourceMeta?: Record<string, unknown> | null;
  usage?: {
    inputTokens: number;
    outputTokens: number;
    cacheReadTokens: number;
    cacheWriteTokens: number;
  } | null;
  /** 用户消息发送时选的模式 */
  requestedMode?: RunMode | null;
  /** 助手消息对应运行的实际模式 */
  runMode?: RunMode | null;
}

export type TimelineItemType =
  | "text"
  | "thinking"
  | "tool_use"
  | "tool_result"
  | "error"
  | "plan"
  | "permission"
  | "mode_change"
  | "todo"
  | "agent_start"
  | "agent_end"
  | "plan_action";

export interface TimelineItem {
  seq: number;
  eventType: TimelineItemType;
  callId: string | null;
  tool: string | null;
  content: string | null;
  input: Record<string, unknown> | null;
  output: string | null;
  createdAt: string;
  replacesFinalText?: boolean;
  parentCallId?: string | null;
  status?: string | null;
  /** MCP 工具的原始 CallToolResult（content / structuredContent / isError），MCP Apps 推给页面 */
  outputJson?: unknown;
}

export interface PlanActionInput {
  sessionId: string;
  planRunId: string;
  planId: string;
  revision: number;
  action: PlanActionKind;
  feedback?: string;
}

export interface PlanActionResult {
  messages: ChatMessage[];
  duplicated: boolean;
}

export interface QuickAction {
  label: string;
  prompt: string;
  primary: boolean;
  /** 结构化动作（如 workflow.gate）；有它时前端执行动作而不是发送 prompt */
  action?: Record<string, unknown> | null;
}

export interface MessageAttachment {
  id: string;
  name: string;
  path: string;
  mimeType: string;
  size: number;
}

export interface MessageAttachmentInput {
  name: string;
  path: string;
  mimeType: string;
  size: number;
}

/** 前端可声明的消息来源；后端只放行 genui（界面块提交） */
export interface MessageSourceInput {
  sourceType: "genui";
  meta: Record<string, unknown>;
}

/** 输入框上方排队消息；落库后刷新 / 重启可恢复 */
export interface PersistedQueuedMessage {
  id: string;
  sessionId: string;
  content: string;
  attachments: MessageAttachmentInput[];
  requestedMode?: RunMode;
  priority?: boolean;
  immediate?: boolean;
  source?: MessageSourceInput;
  feishuRecipients?: FeishuRecipientInput[];
  createdAt: string;
}

/** 会话里的一个 Canvas 实例（方案 §5.3）。URL 不入库，由 ensureCanvasHosted 懒托管时给出 */
export interface CanvasInstance {
  instanceId: string;
  sessionId: string;
  canvasId: string;
  title: string;
  /** 智能体用 `multara canvas status` 写的状态文案 */
  status: string;
  input: unknown;
  hasContext: boolean;
  createdByAgent: string | null;
  /** 关标签只改这个；实例和服务都保留 */
  visible: boolean;
  /** 固定到所有会话：别的会话的列表里也出现，sessionId 仍是原会话 */
  pinned?: boolean;
  /** session：会话里临时写的；workspace：仓库里 .multara/canvases/ 的 */
  scope?: "session" | "workspace";
  createdAt: string;
  updatedAt: string;
}

/** 已注册、无必填输入、本会话还没开的定义（「添加上下文 → Canvas...」的「可打开」组） */
export interface CanvasDefinition {
  canvasId: string;
  title: string;
  description: string;
  scope?: "session" | "workspace";
  workspaceId?: string;
}

export interface CanvasListing {
  enabled: boolean;
  instances: CanvasInstance[];
  available: CanvasDefinition[];
}

export interface AgentRun {
  id: string;
  sessionId: string;
  agentId: string;
  runtimeId: string;
  parentRunId: string | null;
  assignment: string;
  status: RunStatus;
  createdAt: string;
}

export interface RunEvent {
  runId: string;
  sessionId: string;
  agentId: string;
  status: RunStatus;
  chunk: string | null;
  error: string | null;
  timelineItem: TimelineItem | null;
  replacesFinalText?: boolean;
  elapsedMs: number | null;
  eventKind?: string | null;
  messageId?: string | null;
  filePath?: string | null;
  snapshotContent?: string | null;
  /** 快照时文件不存在。空文件为 false。 */
  snapshotAbsent?: boolean | null;
  affectedFile?: string | null;
  workspaceId?: string | null;
  /** 还没有输出前，运行走到了哪一步。eventKind 为 "phase" 的事件只带这个。 */
  phase?: RunPhase | null;
  /** 前端收到该事件的时间，不来自后端。用来判断运行时是否长时间没有输出。 */
  lastEventAtMs?: number;
}

/** 运行在出第一条输出前的阶段，和后端 executor 的 phase_key 一一对应。 */
export type RunPhase = "preparing" | "spawning" | "connecting" | "resuming" | "creating" | "awaiting";

export interface GlobalResource {
  id: string;
  kind: ResourceKind;
  owner: string;
  /** global 或 workspace。 */
  scope: "global" | "workspace";
  /** 来源显示名，例如 Claude Code 或 项目名 · .github/skills。 */
  sourceLabel: string;
  name: string;
  description: string;
  sourcePath: string;
  enabled: boolean;
  /** 技能取 SKILL.md 的修改时间，MCP 取配置文件的修改时间。 */
  updatedAt: string;
  /** MCP 传输：stdio 本地命令，http / sse 远程。技能为空。 */
  transport: "" | "stdio" | "http" | "sse";
  /** 命令或 URL，不含密钥。 */
  summary: string;
  needsAuth: boolean;
  /** ready | needs_auth | needs_input | disabled | incomplete。技能为空。 */
  configStatus: "" | "ready" | "needs_auth" | "needs_input" | "disabled" | "incomplete";
}

export interface ResourceSource {
  owner: string;
  kind: ResourceKind;
  label: string;
  scope: "global" | "workspace";
  path: string;
  exists: boolean;
}

export interface PromptFile {
  path: string;
  name: string;
  description: string;
  sourceLabel: string;
}

export interface CatalogItem {
  kind: ResourceKind;
  id: string;
  name: string;
  description: string;
  source: string;
  url: string;
  install: string;
}

export interface McpInput {
  name: string;
  previousName?: string;
  owner?: string;
  transport: "stdio" | "http" | "sse";
  command: string;
  cwd?: string;
  envFile?: string;
  args: string[];
  url: string;
  envText: string;
  headersText: string;
  needsAuth: boolean;
  enabled: boolean;
}

export interface McpForm extends McpInput {
  owner: string;
}

export interface McpInputs {
  ids: string[];
  values: Record<string, string>;
}

export interface McpCapability {
  name: string;
  title: string;
  description: string;
  uri: string;
}

export interface McpProbe {
  ok: boolean;
  status: string;
  serverName: string;
  serverVersion: string;
  protocolVersion: string;
  instructions: string;
  tools: McpCapability[];
  resources: McpCapability[];
  prompts: McpCapability[];
  log: string;
  error: string;
  durationMs: number;
  missingInputs: string[];
}

export interface McpToolsCacheEntry {
  id: string;
  owner: string;
  name: string;
  probe: McpProbe;
  updatedAtMs: number;
}

export interface McpToolsCacheEntry {
  id: string;
  owner: string;
  name: string;
  probe: McpProbe;
  updatedAtMs: number;
}

export interface DashboardStats {
  running: number;
  queued: number;
  completedToday: number;
  failedToday: number;
}

export interface Automation {
  id: string;
  name: string;
  projectId: string | null;
  targetType: "agent" | "squad" | "workflow";
  targetId: string;
  prompt: string;
  /** 目标为工作流时的入参映射（JSON 模板，可用 {{ payload }} / {{ prompt }}） */
  inputsTemplate: string;
  triggerType: "manual" | "schedule" | "webhook" | "api";
  intervalMinutes: number | null;
  eventName: string | null;
  enabled: boolean;
  lastRunAt: string | null;
  createdAt: string;
  triggerId: string | null;
  cronExpression: string | null;
  timezone: string | null;
  nextRunAt: string | null;
  webhookToken: string | null;
  lastRunStatus: string | null;
}

export type AutomationInput = Omit<
  Automation,
  "id" | "lastRunAt" | "createdAt" | "triggerId" | "nextRunAt" | "webhookToken" | "lastRunStatus"
> & { id?: string; signingSecret?: string | null };

export interface AutomationRun {
  id: string;
  automationId: string;
  source: "schedule" | "manual" | "webhook" | "api";
  status: "pending" | "running" | "skipped" | "completed" | "failed";
  plannedAt: string | null;
  triggeredAt: string;
  completedAt: string | null;
  failureReason: string | null;
  reasonCode: string | null;
}

export interface WebhookDelivery {
  id: string;
  dedupeKey: string;
  event: string | null;
  status: "queued" | "dispatched" | "rejected" | "ignored" | "failed";
  automationRunId: string | null;
  reasonCode: string | null;
  createdAt: string;
}

export interface StatisticGroup {
  /** 按智能体分组时为 agent id，用来取头像 */
  id?: string;
  name: string;
  total: number;
  completed: number;
  failed: number;
  seconds: number;
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens: number;
  cacheWriteTokens: number;
  costUsd: number;
}

export interface UsageDay {
  date: string;
  total: number;
  failed: number;
  seconds: number;
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens: number;
  cacheWriteTokens: number;
  costUsd: number;
}

export interface RunStatistics {
  total: number;
  completed: number;
  failed: number;
  stopped: number;
  successRate: number;
  averageDurationSeconds: number;
  totalSeconds: number;
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens: number;
  cacheWriteTokens: number;
  costUsd: number;
  daily: UsageDay[];
  byRuntime: StatisticGroup[];
  byAgent: StatisticGroup[];
}

export interface AgentActivityRecord {
  id: string;
  status: string;
  assignment: string;
  createdAt: string;
  completedAt: string | null;
  sessionId: string;
  sessionTitle: string;
  taskId: string | null;
  projectId: string | null;
}

export interface InboxItem {
  id: string;
  sessionId: string;
  projectId: string | null;
  taskId: string | null;
  title: string;
  preview: string;
  status: "completed" | "failed" | "stopped" | string;
  read: boolean;
  readMessageId: string | null;
  unreadCount: number;
  createdAt: string;
  archivedAt?: string | null;
  /** feishu / lark。渠道会话才有。 */
  channelType?: string | null;
  /** 最近一条用户提问。只用于收件箱列表。 */
  prompt?: string | null;
  /** 集成会话的人名、群名或备注。只用于收件箱列表。 */
  channelLabel?: string | null;
}

export interface InboxInput {
  sessionId: string;
  projectId?: string | null;
  taskId?: string | null;
  title: string;
  preview: string;
  status: string;
}

export interface BootstrapData {
  projects: Project[];
  workspaces: Workspace[];
  runtimes: Runtime[];
  agents: Agent[];
  squads: Squad[];
  sessions: ChatSession[];
  tasks: Task[];
  resources: GlobalResource[];
  stats: DashboardStats;
  automations: Automation[];
  inbox: InboxItem[];
  settings: Record<string, string>;
  /** 进行中的冲突合并（每个对应一个专属临时 Worktree 和一个聊天会话） */
  mergeSessions?: MergeSession[];
}

export interface MergeSession {
  id: string;
  projectId: string;
  /** 解决冲突用的聊天会话 */
  sessionId: string;
  /** 临时合并 Worktree 对应的工作区 */
  workspaceId: string;
  /** 发起合并的原工作区 */
  sourceWorkspaceId: string;
  sourceLabel: string;
  targetBranch: string;
  targetRemote?: string | null;
  push: boolean;
  conflicts: string[];
  createdAt: string;
}

export interface MergePreview {
  sourceLabel: string;
  sourceCommit: string;
  /** 有未提交改动。合并和回到原来的工作区都会因此失败。 */
  dirty: boolean;
  /** 相对上游还没推送的提交数。 */
  unpushed: number;
  /** 有远程，但当前分支还没设置上游。 */
  missingUpstream: boolean;
  hasRemote: boolean;
  /** Worktree 创建时的来源分支 */
  origin?: { baseRef: string; baseCommit: string; commits: number; files: number } | null;
  target?: {
    branch: string;
    remote?: string | null;
    display: string;
    exists: boolean;
    hasRemoteBranch: boolean;
    commits: number;
    files: number;
    /** fast_forward / merge / conflict / up_to_date / missing */
    plan: string;
    targetAhead: number;
    conflictFiles: string[];
    checkedOutAt?: string | null;
  } | null;
}

export interface MergeIntoResult {
  status: "up_to_date" | "merged" | "conflict";
  sourceLabel: string;
  targetDisplay: string;
  commit?: string | null;
  fastForward: boolean;
  pushed: boolean;
  localUpdated: boolean;
  notes: string[];
  conflicts: string[];
  mergeSession?: MergeSession | null;
  session?: ChatSession | null;
  workspace?: Workspace | null;
}

export interface MergePullResult {
  status: "up_to_date" | "updated" | "conflict";
  conflicts: string[];
}

export interface MergeFinishResult {
  commit: string;
  sourceLabel: string;
  targetDisplay: string;
  pushed: boolean;
  localUpdated: boolean;
  notes: string[];
}

export type ChannelType =
  | "feishu"
  | "lark"
  | "slack"
  | "dingtalk"
  | "wecom"
  | "telegram"
  | "weixin"
  | "qq";
export type ChannelStatus = "connected" | "connecting" | "disconnected" | "error";

export interface ChannelInstallation {
  id: string;
  channelType: ChannelType;
  name: string;
  /** @deprecated 改由授权用户各自配置；列表接口仍可能带回历史值 */
  targetType?: "agent" | "squad" | string;
  /** @deprecated 同上 */
  targetId?: string;
  projectId?: string | null;
  appId: string;
  region: "feishu" | "lark";
  botName?: string | null;
  botAvatar?: string | null;
  botOpenId?: string | null;
  groupEnabled: boolean;
  pairingCode: string;
  pairingRequired?: boolean;
  defaultTargetType?: string | null;
  defaultTargetId?: string | null;
  defaultGrant?: import("./channel-grant").ChannelGrant;
  enabled: boolean;
  status: ChannelStatus;
  lastError?: string | null;
  hasSecret: boolean;
}

export interface ChannelInstallationInput {
  id?: string;
  name: string;
  channelType: ChannelType;
  projectId?: string | null;
  appId: string;
  appSecret?: string;
  /** Slack App-level Token（xapp-） */
  appToken?: string;
  region?: "feishu" | "lark";
  groupEnabled: boolean;
  enabled: boolean;
}

export interface ChannelGroup {
  chatId: string;
  displayName?: string | null;
  createdAt: string;
  note?: string | null;
  targetType?: "agent" | "squad" | null;
  targetId?: string | null;
  permissions?: import("./channel-grant").ChannelGrant | null;
}

export interface ChannelUser {
  channelUserId: string;
  displayName?: string | null;
  role: string;
  /** 没拿到姓名的原因（如缺少飞书通讯录权限） */
  nameError?: string | null;
  /** 授权（配对成功）时间，ISO 字符串 */
  createdAt: string;
  note?: string | null;
  /** 该用户绑定的智能体或小队；未设置为空 */
  targetType?: "agent" | "squad" | null;
  targetId?: string | null;
  permissions?: import("./channel-grant").ChannelGrant;
}
