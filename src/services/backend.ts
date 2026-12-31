import { getVersion } from "@tauri-apps/api/app";
import { open, save } from "@tauri-apps/plugin-dialog";
import { bytesToBase64 } from "./explorer-backend";
import { connectDevBackend, hasBackend, inTauri, invoke } from "./dev-backend";
import { isWebClient } from "./runtime-env";
import { BYTES_PER_MB, MAX_FRAME_BYTES } from "./web-transport";

export { connectDevBackend, hasBackend, inTauri };
import { titleSeedText } from "../components/chat/composer-content";
import { t } from "../i18n";
import type {
  Diagnostic,
  NodeLogChunk,
  NodeTemplate,
  RenderPreview,
  RunDetail,
  SaveResult,
  SecretName,
  Workflow,
  WorkflowDef,
  WorkflowDetail,
  WorkflowEvent,
  WorkflowNodeValues,
  WorkflowRun,
  WorkflowSummary,
  WorkflowTemplateMeta,
} from "../domain/workflow";
import {
  fixtureFlowTemplates,
  fixtureRunDetail,
  fixtureRuns,
} from "../dev/workflow-fixtures";
import {
  downloadJson,
  memoryCreateWorkflow,
  memoryDeleteNodeTemplate,
  memoryDeleteWorkflow,
  memoryDuplicateWorkflow,
  memoryExportFile,
  memoryGetWorkflow,
  memoryImportText,
  memoryListWorkflows,
  memoryNodeTemplates,
  memoryDeleteSecret,
  memoryPublishWorkflow,
  memoryResetExamples,
  memorySaveNodeTemplate,
  memorySaveWorkflowDraft,
  memorySecrets,
  memorySetSecret,
  memorySetWorkflowEnabled,
  memoryUpdateWorkflowMeta,
  pickTextFile,
} from "../dev/workflow-memory";
import type {
  ActiveDiffData,
  SessionDiffData,
  SnapshotEntry,
} from "../domain/diff";
import type {
  BootstrapData,
  CatalogItem,
  ChatMessage,
  ChatSession,
  ChannelInstallation,
  ChannelInstallationInput,
  ChannelUser,
  FeishuContact,
  FeishuRecipientInput,
  MessageAttachmentInput,
  MessageSourceInput,
  PersistedQueuedMessage,
  CanvasDefinition,
  CanvasInstance,
  CanvasListing,
  CustomRuntimeForm,
  CustomRuntimeInput,
  FileContent,
  FileEntry,
  Project,
  Agent,
  Automation,
  InboxInput,
  InboxItem,
  AutomationInput,
  AutomationRun,
  GlobalResource,
  McpForm,
  McpInput,
  McpInputs,
  McpProbe,
  McpToolsCacheEntry,
  PromptFile,
  ResourceKind,
  ResourceSource,
  GitCommitInput,
  GitIndexFile,
  GitLineBlame,
  GitCommitFile,
  GitCompareRefs,
  GitHistoryPage,
  GitRepositoryStatus,
  MergeFinishResult,
  MergePullResult,
  MergeIntoResult,
  MergePreview,
  PlanActionInput,
  PlanActionResult,
  RunMode,
  Squad,
  Task,
  TaskInput,
  AgentActivityRecord,
  TaskRunRecord,
  TaskStatus,
  RunStatistics,
  Workspace,
  WorkspaceCandidate,
  WebhookDelivery,
} from "../domain/types";
import { CLI_CATALOG } from "../domain/cli-catalog";
import {
  createShowcase,
  showcaseDeviceHosts,
  showcaseDirectory,
  showcaseFile,
  showcaseGit,
  showcaseHostDevices,
  showcaseMessages,
} from "./showcase-fixture";

const previewData: BootstrapData = createShowcase();

export async function bootstrap(): Promise<BootstrapData> {
  if (!hasBackend()) return structuredClone(previewData);
  return invoke<BootstrapData>("bootstrap");
}

export type TaskInboxSurfaces = Pick<BootstrapData, "tasks" | "sessions" | "inbox">;

export async function listTaskInboxSurfaces(): Promise<TaskInboxSurfaces> {
  if (!hasBackend()) {
    return structuredClone({ tasks: previewData.tasks, sessions: previewData.sessions, inbox: previewData.inbox });
  }
  return invoke<TaskInboxSurfaces>("list_task_inbox_surfaces");
}

/** 智能体/小队页轻量刷新，避免整包 bootstrap（含 detect）卡住首屏。 */
export async function listProjectsAndWorkspaces(): Promise<{
  projects: BootstrapData["projects"];
  workspaces: BootstrapData["workspaces"];
}> {
  if (!hasBackend()) {
    return {
      projects: structuredClone(previewData.projects),
      workspaces: structuredClone(previewData.workspaces),
    };
  }
  const [projects, workspaces] = await invoke<
    [BootstrapData["projects"], BootstrapData["workspaces"]]
  >("list_projects_and_workspaces");
  return { projects, workspaces };
}

export async function listActiveMergeSessions(): Promise<NonNullable<BootstrapData["mergeSessions"]>> {
  if (!hasBackend()) return [];
  return invoke<NonNullable<BootstrapData["mergeSessions"]>>("list_active_merge_sessions");
}

export async function listAgentsAndSquads(): Promise<{
  agents: BootstrapData["agents"];
  squads: BootstrapData["squads"];
}> {
  if (!hasBackend()) {
    return {
      agents: structuredClone(previewData.agents),
      squads: structuredClone(previewData.squads),
    };
  }
  const [agents, squads] = await invoke<[BootstrapData["agents"], BootstrapData["squads"]]>(
    "list_agents_and_squads",
  );
  return { agents, squads };
}

/** 启动后台加载运行时（走后端缓存）；用户点「重新检测」用 detectRuntimes。 */
export async function listRuntimes(): Promise<BootstrapData["runtimes"]> {
  if (!hasBackend()) return structuredClone(previewData.runtimes);
  return invoke<BootstrapData["runtimes"]>("list_runtimes");
}

export async function detectRuntimes(): Promise<BootstrapData["runtimes"]> {
  if (!hasBackend()) return structuredClone(previewData.runtimes);
  return invoke<BootstrapData["runtimes"]>("detect_runtimes");
}

let previewCursorHttp1 = false;

export async function getCursorHttp1ForAgent(): Promise<boolean> {
  if (!hasBackend()) return previewCursorHttp1;
  return invoke<boolean>("get_cursor_http1_for_agent");
}

export async function setCursorHttp1ForAgent(enabled: boolean): Promise<boolean> {
  if (!hasBackend()) return (previewCursorHttp1 = enabled);
  return invoke<boolean>("set_cursor_http1_for_agent", { enabled });
}

export async function configureRuntime(
  runtimeId: string,
  maxConcurrent: number,
): Promise<BootstrapData["runtimes"]> {
  if (!hasBackend()) {
    const runtime = previewData.runtimes.find((item) => item.id === runtimeId);
    if (runtime) runtime.maxConcurrent = maxConcurrent;
    return structuredClone(previewData.runtimes);
  }
  return invoke<BootstrapData["runtimes"]>("configure_runtime", { runtimeId, maxConcurrent });
}

export async function saveCustomRuntime(input: CustomRuntimeInput): Promise<BootstrapData["runtimes"]> {
  if (!hasBackend()) throw new Error("请在桌面应用中配置自定义运行时");
  return invoke<BootstrapData["runtimes"]>("save_custom_runtime", { input });
}

export async function getCustomRuntime(runtimeId: string): Promise<CustomRuntimeForm> {
  if (!hasBackend()) {
    return {
      id: runtimeId,
      name: "Custom",
      command: "claude",
      args: [],
      maxConcurrent: 6,
      provider: "claude",
      protocol: "anthropic",
      apiUrl: "",
      apiKey: "",
      models: [],
      env: {},
      kind: "profile",
      description: "",
      wireApi: "responses",
      apiFormat: "",
      keyStyle: "bearer",
      gatewayOptions: {
        compatibilityMode: "auto",
        fullUrl: false,
        customUserAgent: "",
        customHeaders: {},
        reasoningEffort: "auto",
        promptCache: true,
      },
      hasApiKey: false,
    };
  }
  return invoke<CustomRuntimeForm>("get_custom_runtime", { runtimeId });
}

export async function probeRuntimeCommand(command: string, provider: string): Promise<string | null> {
  if (!hasBackend()) return command ? `/usr/local/bin/${command}` : null;
  return invoke<string | null>("probe_runtime_command", { command, provider });
}

export async function testRuntimeConnection(input: {
  id?: string;
  provider: string;
  command: string;
  args: string[];
  apiUrl: string;
  apiKey: string;
  model: string;
  wireApi: string;
  apiFormat: string;
  keyStyle: string;
  gatewayOptions: import("../domain/types").GatewayOptions;
  env: Record<string, string>;
}): Promise<string> {
  if (!hasBackend()) throw new Error("请在桌面应用中测试连接");
  return invoke<string>("test_runtime_connection", { input });
}

export async function deleteCustomRuntime(runtimeId: string): Promise<BootstrapData["runtimes"]> {
  if (!hasBackend()) return structuredClone(previewData.runtimes);
  return invoke<BootstrapData["runtimes"]>("delete_custom_runtime", { runtimeId });
}

export async function scanResources(): Promise<GlobalResource[]> {
  if (!hasBackend()) return structuredClone(previewData.resources);
  return invoke<GlobalResource[]>("scan_resources");
}

function previewSkill(name: string, description: string, owner = "multara"): GlobalResource {
  return {
    id: `skill:${owner}:${name}`,
    kind: "skill",
    owner,
    scope: owner.startsWith("ws/") ? "workspace" : "global",
    sourceLabel: owner === "multara" ? "Multara" : owner,
    name,
    description: description || "用户创建的 Skill。",
    sourcePath: `~/.multara/skills/${name}`,
    enabled: true,
    updatedAt: new Date().toISOString(),
    transport: "",
    summary: "",
    needsAuth: false,
    configStatus: "",
  };
}

export async function listResourceSources(kind: ResourceKind): Promise<ResourceSource[]> {
  if (!hasBackend()) {
    return CLI_CATALOG
      .filter((item) => (kind === "skill" ? item.skillsHome : item.mcpHome || item.mcpSpecial))
      .map((item) => ({
        owner: item.id,
        kind,
        label: item.label,
        scope: "global" as const,
        path: kind === "skill" ? `~/${item.skillsHome}` : (item.mcpHome ? `~/${item.mcpHome}` : "vscode"),
        exists: true,
      }));
  }
  return invoke<ResourceSource[]>("list_resource_sources", { kind });
}

export async function searchCatalog(kind: ResourceKind, query: string): Promise<CatalogItem[]> {
  if (!hasBackend()) return [];
  return invoke<CatalogItem[]>("search_catalog", { kind, query });
}

export async function revealResource(resourceId: string): Promise<void> {
  if (!hasBackend()) throw new Error("浏览器预览不能打开本机路径");
  await invoke("reveal_resource", { resourceId });
}

export async function createSkill(name: string, description: string, body: string, owner = "multara"): Promise<GlobalResource> {
  if (!hasBackend()) {
    const folder = name.trim().replace(/\s+/g, "-") || "skill";
    const created = previewSkill(folder, description.trim(), owner);
    previewData.resources.push(created);
    return created;
  }
  return invoke<GlobalResource>("create_skill", { name, description, body, owner });
}

export async function generateSkill(requirement: string, owner = "multara"): Promise<GlobalResource> {
  if (!hasBackend()) {
    const created = previewSkill("generated-skill", requirement.trim(), owner);
    previewData.resources.push(created);
    return created;
  }
  return invoke<GlobalResource>("generate_skill", { requirement, owner });
}

export async function importSkillFromFolder(path: string, owner = "multara"): Promise<GlobalResource> {
  if (!hasBackend()) throw new Error("浏览器预览不能导入本机文件夹");
  return invoke<GlobalResource>("import_skill_from_folder", { path, owner });
}

export async function importSkillFromUrl(url: string, owner = "multara"): Promise<GlobalResource> {
  if (!hasBackend()) throw new Error("浏览器预览不能从 URL 安装 Skill");
  return invoke<GlobalResource>("import_skill_from_url", { url, owner });
}

export async function deleteSkill(resourceId: string): Promise<GlobalResource[]> {
  if (!hasBackend()) {
    previewData.resources = previewData.resources.filter((item) => item.id !== resourceId);
    return [...previewData.resources];
  }
  return invoke<GlobalResource[]>("delete_skill", { resourceId });
}

export async function setSkillEnabled(resourceId: string, enabled: boolean): Promise<GlobalResource[]> {
  if (!hasBackend()) {
    const item = previewData.resources.find((entry) => entry.id === resourceId);
    if (item) item.enabled = enabled;
    return [...previewData.resources];
  }
  return invoke<GlobalResource[]>("set_skill_enabled", { resourceId, enabled });
}

export async function listPromptFiles(): Promise<PromptFile[]> {
  if (!hasBackend()) return [];
  return invoke<PromptFile[]>("list_prompt_files");
}

export async function convertPromptToSkill(path: string, owner = "multara"): Promise<GlobalResource> {
  if (!hasBackend()) throw new Error("浏览器预览不能转换提示文件");
  return invoke<GlobalResource>("convert_prompt_to_skill", { path, owner });
}

const previewSkillFiles: FileEntry[] = [
  { name: "SKILL.md", path: "SKILL.md", isDirectory: false, depth: 0 },
  { name: "references", path: "references", isDirectory: true, depth: 0 },
];

export async function listSkillDirectory(resourceId: string, path?: string): Promise<FileEntry[]> {
  if (!hasBackend()) return path ? [{ name: "checklist.md", path: "references/checklist.md", isDirectory: false, depth: 0 }] : previewSkillFiles;
  return invoke<FileEntry[]>("list_skill_directory", { resourceId, path: path || null });
}

export async function readSkillFile(resourceId: string, path: string): Promise<FileContent> {
  if (!hasBackend()) {
    return {
      workspaceId: resourceId,
      path,
      content: path.endsWith(".md") ? "# 代码安全审查\n\n检查权限、输入和依赖。\n" : "",
      language: path.endsWith(".md") ? "markdown" : "plaintext",
      size: 24,
      readOnly: true,
    };
  }
  return invoke<FileContent>("read_skill_file", { resourceId, path });
}

export async function writeSkillFile(resourceId: string, path: string, content: string): Promise<void> {
  if (!hasBackend()) throw new Error("浏览器预览不能写入本机文件");
  await invoke("write_skill_file", { resourceId, path, content });
}

export async function skillFileCount(resourceId: string): Promise<number> {
  if (!hasBackend()) return resourceId ? 2 : 0;
  return invoke<number>("skill_file_count", { resourceId });
}

function previewMcpStatus(item: GlobalResource): GlobalResource["configStatus"] {
  if (!item.enabled) return "disabled";
  if (!item.summary) return "incomplete";
  if (item.needsAuth) return "needs_auth";
  return "ready";
}

export async function saveMcp(input: McpInput): Promise<GlobalResource[]> {
  if (!hasBackend()) {
    const owner = input.owner || "multara";
    const summary = input.transport === "stdio" ? [input.command.trim(), ...input.args].filter(Boolean).join(" ") : input.url.trim();
    const existing = previewData.resources.find((item) => item.kind === "mcp" && item.owner === owner && item.name === (input.previousName || input.name));
    const next: GlobalResource = {
      id: `mcp:${owner}:${input.name}`,
      kind: "mcp",
      owner,
      scope: owner.startsWith("ws/") ? "workspace" : "global",
      sourceLabel: owner === "multara" ? "Multara" : owner,
      name: input.name,
      description: summary,
      sourcePath: "~/.multara/mcp.json",
      enabled: input.enabled,
      updatedAt: new Date().toISOString(),
      transport: input.transport,
      summary,
      needsAuth: input.needsAuth,
      configStatus: "ready",
    };
    next.configStatus = previewMcpStatus(next);
    if (existing) Object.assign(existing, next);
    else previewData.resources.push(next);
    return [...previewData.resources];
  }
  return invoke<GlobalResource[]>("save_mcp", { input });
}

export async function installMcp(name: string, entryJson: string, owner = "multara"): Promise<GlobalResource[]> {
  if (!hasBackend()) throw new Error("浏览器预览不能安装 MCP");
  return invoke<GlobalResource[]>("install_mcp", { name, entryJson, owner });
}

export async function deleteMcp(name: string, owner = "multara"): Promise<GlobalResource[]> {
  if (!hasBackend()) {
    previewData.resources = previewData.resources.filter((item) => !(item.kind === "mcp" && item.owner === owner && item.name === name));
    return [...previewData.resources];
  }
  return invoke<GlobalResource[]>("delete_mcp", { name, owner });
}

export async function setMcpEnabled(name: string, enabled: boolean, owner = "multara"): Promise<GlobalResource[]> {
  if (!hasBackend()) {
    const item = previewData.resources.find((entry) => entry.kind === "mcp" && entry.owner === owner && entry.name === name);
    if (item) {
      item.enabled = enabled;
      item.configStatus = previewMcpStatus(item);
    }
    return [...previewData.resources];
  }
  return invoke<GlobalResource[]>("set_mcp_enabled", { name, enabled, owner });
}

export async function authorizeMcp(name: string, owner = "multara"): Promise<GlobalResource[]> {
  if (!hasBackend()) throw new Error("浏览器预览不能授权 MCP");
  return invoke<GlobalResource[]>("authorize_mcp", { name, owner });
}

export async function signOutMcp(name: string): Promise<GlobalResource[]> {
  if (!hasBackend()) return [...previewData.resources];
  return invoke<GlobalResource[]>("sign_out_mcp", { name });
}

export async function getMcp(name: string, owner = "multara"): Promise<McpForm> {
  if (!hasBackend()) {
    return {
      name,
      owner,
      transport: "stdio",
      command: "npx",
      cwd: "",
      envFile: "",
      args: ["@modelcontextprotocol/server-filesystem"],
      url: "",
      envText: "",
      headersText: "",
      needsAuth: false,
      enabled: true,
    };
  }
  return invoke<McpForm>("get_mcp", { name, owner });
}

export async function getMcpJson(name: string, owner = "multara"): Promise<string> {
  if (!hasBackend()) return "{}";
  return invoke<string>("get_mcp_json", { name, owner });
}

export async function getMcpInputs(name: string, owner = "multara"): Promise<McpInputs> {
  if (!hasBackend()) return { ids: [], values: {} };
  return invoke<McpInputs>("get_mcp_inputs", { name, owner });
}

export async function saveMcpInputs(name: string, values: Record<string, string>): Promise<void> {
  if (!hasBackend()) return;
  await invoke("save_mcp_inputs", { name, values });
}

export async function probeMcp(name: string, owner = "multara"): Promise<McpProbe> {
  if (!hasBackend()) {
    return {
      ok: true,
      status: "running",
      serverName: name,
      serverVersion: "preview",
      protocolVersion: "2025-06-18",
      instructions: "",
      tools: [{ name: "list", title: "List", description: "预览工具", uri: "" }],
      resources: [],
      prompts: [],
      log: "preview probe",
      error: "",
      durationMs: 12,
      missingInputs: [],
    };
  }
  return invoke<McpProbe>("probe_mcp", { name, owner });
}

export async function listMcpToolCache(): Promise<McpToolsCacheEntry[]> {
  if (!hasBackend()) return [];
  return invoke<McpToolsCacheEntry[]>("list_mcp_tool_cache");
}

/** 后台串行刷新工具缓存，立即返回，不阻塞 UI。 */
export async function scheduleMcpToolsRefresh(resourceIds: string[], force = false): Promise<void> {
  if (!hasBackend()) return;
  await invoke("schedule_mcp_tools_refresh", { resourceIds, force });
}

export async function transferResource(
  resourceId: string,
  targetOwner: string,
  copy: boolean,
): Promise<GlobalResource[]> {
  if (!hasBackend()) throw new Error("浏览器预览不能迁移本机资源");
  return invoke<GlobalResource[]>("transfer_resource", { resourceId, targetOwner, copy });
}

export type ActionChanges = Record<string, string | null>;
export interface SkillActionPreview {
  skill: string;
  script?: string;
  sha256?: string;
  digest?: string;
  registered: boolean;
  current: boolean;
  error?: string;
  missing?: string[];
  dependencies?: string[];
  actions?: Record<string, { required: string[]; readOnly: boolean; projectContext: boolean }>;
}

export async function skillActionPreviews(agentId: string, skillIds: string[]): Promise<SkillActionPreview[]> {
  if (!hasBackend()) return [];
  return invoke("skill_action_previews", { agentId, skillIds });
}

export async function saveAgent(input: Omit<Agent, "id"> & { id?: string }, actionChanges?: ActionChanges): Promise<Agent[]> {
  if (!hasBackend()) throw new Error("请在桌面应用中配置智能体");
  return invoke<Agent[]>("save_agent", { input, actionChanges });
}

export async function deleteAgent(agentId: string): Promise<Agent[]> {
  if (!hasBackend()) return [];
  return invoke<Agent[]>("delete_agent", { agentId });
}

export async function saveSquad(input: Omit<Squad, "id"> & { id?: string }): Promise<Squad[]> {
  if (!hasBackend()) throw new Error("请在桌面应用中配置小队");
  return invoke<Squad[]>("save_squad", { input });
}

export async function deleteSquad(squadId: string): Promise<Squad[]> {
  if (!hasBackend()) return [];
  return invoke<Squad[]>("delete_squad", { squadId });
}

export async function createTask(input: TaskInput): Promise<Task> {
  if (!hasBackend()) {
    const created: Task = {
      id: crypto.randomUUID(),
      sessionId: crypto.randomUUID(),
      title: input.title,
      description: input.description,
      agentId: input.agentId,
      status: input.status ?? "todo",
      createdAt: new Date().toISOString(),
      updatedAt: new Date().toISOString(),
      parentTaskId: input.parentTaskId ?? null,
      defaultMode: input.requestedMode ?? "auto",
    };
    previewData.sessions.unshift({
      id: created.sessionId,
      projectId: input.projectIds?.[0] ?? input.projectId ?? null,
      projectIds: input.projectIds ?? (input.projectId ? [input.projectId] : []),
      title: created.title,
      targetType: "agent",
      targetId: created.agentId,
      createdAt: created.createdAt,
      updatedAt: created.updatedAt,
      defaultMode: created.defaultMode,
    });
    previewData.tasks.unshift(created);
    return structuredClone(created);
  }
  return invoke<Task>("create_task", { input });
}

export async function updateTaskMeta(input: {
  taskId: string;
  labels?: string[];
  parentTaskId?: string | null;
}): Promise<Task> {
  if (!hasBackend()) {
    const task = previewData.tasks.find((item) => item.id === input.taskId);
    if (!task) throw new Error("任务不存在");
    if (input.labels) task.labels = input.labels;
    if (input.parentTaskId !== undefined) task.parentTaskId = input.parentTaskId;
    task.updatedAt = new Date().toISOString();
    return structuredClone(task);
  }
  return invoke<Task>("update_task_meta", {
    taskId: input.taskId,
    input: {
      labels: input.labels,
      parentTaskId: input.parentTaskId === undefined ? undefined : input.parentTaskId,
    },
  });
}

export async function updateTask(input: {
  taskId: string;
  title?: string;
  description?: string;
  status?: TaskStatus;
  agentId?: string;
}): Promise<Task> {
  if (!hasBackend()) {
    const task = previewData.tasks.find((item) => item.id === input.taskId);
    if (!task) throw new Error("任务不存在");
    if (input.title?.trim()) task.title = input.title.trim();
    if (input.description != null) task.description = input.description;
    if (input.status) task.status = input.status;
    if (input.agentId) task.agentId = input.agentId;
    task.updatedAt = new Date().toISOString();
    const session = previewData.sessions.find((item) => item.id === task.sessionId);
    if (session) {
      session.title = task.title;
      session.targetId = task.agentId;
      session.updatedAt = task.updatedAt;
    }
    return structuredClone(task);
  }
  return invoke<Task>("update_task", {
    taskId: input.taskId,
    title: input.title,
    description: input.description,
    status: input.status,
    agentId: input.agentId,
  });
}

export async function listAgentRuns(agentId: string): Promise<AgentActivityRecord[]> {
  if (!hasBackend()) return [];
  return invoke<AgentActivityRecord[]>("list_agent_runs", { agentId });
}

export type ActiveRun = {
  id: string;
  sessionId: string;
  agentId: string;
  status: "queued" | "running";
};

/** 启动时灌进 runStates，让「运行中 / 排队」直接从状态数出来 */
export async function listActiveRuns(): Promise<ActiveRun[]> {
  if (!hasBackend()) return [];
  return invoke<ActiveRun[]>("list_active_runs");
}

/** a：可读可切；b：可切但字段可能变；c：快照提供商配置；d：只能看状态和去终端登录 */
export type RuntimeAccountTier = "a" | "b" | "c" | "d";

export interface RuntimeAccount {
  id: string;
  label: string | null;
  name: string | null;
  capturedAt: number;
  current: boolean;
}

export interface RuntimeAccountStatus {
  runtimeId: string;
  tier: RuntimeAccountTier;
  switchable: boolean;
  reason: string | null;
  overrideEnv: string | null;
  /** signedIn 为 null：读不到登录状态 */
  live: { signedIn: boolean | null; label: string | null; accountId: string | null };
  accounts: RuntimeAccount[];
  runningElsewhere: boolean;
}

export async function listRuntimeAccountSummaries(runtimeIds: string[]): Promise<RuntimeAccountStatus[]> {
  if (!hasBackend()) return [];
  return invoke<RuntimeAccountStatus[]>("runtime_account_summaries", { runtimeIds });
}

export async function getRuntimeAccountStatus(runtimeId: string): Promise<RuntimeAccountStatus> {
  if (!hasBackend()) throw new Error("请在桌面应用中管理 CLI 账号");
  return invoke<RuntimeAccountStatus>("runtime_account_status", { runtimeId });
}

export async function switchRuntimeAccount(runtimeId: string, accountId: string): Promise<RuntimeAccountStatus> {
  return invoke<RuntimeAccountStatus>("runtime_account_switch", { runtimeId, accountId });
}

export async function removeRuntimeAccount(runtimeId: string, accountId: string): Promise<RuntimeAccountStatus> {
  return invoke<RuntimeAccountStatus>("runtime_account_remove", { runtimeId, accountId });
}

export async function renameRuntimeAccount(
  runtimeId: string,
  accountId: string,
  name: string,
): Promise<RuntimeAccountStatus> {
  return invoke<RuntimeAccountStatus>("runtime_account_rename", { runtimeId, accountId, name });
}

/** 选择账号导出路径；取消时返回 null */
export async function pickRuntimeAccountExportPath(runtimeId: string): Promise<string | null> {
  if (!inTauri()) return null;
  return save({
    defaultPath: `${runtimeId}-accounts.multara-accounts.json`,
    filters: [{ name: "Multara Accounts", extensions: ["json"] }],
  });
}

/** 选择账号导出文件；取消时返回 null */
export async function pickRuntimeAccountImportPath(): Promise<string | null> {
  if (!inTauri()) return null;
  const picked = await open({
    multiple: false,
    directory: false,
    filters: [{ name: "Multara Accounts", extensions: ["json"] }],
  });
  return typeof picked === "string" ? picked : null;
}

/** 把这个运行时已收录的账号写成文件。文件里含登录凭据。 */
export async function exportRuntimeAccounts(runtimeId: string, path: string): Promise<RuntimeAccountStatus> {
  return invoke<RuntimeAccountStatus>("runtime_account_export", { runtimeId, path });
}

/** 把导出文件合并进这个运行时。不改当前登录，需要再点切换。 */
export async function importRuntimeAccounts(
  runtimeId: string,
  path: string,
): Promise<{ status: RuntimeAccountStatus; added: number; updated: number }> {
  return invoke("runtime_account_import", { runtimeId, path });
}

/** 内嵌终端里要输入的登录命令；调用时会先把当前登录收进账号库 */
export async function getRuntimeLoginCommand(runtimeId: string): Promise<{ cwd: string; command: string }> {
  if (!hasBackend()) throw new Error("请在桌面应用中登录 CLI");
  return invoke<{ cwd: string; command: string }>("runtime_account_login", { runtimeId });
}

/** session | weekly | monthly | other */
export type RuntimeUsageWindowKind = "session" | "weekly" | "monthly" | "other";

export interface RuntimeUsageWindow {
  id: string;
  kind: RuntimeUsageWindowKind | string;
  label: string;
  usedPercent: number;
  resetsAt?: string;
  windowDurationMins?: number;
}

export interface RuntimeUsageUnavailable {
  reason: "unsupported" | "probeFailed" | "noCredentials" | string;
  message?: string;
}

export interface RuntimeUsage {
  runtimeId: string;
  /** 按账号查询时带上；列表上的当前登录探测没有这一项 */
  accountId?: string;
  supported: boolean;
  email?: string;
  plan?: string;
  checkedAt: string;
  windows: RuntimeUsageWindow[];
  unavailable?: RuntimeUsageUnavailable;
}

export async function probeRuntimeUsage(runtimeId: string): Promise<RuntimeUsage> {
  if (!hasBackend()) {
    return {
      runtimeId,
      supported: false,
      checkedAt: new Date().toISOString(),
      windows: [],
      unavailable: { reason: "unsupported" },
    };
  }
  return invoke<RuntimeUsage>("probe_runtime_usage", { runtimeId });
}

export async function probeRuntimeUsages(runtimeIds: string[]): Promise<RuntimeUsage[]> {
  if (!hasBackend()) return [];
  return invoke<RuntimeUsage[]>("probe_runtime_usages", { runtimeIds });
}

/** 用账号库里这个账号保存的登录查用量。不切换当前 CLI 登录。 */
export async function probeRuntimeAccountUsage(
  runtimeId: string,
  accountId: string,
): Promise<RuntimeUsage> {
  if (!hasBackend()) {
    return {
      runtimeId,
      accountId,
      supported: false,
      checkedAt: new Date().toISOString(),
      windows: [],
      unavailable: { reason: "unsupported" },
    };
  }
  return invoke<RuntimeUsage>("probe_runtime_account_usage", { runtimeId, accountId });
}

export interface RuntimeModels {
  /** false：该运行时不接收 --model，填了也会被忽略 */
  supported: boolean;
  /** cli：CLI 实时查询；preset：官方别名；manual：只能手填 */
  source: "cli" | "preset" | "manual";
  models: Array<{ id: string; label: string }>;
  error?: string | null;
}

export async function listRuntimeModels(runtimeId: string, refresh = false): Promise<RuntimeModels> {
  if (!hasBackend()) {
    // 浏览器预览没有 CLI，给一份示例数据便于看界面
    if (runtimeId === "cursor") {
      return {
        supported: true,
        source: "cli",
        models: [
          { id: "auto", label: "Auto" },
          { id: "composer-2.5", label: "Composer 2.5" },
          { id: "claude-opus-5-5-medium", label: "Claude Opus 5.5 1M" },
          { id: "gpt-5.6-sol-high", label: "GPT-5.6 Sol 1M High" },
        ],
      };
    }
    const supported = ["claude", "codebuddy", "codex", "copilot", "opencode", "codearts", "deveco", "gemini", "qwen", "pi", "omp"].includes(runtimeId);
    return { supported, source: "manual", models: [] };
  }
  return invoke<RuntimeModels>("list_runtime_models", { runtimeId, refresh });
}

export interface AgentSystemContext {
  /** 每次运行附加在最前面的平台说明（运行时简报），工作区等运行期才确定的内容是占位 */
  runtimeBrief: string;
  /** 所有智能体都会拿到的内置 skill，不能关闭 */
  builtinSkills: Array<{ name: string; title?: string; description: string }>;
}

export interface AgentMemoryFile {
  name: string;
  updatedAt: string;
  bytes: number;
}

export async function listAgentMemory(agentId: string): Promise<AgentMemoryFile[]> {
  if (!hasBackend()) return [];
  return invoke<AgentMemoryFile[]>("list_agent_memory", { agentId });
}

export async function readAgentMemory(agentId: string, name: string): Promise<string> {
  if (!hasBackend()) return "";
  return invoke<string>("read_agent_memory", { agentId, name });
}

export async function writeAgentMemory(agentId: string, name: string, content: string): Promise<void> {
  if (!hasBackend()) return;
  await invoke("write_agent_memory", { agentId, name, content });
}

export async function agentSystemContext(agentId: string): Promise<AgentSystemContext> {
  if (!hasBackend()) {
    return {
      runtimeBrief: `# Multara Agent Runtime\n你是 Multara 里的 coding agent。平台对象只能通过 \`multara\` CLI 操作…\n\n## Agent Identity\n**You are: ${agentId}**\n\n（浏览器预览：完整内容在桌面端生成）`,
      builtinSkills: [
        { name: "multara-onboarding", description: "欢迎会话的引导。" },
        { name: "multara-working-on-tasks", description: "创建、更新任务，并列出任务与运行。" },
        { name: "multara-creating-agents", description: "创建、更新智能体。" },
      ],
    };
  }
  return invoke<AgentSystemContext>("agent_system_context", { agentId });
}

export async function listTaskRuns(taskId: string): Promise<TaskRunRecord[]> {
  if (!hasBackend()) return [];
  return invoke("list_task_runs", { taskId });
}

export async function acknowledgeTaskReview(taskId: string): Promise<Task> {
  if (!hasBackend()) {
    const task = previewData.tasks.find((item) => item.id === taskId);
    if (!task) throw new Error("任务不存在");
    if (task.review === "pending") task.review = "seen";
    return structuredClone(task);
  }
  return invoke<Task>("acknowledge_task_review", { taskId });
}

export async function setTaskArchived(taskId: string, archived: boolean): Promise<Task> {
  if (!hasBackend()) {
    const task = previewData.tasks.find((item) => item.id === taskId);
    if (!task) throw new Error("任务不存在");
    task.archivedAt = archived ? new Date().toISOString() : null;
    task.updatedAt = new Date().toISOString();
    return structuredClone(task);
  }
  return invoke<Task>("set_task_archived", { taskId, archived });
}

export async function updateTaskStatus(taskId: string, status: TaskStatus): Promise<Task[]> {
  if (!hasBackend()) {
    const task = previewData.tasks.find((item) => item.id === taskId);
    if (task) {
      task.status = status;
      task.updatedAt = new Date().toISOString();
    }
    return structuredClone(previewData.tasks);
  }
  return invoke<Task[]>("update_task_status", { taskId, status });
}

export const TASK_RUNNING_PREFIX = "TASK_RUNNING:";

export async function deleteTask(taskId: string, force = false): Promise<Task[]> {
  if (!hasBackend()) {
    const task = previewData.tasks.find((item) => item.id === taskId);
    previewData.tasks = previewData.tasks.filter((item) => item.id !== taskId);
    if (task) previewData.sessions = previewData.sessions.filter((item) => item.id !== task.sessionId);
    return structuredClone(previewData.tasks);
  }
  return invoke<Task[]>("delete_task", { taskId, force });
}

export async function saveAutomation(input: AutomationInput): Promise<Automation[]> {
  if (!hasBackend()) throw new Error("请在桌面应用中配置自动化");
  return invoke<Automation[]>("save_automation", { input });
}

export async function setAutomationEnabled(automationId: string, enabled: boolean): Promise<Automation[]> {
  if (!hasBackend()) throw new Error("请在桌面应用中配置自动化");
  return invoke<Automation[]>("set_automation_enabled", { automationId, enabled });
}

export async function deleteAutomation(automationId: string): Promise<Automation[]> {
  if (!hasBackend()) return [];
  return invoke<Automation[]>("delete_automation", { automationId });
}

export async function runAutomation(automationId: string): Promise<void> {
  if (!hasBackend()) throw new Error("浏览器预览不能运行自动化");
  await invoke("run_automation", { automationId });
}

export async function createChatSession(input: {
  projectId: string | null;
  targetType: "agent" | "squad";
  targetId: string;
  title?: string;
}): Promise<BootstrapData["sessions"][number]> {
  if (!hasBackend()) {
    const created = {
      id: crypto.randomUUID(),
      projectId: input.projectId,
      title: input.title || "新对话",
      targetType: input.targetType,
      targetId: input.targetId,
      createdAt: new Date().toISOString(),
      updatedAt: new Date().toISOString(),
    };
    previewData.sessions.unshift(created);
    return structuredClone(created);
  }
  return invoke<BootstrapData["sessions"][number]>("create_chat_session", { input });
}

export async function updateChatSessionTitle(sessionId: string, title: string): Promise<string> {
  if (!hasBackend()) {
    const session = previewData.sessions.find((item) => item.id === sessionId);
    if (!session) throw new Error("聊天不存在");
    session.title = title.trim().slice(0, 24) || "新对话";
    return session.title;
  }
  return invoke<string>("update_chat_session_title", { sessionId, title });
}

export async function generateChatSessionTitle(prompt: string): Promise<string> {
  if (!hasBackend()) {
    return titleFromPrompt(prompt);
  }
  return invoke<string>("generate_chat_session_title", { prompt });
}

export function titleFromPrompt(content: string) {
  // 优先人文文本截断；无正文时才用 chip 标签。避免 UUID 工作区目录名抢占标题。
  const text = titleSeedText(content).replace(/\s+/g, " ").trim();
  return [...text].slice(0, 18).join("") || t("chat.newChatLabel");
}

export async function updateChatSessionTarget(
  sessionId: string,
  targetType: "agent" | "squad",
  targetId: string,
): Promise<void> {
  if (!hasBackend()) return;
  await invoke("update_chat_session_target", { sessionId, targetType, targetId });
}

export async function setSessionDefaultMode(sessionId: string, mode: RunMode): Promise<void> {
  if (!hasBackend()) {
    const session = previewData.sessions.find((item) => item.id === sessionId);
    if (session) session.defaultMode = mode;
    return;
  }
  await invoke("set_session_default_mode", { sessionId, mode });
}

export async function planAction(input: PlanActionInput): Promise<PlanActionResult> {
  if (!hasBackend()) throw new Error("浏览器预览不能操作计划");
  return invoke<PlanActionResult>("plan_action", { input });
}

export async function listChatMessages(sessionId: string): Promise<ChatMessage[]> {
  if (!hasBackend()) return structuredClone(showcaseMessages(sessionId));
  return invoke<ChatMessage[]>("list_chat_messages", { sessionId });
}

export interface SessionDiagnostic {
  kind: "multara-chat-diagnostics";
  schemaVersion: number;
  exportedAt: string;
  appVersion: string;
  note: string;
  clipped: boolean;
  session: { id: string; title: string } | null;
  signals: unknown;
  runs: Array<{ id: string; status: string }>;
  messages: ChatMessage[];
  processLog: { matchedLines: string[]; dropped: number; missing: string[] };
}

export async function exportSessionDiagnostics(sessionId: string): Promise<SessionDiagnostic> {
  if (!hasBackend()) throw new Error("Diagnostics export requires the desktop app");
  return invoke<SessionDiagnostic>("export_session_diagnostics", { sessionId });
}

export interface RawSessionInfo {
  id: string;
  title: string;
  projectId: string | null;
  targetType: string;
  targetId: string;
  defaultMode: string;
  createdAt: string;
  updatedAt: string;
}

export interface RawRunInvocation {
  program: string;
  args: string[];
  cwd: string;
  delivery: string;
  resumeId: string | null;
  promptChars: number;
  promptTruncated: boolean;
}

export interface RawRunSummary {
  id: string;
  agentId: string;
  runtimeId: string;
  parentRunId: string | null;
  status: string;
  mode: string | null;
  effort: string | null;
  modelOverride: string | null;
  usageModel: string | null;
  turnId: string | null;
  createdAt: string;
  startedAt: string | null;
  completedAt: string | null;
  assignment: string;
  inputTokens: number | null;
  outputTokens: number | null;
  cacheReadTokens: number | null;
  cacheWriteTokens: number | null;
  costUsd: number | null;
  eventCount: number;
  invocation: RawRunInvocation | null;
}

export interface RawSessionData {
  kind: "multara-session-raw";
  schemaVersion: number;
  generatedAt: string;
  session: RawSessionInfo | null;
  runs: RawRunSummary[];
}

export interface RawRunInvocationFull extends RawRunInvocation {
  prompt: string | null;
  createdAt: string;
}

export interface RawMessage {
  id: string;
  role: string;
  content: string;
  createdAt: string;
  failureReason: string | null;
  elapsedMs: number | null;
  messageKind: string;
}

export interface RawRunEvent {
  seq: number;
  eventType: string;
  callId: string | null;
  tool: string | null;
  content: string | null;
  inputJson: string | null;
  output: string | null;
  outputJson: string | null;
  createdAt: string;
  parentCallId: string | null;
  status: string | null;
}

export interface RawRunDetail {
  run: RawRunSummary;
  invocation: RawRunInvocationFull | null;
  userMessage: RawMessage | null;
  assistantMessages: RawMessage[];
  events: RawRunEvent[];
  eventCount: number;
  nextAfterSeq: number | null;
  hasMore: boolean;
}

export async function listSessionRawRuns(sessionId: string): Promise<RawSessionData> {
  if (!hasBackend()) throw new Error("Raw session data requires the desktop app");
  return invoke<RawSessionData>("list_session_raw_runs", { sessionId });
}

export async function getRunRawDetail(
  runId: string,
  afterSeq?: number | null,
  limit?: number | null,
): Promise<RawRunDetail> {
  if (!hasBackend()) throw new Error("Raw session data requires the desktop app");
  return invoke<RawRunDetail>("get_run_raw_detail", {
    runId,
    afterSeq: afterSeq ?? null,
    limit: limit ?? null,
  });
}

export async function saveDiagnosticFile(path: string, contents: string): Promise<void> {
  if (!hasBackend()) throw new Error("Diagnostics export requires the desktop app");
  await invoke("save_diagnostic_file", { path, contents });
}

export async function exportRecentErrorLog(): Promise<string> {
  if (!hasBackend()) throw new Error("Log export requires the desktop app");
  return invoke<string>("export_recent_error_log");
}

export async function saveLogFile(path: string, contents: string): Promise<void> {
  if (!hasBackend()) throw new Error("Log export requires the desktop app");
  await invoke("save_log_file", { path, contents });
}

export async function loadAttachmentPreview(attachmentId: string): Promise<string | null> {
  if (!hasBackend() || attachmentId.startsWith("pending:")) return null;
  try {
    return await invoke<string>("load_attachment_preview", { attachmentId });
  } catch {
    return null;
  }
}

export async function openMessageAttachment(attachmentId: string): Promise<void> {
  if (!hasBackend() || attachmentId.startsWith("pending:")) return;
  await invoke("open_message_attachment", { attachmentId });
}

// eslint-disable-next-line no-control-regex
const UNSAFE_URL_CHARS = /[\s"<>^|`\u0000-\u001f\u007f]/;

export type DictationEnvironment = { supported: boolean; reason: string | null };

/** macOS 上从终端 / 编辑器启动的开发构建一点麦克风就会被系统（TCC）杀掉，先问后端能不能用。 */
export async function dictationEnvironment(): Promise<DictationEnvironment> {
  // 网页设备的麦克风在浏览器这端，主机的系统权限与它无关
  if (!hasBackend() || isWebClient()) return { supported: true, reason: null };
  try {
    return await invoke<DictationEnvironment>("dictation_environment");
  } catch {
    return { supported: false, reason: "unknown" };
  }
}

export async function openExternalUrl(url: string): Promise<void> {
  if (!/^https?:\/\//i.test(url) || UNSAFE_URL_CHARS.test(url)) return;
  if (!hasBackend() || isWebClient()) {
    window.open(url, "_blank", "noopener,noreferrer");
    return;
  }
  await invoke("open_external_url", { url });
}

export type InboxBrowserSetArgs = {
  browserId: string;
  url?: string | null;
  x: number;
  y: number;
  width: number;
  height: number;
  visible: boolean;
  logLabel?: string | null;
};

/** 桌面内嵌浏览器（child Webview）；浏览器预览无此能力。 */
export async function inboxBrowserSet(args: InboxBrowserSetArgs): Promise<void> {
  if (!inTauri()) return;
  await invoke("inbox_browser_set", {
    browserId: args.browserId,
    url: args.url ?? null,
    x: args.x,
    y: args.y,
    width: args.width,
    height: args.height,
    visible: args.visible,
    logLabel: args.logLabel ?? null,
  });
}

export async function inboxBrowserBack(browserId: string): Promise<void> {
  if (!inTauri()) return;
  await invoke("inbox_browser_back", { browserId });
}

export async function inboxBrowserForward(browserId: string): Promise<void> {
  if (!inTauri()) return;
  await invoke("inbox_browser_forward", { browserId });
}

export async function inboxBrowserReload(browserId: string): Promise<void> {
  if (!inTauri()) return;
  await invoke("inbox_browser_reload", { browserId });
}

export async function inboxBrowserDestroy(browserId: string): Promise<void> {
  if (!inTauri()) return;
  await invoke("inbox_browser_destroy", { browserId });
}

export async function inboxBrowserEval(browserId: string, script: string): Promise<string> {
  if (!inTauri()) return "";
  return invoke<string>("inbox_browser_eval", { browserId, script });
}

export async function inboxBrowserConsoleLogs(browserId: string): Promise<string> {
  if (!inTauri()) return "";
  return invoke<string>("inbox_browser_console_logs", { browserId });
}

export async function inboxBrowserFreezeSnapshot(browserId: string): Promise<string> {
  if (!inTauri()) throw new Error("Browser snapshot requires the desktop app");
  return invoke<string>("inbox_browser_freeze_snapshot", { browserId });
}

export async function inboxBrowserScreenshot(
  browserId: string,
  rect?: {
    x?: number;
    y?: number;
    width?: number;
    height?: number;
  },
): Promise<string> {
  if (!inTauri()) throw new Error("Browser screenshot requires the desktop app");
  return invoke<string>("inbox_browser_screenshot", {
    browserId,
    x: rect?.x ?? null,
    y: rect?.y ?? null,
    width: rect?.width ?? null,
    height: rect?.height ?? null,
  });
}

// ---------- Canvas（生成式界面 L2） ----------

export async function listCanvasInstances(sessionId: string): Promise<CanvasListing> {
  if (!hasBackend()) return { enabled: false, instances: [], available: [] };
  return invoke<CanvasListing>("list_canvas_instances", { sessionId });
}

/** 懒托管：首次显示时才起服务，返回 `http://127.0.0.1:<port>/<token>/` */
export async function ensureCanvasHosted(sessionId: string, instanceId: string): Promise<string> {
  if (!hasBackend()) throw new Error("Canvas requires the desktop app");
  return invoke<string>("ensure_canvas_hosted", { sessionId, instanceId });
}

/** 服务当前的地址；没在跑返回 null（不会起服务，用来探测断开） */
export async function canvasHostedUrl(sessionId: string, instanceId: string): Promise<string | null> {
  if (!hasBackend()) return null;
  return invoke<string | null>("canvas_hosted_url", { sessionId, instanceId });
}

export async function setCanvasVisible(sessionId: string, instanceId: string, visible: boolean): Promise<void> {
  if (!hasBackend()) return;
  await invoke("set_canvas_visible", { sessionId, instanceId, visible });
}

export async function openRegisteredCanvas(sessionId: string, canvasId: string): Promise<CanvasInstance> {
  return invoke<CanvasInstance>("open_registered_canvas", { sessionId, canvasId });
}

/** 固定到所有会话（五期） */
export async function setCanvasPinned(sessionId: string, instanceId: string, pinned: boolean): Promise<void> {
  if (!hasBackend()) return;
  await invoke("set_canvas_pinned", { sessionId, instanceId, pinned });
}

/** 需求工作区里 .multara/canvases/ 下可直接打开的定义（新建聊天菜单用） */
export async function listProjectCanvases(projectId: string): Promise<CanvasDefinition[]> {
  if (!hasBackend()) return [];
  return invoke<CanvasDefinition[]>("list_project_canvases", { projectId });
}

export async function closeCanvas(sessionId: string, instanceId: string): Promise<void> {
  if (!hasBackend()) return;
  await invoke("close_canvas", { sessionId, instanceId });
}

/** 前端处理完 `ui-outbound` / `terminal-ctl` 等控制通道请求后的应答 */
export async function resolveUiOutbound(
  requestId: string,
  result: { ok: boolean; reason?: string; message?: string; value?: unknown },
): Promise<void> {
  if (!hasBackend()) return;
  await invoke("resolve_ui_outbound", { requestId, result });
}

// ---------- MCP Apps（生成式界面 L3） ----------

export interface McpAppInfo {
  serverKey: string;
  server: string;
  tool: string;
  resourceUri: string;
  url: string;
  origin: string;
  csp: unknown;
  permissions: { clipboardWrite: boolean };
  prefersBorder: boolean;
}

/** 这个工具有没有界面；有就托管，返回页面地址（没开 MCP Apps 或工具没界面时 null） */
export async function mcpAppResolve(tool: string): Promise<McpAppInfo | null> {
  if (!hasBackend()) return null;
  return invoke<McpAppInfo | null>("mcp_app_resolve", { tool });
}

/** 页面的 tools/call、resources/read、日志 */
export async function mcpAppCall(serverKey: string, method: string, params: unknown): Promise<unknown> {
  return invoke("mcp_app_call", { serverKey, method, params: params ?? {} });
}

export async function upsertInboxItem(input: InboxInput): Promise<InboxItem> {
  if (!hasBackend()) {
    const now = new Date().toISOString();
    const existing = previewData.inbox.find((item) => item.sessionId === input.sessionId);
    const next: InboxItem = {
      id: existing?.id ?? `inbox-${input.sessionId}`,
      sessionId: input.sessionId,
      projectId: input.projectId ?? null,
      taskId: input.taskId ?? null,
      title: input.title,
      preview: input.preview || "对话已结束",
      status: input.status,
      read: false,
      readMessageId: existing?.readMessageId ?? null,
      unreadCount: existing?.unreadCount ?? 1,
      createdAt: now,
    };
    previewData.inbox = [
      next,
      ...previewData.inbox.filter((item) => item.sessionId !== input.sessionId),
    ];
    return structuredClone(next);
  }
  return invoke<InboxItem>("upsert_inbox_item", { input });
}

export async function markInboxRead(id: string, messageId?: string | null): Promise<void> {
  if (!hasBackend()) {
    const item = previewData.inbox.find((entry) => entry.id === id);
    if (item) {
      item.read = true;
      item.unreadCount = 0;
      if (messageId) item.readMessageId = messageId;
    }
    return;
  }
  await invoke("mark_inbox_read", { id, messageId: messageId || null });
}

export async function markInboxUnread(id: string): Promise<void> {
  if (!hasBackend()) {
    const item = previewData.inbox.find((entry) => entry.id === id);
    if (item) {
      item.read = false;
      item.unreadCount = Math.max(1, item.unreadCount);
    }
    return;
  }
  await invoke("mark_inbox_unread", { id });
}

export async function markInboxAllRead(): Promise<void> {
  if (!hasBackend()) {
    for (const item of previewData.inbox) {
      item.read = true;
      item.unreadCount = 0;
    }
    return;
  }
  await invoke("mark_inbox_all_read");
}

export async function archiveInboxItem(id: string): Promise<void> {
  if (!hasBackend()) {
    previewData.inbox = previewData.inbox.filter((item) => item.id !== id);
    return;
  }
  await invoke("archive_inbox_item", { id });
}

export async function deleteInboxItem(id: string): Promise<void> {
  if (!hasBackend()) {
    previewData.inbox = previewData.inbox.filter((item) => item.id !== id);
    return;
  }
  await invoke("delete_inbox_item", { id });
}

export async function forkChatSession(
  sessionId: string,
  untilMessageId?: string | null,
): Promise<ChatSession> {
  if (!hasBackend()) throw new Error("请在桌面应用中复制会话");
  return invoke<ChatSession>("fork_chat_session", {
    sessionId,
    untilMessageId: untilMessageId ?? null,
  });
}

export async function compactChatSession(sessionId: string): Promise<string> {
  if (!hasBackend()) return "本地预览不会压缩对话。";
  return invoke<string>("compact_chat_session", { sessionId });
}

export async function resolvePermission(
  requestId: string,
  optionId: string,
  runId?: string | null,
): Promise<boolean> {
  if (!hasBackend()) return true;
  return invoke<boolean>("resolve_permission", { requestId, optionId, runId: runId || null });
}

export async function listAutomationRuns(automationId: string): Promise<AutomationRun[]> {
  if (!hasBackend()) return [];
  return invoke<AutomationRun[]>("list_automation_runs", { automationId });
}

export async function listWebhookDeliveries(automationId: string): Promise<WebhookDelivery[]> {
  if (!hasBackend()) return [];
  return invoke<WebhookDelivery[]>("list_webhook_deliveries", { automationId });
}

export async function getRunStatistics(days = 30, projectId = "", agentId = ""): Promise<RunStatistics> {
  if (!hasBackend()) return previewStatistics(days, projectId, agentId);
  return invoke<RunStatistics>("get_run_statistics", {
    days,
    projectId: projectId || null,
    agentId: agentId || null,
  });
}

/** 浏览器预览没有本机运行记录，用固定样本把用量页的图表和排行画出来。 */
function previewUsage(total: number, failed: number, seconds: number, share = 1) {
  const inputTokens = Math.round(total * 1800 * share);
  const outputTokens = Math.round(total * 420 * share);
  const cacheReadTokens = Math.round(total * 260 * share);
  return {
    total,
    failed,
    seconds,
    inputTokens,
    outputTokens,
    cacheReadTokens,
    cacheWriteTokens: 0,
    costUsd: Number(((inputTokens * 3 + outputTokens * 15 + cacheReadTokens * 0.3) / 1_000_000).toFixed(4)),
  };
}

function previewStatistics(days: number, projectId: string, agentId = ""): RunStatistics {
  const scale = projectId || agentId ? 0.4 : 1;
  const daily = [];
  const today = new Date();
  for (let offset = days - 1; offset >= 0; offset -= 1) {
    const date = new Date(today.getFullYear(), today.getMonth(), today.getDate() - offset);
    const key = `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
    const quiet = offset % 4 === 0;
    const total = quiet ? 0 : Math.max(1, Math.round((2 + (offset % 5)) * scale));
    const failed = !quiet && offset % 6 === 0 ? 1 : 0;
    daily.push({ date: key, ...previewUsage(total, failed, total * 210) });
  }
  const total = daily.reduce((sum, item) => sum + item.total, 0);
  const failed = daily.reduce((sum, item) => sum + item.failed, 0);
  const stopped = projectId || agentId ? 0 : 1;
  const completed = Math.max(0, total - failed - stopped);
  const totalSeconds = daily.reduce((sum, item) => sum + item.seconds, 0);
  const inputTokens = daily.reduce((sum, item) => sum + item.inputTokens, 0);
  const outputTokens = daily.reduce((sum, item) => sum + item.outputTokens, 0);
  const cacheReadTokens = daily.reduce((sum, item) => sum + item.cacheReadTokens, 0);
  const costUsd = daily.reduce((sum, item) => sum + item.costUsd, 0);
  const mikuTotal = Math.max(1, Math.round(total * 0.7));
  const mikuFailed = Math.min(failed, Math.max(0, failed - 1));
  const mikuUsage = previewUsage(mikuTotal, mikuFailed, totalSeconds * 0.7, 1);
  const reviewTotal = Math.max(0, total - mikuTotal);
  const reviewUsage = previewUsage(reviewTotal, failed - mikuFailed, totalSeconds * 0.3, 1);
  const agents = [
    { id: "miku", name: "Miku", completed: mikuTotal - mikuFailed, ...mikuUsage },
    { id: "reviewer", name: "审查员", completed: Math.max(0, completed - (mikuTotal - mikuFailed)), ...reviewUsage },
  ].filter((item) => item.total > 0);
  return {
    total,
    completed,
    failed,
    stopped,
    successRate: completed + failed === 0 ? 0 : (completed / (completed + failed)) * 100,
    averageDurationSeconds: total === 0 ? 0 : totalSeconds / total,
    totalSeconds,
    inputTokens,
    outputTokens,
    cacheReadTokens,
    cacheWriteTokens: 0,
    costUsd,
    daily,
    byRuntime: [
      { name: "cursor", total, completed, failed, seconds: totalSeconds, inputTokens, outputTokens, cacheReadTokens, cacheWriteTokens: 0, costUsd },
    ],
    byAgent: agentId ? agents.filter((item) => item.id === agentId) : agents,
  };
}

export async function saveSettings(settings: Record<string, string>): Promise<Record<string, string>> {
  if (!hasBackend()) {
    previewData.settings = { ...previewData.settings, ...settings };
    return structuredClone(previewData.settings);
  }
  return invoke<Record<string, string>>("save_settings", { settings });
}

/** 把前端已解析的界面语言同步到后端 tr! / 提示词缓存（设置 → 通用 → 语言）。 */
export async function syncAppLocale(locale: string): Promise<void> {
  if (!hasBackend()) return;
  await invoke<string>("sync_app_locale", { locale });
}

export async function appVersion(): Promise<string> {
  if (inTauri()) return getVersion();
  if (hasBackend()) return "dev";
  return "0.1.0";
}

export async function checkGitExecutable(path: string): Promise<string> {
  if (!hasBackend()) return "git version preview";
  return invoke<string>("check_git_executable", { path });
}

export async function generateBranchName(requirementName: string): Promise<string> {
  if (!hasBackend()) {
    await new Promise((resolve) => setTimeout(resolve, 480));
    const prefix = previewData.settings.branchPrefix || "feat";
    return `${prefix}/short-branch`;
  }
  return invoke<string>("generate_branch_name", { requirementName });
}

export async function createProject(name: string, note: string): Promise<Project> {
  if (!hasBackend()) {
    const now = new Date().toISOString();
    const project: Project = {
      id: crypto.randomUUID(),
      name,
      note,
      workspaceCount: 0,
      createdAt: now,
      openedAt: now,
    };
    previewData.projects.unshift(project);
    return structuredClone(project);
  }
  return invoke<Project>("create_project", { name, note });
}

export async function updateProject(id: string, name: string, note: string): Promise<Project> {
  if (!hasBackend()) {
    const project = previewData.projects.find((item) => item.id === id);
    if (!project) throw new Error("需求不存在");
    project.name = name;
    project.note = note;
    return structuredClone(project);
  }
  return invoke<Project>("update_project", { id, name, note });
}

export type DeleteProjectWorkspaceOptions = {
  workspaceId: string;
  deleteLocalBranch?: boolean;
  deleteRemoteBranch?: boolean;
  deleteCopyDirectory?: boolean;
};

export async function detachWorkspace(
  workspaceId: string,
  options?: DeleteProjectWorkspaceOptions,
): Promise<void> {
  if (!hasBackend()) return;
  await invoke("detach_workspace", {
    workspaceId,
    options: options
      ? {
          workspaceId,
          deleteLocalBranch: Boolean(options.deleteLocalBranch),
          deleteRemoteBranch: Boolean(options.deleteRemoteBranch),
          deleteCopyDirectory: Boolean(options.deleteCopyDirectory),
        }
      : null,
  });
}

export async function setProjectArchived(projectId: string, archived: boolean): Promise<string | null> {
  if (!hasBackend()) {
    const archivedAt = archived ? new Date().toISOString() : null;
    const project = previewData.projects.find((item) => item.id === projectId);
    if (project) project.archivedAt = archivedAt;
    return archivedAt;
  }
  return invoke<string | null>("set_project_archived", { projectId, archived });
}

export async function deleteProject(
  projectId: string,
  workspaceOptions: DeleteProjectWorkspaceOptions[] = [],
): Promise<void> {
  if (!hasBackend()) {
    previewData.projects = previewData.projects.filter((project) => project.id !== projectId);
    previewData.workspaces = previewData.workspaces.filter((workspace) => workspace.projectId !== projectId);
    return;
  }
  await invoke("delete_project", { projectId, workspaceOptions });
}

export async function selectFolder(): Promise<string | null> {
  const selected = await selectFolders();
  return selected[0] ?? null;
}

export async function selectPaths(directory: boolean): Promise<string[]> {
  // 系统文件对话框只在 WebView 里可用，浏览器桥不能调 plugin-dialog。
  if (!inTauri()) return [];
  const selected = await open({ directory, multiple: true });
  if (!selected) return [];
  return Array.isArray(selected) ? selected : [selected];
}

export type PickedPath = { path: string; isDirectory: boolean };

/** 选择器的起始目录：优先工作区，没有则让后端从用户主目录打开。 */
export function workspacePickDirectory(
  workspaces: { workPath?: string | null; sourcePath?: string | null }[],
): string | undefined {
  for (const item of workspaces) {
    const path = (item.workPath || item.sourcePath || "").trim();
    if (path) return path;
  }
  return undefined;
}

/** 系统选择器：一次可多选文件和/或文件夹（macOS 支持混选）。 */
export async function selectFilesOrFolders(directory?: string): Promise<PickedPath[]> {
  // 系统选择器会弹在主机上，网页设备不可用
  if (!hasBackend() || isWebClient()) return [];
  return invoke<PickedPath[]>("select_files_or_folders", {
    directory: directory?.trim() || null,
  });
}

export async function selectFolders(): Promise<string[]> {
  if (!inTauri()) return [];
  const selected = await open({ directory: true, multiple: true });
  if (Array.isArray(selected)) return selected;
  return typeof selected === "string" ? [selected] : [];
}

export async function addWorkspace(
  projectId: string,
  sourcePath: string,
  mode: "isolated" | "direct",
  baseRef?: string | null,
  checkoutName?: string | null,
  createBranch?: boolean,
): Promise<Workspace> {
  if (!hasBackend()) throw new Error("请在 Tauri 应用中选择并添加本机目录");
  return invoke<Workspace>("add_workspace", {
    projectId,
    sourcePath,
    mode,
    baseRef,
    checkoutName,
    createBranch,
  });
}

export async function scanWorkspaceCandidates(sourcePath: string): Promise<WorkspaceCandidate[]> {
  if (!hasBackend()) return [];
  return invoke<WorkspaceCandidate[]>("scan_workspace_candidates", { sourcePath });
}

export async function searchWorkspace(
  workspaceId: string,
  options: {
    query: string;
    caseSensitive: boolean;
    wholeWord: boolean;
    regex: boolean;
    include: string;
    exclude: string;
    useExcludeSettings?: boolean;
  },
  cancelKey?: string,
): Promise<{
  matches: Array<{
    path: string;
    line: number;
    column: number;
    length: number;
    preview: string;
    previewColumn: number;
  }>;
  truncated: boolean;
  error: string;
}> {
  if (!hasBackend()) return { matches: [], truncated: false, error: "" };
  return invoke("search_workspace", {
    workspaceId,
    query: options.query,
    caseSensitive: options.caseSensitive,
    wholeWord: options.wholeWord,
    useRegex: options.regex,
    include: options.include,
    exclude: options.exclude,
    useExcludeSettings: options.useExcludeSettings !== false,
    cancelKey,
  });
}

export interface TerminalProfile {
  id: string;
  name: string;
  path: string;
  args: string[];
  /** pwsh / bash / git-bash / zsh / fish / cmd / other */
  kind: string;
  isDefault: boolean;
}

export interface OpenedTerminal {
  id: string;
  pid: number;
  profileId: string;
  shell: string;
  kind: string;
  /** 是否注入了 shell 集成脚本（OSC 633）。 */
  integration: boolean;
}

export interface OpenTerminalInfo {
  id: string;
  title: string;
  cwd: string;
  pid: number;
}

export async function terminalListOpen(): Promise<OpenTerminalInfo[]> {
  if (!hasBackend()) return [];
  return invoke<OpenTerminalInfo[]>("terminal_list_open");
}

export async function terminalReadScreen(id: string): Promise<string> {
  if (!hasBackend()) return "";
  return invoke<string>("terminal_read_screen", { id });
}

export async function terminalOpen(cwd: string, profile?: string): Promise<OpenedTerminal> {
  if (!hasBackend()) throw new Error("浏览器预览不能启动终端");
  return invoke<OpenedTerminal>("terminal_open", { cwd, profile: profile || null });
}

export interface HostDevice {
  id: string;
  name: string;
  platform: "ios" | "android";
  kind: "simulator" | "emulator" | "phone";
  state: "booted" | "off";
  detail: string;
  host?: string;
}

export interface DeviceSshHost {
  alias: string;
  target: string;
  label?: string;
}

export async function listDeviceHosts(): Promise<DeviceSshHost[]> {
  if (!hasBackend()) return showcaseDeviceHosts();
  return invoke("list_device_hosts");
}

export async function addDeviceHost(target: string, label?: string): Promise<DeviceSshHost> {
  return invoke("add_device_host", { target, label: label || null });
}

export async function removeDeviceHost(alias: string): Promise<void> {
  await invoke("remove_device_host", { alias });
}

export async function listHostDevices(): Promise<{ devices: HostDevice[]; notes: string[] }> {
  if (!hasBackend()) return showcaseHostDevices();
  return invoke("list_host_devices");
}

export async function devicePower(id: string, on: boolean): Promise<void> {
  await invoke("device_power", { id, on });
}

export async function deviceScreenshot(id: string): Promise<{ pngBase64: string; width: number; height: number }> {
  return invoke("device_screenshot", { id });
}

export async function writeUserFile(path: string, bytes: Uint8Array): Promise<void> {
  await invoke("write_user_file", { path, bytesBase64: bytesToBase64(bytes) });
}

export async function deviceHubBase(host?: string | null): Promise<string> {
  return invoke("device_hub_base", { host: host || null });
}

export async function deviceHubForget(host: string): Promise<void> {
  await invoke("device_hub_forget", { host });
}

export async function deviceHubHttp(method: string, path: string, body?: string): Promise<{ status: number; body: string }> {
  return invoke("device_hub_http", { method, path, body: body ?? null });
}

export async function deviceUi(id: string, action: "appearance" | "text", value: string): Promise<void> {
  await invoke("device_ui", { id, action, value });
}

export async function deviceAction(input: {
  id: string;
  action: string;
  value?: string;
  appId?: string;
  permission?: string;
  decision?: string;
  latitude?: number;
  longitude?: number;
}): Promise<void> {
  await invoke("device_action", {
    id: input.id,
    action: input.action,
    value: input.value ?? null,
    appId: input.appId ?? null,
    permission: input.permission ?? null,
    decision: input.decision ?? null,
    latitude: input.latitude ?? null,
    longitude: input.longitude ?? null,
  });
}

export async function deviceInput(input: {
  id: string;
  action: string;
  x?: number;
  y?: number;
  x2?: number;
  y2?: number;
  text?: string;
}): Promise<void> {
  await invoke("device_input", input);
}

export async function terminalProfiles(): Promise<TerminalProfile[]> {
  if (!hasBackend()) return [];
  return invoke<TerminalProfile[]>("terminal_profiles");
}

export interface ResolvedTerminalPath {
  path: string;
  isDirectory: boolean;
}

export async function terminalResolvePaths(cwd: string, candidates: string[]): Promise<Array<ResolvedTerminalPath | null>> {
  if (!hasBackend() || !candidates.length) return candidates.map(() => null);
  return invoke<Array<ResolvedTerminalPath | null>>("terminal_resolve_paths", { cwd, candidates });
}

export async function terminalClipboardText(): Promise<string> {
  // 网页设备要读的是浏览器这端的剪贴板，不是主机的
  if (!hasBackend() || isWebClient()) return navigator.clipboard?.readText?.() ?? "";
  return invoke<string>("terminal_clipboard_text");
}

export async function terminalFreePort(port: number): Promise<number> {
  if (!hasBackend()) return 0;
  return invoke<number>("terminal_free_port", { port });
}

export async function terminalCommandNames(): Promise<string[]> {
  if (!hasBackend()) return [];
  return invoke<string[]>("terminal_command_names");
}

export async function terminalWrite(id: string, data: string): Promise<void> {
  if (!hasBackend()) return;
  await invoke("terminal_write", { id, data });
}

export async function terminalResize(id: string, cols: number, rows: number): Promise<void> {
  if (!hasBackend()) return;
  await invoke("terminal_resize", { id, cols, rows });
}

export async function terminalClose(id: string): Promise<void> {
  if (!hasBackend()) return;
  await invoke("terminal_close", { id });
}

export async function terminalPublish(input: {
  id: string;
  title: string;
  cwd: string;
  lineOffset: number;
  text: string;
  active: boolean;
}): Promise<void> {
  if (!hasBackend()) return;
  await invoke("terminal_publish", input);
}

export interface TerminalService {
  id: string;
  ports: number[];
}

export async function terminalServices(): Promise<TerminalService[]> {
  if (!hasBackend()) return [];
  return invoke<TerminalService[]>("terminal_services");
}

export async function listQuickOpenFiles(workspaceId: string): Promise<FileEntry[]> {
  if (!hasBackend()) return [];
  return invoke<FileEntry[]>("list_quick_open_files", { workspaceId });
}

export interface SourceFileRecord {
  path: string;
  mtime: number;
  content?: string | null;
}

export async function collectSourceFiles(
  workspaceId: string,
  extensions: string[],
  known: Record<string, number>,
): Promise<{ files: SourceFileRecord[]; truncated: boolean }> {
  if (!hasBackend()) return { files: [], truncated: false };
  return invoke("collect_source_files", { workspaceId, extensions, known });
}

export interface TypingFileRecord {
  path: string;
  diskPath?: string | null;
  content: string;
}

export async function collectWorkspaceTypings(workspaceId: string): Promise<TypingFileRecord[]> {
  if (!hasBackend()) return [];
  return invoke<TypingFileRecord[]>("collect_workspace_typings", { workspaceId });
}

export interface LspServerInfo {
  id: string;
  command: string;
  rootPath: string;
  initializationOptions?: unknown;
}

export async function lspStart(workspaceId: string, language: string): Promise<LspServerInfo | null> {
  if (!hasBackend()) return null;
  return invoke<LspServerInfo | null>("lsp_start", { workspaceId, language });
}

export async function lspSend(id: string, message: string): Promise<void> {
  if (!hasBackend()) return;
  await invoke("lsp_send", { id, message });
}

export async function lspStop(id: string): Promise<void> {
  if (!hasBackend()) return;
  await invoke("lsp_stop", { id });
}

export function isTauriRuntime(): boolean {
  return inTauri();
}

export async function listWorkspaceTree(workspaceId: string): Promise<FileEntry[]> {
  if (!hasBackend()) return [];
  return invoke<FileEntry[]>("list_workspace_tree", { workspaceId });
}

export async function listWorkspaceDirectory(
  workspaceId: string,
  path?: string,
): Promise<FileEntry[]> {
  if (!hasBackend()) return showcaseDirectory(workspaceId, path);
  return invoke<FileEntry[]>("list_workspace_directory", { workspaceId, path: path || null });
}

const FILE_MISSING_PREFIX = "NOT_FOUND:";

/** 读文件时文件已不在（被删或被移走）。 */
export class FileMissingError extends Error {}

export async function readWorkspaceFile(workspaceId: string, path: string): Promise<FileContent> {
  if (!hasBackend()) {
    const file = showcaseFile(workspaceId, path);
    if (!file) throw new Error("浏览器预览不能读取本机文件");
    return file;
  }
  return invoke<FileContent>("read_workspace_file", { workspaceId, path }).catch((cause) => {
    const message = cause instanceof Error ? cause.message : String(cause);
    if (!message.startsWith(FILE_MISSING_PREFIX)) throw cause;
    throw new FileMissingError(message.slice(FILE_MISSING_PREFIX.length));
  });
}

export async function readSessionScratchFile(sessionId: string, path: string): Promise<FileContent> {
  if (!hasBackend()) throw webRunOnly();
  return invoke("read_session_scratch_file", { sessionId, path });
}

export async function readExternalFile(path: string): Promise<FileContent> {
  if (!hasBackend()) throw new Error("浏览器预览不能读取本机文件");
  return invoke<FileContent>("read_external_file", { path });
}

export async function listExternalDirectory(path: string): Promise<FileEntry[]> {
  if (!hasBackend()) return [];
  return invoke<FileEntry[]>("list_external_directory", { path });
}

export async function writeWorkspaceFile(
  workspaceId: string,
  path: string,
  content: string,
): Promise<void> {
  if (!hasBackend()) throw new Error("浏览器预览不能写入本机文件");
  await invoke("write_workspace_file", { workspaceId, path, content });
}

export async function createWorkspaceFile(
  workspaceId: string,
  path: string,
  content = "",
): Promise<void> {
  if (!hasBackend()) throw new Error("浏览器预览不能创建本机文件");
  await invoke("create_workspace_file", { workspaceId, path, content });
}

export async function createWorkspaceDirectory(workspaceId: string, path: string): Promise<void> {
  if (!hasBackend()) throw new Error("浏览器预览不能创建本机文件夹");
  await invoke("create_workspace_directory", { workspaceId, path });
}

export async function renameWorkspaceEntry(
  workspaceId: string,
  from: string,
  to: string,
): Promise<void> {
  if (!hasBackend()) throw new Error("浏览器预览不能重命名本机文件");
  await invoke("rename_workspace_entry", { workspaceId, from, to });
}

export async function deleteWorkspaceEntry(workspaceId: string, path: string): Promise<void> {
  if (!hasBackend()) throw new Error("浏览器预览不能删除本机文件");
  await invoke("delete_workspace_entry", { workspaceId, path });
}

export async function revealWorkspacePath(workspaceId: string, path?: string): Promise<void> {
  if (!hasBackend()) throw new Error("浏览器预览不能打开本机资源管理器");
  await invoke("reveal_workspace_path", { workspaceId, path: path || null });
}

export async function listProjectGitStatus(projectId: string): Promise<GitRepositoryStatus[]> {
  if (!hasBackend()) return showcaseGit(projectId);
  return invoke<GitRepositoryStatus[]>("list_project_git_status", { projectId });
}

export async function workspaceDirectorySizes(
  workspaceIds: string[],
): Promise<{ id: string; bytes: number; missing: boolean }[]> {
  if (!hasBackend() || !workspaceIds.length) return [];
  return invoke("workspace_directory_sizes", { workspaceIds });
}

export type CheckoutGap = {
  workspaceId: string;
  sourcePath: string;
  branch: string | null;
  kind: string;
};

export async function checkoutGaps(projectId: string): Promise<CheckoutGap[]> {
  if (!hasBackend()) return [];
  return invoke<CheckoutGap[]>("checkout_gaps", { projectId });
}

export async function gitIndexFile(workspaceId: string, path: string): Promise<GitIndexFile> {
  if (!hasBackend()) return { inRepo: false, tracked: false, binary: false, content: "" };
  return invoke<GitIndexFile>("git_index_file", { workspaceId, path });
}

export async function gitHeadFile(workspaceId: string, path: string): Promise<GitIndexFile> {
  if (!hasBackend()) return { inRepo: false, tracked: false, binary: false, content: "" };
  return invoke<GitIndexFile>("git_head_file", { workspaceId, path });
}

export async function gitBlameLine(
  workspaceId: string,
  path: string,
  line: number,
  revision?: string,
): Promise<GitLineBlame | null> {
  if (!hasBackend()) return null;
  return invoke<GitLineBlame | null>("git_blame_line", {
    workspaceId,
    path,
    line,
    revision: revision ?? null,
  });
}

/** 整文件 blame：`null` 表示不在仓库里；空数组表示整个文件都没有历史（尚未提交）。 */
export async function gitBlameFile(workspaceId: string, path: string): Promise<GitLineBlame[] | null> {
  if (!hasBackend()) return null;
  return invoke<GitLineBlame[] | null>("git_blame_file", { workspaceId, path });
}

export async function gitRevisionFile(
  workspaceId: string,
  revision: string,
  path: string,
): Promise<GitIndexFile> {
  if (!hasBackend()) return { inRepo: false, tracked: false, binary: false, content: "" };
  return invoke<GitIndexFile>("git_revision_file", { workspaceId, revision, path });
}

export async function gitLog(
  workspaceId: string,
  skip: number,
  limit: number,
  path?: string,
  options?: { range?: string; grep?: string },
): Promise<GitHistoryPage> {
  if (!hasBackend()) return { items: [], hasMore: false };
  return invoke<GitHistoryPage>("git_log_workspace", {
    workspaceId,
    skip,
    limit,
    path: path ?? null,
    range: options?.range ?? null,
    grep: options?.grep ?? null,
  });
}

export async function gitCompareRefs(
  workspaceId: string,
  base: string,
  head: string,
): Promise<GitCompareRefs> {
  if (!hasBackend()) return { ahead: 0, behind: 0, files: 0 };
  return invoke<GitCompareRefs>("git_compare_refs_workspace", { workspaceId, base, head });
}

export async function gitCommitFiles(workspaceId: string, hash: string): Promise<GitCommitFile[]> {
  if (!hasBackend()) return [];
  return invoke<GitCommitFile[]>("git_commit_files", { workspaceId, hash });
}

export async function gitRemoveFiles(workspaceId: string, paths: string[]): Promise<void> {
  if (!hasBackend()) return;
  await invoke("git_remove_files", { workspaceId, paths });
}

export async function gitStageFiles(
  workspaceId: string,
  paths: string[],
  staged: boolean,
): Promise<void> {
  if (!hasBackend()) return;
  await invoke("git_stage_files", { workspaceId, paths, staged });
}

export async function gitStageContents(
  workspaceId: string,
  path: string,
  contents: string,
): Promise<void> {
  if (!hasBackend()) return;
  await invoke("git_stage_contents", { workspaceId, path, contents });
}

export async function gitDiscardFiles(workspaceId: string, paths: string[]): Promise<void> {
  if (!hasBackend()) return;
  await invoke("git_discard_files", { workspaceId, paths });
}

export async function gitStageRepository(workspaceId: string, staged: boolean): Promise<void> {
  if (!hasBackend()) return;
  await invoke("git_stage_repository", { workspaceId, staged });
}

export async function generateGitCommitMessage(workspaceId: string): Promise<string> {
  if (!hasBackend()) return "feat: update workspace changes";
  return invoke<string>("generate_git_commit_message", { workspaceId });
}

export async function gitCommitWorkspace(
  workspaceId: string,
  message: string,
  skipVerify = false,
): Promise<GitRepositoryStatus> {
  return invoke<GitRepositoryStatus>("git_commit_workspace", { workspaceId, message, skipVerify });
}

export async function gitCommitMultiple(inputs: GitCommitInput[]): Promise<GitRepositoryStatus[]> {
  return invoke<GitRepositoryStatus[]>("git_commit_multiple", { inputs });
}

export async function gitSwitchWorkspaceBranch(
  workspaceId: string,
  branch: string,
  create: boolean,
  from?: string | null,
  detach = false,
): Promise<GitRepositoryStatus> {
  return invoke<GitRepositoryStatus>("git_switch_workspace_branch", {
    workspaceId,
    branch,
    create,
    from: from || null,
    detach,
  });
}

export async function gitGraphCommitAction(
  workspaceId: string,
  action: string,
  hash: string,
  name = "",
): Promise<void> {
  await invoke("git_graph_commit_action", { workspaceId, action, hash, name });
}

export interface BranchRenameReport {
  previousBranch: string;
  localRenamed: boolean;
  localBranch: string;
  remoteAttempted: boolean;
  remoteOk: boolean;
  remoteError: string;
  hadUpstream: boolean;
  upstream: string;
}

export async function gitRenameWorkspaceBranch(
  workspaceId: string,
  branch: string,
  renameRemote = false,
): Promise<BranchRenameReport> {
  return invoke<BranchRenameReport>("git_rename_workspace_branch", { workspaceId, branch, renameRemote });
}

export async function gitSetBranchUpstream(workspaceId: string, upstream: string): Promise<string> {
  return invoke<string>("git_set_branch_upstream", { workspaceId, upstream });
}

export async function gitMergeWorkspaceBranch(
  workspaceId: string,
  branch: string,
): Promise<GitRepositoryStatus> {
  return invoke<GitRepositoryStatus>("git_merge_workspace_branch", { workspaceId, branch });
}

export async function gitAbortWorkspaceMerge(workspaceId: string): Promise<GitRepositoryStatus> {
  return invoke<GitRepositoryStatus>("git_abort_workspace_merge", { workspaceId });
}

function previewMergeTarget(target: string): NonNullable<MergePreview["target"]> {
  const branch = target.replace(/^origin\//, "");
  const display = target.startsWith("origin/") ? target : `origin/${branch}`;
  const base = {
    branch,
    remote: "origin",
    display,
    exists: true,
    hasRemoteBranch: true,
    commits: 5,
    files: 12,
    targetAhead: 0,
    conflictFiles: [] as string[],
    checkedOutAt: branch === "main" ? "~/dev/app" : null,
    plan: "fast_forward",
  };
  if (branch.includes("release")) {
    return {
      ...base,
      plan: "conflict",
      commits: 2,
      files: 2,
      targetAhead: 1,
      conflictFiles: ["src/auth.ts", "src/login.vue"],
    };
  }
  if (branch.includes("develop")) {
    return { ...base, plan: "merge", commits: 4, files: 6, targetAhead: 2 };
  }
  return base;
}

export async function gitMergePreview(workspaceId: string, target: string | null): Promise<MergePreview> {
  if (!hasBackend()) {
    // 浏览器预览：给出一份固定数据，便于调样式
    return {
      sourceLabel: "feature/login",
      sourceCommit: "a3f9c21",
      dirty: true,
      unpushed: 1,
      missingUpstream: false,
      hasRemote: true,
      origin: { baseRef: "main", baseCommit: "7be41d0", commits: 5, files: 12 },
      target: target ? previewMergeTarget(target) : null,
    };
  }
  return invoke<MergePreview>("git_merge_preview", { workspaceId, target });
}

export async function gitMergeIntoBranch(input: {
  workspaceId: string;
  target: string;
  push: boolean;
  skipVerify?: boolean;
  chatTargetType: "agent" | "squad";
  chatTargetId: string;
}): Promise<MergeIntoResult> {
  if (!hasBackend()) throw new Error("浏览器预览不能执行合并");
  return invoke<MergeIntoResult>("git_merge_into_branch", { input });
}

export async function gitPullMergeSession(mergeId: string): Promise<MergePullResult> {
  if (!hasBackend()) throw new Error("浏览器预览不能拉取远程");
  return invoke<MergePullResult>("git_pull_merge_session", { mergeId });
}

export async function gitFinishMergeSession(mergeId: string, skipVerify = false): Promise<MergeFinishResult> {
  return invoke<MergeFinishResult>("git_finish_merge_session", { mergeId, skipVerify });
}

export async function gitAbortMergeSession(mergeId: string): Promise<void> {
  await invoke("git_abort_merge_session", { mergeId });
}

export async function gitLeaveMergeSession(mergeId: string): Promise<void> {
  await invoke("git_leave_merge_session", { mergeId });
}

export async function gitFetchWorkspace(workspaceId: string): Promise<GitRepositoryStatus> {
  if (!hasBackend()) throw new Error("浏览器预览不能刷新远程");
  return invoke<GitRepositoryStatus>("git_fetch_workspace", { workspaceId });
}

export async function gitPullWorkspace(workspaceId: string, skipVerify = false): Promise<GitRepositoryStatus> {
  if (!hasBackend()) throw new Error("浏览器预览不能拉取远程");
  return invoke<GitRepositoryStatus>("git_pull_workspace", { workspaceId, skipVerify });
}

export async function gitPushWorkspace(workspaceId: string, skipVerify = false): Promise<GitRepositoryStatus> {
  if (!hasBackend()) throw new Error("浏览器预览不能推送远程");
  return invoke<GitRepositoryStatus>("git_push_workspace", { workspaceId, skipVerify });
}

export async function gitSyncWorkspace(workspaceId: string, skipVerify = false): Promise<GitRepositoryStatus> {
  if (!hasBackend()) throw new Error("浏览器预览不能同步远程");
  return invoke<GitRepositoryStatus>("git_sync_workspace", { workspaceId, skipVerify });
}

export async function gitRepairWorktreeRuntime(workspaceId: string): Promise<string> {
  if (!hasBackend()) throw new Error("浏览器预览不能补钩子运行时");
  return invoke<string>("git_repair_worktree_runtime", { workspaceId });
}

/** base64 每 4 个字符承载 3 字节原文 */
const BASE64_PAYLOAD_RATIO = 3 / 4;

export async function savePastedAttachment(
  bytesBase64: string,
  mimeType: string,
  name?: string,
): Promise<MessageAttachmentInput> {
  if (!hasBackend()) {
    throw new Error("当前环境不支持粘贴图片");
  }
  if (isWebClient() && (bytesBase64?.length ?? 0) >= MAX_FRAME_BYTES) {
    throw new Error(t("web.attachment.tooLarge", { size: Math.floor((MAX_FRAME_BYTES * BASE64_PAYLOAD_RATIO) / BYTES_PER_MB) }));
  }
  return invoke<MessageAttachmentInput>("save_pasted_attachment", { bytesBase64, mimeType, name });
}

export async function selectMessageAttachments(): Promise<MessageAttachmentInput[]> {
  if (!inTauri()) return [];
  const selected = await open({
    directory: false,
    multiple: true,
    filters: [{ name: "支持的附件", extensions: ["png", "jpg", "jpeg", "gif", "webp", "pdf", "txt", "md", "json", "csv", "log", "zip"] }],
  });
  const paths = Array.isArray(selected) ? selected : selected ? [selected] : [];
  return paths.map((path) => {
    const name = path.split(/[\\/]/).pop() || "附件";
    const extension = name.split(".").pop()?.toLowerCase() ?? "";
    const mimeType = ({ png: "image/png", jpg: "image/jpeg", jpeg: "image/jpeg", gif: "image/gif", webp: "image/webp", pdf: "application/pdf" } as Record<string, string>)[extension] ?? "application/octet-stream";
    return { name, path, mimeType, size: 0 };
  });
}

export async function listFeishuContacts(): Promise<{ enabled: boolean; contacts: FeishuContact[] }> {
  if (!hasBackend()) return { enabled: false, contacts: [] };
  return invoke("list_feishu_contacts");
}

export async function resendFeishuSend(id: string): Promise<void> {
  if (!hasBackend()) return;
  await invoke("resend_feishu_send", { id });
}

export async function sendMessage(
  sessionId: string,
  content: string,
  attachments: MessageAttachmentInput[] = [],
  requestedMode?: RunMode,
  source?: MessageSourceInput,
  feishuRecipients?: FeishuRecipientInput[],
  mentions?: { kind: string; id: string; intent: string }[],
): Promise<ChatMessage[]> {
  if (!hasBackend()) {
    const createdAt = new Date().toISOString();
    const details = {
      runId: null,
      failureReason: null,
      elapsedMs: null,
      messageKind: "message" as const,
      quickActions: [],
      timeline: [],
      attachments: [],
    };
    return [
      {
        id: crypto.randomUUID(), sessionId, role: "user", content, createdAt, requestedMode, ...details,
        ...(source ? { sourceType: source.sourceType, sourceMeta: source.meta } : {}),
      },
      {
        id: crypto.randomUUID(),
        sessionId,
        role: "assistant",
        content: "消息已进入本地调度队列。接入运行时后，将由所选智能体或小队队长执行。",
        createdAt,
        ...details,
      },
    ];
  }
  return invoke<ChatMessage[]>("send_message", {
    sessionId,
    content,
    attachments,
    requestedMode,
    source: source ?? null,
    feishuRecipients: feishuRecipients ?? [],
    mentions: mentions ?? [],
  });
}

export type SessionDelegation = {
  id: string;
  sessionId: string;
  kind: string;
  fromAgentId: string;
  toAgentId: string | null;
  brief: string;
  status: string;
  result: string | null;
  afterId: string | null;
  createdAt: string;
  participants?: string[];
  nextAgentId?: string | null;
  transcript?: string | null;
};

export async function listSessionDelegations(sessionId: string): Promise<SessionDelegation[]> {
  if (!hasBackend()) return [];
  return invoke<SessionDelegation[]>("list_session_delegations", { sessionId });
}

export async function cancelDelegation(delegationId: string): Promise<void> {
  if (!hasBackend()) return;
  await invoke("cancel_delegation", { delegationId });
}

export async function listMessageQueue(): Promise<PersistedQueuedMessage[]> {
  if (!hasBackend()) return [];
  return invoke<PersistedQueuedMessage[]>("list_message_queue");
}

export async function saveMessageQueue(items: PersistedQueuedMessage[]): Promise<void> {
  if (!hasBackend()) return;
  await invoke("save_message_queue", { items });
}

export async function stopRun(runId: string): Promise<void> {
  if (!hasBackend()) return;
  await invoke("stop_run", { runId });
}

export async function loadSessionDiffData(sessionId: string): Promise<SessionDiffData> {
  if (!hasBackend()) return { snapshots: [], chunkStates: [], messageIds: [] };
  return invoke<SessionDiffData>("load_session_diff_data", { sessionId });
}

export async function loadActiveDiffData(): Promise<ActiveDiffData> {
  if (!hasBackend()) return { snapshots: [], chunkStates: [], baselines: [] };
  return invoke<ActiveDiffData>("load_active_diff_data");
}

export async function saveFileBaseline(
  workspaceId: string,
  filePath: string,
  content: string,
): Promise<void> {
  if (!hasBackend()) return;
  await invoke("save_file_baseline", { workspaceId, filePath, content });
}

export async function deleteFileBaseline(workspaceId: string, filePath: string): Promise<void> {
  if (!hasBackend()) return;
  await invoke("delete_file_baseline", { workspaceId, filePath });
}

export async function getSnapshotContent(
  messageId: string,
  workspaceId: string,
  filePath: string,
): Promise<string> {
  if (!hasBackend()) return "";
  return invoke<string>("get_snapshot_content", { messageId, workspaceId, filePath });
}

export async function getTurnSnapshots(
  messageId: string,
  workspaceId: string,
): Promise<SnapshotEntry[]> {
  if (!hasBackend()) return [];
  return invoke<SnapshotEntry[]>("get_turn_snapshots", { messageId, workspaceId });
}

export async function updateChunkState(input: {
  messageId: string;
  workspaceId: string;
  filePath: string;
  chunkKey: string;
  status: "accepted" | "undone" | "pending";
}): Promise<void> {
  if (!hasBackend()) return;
  await invoke("update_chunk_state", input);
}

export async function deleteSnapshotsFrom(
  messageId: string,
  workspaceId: string,
  sessionId: string,
): Promise<void> {
  if (!hasBackend()) return;
  await invoke("delete_snapshots_from", { messageId, workspaceId, sessionId });
}

export async function truncateSessionFromMessage(
  sessionId: string,
  messageId: string,
  alsoClearSnapshots = true,
): Promise<void> {
  if (!hasBackend()) return;
  await invoke("truncate_session_from_message", {
    sessionId,
    messageId,
    alsoClearSnapshots,
  });
}

export async function listChannelInstallations(): Promise<ChannelInstallation[]> {
  if (!hasBackend()) return [];
  return invoke<ChannelInstallation[]>("list_channel_installations");
}

export async function saveChannelInstallation(
  input: ChannelInstallationInput,
): Promise<ChannelInstallation> {
  if (!hasBackend()) {
    return { ...input, id: input.id ?? "preview", botName: null, botOpenId: null, pairingCode: "000000", status: "disconnected", lastError: null, hasSecret: true } as ChannelInstallation;
  }
  return invoke<ChannelInstallation>("save_channel_installation", { input });
}

export async function deleteChannelInstallation(id: string): Promise<void> {
  if (!hasBackend()) return;
  await invoke("delete_channel_installation", { id });
}

export async function setChannelGroupEnabled(id: string, enabled: boolean): Promise<void> {
  if (!hasBackend()) return;
  await invoke("set_channel_group_enabled", { id, enabled });
}

export async function setChannelEnabled(id: string, enabled: boolean): Promise<void> {
  if (!hasBackend()) return;
  await invoke("set_channel_enabled", { id, enabled });
}

export interface WeixinLoginView {
  sessionId: string;
  status: "wait" | "scanned" | "need_verifycode" | "expired" | "confirmed" | "error" | string;
  imageUrl: string;
  installationId?: string | null;
}

export async function beginWeixinLogin(input: {
  name: string;
  projectId?: string | null;
}): Promise<WeixinLoginView> {
  if (!hasBackend()) {
    return { sessionId: "preview", status: "wait", imageUrl: "", installationId: null };
  }
  return invoke<WeixinLoginView>("begin_weixin_login", { input });
}

export async function pollWeixinLogin(sessionId: string): Promise<WeixinLoginView> {
  if (!hasBackend()) return { sessionId, status: "expired", imageUrl: "" };
  return invoke<WeixinLoginView>("poll_weixin_login", { sessionId });
}

export async function submitWeixinVerifyCode(sessionId: string, code: string): Promise<void> {
  if (!hasBackend()) return;
  await invoke("submit_weixin_verify_code", { sessionId, code });
}

export interface FeishuPersonalView {
  sessionId: string;
  status: "pending" | "confirmed" | "expired" | "denied" | string;
  qrSvg: string;
  pollIntervalSeconds: number;
  installationId?: string | null;
  message?: string | null;
}

export async function beginFeishuPersonal(input: {
  name: string;
  region: "feishu" | "lark";
  groupEnabled: boolean;
}): Promise<FeishuPersonalView> {
  if (!hasBackend()) {
    return { sessionId: "preview", status: "pending", qrSvg: "", pollIntervalSeconds: 5 };
  }
  return invoke<FeishuPersonalView>("begin_feishu_personal", { input });
}

export async function pollFeishuPersonal(sessionId: string): Promise<FeishuPersonalView> {
  if (!hasBackend()) {
    return { sessionId, status: "expired", qrSvg: "", pollIntervalSeconds: 5 };
  }
  return invoke<FeishuPersonalView>("poll_feishu_personal", { sessionId });
}

export async function testChannelInstallation(
  id: string,
): Promise<Record<string, string>> {
  if (!hasBackend()) return { name: "预览机器人", openId: "ou_preview" };
  return invoke<Record<string, string>>("test_channel_installation", { id });
}

export async function listChannelGroups(id: string): Promise<import("../domain/types").ChannelGroup[]> {
  if (!hasBackend()) return [];
  return invoke("list_channel_groups", { id });
}

export async function refreshChannelGroups(id: string): Promise<import("../domain/types").ChannelGroup[]> {
  if (!hasBackend()) return [];
  return invoke("refresh_channel_groups", { id });
}

export async function removeChannelGroup(id: string, chatId: string): Promise<void> {
  if (!hasBackend()) return;
  await invoke("remove_channel_group", { id, chatId });
}

export async function setChannelGroupNote(id: string, chatId: string, note: string): Promise<void> {
  if (!hasBackend()) return;
  await invoke("set_channel_group_note", { id, chatId, note });
}

export async function setChannelGroupTarget(
  id: string,
  chatId: string,
  targetType: "agent" | "squad" | null,
  targetId: string | null,
): Promise<void> {
  if (!hasBackend()) return;
  await invoke("set_channel_group_target", { id, chatId, targetType, targetId });
}

export async function setChannelGroupGrant(
  id: string,
  chatId: string,
  grant: import("../domain/channel-grant").ChannelGrant,
): Promise<void> {
  if (!hasBackend()) return;
  await invoke("set_channel_group_grant", { id, chatId, grant });
}

export async function listChannelAllowedUsers(id: string): Promise<ChannelUser[]> {
  if (!hasBackend()) return [];
  return invoke<ChannelUser[]>("list_channel_allowed_users", { id });
}

export async function removeChannelAllowedUser(id: string, userId: string): Promise<void> {
  if (!hasBackend()) return;
  await invoke("remove_channel_allowed_user", { id, userId });
}

export async function setChannelUserNote(id: string, userId: string, note: string): Promise<void> {
  if (!hasBackend()) return;
  await invoke("set_channel_user_note", { id, userId, note });
}

export async function setChannelUserTarget(
  id: string,
  userId: string,
  targetType: "agent" | "squad" | null,
  targetId: string | null,
): Promise<void> {
  if (!hasBackend()) return;
  await invoke("set_channel_user_target", { id, userId, targetType, targetId });
}

export async function setChannelPairingRequired(id: string, required: boolean): Promise<void> {
  if (!hasBackend()) return;
  await invoke("set_channel_pairing_required", { id, required });
}

export async function setChannelDefaults(
  id: string,
  targetType: "agent" | "squad" | null,
  targetId: string | null,
  grant: import("../domain/channel-grant").ChannelGrant,
): Promise<void> {
  if (!hasBackend()) return;
  await invoke("set_channel_defaults", { id, targetType, targetId, grant });
}

export async function setChannelUserGrant(
  id: string,
  userId: string,
  grant: import("../domain/channel-grant").ChannelGrant,
): Promise<void> {
  if (!hasBackend()) return;
  await invoke("set_channel_user_grant", { id, userId, grant });
}

export async function rotateChannelPairingCode(id: string): Promise<string> {
  if (!hasBackend()) return "000000";
  return invoke<string>("rotate_channel_pairing_code", { id });
}

// ---------- 工作流（src-tauri/src/workflow/commands.rs） ----------

function webRunOnly(): Error {
  return new Error(t("workflow.web.runUnavailable"));
}

export async function listWorkflows(): Promise<WorkflowSummary[]> {
  if (!hasBackend()) return memoryListWorkflows();
  return invoke<WorkflowSummary[]>("list_workflows");
}

export async function getWorkflow(workflowId: string): Promise<WorkflowDetail> {
  if (!hasBackend()) return memoryGetWorkflow(workflowId);
  return invoke<WorkflowDetail>("get_workflow", { workflowId });
}

export async function createWorkflow(input: { name: string; description?: string; templateId?: string | null }): Promise<Workflow> {
  if (!hasBackend()) return memoryCreateWorkflow(input.name, input.description ?? "", input.templateId);
  return invoke<Workflow>("create_workflow", {
    name: input.name,
    description: input.description ?? "",
    templateId: input.templateId ?? null,
  });
}

export async function updateWorkflowMeta(workflowId: string, name: string, description: string, icon?: string): Promise<Workflow> {
  if (!hasBackend()) return memoryUpdateWorkflowMeta(workflowId, name, description, icon ?? "");
  return invoke<Workflow>("update_workflow_meta", { workflowId, name, description, icon: icon ?? null });
}

export async function setWorkflowEnabled(workflowId: string, enabled: boolean): Promise<void> {
  if (!hasBackend()) {
    memorySetWorkflowEnabled(workflowId, enabled);
    return;
  }
  await invoke("set_workflow_enabled", { workflowId, enabled });
}

/** 浏览器：草稿写在内存里，并返回新的 updatedAt 让编辑器保持可用 */
export async function saveWorkflowDraft(workflowId: string, draft: WorkflowDef, expectedUpdatedAt: string | null): Promise<SaveResult> {
  if (!hasBackend()) return { updatedAt: memorySaveWorkflowDraft(workflowId, draft), diagnostics: [] };
  return invoke<SaveResult>("save_workflow_draft", { workflowId, draft, expectedUpdatedAt });
}

export async function validateWorkflow(draft: WorkflowDef): Promise<Diagnostic[]> {
  if (!hasBackend()) return [];
  return invoke<Diagnostic[]>("validate_workflow", { draft });
}

export async function publishWorkflow(workflowId: string, note: string): Promise<number> {
  if (!hasBackend()) return memoryPublishWorkflow(workflowId, note);
  return invoke<number>("publish_workflow", { workflowId, note });
}

export async function deleteWorkflow(workflowId: string): Promise<void> {
  if (!hasBackend()) {
    memoryDeleteWorkflow(workflowId);
    return;
  }
  await invoke("delete_workflow", { workflowId });
}

export async function duplicateWorkflow(workflowId: string): Promise<Workflow> {
  if (!hasBackend()) return memoryDuplicateWorkflow(workflowId);
  return invoke<Workflow>("duplicate_workflow", { workflowId });
}

export async function exportWorkflow(workflowId: string, path: string): Promise<void> {
  if (!hasBackend()) {
    downloadJson(`${path || "workflow"}.json`, memoryExportFile(workflowId));
    return;
  }
  await invoke("export_workflow", { workflowId, path });
}

export async function importWorkflow(path: string): Promise<Workflow> {
  return invoke<Workflow>("import_workflow", { path });
}

/** 浏览器导入：读用户选中的 JSON 文本 */
export async function importWorkflowText(raw: string): Promise<Workflow> {
  return memoryImportText(raw);
}

export function downloadWorkflowExport(workflowId: string) {
  const file = memoryExportFile(workflowId);
  downloadJson(`${file.name || "workflow"}.multara-flow.json`, file);
}

export function pickWorkflowJsonText(): Promise<string | null> {
  return pickTextFile();
}

export async function listNodeTemplates(): Promise<NodeTemplate[]> {
  if (!hasBackend()) return memoryNodeTemplates();
  return invoke<NodeTemplate[]>("list_node_templates");
}

/** `template` 为 { nodes, edges }（选区），后端落成用户节点模板并返回最新列表 */
export async function saveNodeTemplate(
  name: string,
  description: string,
  template: { nodes: unknown[]; edges: unknown[] },
): Promise<NodeTemplate[]> {
  if (!hasBackend()) return memorySaveNodeTemplate(name, description, template as { nodes: NodeTemplate["nodes"]; edges: NodeTemplate["edges"] });
  return invoke<NodeTemplate[]>("save_node_template", { name, description, template });
}

export async function deleteNodeTemplate(templateId: string): Promise<NodeTemplate[]> {
  if (!hasBackend()) return memoryDeleteNodeTemplate(templateId);
  return invoke<NodeTemplate[]>("delete_node_template", { templateId });
}

export async function listWorkflowTemplates(): Promise<WorkflowTemplateMeta[]> {
  if (!hasBackend()) return fixtureFlowTemplates();
  return invoke<WorkflowTemplateMeta[]>("list_workflow_templates");
}

/** 开发模式：恢复内置简单 / 中等 / 复杂示例工作流 */
export async function resetWorkflowExamples(): Promise<WorkflowSummary[]> {
  if (!hasBackend()) return memoryResetExamples();
  return invoke<WorkflowSummary[]>("reset_workflow_examples");
}

export async function workflowRenderPreview(input: {
  draft: WorkflowDef;
  nodeId: string;
  source: string;
  isExpression?: boolean;
  sampleInputs?: Record<string, unknown>;
}): Promise<RenderPreview> {
  if (!hasBackend()) {
    return {
      rendered: input.source,
      error: null,
      variables: {
        inputs: {},
        run: { id: "run-id", short_id: "abc123", inputs: {}, started_at: "" },
        workflow: { name: "workflow", slug: "workflow", version: 1 },
        ws: {},
        iteration: 0,
        attempt: 1,
        nodes: {},
      },
    };
  }
  return invoke<RenderPreview>("workflow_render_preview", {
    draft: input.draft,
    nodeId: input.nodeId,
    source: input.source,
    isExpression: input.isExpression ?? false,
    sampleInputs: input.sampleInputs ?? null,
  });
}

/** draft=true：用草稿跑一次（version 0 临时版本） */
export async function startWorkflowRun(workflowId: string, inputs: Record<string, unknown>, draft = false): Promise<WorkflowRun> {
  if (!hasBackend()) throw webRunOnly();
  return invoke<WorkflowRun>("start_workflow_run", { workflowId, inputs, draft });
}

export async function listWorkflowRuns(filter: { workflowId?: string | null; status?: string | null; limit?: number } = {}): Promise<WorkflowRun[]> {
  if (!hasBackend()) {
    const runs = fixtureRuns(filter.workflowId ?? undefined);
    return filter.status ? runs.filter((run) => run.status === filter.status) : runs;
  }
  return invoke<WorkflowRun[]>("list_workflow_runs", {
    workflowId: filter.workflowId ?? null,
    status: filter.status ?? null,
    limit: filter.limit ?? 100,
  });
}

export async function getWorkflowRun(runId: string): Promise<RunDetail> {
  if (!hasBackend()) return fixtureRunDetail(runId);
  return invoke<RunDetail>("get_workflow_run", { runId });
}

/** 节点运行的输入快照与输出值（完整值，非 4KB 预览） */
export async function getWorkflowNodeValues(nodeRunId: string): Promise<WorkflowNodeValues> {
  if (!hasBackend()) return { inputs: {}, outputs: {} };
  return invoke<WorkflowNodeValues>("get_workflow_node_values", { nodeRunId });
}

export async function getWorkflowNodeLog(nodeRunId: string, offset = 0): Promise<NodeLogChunk> {
  if (!hasBackend()) return { text: "$ pnpm test\n\n PASS  src/a.test.ts\n Tests: 12 passed\n", nextOffset: 0, eof: true };
  return invoke<NodeLogChunk>("get_workflow_node_log", { nodeRunId, offset });
}

export async function listWorkflowEvents(runId: string, afterSeq = 0): Promise<WorkflowEvent[]> {
  if (!hasBackend()) return [];
  return invoke<WorkflowEvent[]>("list_workflow_events", { runId, afterSeq });
}

export async function cancelWorkflowRun(runId: string): Promise<void> {
  if (!hasBackend()) throw webRunOnly();
  await invoke("cancel_workflow_run", { runId });
}

export async function retryWorkflowNode(runId: string, nodeId: string, resetWorkspace: boolean): Promise<void> {
  if (!hasBackend()) throw webRunOnly();
  await invoke("retry_workflow_node", { runId, nodeId, resetWorkspace });
}

/** 跳过失败节点：标 succeeded，输出由用户手填（port -> value） */
export async function skipWorkflowNode(runId: string, nodeId: string, outputs: unknown): Promise<void> {
  if (!hasBackend()) throw webRunOnly();
  await invoke("skip_workflow_node", { runId, nodeId, outputs });
}

export async function workflowOutcome(workflowId: string, runId?: string): Promise<{ taskIds: string[]; artifactDir: string | null; runId: string | null }> {
  if (!hasBackend()) return { taskIds: [], artifactDir: null, runId: null };
  return invoke("workflow_outcome", { workflowId, runId: runId ?? null });
}

export async function setWorkflowTasks(workflowId: string, taskIds: string[]): Promise<void> {
  if (!hasBackend()) return;
  await invoke("set_workflow_tasks", { workflowId, taskIds });
}

export async function listWorkflowDirectory(runId: string, path?: string): Promise<import("../domain/types").FileEntry[]> {
  if (!hasBackend()) return [];
  return invoke("list_workflow_directory", { runId, path: path ?? null });
}

export async function readWorkflowFile(runId: string, path: string): Promise<import("../domain/types").FileContent> {
  if (!hasBackend()) throw webRunOnly();
  return invoke("read_workflow_file", { runId, path });
}

export async function confirmWorkflowNode(nodeRunId: string, target: string): Promise<void> {
  if (!hasBackend()) throw webRunOnly();
  await invoke("confirm_workflow_node", { nodeRunId, target });
}

export async function decideWorkflowGate(
  nodeRunId: string,
  decision: string,
  comment = "",
  form: unknown = null,
): Promise<void> {
  if (!hasBackend()) throw webRunOnly();
  await invoke("decide_workflow_gate", { nodeRunId, decision, comment, form });
}

export async function deleteWorkflowRun(runId: string, removeWorktrees = false): Promise<void> {
  if (!hasBackend()) throw webRunOnly();
  await invoke("delete_workflow_run", { runId, removeWorktrees });
}

export async function listWorkflowSecrets(): Promise<SecretName[]> {
  if (!hasBackend()) return memorySecrets();
  return invoke<SecretName[]>("list_workflow_secrets");
}

/** 值只写不读：后端从不返回密钥值 */
export async function setWorkflowSecret(name: string, value: string, description = ""): Promise<SecretName[]> {
  if (!hasBackend()) return memorySetSecret(name, value, description);
  return invoke<SecretName[]>("set_workflow_secret", { name, value, description });
}

export async function deleteWorkflowSecret(name: string): Promise<SecretName[]> {
  if (!hasBackend()) return memoryDeleteSecret(name);
  return invoke<SecretName[]>("delete_workflow_secret", { name });
}

/** 选择 .multara-flow.json 文件（导入）；浏览器预览返回 null */
export async function pickWorkflowImportFile(): Promise<string | null> {
  if (!inTauri()) return null;
  const picked = await open({ multiple: false, directory: false, filters: [{ name: "Multara Flow", extensions: ["json"] }] });
  return typeof picked === "string" ? picked : null;
}

/** 选择导出路径；浏览器预览返回 null */
export async function pickWorkflowExportPath(defaultName: string): Promise<string | null> {
  if (!inTauri()) return null;
  return save({ defaultPath: `${defaultName}.multara-flow.json`, filters: [{ name: "Multara Flow", extensions: ["json"] }] });
}
