use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RunMode {
    #[default]
    Auto,
    Plan,
    Agent,
}

impl RunMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Plan => "plan",
            Self::Agent => "agent",
        }
    }
}

impl std::str::FromStr for RunMode {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "auto" | "" => Ok(Self::Auto),
            "plan" => Ok(Self::Plan),
            "agent" => Ok(Self::Agent),
            _ => Err(tr!("无效运行模式：{value}", value = value)),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeCapabilities {
    pub requested_modes: Vec<RunMode>,
    pub auto_plan: bool,
    pub observable_mode_changes: bool,
    pub interactive_mode_switch: bool,
    pub structured_plan: bool,
    pub native_subagents: bool,
    pub nested_subagents: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_unsupported_reason: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub note: String,
    pub workspace_count: u32,
    pub created_at: String,
    pub opened_at: String,
    pub archived_at: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub id: String,
    pub project_id: String,
    pub session_id: Option<String>,
    pub source_workspace_id: Option<String>,
    pub name: String,
    pub kind: &'static str,
    pub source_path: String,
    pub work_path: String,
    pub branch: Option<String>,
    pub isolation_mode: &'static str,
    pub created_at: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceCandidate {
    pub path: String,
    pub name: String,
    pub kind: &'static str,
    pub branches: Vec<String>,
    pub current_branch: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub is_directory: bool,
    pub depth: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symlink_target: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileContent {
    pub workspace_id: String,
    pub path: String,
    pub content: String,
    pub language: String,
    pub size: u64,
    pub read_only: bool,
    /// 空字符串表示文本。image / audio / video 时 content 是 data URL，只读预览。
    #[serde(default)]
    pub media: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitFileStatus {
    pub path: String,
    pub index_status: String,
    pub worktree_status: String,
    pub staged: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitIndexFile {
    pub in_repo: bool,
    pub tracked: bool,
    pub binary: bool,
    pub content: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitLineBlame {
    pub committed: bool,
    pub hash: String,
    pub author_name: String,
    pub author_email: String,
    pub author_time: i64,
    pub subject: String,
    /// 这个提交之前最后一次改动该文件的提交（porcelain 的 `previous` 行）；没有则为空。
    pub previous: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHistoryItem {
    pub hash: String,
    pub parents: Vec<String>,
    pub subject: String,
    pub author: String,
    pub committed_at: String,
    pub refs: Vec<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHistoryPage {
    pub items: Vec<GitHistoryItem>,
    pub has_more: bool,
}

/// 比较两个引用：ahead / behind 提交数与变更文件数（对齐 GitLens Compare）。
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCompareRefs {
    pub ahead: u32,
    pub behind: u32,
    pub files: u32,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitFile {
    pub path: String,
    pub status: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitRepositoryStatus {
    pub workspace_id: String,
    pub name: String,
    pub path: String,
    pub branch: String,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub has_remote: bool,
    pub merging: bool,
    /// 合并或压合进行中时，git 写在 MERGE_MSG / SQUASH_MSG 里的提交说明（已去掉 # 注释）。
    pub commit_message: String,
    pub changes: Vec<GitFileStatus>,
    pub branches: Vec<String>,
    pub remote_branches: Vec<String>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitInput {
    pub workspace_id: String,
    pub message: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Runtime {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub command: String,
    pub args: Vec<String>,
    pub path: Option<String>,
    pub version: Option<String>,
    pub status: &'static str,
    pub max_concurrent: u8,
    #[serde(default)]
    pub protocol: String,
    #[serde(default)]
    pub api_url: String,
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub description: String,
    pub capabilities: RuntimeCapabilities,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomRuntimeInput {
    pub id: Option<String>,
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub max_concurrent: u8,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub protocol: String,
    #[serde(default)]
    pub api_url: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default)]
    pub env: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub wire_api: String,
    #[serde(default)]
    pub api_format: String,
    #[serde(default)]
    pub key_style: String,
    #[serde(default)]
    pub gateway_options: GatewayOptions,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayOptions {
    #[serde(default)]
    pub compatibility_mode: String,
    #[serde(default)]
    pub full_url: bool,
    #[serde(default)]
    pub custom_user_agent: String,
    #[serde(default)]
    pub custom_headers: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub reasoning_effort: String,
    #[serde(default)]
    pub prompt_cache: bool,
}

impl Default for GatewayOptions {
    fn default() -> Self {
        Self {
            compatibility_mode: "auto".into(),
            full_url: false,
            custom_user_agent: String::new(),
            custom_headers: std::collections::HashMap::new(),
            reasoning_effort: "auto".into(),
            prompt_cache: true,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomRuntimeForm {
    pub id: String,
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub max_concurrent: u8,
    pub provider: String,
    pub protocol: String,
    pub api_url: String,
    pub api_key: String,
    pub models: Vec<String>,
    pub env: std::collections::HashMap<String, String>,
    pub kind: String,
    pub description: String,
    pub wire_api: String,
    pub api_format: String,
    pub key_style: String,
    pub gateway_options: GatewayOptions,
    pub has_api_key: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Agent {
    pub id: String,
    pub name: String,
    pub avatar: String,
    pub description: String,
    pub instructions: String,
    pub runtime_id: String,
    pub model: String,
    pub max_concurrent_tasks: u8,
    pub skill_ids: Vec<String>,
    pub mcp_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system_instructions: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInput {
    pub id: Option<String>,
    pub name: String,
    pub avatar: String,
    pub description: String,
    pub instructions: String,
    pub runtime_id: String,
    pub model: String,
    pub max_concurrent_tasks: u8,
    pub skill_ids: Vec<String>,
    pub mcp_ids: Vec<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Squad {
    pub id: String,
    pub name: String,
    pub description: String,
    /// 队长处理该小队任务时注入到 prompt 的指引。
    pub instructions: String,
    pub leader_agent_id: String,
    pub member_agent_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SquadInput {
    pub id: Option<String>,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub instructions: String,
    pub leader_agent_id: String,
    pub member_agent_ids: Vec<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSession {
    pub id: String,
    pub project_id: Option<String>,
    pub project_ids: Vec<String>,
    pub title: String,
    pub target_type: &'static str,
    pub target_id: String,
    pub created_at: String,
    pub updated_at: String,
    pub default_mode: RunMode,
    /// 最近一次已结束 run 的执行者；需求列表空闲态用来展示头像，不只靠内存里的 runStates。
    pub last_run_agent_id: Option<String>,
    pub last_run_at: Option<String>,
    /// 由远程设备创建时的设备名；本机创建为 None。
    pub origin_device: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub created_by_cli: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskChangedFile {
    pub workspace_id: String,
    pub file_path: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub session_id: String,
    pub title: String,
    pub description: String,
    pub agent_id: String,
    pub status: &'static str,
    pub created_at: String,
    pub updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_task_id: Option<String>,
    /// 派活来源会话。子任务还在跑时，来源会话也要算作运行中。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_session_id: Option<String>,
    /// 创建这条任务的智能体。没有则是用户在界面里建的。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_agent_id: Option<String>,
    #[serde(default)]
    pub labels: Vec<String>,
    pub default_mode: RunMode,
    /// 最近一次已结束运行。成功是 `success`，失败是 `failed`，手动停止或退出中断是 `stopped`。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result_run_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result_kind: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub result_reason: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub changed_file_count: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed_files: Vec<TaskChangedFile>,
    /// `pending` 代码待检查，`seen` 已检查。没改文件时为空。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<String>,
    /// 归档时间。有值时任务列表不再展示。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived_at: Option<String>,
}

fn is_zero(value: &i64) -> bool {
    *value == 0
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskInput {
    pub title: String,
    pub description: String,
    pub agent_id: String,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub project_ids: Vec<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub source_session_id: Option<String>,
    #[serde(default)]
    pub parent_task_id: Option<String>,
    #[serde(default)]
    pub requested_mode: RunMode,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSessionInput {
    pub project_id: Option<String>,
    pub target_type: String,
    pub target_id: String,
    pub title: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineItem {
    pub seq: u32,
    pub event_type: &'static str,
    pub call_id: Option<String>,
    pub tool: Option<String>,
    pub content: Option<String>,
    pub input: Option<serde_json::Value>,
    pub output: Option<String>,
    pub created_at: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub replaces_final_text: bool,
    /// 子代理（Claude Task/Agent）里的调用指向发起它的父调用。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_call_id: Option<String>,
    /// 工具调用结果：`ok` 或 `error`。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// MCP 工具的原始结果（`CallToolResult`：content / structuredContent / isError），MCP Apps 推给页面用。
    /// `output` 仍是压平的文本。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_json: Option<serde_json::Value>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickAction {
    pub label: String,
    pub prompt: String,
    #[serde(default)]
    pub primary: bool,
    /// 结构化动作（如工作流审批）；有它时前端不发送 prompt，而是执行动作
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<serde_json::Value>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageAttachment {
    pub id: String,
    pub name: String,
    pub path: String,
    pub mime_type: String,
    pub size: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageAttachmentInput {
    pub name: String,
    pub path: String,
    pub mime_type: String,
    pub size: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeishuSendView {
    pub id: String,
    pub actor_run_id: String,
    pub label: String,
    pub installation_name: String,
    pub text: String,
    pub status: String,
    pub error: Option<String>,
    pub inbox_session_id: Option<String>,
    pub revoked: bool,
    pub resendable: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageUsage {
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_write_tokens: i64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: String,
    pub session_id: String,
    pub turn_id: Option<String>,
    pub role: &'static str,
    pub content: String,
    pub run_id: Option<String>,
    pub agent_id: Option<String>,
    pub audience_type: Option<&'static str>,
    pub audience_id: Option<String>,
    pub target_type: Option<&'static str>,
    pub target_id: Option<String>,
    pub failure_reason: Option<String>,
    pub elapsed_ms: Option<u64>,
    pub message_kind: &'static str,
    pub quick_actions: Vec<QuickAction>,
    pub timeline: Vec<TimelineItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncated_before: Option<usize>,
    pub attachments: Vec<MessageAttachment>,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feedback: Option<String>,
    /// 消息来源渠道；NULL 表示本地输入。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_meta: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requested_mode: Option<RunMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_mode: Option<RunMode>,
    /// 这次运行回传的 token。没有计数时不带，界面按正文估算对话。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<MessageUsage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub feishu_sends: Vec<FeishuSendView>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunEvent {
    pub run_id: String,
    pub session_id: String,
    pub agent_id: String,
    pub status: &'static str,
    pub chunk: Option<String>,
    pub error: Option<String>,
    pub timeline_item: Option<TimelineItem>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub replaces_final_text: bool,
    pub elapsed_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_kind: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot_content: Option<String>,
    /// 快照时文件不存在。空文件为 false，撤销写回空内容。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot_absent: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub affected_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    /// 还没有输出前的运行阶段：preparing / spawning / connecting / resuming / creating / awaiting。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phase: Option<&'static str>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalResource {
    pub id: String,
    pub kind: &'static str,
    pub owner: String,
    /// global 或 workspace。
    pub scope: &'static str,
    /// 来源的显示名，例如 "Claude Code" 或 "项目名 · .github/skills"。
    pub source_label: String,
    pub name: String,
    pub description: String,
    pub source_path: String,
    pub enabled: bool,
    /// 技能取 SKILL.md 的修改时间，MCP 取配置文件的修改时间。
    pub updated_at: String,
    /// MCP 传输：stdio、http 或 sse。技能为空。
    pub transport: String,
    /// 命令或 URL，列表里不放密钥。
    pub summary: String,
    pub needs_auth: bool,
    /// ready、needs_auth、needs_input、disabled、incomplete。技能为空。
    pub config_status: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceSource {
    pub owner: String,
    pub kind: &'static str,
    pub label: String,
    pub scope: &'static str,
    pub path: String,
    pub exists: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptFile {
    pub path: String,
    pub name: String,
    pub description: String,
    pub source_label: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpInputs {
    pub ids: Vec<String>,
    pub values: serde_json::Map<String, serde_json::Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpInput {
    pub name: String,
    #[serde(default)]
    pub previous_name: Option<String>,
    /// 写入哪个来源，默认 multara。
    #[serde(default)]
    pub owner: Option<String>,
    pub transport: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub cwd: String,
    #[serde(default)]
    pub env_file: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub env_text: String,
    #[serde(default)]
    pub headers_text: String,
    #[serde(default)]
    pub needs_auth: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpForm {
    pub name: String,
    pub owner: String,
    pub transport: String,
    pub command: String,
    pub cwd: String,
    pub env_file: String,
    pub args: Vec<String>,
    pub url: String,
    pub env_text: String,
    pub headers_text: String,
    pub needs_auth: bool,
    pub enabled: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardStats {
    pub running: u32,
    pub queued: u32,
    pub completed_today: u32,
    pub failed_today: u32,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Automation {
    pub id: String,
    pub name: String,
    pub project_id: Option<String>,
    pub target_type: String,
    pub target_id: String,
    pub prompt: String,
    pub trigger_type: String,
    pub interval_minutes: Option<u32>,
    pub event_name: Option<String>,
    pub enabled: bool,
    pub last_run_at: Option<String>,
    pub created_at: String,
    pub trigger_id: Option<String>,
    pub cron_expression: Option<String>,
    pub timezone: Option<String>,
    pub next_run_at: Option<String>,
    pub webhook_token: Option<String>,
    pub last_run_status: Option<String>,
    /// target_type = workflow 时：入参映射（JSON 模板，可用 payload / prompt）
    pub inputs_template: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationInput {
    pub id: Option<String>,
    pub name: String,
    pub project_id: Option<String>,
    pub target_type: String,
    pub target_id: String,
    pub prompt: String,
    pub trigger_type: String,
    pub interval_minutes: Option<u32>,
    pub event_name: Option<String>,
    pub enabled: bool,
    pub cron_expression: Option<String>,
    pub timezone: Option<String>,
    pub signing_secret: Option<String>,
    #[serde(default)]
    pub mode: Option<RunMode>,
    #[serde(default)]
    pub inputs_template: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationRun {
    pub id: String,
    pub automation_id: String,
    pub source: String,
    pub status: String,
    pub planned_at: Option<String>,
    pub triggered_at: String,
    pub completed_at: Option<String>,
    pub failure_reason: Option<String>,
    pub reason_code: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookInput {
    pub token: String,
    pub event: Option<String>,
    pub dedupe_key: String,
    pub payload: String,
    pub signature: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookDelivery {
    pub id: String,
    pub dedupe_key: String,
    pub event: Option<String>,
    pub status: String,
    pub automation_run_id: Option<String>,
    pub reason_code: Option<String>,
    pub created_at: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatisticGroup {
    /// 按智能体分组时是 agent_id（前端据此取头像）；按运行时分组时为空
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    pub total: u32,
    pub completed: u32,
    pub failed: u32,
    pub seconds: f64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_write_tokens: i64,
    pub cost_usd: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageDay {
    pub date: String,
    pub total: u32,
    pub failed: u32,
    pub seconds: f64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_write_tokens: i64,
    pub cost_usd: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunStatistics {
    pub total: u32,
    pub completed: u32,
    pub failed: u32,
    pub stopped: u32,
    pub success_rate: f64,
    pub average_duration_seconds: f64,
    pub total_seconds: f64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_write_tokens: i64,
    pub cost_usd: f64,
    pub daily: Vec<UsageDay>,
    pub by_runtime: Vec<StatisticGroup>,
    pub by_agent: Vec<StatisticGroup>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentActivityRecord {
    pub id: String,
    pub status: String,
    pub assignment: String,
    pub created_at: String,
    pub completed_at: Option<String>,
    pub session_id: String,
    pub session_title: String,
    pub task_id: Option<String>,
    pub project_id: Option<String>,
}

/// 启动时灌进前端 runStates，用来直接统计「运行中 / 排队」而不靠加减计数。
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveRun {
    pub id: String,
    pub session_id: String,
    pub agent_id: String,
    pub status: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxItem {
    pub id: String,
    pub session_id: String,
    pub project_id: Option<String>,
    pub task_id: Option<String>,
    pub title: String,
    pub preview: String,
    pub status: String,
    pub read: bool,
    pub read_message_id: Option<String>,
    pub unread_count: i64,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archived_at: Option<String>,
    /// 飞书 / Lark 等渠道会话。没有绑定则为空。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_type: Option<String>,
    /// 这条会话里最近一条用户提问。只给列表展示，不写回标题。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// 集成会话的人名、群名或备注。只给列表展示。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_label: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxInput {
    pub session_id: String,
    pub project_id: Option<String>,
    pub task_id: Option<String>,
    pub title: String,
    pub preview: String,
    pub status: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapData {
    pub projects: Vec<Project>,
    pub workspaces: Vec<Workspace>,
    pub runtimes: Vec<Runtime>,
    pub agents: Vec<Agent>,
    pub squads: Vec<Squad>,
    pub sessions: Vec<ChatSession>,
    pub tasks: Vec<Task>,
    pub resources: Vec<GlobalResource>,
    pub stats: DashboardStats,
    pub automations: Vec<Automation>,
    pub inbox: Vec<InboxItem>,
    pub settings: std::collections::HashMap<String, String>,
    pub merge_sessions: Vec<crate::merge_flow::MergeSession>,
}
