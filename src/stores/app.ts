import { appStorage } from "../utils/safe-storage";
import { defineStore, getActivePinia } from "pinia";
import { computed, getCurrentScope, ref, watch, type ComputedRef } from "vue";
import { onAppEvent } from "../dev/dev-events";
import { notifyDesktop } from "../utils/desktop-notify";
import type { Agent, AutomationInput, BootstrapData, ChatMessage, CustomRuntimeInput, EditorSelectionContext, FeishuRecipientInput, McpInput, MergeSession, MessageAttachmentInput, MessageSourceInput, PlanActionInput, RunEvent, RunMode, RunStatus, Squad, TaskInput, TaskStatus } from "../domain/types";
import { isPastedImage, titleSeedText } from "../components/chat/composer-content";
import { liveAssignmentAudience } from "../components/chat/message-speaker";
import { derivePlanStates, latestAwaitingPlan, type PlanStates } from "../components/chat/plan-state";
import { DEFAULT_RUN_MODE } from "../components/chat/run-mode";
import * as backend from "../services/backend";
import { hasLiveEvents, isWebClient } from "../services/runtime-env";
import { RECONNECTED_EVENT } from "../services/web-transport";
import {
  clearLegacyDismissed,
  loadActiveTabsMap,
  loadLegacyDismissed,
  loadOpenTabsMap,
  persistActiveTabsMap,
  persistOpenTabsMap,
  tabScope,
} from "./chat-open-tabs";
import { clearLastProjectsPath } from "../views/dashboard/last-projects-path";
import { sessionProjectsForHome } from "../views/dashboard/project-home";
import { boardStatusFromRun } from "../views/task-board";
import { setFileIconTheme } from "../file-icons";
import { useDiffStore } from "./diff";
import { mergeById, patchById } from "./merge-by-id";
import { executeReask } from "./reask";
import { applyAssistantChunk } from "../domain/assistant-text";
import { mergePersistedMessages } from "../components/chat/message-run-state";
import { hasAwaitingQuestion } from "../components/chat/question-state";
import { isGenUiEnabled } from "../components/chat/genui/block";
import { previewFromTimelineItem } from "../components/chat/agent-preview";
import { attachmentsAsInput, lastUnansweredUser } from "../components/chat/unanswered-turn";
import { canClearInboxUnread, currentAppPath, inboxPreview, shouldNotifyInbox } from "../domain/inbox";
import { remoteHostId } from "../services/remote-target";
import { confirmDialog } from "../components/ui/confirm-dialog";
import { t, translate } from "../i18n";
import { isWorkflowNodeSession, isWorkflowRunSession } from "../domain/workflow";

// 跳过的提问按消息 id 记在本地，刷新后卡片不会再弹出来；只留最近 200 条
const RUN_STATE_HISTORY_LIMIT = 30;
/** 多个运行接连结束时，智能体/小队列表只拉一次 */
const AGENTS_REFRESH_COALESCE_MS = 300;
const DISMISSED_QUESTIONS_KEY = "multara.dismissedQuestions";
function readDismissedQuestions(): string[] {
  try {
    const parsed = JSON.parse(appStorage.getItem(DISMISSED_QUESTIONS_KEY) ?? "[]");
    return Array.isArray(parsed) ? parsed.filter((item): item is string => typeof item === "string") : [];
  } catch {
    return [];
  }
}

export type WorkspaceAddRequest = {
  name: string;
  path: string;
  mode: "isolated" | "direct";
  baseRef?: string | null;
  checkoutName?: string | null;
  createBranch?: boolean;
};

export type WorkspacePrepJob = {
  id: string;
  projectId: string;
  name: string;
  path: string;
  status: "preparing" | "failed";
  error?: string;
};

export const useAppStore = defineStore("app", () => {
  const data = ref<BootstrapData | null>(null);
  const messages = ref<Record<string, ChatMessage[]>>({});
  const delegations = ref<Record<string, backend.SessionDelegation[]>>({});
  const loading = ref(false);
  /** 运行时列表在首屏后后台探测；为 false 时 `data.runtimes` 还不可信，界面显示「检测中」。 */
  const runtimesReady = ref(false);
  const error = ref("");
  const chatOpen = ref(false);
  /** 全局「新建任务」弹窗（侧栏按钮 / Alt+C / 任务页共用） */
  const taskCreateOpen = ref(false);
  const taskCreateStatus = ref<TaskStatus>("todo");
  /** 从待规划 / 待办列的加号打开时，状态已由那一列决定，弹窗不再提供选择。 */
  const taskCreateLockStatus = ref(false);
  /** 待规划卡片点开时，接着编辑这一条，而不是新建。 */
  const taskCreateTaskId = ref("");
  /** Alt+C 打开时不把当前对话记成来源；菜单和列上的新建仍记。 */
  const taskCreateOmitSource = ref(false);
  function openTaskCreate(status: TaskStatus = "todo", options?: { lockStatus?: boolean; taskId?: string; omitSource?: boolean }) {
    taskCreateStatus.value = status;
    taskCreateLockStatus.value = options?.lockStatus === true;
    taskCreateTaskId.value = options?.taskId ?? "";
    taskCreateOmitSource.value = options?.omitSource === true;
    taskCreateOpen.value = true;
  }
  function closeTaskCreate() {
    taskCreateOpen.value = false;
    taskCreateTaskId.value = "";
    taskCreateOmitSource.value = false;
  }
  const activeSessionId = ref("welcome");
  /** 收件箱详情里当前打开的会话；该会话结束时只刷新条目、不增加未读。 */
  const activeInboxSessionId = ref<string | null>(null);
  /** 各聊天面正在展示的会话（引用计数）；用于结束时不标未读、以及看过即清未读。 */
  const inboxSessionViewers = ref<Record<string, number>>({});
  /** requestedMode 在点击发送时冻结，排队期间切换模式不影响它；id/createdAt 用于落库恢复 */
  type QueuedMessage = {
    id: string;
    sessionId: string;
    content: string;
    attachments: MessageAttachmentInput[];
    requestedMode?: RunMode;
    priority?: boolean;
    immediate?: boolean;
    source?: MessageSourceInput;
    feishuRecipients?: FeishuRecipientInput[];
    mentions?: { kind: string; id: string; intent: string }[];
    createdAt: string;
  };
  const queuedMessages = ref<QueuedMessage[]>([]);
  let queuePersistTimer = 0;
  let queuePersistInFlight: Promise<void> | null = null;
  const dismissedQuestions = ref(new Set<string>(readDismissedQuestions()));
  const sendingSessions = ref(new Set<string>());
  const pendingRunSessions = ref(new Set<string>());
  const optimisticMessages = new Map<string, string>();
  /** 尚未落库就被撤回的乐观 user 消息；sendMessage 返回后删掉服务端记录。 */
  const withdrawnOptimistic = new Set<string>();
  // 撤回和结束事件都会重载消息。后发起的那次为准，避免把已经删掉的「运行已停止。」又画回来。
  const messageLoadTicket = new Map<string, number>();
  const runStates = ref<Record<string, RunEvent>>({});
  const composerContexts = ref<EditorSelectionContext[]>([]);
  const composerFocusNonce = ref(0);
  /** 输入框上方提示按会话隔离，切需求 / 切对话不串台。 */
  const composerNotices = ref<Record<string, { message: string; searchQuery: string }>>({});
  const quickOpenRequest = ref<{ query: string; nonce: number } | null>(null);
  const sendFailure = ref<{
    nonce: number;
    sessionId: string;
    content: string;
    attachments: MessageAttachmentInput[];
    requestedMode?: RunMode;
    /** 界面块提交失败：不把机读文本塞回输入框，块会自动恢复可点 */
    source?: MessageSourceInput;
    message: string;
  } | null>(null);
  const fileReveal = ref<{
    path: string;
    workspaceId?: string;
    startLine?: number;
    endLine?: number;
    nonce: number;
  } | null>(null);
  /** 执行模式右侧浏览器：AI 导航到某 URL 时主动打开。 */
  const browserReveal = ref<{ url: string; nonce: number; sessionId?: string } | null>(null);
  /** 智能体的点击、填写等浏览器操作，侧栏跟着做。 */
  /** 执行/编码模式集成终端：控制通道或预览请求主动展开。 */
  const terminalReveal = ref<{ workspaceId?: string; terminalId?: string; nonce: number } | null>(null);
  const workspaceJobs = ref<WorkspacePrepJob[]>([]);
  const openSessionTabs = ref<Record<string, string[]>>(loadOpenTabsMap());
  const activeSessionTabs = ref<Record<string, string>>(loadActiveTabsMap());
  let eventsReady = false;
  let taskInboxRefresh: Promise<void> | undefined;
  let taskInboxRefreshQueued = false;
  let agentsRefresh: Promise<void> | undefined;

  const activeSession = computed(() =>
    data.value?.sessions.find((session) => session.id === activeSessionId.value),
  );
  const activeRunIds = computed(() =>
    Object.values(runStates.value)
      .filter((event) =>
        event.sessionId === activeSessionId.value &&
        (event.status === "queued" || event.status === "running") &&
        !event.runId.startsWith("pending:")
      )
      .map((event) => event.runId),
  );

  function isLiveRunStatus(status: RunStatus) {
    return status === "queued" || status === "running";
  }

  function countLiveRuns(status: "queued" | "running") {
    return Object.values(runStates.value).filter(
      (event) => event.status === status && !event.runId.startsWith("pending:"),
    ).length;
  }

  /** 右下角 / 统计页「运行中」「排队」直接听 runStates，不再手加减 */
  const runningCount = computed(() => countLiveRuns("running"));
  const queuedCount = computed(() => countLiveRuns("queued"));
  watch([runningCount, queuedCount], ([running, queued]) => {
    if (!data.value) return;
    data.value.stats.running = running;
    data.value.stats.queued = queued;
  });

  function rememberActiveRun(run: { id: string; sessionId: string; agentId: string; status: RunStatus }) {
    if (!isLiveRunStatus(run.status)) return;
    const current = runStates.value[run.id];
    if (current) {
      if (isLiveRunStatus(current.status) && current.status !== run.status) {
        runStates.value[run.id] = { ...current, status: run.status };
      }
      return;
    }
    runStates.value[run.id] = {
      runId: run.id,
      sessionId: run.sessionId,
      agentId: run.agentId,
      status: run.status,
      chunk: null,
      error: null,
      timelineItem: null,
      elapsedMs: null,
      lastEventAtMs: Date.now(),
    };
  }

  /** 桌面端事件偶发对不齐库里的进行中运行（集成消息不在当前页）。只补状态，不重拉消息。 */
  let reconcilingRuns = false;
  async function reconcileActiveRuns() {
    if (!(backend.inTauri() || isWebClient()) || reconcilingRuns) return;
    reconcilingRuns = true;
    try {
      const active = await backend.listActiveRuns();
      const live = new Set(active.map((run) => run.id));
      for (const run of active) rememberActiveRun(run);
      for (const [id, event] of Object.entries(runStates.value)) {
        if (id.startsWith("pending:")) continue;
        if ((event.status === "queued" || event.status === "running") && !live.has(id)) {
          runStates.value[id] = { ...event, status: "completed", chunk: null, timelineItem: null };
        }
      }
      await refreshMergeSurfaces();
    } catch (cause) {
      console.error("[app] reconcile active runs failed", cause);
    } finally {
      reconcilingRuns = false;
    }
  }

  function startRunReconcile() {
    if (!(backend.inTauri() || isWebClient())) return;
    window.setInterval(() => { void reconcileActiveRuns(); }, 2000);
  }

  async function seedActiveRuns() {
    try {
      const active = await backend.listActiveRuns();
      for (const run of active) rememberActiveRun(run);
    } catch (cause) {
      console.error("[app] seed active runs failed", cause);
    }
  }

  /** 浏览器没有 Tauri 事件。底栏的运行数只听 runStates，要自己跟库里的进行中运行对齐。 */
  let browserSyncing = false;
  async function syncActiveRuns() {
    if (!backend.hasBackend() || browserSyncing) return;
    browserSyncing = true;
    const watched = new Set<string>(pendingRunSessions.value);
    for (const event of Object.values(runStates.value)) {
      if ((event.status === "queued" || event.status === "running") && !event.runId.startsWith("pending:")) {
        watched.add(event.sessionId);
      }
    }
    try {
      const active = await backend.listActiveRuns();
      const live = new Set(active.map((run) => run.id));
      const liveSessions = new Set(active.map((run) => run.sessionId));
      for (const run of active) rememberActiveRun(run);
      for (const [id, event] of Object.entries(runStates.value)) {
        if (id.startsWith("pending:")) continue;
        if ((event.status === "queued" || event.status === "running") && !live.has(id)) {
          runStates.value[id] = { ...event, status: "completed", chunk: null };
        }
      }
      // 回复已经写进 run_events，但浏览器收不到 run-event。进行中也要读回来，否则抽屉一直停在「启动中」。
      for (const sessionId of liveSessions) {
        await reloadPersistedMessages(sessionId);
      }
      for (const sessionId of watched) {
        if (sendingSessions.value.has(sessionId) || liveSessions.has(sessionId)) continue;
        pendingRunSessions.value.delete(sessionId);
        await reloadPersistedMessages(sessionId);
      }
    } catch (cause) {
      console.error("[app] sync active runs failed", cause);
    } finally {
      browserSyncing = false;
    }
  }

  function startBrowserRunSync() {
    if (backend.inTauri() || isWebClient() || !backend.hasBackend()) return;
    window.setInterval(() => { void syncActiveRuns(); }, 1000);
  }
  function liveRunIds(sessionId: string) {
    return Object.values(runStates.value)
      .filter((event) =>
        event.sessionId === sessionId
        && (event.status === "queued" || event.status === "running")
        && !event.runId.startsWith("pending:"),
      )
      .map((event) => event.runId);
  }

  /** 从这个会话派出去、并且自己还有进行中运行的子任务会话。 */
  function runningOriginChildSessionIds(sessionId: string) {
    const seen = new Set<string>([sessionId]);
    const pending = [sessionId];
    const found: string[] = [];
    while (pending.length) {
      const origin = pending.pop()!;
      for (const task of data.value?.tasks ?? []) {
        if (task.originSessionId !== origin || !task.sessionId || seen.has(task.sessionId)) continue;
        seen.add(task.sessionId);
        pending.push(task.sessionId);
        if (liveRunIds(task.sessionId).length) found.push(task.sessionId);
      }
    }
    return found;
  }

  function sessionProcessing(sessionId: string) {
    return sendingSessions.value.has(sessionId)
      || pendingRunSessions.value.has(sessionId)
      || liveRunIds(sessionId).length > 0
      || runningOriginChildSessionIds(sessionId).length > 0;
  }
  const processingMessage = computed(() => sessionProcessing(activeSessionId.value));

  // 每个会话一份计划状态缓存：流式更新只让该会话重算。挂在 store 自己的作用域上，不随组件卸载停掉。
  const storeScope = getCurrentScope();
  const planStateCache = new Map<string, ComputedRef<PlanStates>>();
  function messageRunStatus(message: ChatMessage) {
    return message.runId ? runStates.value[message.runId]?.status : undefined;
  }
  function planStates(sessionId: string): PlanStates {
    let cached = planStateCache.get(sessionId);
    if (!cached) {
      const create = () => computed(() => derivePlanStates(messages.value[sessionId] ?? [], messageRunStatus));
      cached = storeScope?.run(create) ?? create();
      planStateCache.set(sessionId, cached);
    }
    return cached.value;
  }

  function sessionMode(sessionId: string): RunMode {
    const session = data.value?.sessions.find((item) => item.id === sessionId);
    const task = data.value?.tasks.find((item) => item.sessionId === sessionId);
    return session?.defaultMode ?? task?.defaultMode ?? DEFAULT_RUN_MODE;
  }

  async function setSessionMode(sessionId: string, mode: RunMode) {
    const session = data.value?.sessions.find((item) => item.id === sessionId);
    if (!session || session.defaultMode === mode) return;
    const previous = session.defaultMode;
    session.defaultMode = mode;
    try {
      await backend.setSessionDefaultMode(sessionId, mode);
    } catch (cause) {
      session.defaultMode = previous;
      throw cause;
    }
  }

  async function initialize() {
    loading.value = true;
    error.value = "";
    try {
      // 浏览器 DEV：等 Tauri WebView worker，否则仍走 preview mock。
      await backend.connectDevBackend();
      const previousRuntimes = data.value?.runtimes ?? [];
      data.value = await backend.bootstrap();
      if (runtimesReady.value) data.value.runtimes = previousRuntimes;
      else void loadRuntimes();
      const { applyThemeSetting } = await import("../theme");
      applyThemeSetting(data.value.settings.theme);
      const { applyLanguageSetting } = await import("../i18n");
      applyLanguageSetting(data.value.settings.language);
      setFileIconTheme(data.value.settings.fileIconTheme);
      await registerRunEvents();
      await seedActiveRuns();
      startBrowserRunSync();
      startRunReconcile();
      await restoreMessageQueue();
      if (!data.value.sessions.some((session) => session.id === activeSessionId.value)) {
        activeSessionId.value = data.value.sessions.find((session) => !isWorkflowNodeSession(session.id))?.id ?? "";
      }
      // 当前会话消息和 diff 数据后台补齐，不挡首屏
      if (activeSessionId.value) {
        void loadMessages(activeSessionId.value).catch((cause) => {
          console.error("[app] initial messages load failed", cause);
        });
      }
      void useDiffStore().loadActive().catch((cause) => {
        console.error("[app] initial diff load failed", cause);
      });
      // MCP 工具列表：先灌缓存，再后台串行刷新，不挡启动
      void import("./mcp-tools").then(async ({ useMcpToolsStore }) => {
        const mcpTools = useMcpToolsStore();
        await mcpTools.hydrate();
        mcpTools.refreshInBackground(data.value?.resources.filter((item) => item.kind === "mcp") ?? []);
      });
      // 自动更新：静默检查/下载，下次启动安装；只有桌面端有更新器
      if (backend.inTauri()) void import("./updater").then(async ({ useUpdaterStore }) => {
        const { setUpdateProxy } = await import("../services/update");
        setUpdateProxy(data.value?.settings.updateProxy ?? "");
        const autoUpdate = data.value?.settings.autoUpdate !== "false";
        void useUpdaterStore().boot(autoUpdate);
      });
    } catch (cause) {
      error.value = cause instanceof Error ? cause.message : String(cause);
    } finally {
      loading.value = false;
    }
  }

  async function registerRunEvents() {
    if (eventsReady || !hasLiveEvents()) return;
    eventsReady = true;
    // 网页设备断线重连：拉回列表、对齐进行中运行、重读当前会话，不整页刷新以免丢草稿
    await onAppEvent(RECONNECTED_EVENT, async () => {
      await syncFromHost().catch((cause) => console.error("[app] reconnect sync failed", cause));
      await reconcileActiveRuns();
      if (activeSessionId.value) await reloadPersistedMessages(activeSessionId.value).catch(() => undefined);
      await refreshTaskInboxSurfaces().catch(() => undefined);
    });
    await onAppEvent<string>("session-messages-changed", async ({ payload }) => {
      if (!payload) return;
      await Promise.all([
        refreshTaskInboxSurfaces().catch((cause) => {
          console.error("[app] session refresh failed", cause);
        }),
        reloadPersistedMessages(payload),
      ]);
    });
    await onAppEvent("inbox-changed", async () => {
      await refreshTaskInboxSurfaces().catch((cause) => {
        console.error("[app] inbox refresh failed", cause);
      });
    });
    await onAppEvent<RunEvent>("run-event", async ({ payload }) => {
      if (payload.eventKind === "file_snapshot" && payload.messageId && payload.filePath != null) {
        if (!payload.workspaceId) {
          console.error("[diff] file_snapshot 缺少 workspaceId，已丢弃", payload);
          return;
        }
        useDiffStore().onSnapshotReceived(
          payload.messageId,
          payload.filePath,
          payload.snapshotContent ?? "",
          payload.sessionId,
          payload.workspaceId,
          payload.snapshotAbsent === true,
        );
        return;
      }
      if (payload.eventKind === "file_deleted" && payload.filePath) {
        useDiffStore().onFileDeleted(payload.filePath, payload.workspaceId ?? "");
        return;
      }
      // 快照在 tool_use（写入前）拍；写入完成后靠 affectedFile 再刷一次改动条。
      // 不在这里打开编辑器：Write/Edit 只改磁盘，需要看文件时由用户点卡片或 AI 明确打开。
      if (payload.affectedFile) {
        useDiffStore().notifyDiskChanged();
      }
      const previous = runStates.value[payload.runId];
      const terminal = ["completed", "failed", "stopped"];
      // 阶段事件只推进状态行：不建助手消息，不触发刷新，也不冲掉已有的 timelineItem。
      if (payload.eventKind === "phase") {
        if (previous && terminal.includes(previous.status)) return;
        runStates.value[payload.runId] = {
          ...(previous ?? payload),
          status: payload.status,
          phase: payload.phase ?? previous?.phase ?? null,
          lastEventAtMs: Date.now(),
        };
        return;
      }
      dispatchAgentPreview(payload);
      if (
        previous &&
        terminal.includes(previous.status) &&
        (payload.status === "running" ||
          (previous.status === "stopped" && payload.status === "completed"))
      ) {
        return;
      }
      runStates.value[payload.runId] = {
        ...payload,
        phase: payload.phase ?? previous?.phase ?? null,
        lastEventAtMs: Date.now(),
      };
      // 停止/失败后保持排队，不自动发下一条；只有正常推进时才尝试 drain。
      if (
        pendingRunSessions.value.delete(payload.sessionId)
        && payload.status !== "failed"
        && payload.status !== "stopped"
      ) {
        queueMicrotask(() => drainMessageQueue());
      }
      let surfacesRefresh: Promise<void> | undefined;
      if (data.value) {
        // running / queued 由 runStates 计算属性同步；这里只累计「今日」指标
        if (["completed", "failed", "stopped"].includes(payload.status) && previous?.status === "running") {
          if (payload.status === "completed") data.value.stats.completedToday += 1;
          if (payload.status === "failed") data.value.stats.failedToday += 1;
        }
        // CLI writes become visible at run boundaries, not on every streamed chunk.
        if (previous?.status !== payload.status) {
          surfacesRefresh = refreshTaskInboxSurfaces().catch((cause) => {
            console.error("[app] task/inbox refresh failed", cause);
          });
        }
        syncTaskStatusFromRunEvent(payload);
      }
      const sessionMessages = messages.value[payload.sessionId] ?? [];
      const id = `run:${payload.runId}`;
      let existing = sessionMessages.find((message) => message.id === id);
      const hasOutput = Boolean(payload.timelineItem || payload.chunk);
      const isFailure = payload.status === "failed" || payload.status === "stopped";
      if (!existing && (hasOutput || isFailure)) {
        const session = data.value?.sessions.find((item) => item.id === payload.sessionId);
        const squad = session?.targetType === "squad"
          ? data.value?.squads.find((item) => item.id === session.targetId)
          : undefined;
        const squadInternal = Boolean(squad && payload.agentId !== squad.leaderAgentId);
        const assignmentLeader = liveAssignmentAudience(sessionMessages, payload.agentId);
        const internal = squadInternal || Boolean(assignmentLeader);
        existing = {
          id,
          sessionId: payload.sessionId,
          role: "assistant",
          content: "",
          runId: payload.runId,
          agentId: payload.agentId,
          audienceType: internal ? "agent" : "user",
          audienceId: internal ? (squadInternal ? squad?.leaderAgentId ?? null : assignmentLeader) : null,
          targetType: null,
          targetId: null,
          failureReason: null,
          elapsedMs: null,
          messageKind: "message",
          quickActions: [],
          timeline: [],
          attachments: [],
          createdAt: new Date().toISOString(),
        };
        sessionMessages.push(existing);
      }
      if (
        existing
        && existing.audienceType !== "agent"
        && payload.agentId
      ) {
        const assignmentLeader = liveAssignmentAudience(sessionMessages, payload.agentId);
        if (assignmentLeader) {
          existing.audienceType = "agent";
          existing.audienceId = assignmentLeader;
        }
      }
      if (existing && payload.timelineItem) {
        // seq 单调递增：流式更新的几乎都是最后一项，从尾部找，避免整条时间线 O(n) 扫描和排序。
        const timeline = existing.timeline;
        const incoming = payload.timelineItem;
        const last = timeline[timeline.length - 1];
        if (!last || incoming.seq > last.seq) {
          timeline.push(incoming);
        } else if (incoming.seq === last.seq) {
          timeline[timeline.length - 1] = incoming;
        } else {
          const index = timeline.findIndex((item) => item.seq === incoming.seq);
          if (index >= 0) timeline[index] = incoming;
          else {
            timeline.push(incoming);
            timeline.sort((a, b) => a.seq - b.seq);
          }
        }
        if (payload.timelineItem.eventType === "permission" && payload.timelineItem.status !== "resolved") {
          void captureInboxNotice(payload);
        }
      }
      if (payload.chunk) {
        if (existing) {
          existing.content = applyAssistantChunk(existing.content, payload.chunk, {
            replace: Boolean(payload.replacesFinalText || payload.timelineItem?.replacesFinalText),
            completed: payload.status === "completed",
          });
        }
      } else if (payload.status === "failed" || payload.status === "stopped") {
        if (existing) {
          // 停止/失败时保留已流式出来的正文，等下方从数据库刷新；不要先盖成「已停止」。
          if (payload.status === "failed") {
            existing.failureReason = payload.error;
            if (!existing.content.trim()) {
              existing.content = t("app.taskRunFailed", {
                error: payload.error ?? t("app.taskRunFailedUnknown"),
              });
            }
          }
        }
      }
      if (existing && payload.elapsedMs != null) {
        existing.elapsedMs = payload.elapsedMs;
      }
      // 数组已在 store 里时，push 本身会触发响应；只有首次才需要挂进去，避免每个片段都换新数组。
      if (messages.value[payload.sessionId] !== sessionMessages
        && !(payload.sessionId in messages.value)) {
        messages.value[payload.sessionId] = sessionMessages;
      }
      if (["completed", "failed", "stopped"].includes(payload.status)) {
        await surfacesRefresh;
        await reloadPersistedMessages(payload.sessionId);
        pruneRunStates();
        // 空闲态「谁 / 多久前」：surfaces 合并后再写，避免后端尚未带上 lastRun 时被 merge 冲掉
        const finishedSession = data.value?.sessions.find((item) => item.id === payload.sessionId);
        if (finishedSession && payload.agentId) {
          const endedAt = new Date().toISOString();
          const prevAt = finishedSession.lastRunAt ? Date.parse(finishedSession.lastRunAt) : 0;
          if (!finishedSession.lastRunAt || prevAt <= Date.parse(endedAt)) {
            finishedSession.lastRunAgentId = payload.agentId;
            finishedSession.lastRunAt = endedAt;
          }
        }
        if (previous?.status === "running") {
          await captureInboxNotice(payload);
        }
        if (payload.status === "completed") {
          void useDiffStore().loadActive();
        }
        // 对话里可能通过 CLI 增删智能体、小队、需求、工作区，或直接写入 SKILL.md
        void refreshAgentsAndSquads();
        await refreshProjects().catch((cause) => {
          console.error("[app] project refresh failed", cause);
        });
        await refreshResources().catch((cause) => {
          console.error("[app] skills refresh failed", cause);
        });
        // 完成才继续队列；停止或失败时队列原样保留，等用户手动「立即发送」或再发一条。
        if (payload.status === "completed") {
          queueMicrotask(() => {
            drainMessageQueue();
          });
        }
      }
    });
  }

  function beginMessageLoad(sessionId: string) {
    const ticket = (messageLoadTicket.get(sessionId) ?? 0) + 1;
    messageLoadTicket.set(sessionId, ticket);
    return ticket;
  }

  function messageLoadIsCurrent(sessionId: string, ticket: number) {
    return messageLoadTicket.get(sessionId) === ticket;
  }

  /** 从库里重载会话消息，保留还没落库的乐观消息和进行中的流式消息 */
  async function reloadPersistedMessages(sessionId: string) {
    const ticket = beginMessageLoad(sessionId);
    const persisted = await backend.listChatMessages(sessionId);
    if (!messageLoadIsCurrent(sessionId, ticket)) return;
    const persistedIds = new Set(persisted.map((message) => message.id));
    const live = (messages.value[sessionId] ?? []).filter((message) => {
      if (persistedIds.has(message.id)) return false;
      if (optimisticMessages.has(message.id)) return true;
      if (!message.runId) return false;
      const status = runStates.value[message.runId]?.status;
      return status === "queued" || status === "running";
    });
    messages.value[sessionId] = mergePersistedMessages(persisted, live);
    const nextDelegations = await backend.listSessionDelegations(sessionId);
    if (!messageLoadIsCurrent(sessionId, ticket)) return;
    delegations.value[sessionId] = nextDelegations;
  }

  /** 批准 / 继续完善 / 拒绝计划；后端按 planId + revision + action 幂等 */
  async function planAction(input: PlanActionInput) {
    const result = await backend.planAction(input);
    const current = messages.value[input.sessionId] ?? [];
    const known = new Set(current.map((message) => message.id));
    messages.value[input.sessionId] = [...current, ...result.messages.filter((message) => !known.has(message.id))];
    const startsRun = input.action !== "reject"
      && !result.duplicated
      && !result.messages.some((message) => message.role === "assistant");
    if (startsRun) pendingRunSessions.value.add(input.sessionId);
    await reloadPersistedMessages(input.sessionId);
    return result;
  }

  /** runStates 只增不减，会拖慢所有遍历它的计算属性；只保留进行中的和最近一批已结束的。 */
  function pruneRunStates() {
    const finished = Object.entries(runStates.value).filter(([, event]) =>
      event.status !== "queued" && event.status !== "running",
    );
    const excess = finished.length - RUN_STATE_HISTORY_LIMIT;
    if (excess <= 0) return;
    for (const [runId] of finished.slice(0, excess)) delete runStates.value[runId];
  }

  async function loadRuntimes() {
    try {
      const runtimes = await backend.listRuntimes();
      if (data.value) data.value.runtimes = runtimes;
    } catch (cause) {
      console.error("[app] runtime detection failed", cause);
    } finally {
      runtimesReady.value = true;
    }
  }

  async function refreshRuntimes() {
    if (!data.value) return;
    data.value.runtimes = await backend.detectRuntimes();
    runtimesReady.value = true;
  }

  async function configureRuntime(runtimeId: string, maxConcurrent: number) {
    if (!data.value) return;
    data.value.runtimes = await backend.configureRuntime(runtimeId, maxConcurrent);
  }

  async function saveCustomRuntime(input: CustomRuntimeInput) {
    if (!data.value) return;
    data.value.runtimes = await backend.saveCustomRuntime(input);
  }

  async function deleteCustomRuntime(runtimeId: string) {
    if (!data.value) return;
    data.value.runtimes = await backend.deleteCustomRuntime(runtimeId);
  }

  async function refreshResources() {
    if (!data.value) return;
    data.value.resources = await backend.scanResources();
  }

  async function transferResource(resourceId: string, targetOwner: string, copy: boolean) {
    if (!data.value) return;
    data.value.resources = await backend.transferResource(resourceId, targetOwner, copy);
  }

  async function createSkill(name: string, description: string, body: string, owner = "multara") {
    const created = await backend.createSkill(name, description, body, owner);
    await refreshResources();
    return created;
  }

  async function generateSkill(requirement: string, owner = "multara") {
    const created = await backend.generateSkill(requirement, owner);
    await refreshResources();
    return created;
  }

  async function importSkillFromFolder(path: string, owner = "multara") {
    const created = await backend.importSkillFromFolder(path, owner);
    await refreshResources();
    return created;
  }

  async function importSkillFromUrl(url: string, owner = "multara") {
    const created = await backend.importSkillFromUrl(url, owner);
    await refreshResources();
    return created;
  }

  async function deleteSkill(resourceId: string) {
    if (!data.value) return;
    data.value.resources = await backend.deleteSkill(resourceId);
  }

  async function setSkillEnabled(resourceId: string, enabled: boolean) {
    if (!data.value) return;
    data.value.resources = await backend.setSkillEnabled(resourceId, enabled);
  }

  async function convertPromptToSkill(path: string, owner = "multara") {
    const created = await backend.convertPromptToSkill(path, owner);
    await refreshResources();
    return created;
  }

  async function saveMcp(input: McpInput) {
    if (!data.value) return;
    data.value.resources = await backend.saveMcp(input);
  }

  async function installMcp(name: string, entryJson: string, owner = "multara") {
    if (!data.value) return;
    data.value.resources = await backend.installMcp(name, entryJson, owner);
  }

  async function deleteMcp(name: string, owner = "multara") {
    if (!data.value) return;
    data.value.resources = await backend.deleteMcp(name, owner);
  }

  async function setMcpEnabled(name: string, enabled: boolean, owner = "multara") {
    if (!data.value) return;
    data.value.resources = await backend.setMcpEnabled(name, enabled, owner);
  }

  async function authorizeMcp(name: string, owner = "multara") {
    if (!data.value) return;
    data.value.resources = await backend.authorizeMcp(name, owner);
  }

  async function signOutMcp(name: string) {
    if (!data.value) return;
    data.value.resources = await backend.signOutMcp(name);
  }

  async function saveAgent(input: Omit<Agent, "id"> & { id?: string }, actionChanges?: backend.ActionChanges) {
    if (!data.value) return;
    data.value.agents = await backend.saveAgent(input, actionChanges);
  }

  async function deleteAgent(agentId: string) {
    if (!data.value) return;
    const agents = await backend.deleteAgent(agentId);
    if (!data.value) return;
    // 预览模式没有后端，deleteAgent 返回空列表；桌面端至少还留着 Miku。
    if (agents.length === 0) {
      data.value.agents = data.value.agents.filter((agent) => agent.id !== agentId);
      return;
    }
    data.value.agents = agents;
    try {
      const next = await backend.listAgentsAndSquads();
      if (!data.value) return;
      data.value.agents = next.agents;
      data.value.squads = next.squads;
      await refreshTaskInboxSurfaces();
    } catch (cause) {
      console.error("[app] refresh after agent delete failed", cause);
    }
  }

  async function saveSquad(input: Omit<Squad, "id"> & { id?: string }) {
    if (!data.value) return;
    data.value.squads = await backend.saveSquad(input);
  }

  async function deleteSquad(squadId: string) {
    if (!data.value) return;
    data.value.squads = await backend.deleteSquad(squadId);
  }

  async function createTask(input: TaskInput) {
    if (!data.value) return null;
    const task = await backend.createTask(input);
    data.value.tasks.unshift(task);
    if (!data.value.sessions.some((session) => session.id === task.sessionId)) {
      data.value.sessions.unshift({
        id: task.sessionId,
        projectId: input.projectIds?.[0] ?? input.projectId ?? null,
        projectIds: input.projectIds ?? (input.projectId ? [input.projectId] : []),
        title: task.title,
        targetType: "agent",
        targetId: task.agentId,
        createdAt: task.createdAt,
        updatedAt: task.updatedAt,
        defaultMode: task.defaultMode,
      });
    }
    messages.value[task.sessionId] = [];
    return task;
  }

  async function updateTask(input: {
    taskId: string;
    title?: string;
    description?: string;
    status?: TaskStatus;
    agentId?: string;
  }) {
    if (!data.value) return null;
    const task = await backend.updateTask(input);
    const index = data.value.tasks.findIndex((item) => item.id === task.id);
    if (index >= 0) data.value.tasks[index] = task;
    else data.value.tasks.unshift(task);
    const session = data.value.sessions.find((item) => item.id === task.sessionId);
    if (session) {
      session.title = task.title;
      session.targetId = task.agentId;
      session.updatedAt = task.updatedAt;
    }
    return task;
  }

  async function updateTaskMeta(input: Parameters<typeof backend.updateTaskMeta>[0]) {
    if (!data.value) return null;
    const task = await backend.updateTaskMeta(input);
    const index = data.value.tasks.findIndex((item) => item.id === task.id);
    if (index >= 0) data.value.tasks[index] = task;
    else data.value.tasks.unshift(task);
    return task;
  }

  async function acknowledgeTaskReview(taskId: string) {
    if (!data.value) return null;
    const task = await backend.acknowledgeTaskReview(taskId);
    const index = data.value.tasks.findIndex((item) => item.id === task.id);
    if (index >= 0) data.value.tasks[index] = task;
    return task;
  }

  async function setTaskArchived(taskId: string, archived: boolean) {
    if (!data.value) return;
    const task = await backend.setTaskArchived(taskId, archived);
    const index = data.value.tasks.findIndex((item) => item.id === task.id);
    if (index >= 0) data.value.tasks[index] = task;
  }

  async function updateTaskStatus(taskId: string, status: TaskStatus) {
    if (!data.value) return;
    data.value.tasks = await backend.updateTaskStatus(taskId, status);
  }

  function syncTaskStatusFromRunEvent(payload: RunEvent) {
    if (!data.value) return;
    const task = data.value.tasks.find((item) => item.sessionId === payload.sessionId);
    if (!task) return;
    const sessionStillActive = Object.values(runStates.value).some((event) =>
      event.sessionId === payload.sessionId
      && (event.status === "queued" || event.status === "running")
      && !event.runId.startsWith("pending:")
    );
    const next = boardStatusFromRun(payload.status, task.status, sessionStillActive);
    if (!next || next === task.status) return;
    // 后端 enqueue/finish 已落库；前端只同步本地看板，避免再打一枪 update_task_status。
    task.status = next;
    if (next === "in_progress") {
      task.resultKind = null;
      task.resultReason = "";
      task.resultRunId = null;
    }
    task.updatedAt = new Date().toISOString();
  }

  async function startTask(taskId: string) {
    const task = data.value?.tasks.find((item) => item.id === taskId);
    if (!task) return;
    // 挪进「进行中」时后端会按任务描述排队开跑，这里不再额外 send，避免跑两遍
    await updateTaskStatus(taskId, "in_progress");
    await selectSession(task.sessionId);
  }

  async function deleteTask(taskId: string, options?: { force?: boolean }) {
    if (!data.value) return;
    const task = data.value.tasks.find((item) => item.id === taskId);
    data.value.tasks = await backend.deleteTask(taskId, options?.force === true);
    if (task) {
      data.value.sessions = data.value.sessions.filter((session) => session.id !== task.sessionId);
      data.value.inbox = data.value.inbox.filter((item) => item.sessionId !== task.sessionId);
      delete messages.value[task.sessionId];
      for (const [runId, event] of Object.entries(runStates.value)) {
        if (event.sessionId !== task.sessionId) continue;
        if (event.status !== "queued" && event.status !== "running") continue;
        runStates.value[runId] = { ...event, status: "stopped", chunk: null };
      }
    }
  }

  function sessionHasActiveRuns(sessionId: string) {
    return Object.values(runStates.value).some((event) =>
      event.sessionId === sessionId
      && (event.status === "queued" || event.status === "running")
      && !event.runId.startsWith("pending:")
    );
  }

  /** 该需求下是否有排队 / 运行中的智能体（删需求或卸项目前先拦） */
  function projectHasActiveRuns(projectId: string) {
    const sessions = data.value?.sessions ?? [];
    const taskSessionIds = new Set((data.value?.tasks ?? []).map((task) => task.sessionId));
    for (const event of Object.values(runStates.value)) {
      if (event.status !== "queued" && event.status !== "running") continue;
      if (event.runId.startsWith("pending:")) continue;
      const session = sessions.find((item) => item.id === event.sessionId);
      if (!session) continue;
      if (sessionProjectsForHome(session, taskSessionIds).includes(projectId)) return true;
    }
    return false;
  }

  function isTaskRunningDeleteError(cause: unknown) {
    const message = cause instanceof Error ? cause.message : String(cause);
    return message.startsWith(backend.TASK_RUNNING_PREFIX);
  }

  async function confirmDeleteTask(taskId: string) {
    const task = data.value?.tasks.find((item) => item.id === taskId);
    if (!task) return false;
    const running = sessionHasActiveRuns(task.sessionId);
    const prompt = running
      ? t("app.taskDeleteRunning", { title: task.title })
      : t("app.taskDeleteConfirm", { title: task.title });
    if (!(await confirmDialog(prompt, { danger: true }))) return false;
    try {
      await deleteTask(taskId, { force: running });
      return true;
    } catch (cause) {
      if (running || !isTaskRunningDeleteError(cause)) throw cause;
      if (!(await confirmDialog(t("app.taskDeleteRunning", { title: task.title }), { danger: true }))) {
        return false;
      }
      await deleteTask(taskId, { force: true });
      return true;
    }
  }

  async function saveAutomation(input: AutomationInput) {
    if (!data.value) return;
    data.value.automations = await backend.saveAutomation(input);
  }

  async function setAutomationEnabled(automationId: string, enabled: boolean) {
    if (!data.value) return;
    data.value.automations = await backend.setAutomationEnabled(automationId, enabled);
  }

  async function deleteAutomation(automationId: string) {
    if (!data.value) return;
    data.value.automations = await backend.deleteAutomation(automationId);
  }

  async function runAutomation(automationId: string) {
    await backend.runAutomation(automationId);
  }

  async function saveSettings(settings: Record<string, string>) {
    if (!data.value) return;
    data.value.settings = await backend.saveSettings(settings);
    const { applyLanguageSetting } = await import("../i18n");
    applyLanguageSetting(data.value.settings.language);
    setFileIconTheme(data.value.settings.fileIconTheme);
  }

  async function createProject(name: string, note: string) {
    if (!data.value) return;
    const project = await backend.createProject(name, note);
    data.value.projects.unshift(project);
    return project;
  }

  async function updateProject(id: string, name: string, note: string) {
    if (!data.value) return;
    const project = await backend.updateProject(id, name, note);
    const index = data.value.projects.findIndex((item) => item.id === id);
    if (index >= 0) data.value.projects[index] = project;
    return project;
  }

  async function detachWorkspace(
    workspaceId: string,
    options?: backend.DeleteProjectWorkspaceOptions,
  ) {
    if (!data.value) return;
    await backend.detachWorkspace(workspaceId, options);
    const workspace = data.value.workspaces.find((item) => item.id === workspaceId);
    data.value.workspaces = data.value.workspaces.filter((item) => item.id !== workspaceId);
    if (!workspace) return;
    const project = data.value.projects.find((item) => item.id === workspace.projectId);
    if (project && project.workspaceCount > 0) project.workspaceCount -= 1;
  }

  async function setProjectArchived(projectId: string, archived: boolean) {
    if (!data.value) return;
    const archivedAt = await backend.setProjectArchived(projectId, archived);
    const project = data.value.projects.find((item) => item.id === projectId);
    if (project) project.archivedAt = archivedAt;
  }

  async function deleteProject(
    projectId: string,
    workspaceOptions: backend.DeleteProjectWorkspaceOptions[] = [],
  ) {
    if (!data.value) return;
    await backend.deleteProject(projectId, workspaceOptions);
    data.value.projects = data.value.projects.filter((project) => project.id !== projectId);
    data.value.workspaces = data.value.workspaces.filter((workspace) => workspace.projectId !== projectId);
    data.value.sessions = data.value.sessions.filter((session) => session.projectId !== projectId);
    data.value.inbox = data.value.inbox.filter((item) => item.projectId !== projectId);
    clearLastProjectsPath(projectId);
  }

  function refreshTaskInboxSurfaces(): Promise<void> {
    if (taskInboxRefresh) {
      taskInboxRefreshQueued = true;
      return taskInboxRefresh;
    }
    taskInboxRefresh = (async () => {
      do {
        taskInboxRefreshQueued = false;
        const next = await backend.listTaskInboxSurfaces();
        if (!data.value) return;
        const knownTaskIds = new Set(data.value.tasks.map((item) => item.id));
        data.value.tasks = mergeById(data.value.tasks, next.tasks);
        data.value.sessions = mergeById(data.value.sessions, next.sessions);
        data.value.inbox = mergeById(data.value.inbox, next.inbox);
        for (const task of next.tasks) {
          if (knownTaskIds.has(task.id) || !task.originSessionId) continue;
          void reloadPersistedMessages(task.originSessionId);
        }
      } while (taskInboxRefreshQueued);
    })().finally(() => {
      taskInboxRefresh = undefined;
      taskInboxRefreshQueued = false;
    });
    return taskInboxRefresh;
  }

  /** CLI 的合并写在另一条数据库连接上，界面靠这里把冲突临时区拉进源码管理。 */
  async function refreshMergeSurfaces() {
    if (!data.value) return;
    const next = await backend.listActiveMergeSessions();
    const previous = data.value.mergeSessions ?? [];
    const previousIds = new Set(previous.map((item) => item.id));
    const nextIds = new Set(next.map((item) => item.id));
    data.value.mergeSessions = mergeById(previous, next);
    const appeared = next.some((item) => !previousIds.has(item.id));
    const disappeared = previous.some((item) => !nextIds.has(item.id));
    if (!appeared && !disappeared) return;
    await refreshProjects();
  }

  /** CLI（如对话里 `multara project create`）只写库，需主动拉回需求和工作区。 */
  async function refreshProjects() {
    if (!data.value) return;
    const next = await backend.listProjectsAndWorkspaces();
    data.value.projects = mergeById(data.value.projects, next.projects);
    data.value.workspaces = mergeById(data.value.workspaces, next.workspaces);
  }

  /** 远程模式：主机端数据变化后按 id 补进现有列表。运行中的状态和消息另有事件推送，这里不碰。 */
  let hostSync: Promise<void> | null = null;
  let hostSyncAgain = false;
  async function syncFromHost() {
    if (!data.value) return;
    if (hostSync) {
      hostSyncAgain = true;
      return hostSync;
    }
    hostSync = (async () => {
      do {
        hostSyncAgain = false;
        if (!data.value) return;
        const next = await backend.bootstrap();
        if (!data.value) return;
        patchById(data.value.projects, next.projects);
        patchById(data.value.workspaces, next.workspaces);
        patchById(data.value.agents, next.agents);
        patchById(data.value.squads, next.squads);
        patchById(data.value.sessions, next.sessions);
        patchById(data.value.tasks, next.tasks);
        patchById(data.value.inbox, next.inbox);
        patchById(data.value.automations, next.automations);
        data.value.mergeSessions ??= [];
        patchById(data.value.mergeSessions, next.mergeSessions ?? []);
        Object.assign(data.value.stats, next.stats);
      } while (hostSyncAgain);
    })().finally(() => {
      hostSync = null;
    });
    return hostSync;
  }

  /** CLI（如对话里 `multara agent create`）只写库，需主动拉回前端缓存。 */
  function refreshAgentsAndSquads(): Promise<void> {
    agentsRefresh ??= new Promise<void>((resolve, reject) => {
      window.setTimeout(() => {
        agentsRefresh = undefined;
        backend.listAgentsAndSquads().then((next) => {
          if (!data.value) return;
          data.value.agents = mergeById(data.value.agents, next.agents);
          data.value.squads = mergeById(data.value.squads, next.squads);
        }).then(resolve, reject);
      }, AGENTS_REFRESH_COALESCE_MS);
    });
    return agentsRefresh;
  }

  function setActiveInboxSession(sessionId: string | null) {
    activeInboxSessionId.value = sessionId;
  }

  function isInboxSessionViewed(sessionId: string) {
    return (inboxSessionViewers.value[sessionId] ?? 0) > 0;
  }

  /** 聊天面开始展示某会话；返回释放函数，卸载或切走时调用。 */
  function retainInboxSessionView(sessionId: string) {
    const id = sessionId.trim();
    if (!id) return () => {};
    const current = inboxSessionViewers.value[id] ?? 0;
    inboxSessionViewers.value = { ...inboxSessionViewers.value, [id]: current + 1 };
    return () => {
      const next = (inboxSessionViewers.value[id] ?? 1) - 1;
      const copy = { ...inboxSessionViewers.value };
      if (next <= 0) delete copy[id];
      else copy[id] = next;
      inboxSessionViewers.value = copy;
    };
  }

  function inboxClearAllowed(item: { sessionId: string; taskId?: string | null; projectId?: string | null; channelType?: string | null }) {
    const remote = getActivePinia()?.state.value.remote as { me?: { perms?: string[] } | null } | undefined;
    return canClearInboxUnread(Boolean(remoteHostId()) || isWebClient(), remote?.me?.perms ?? [], item);
  }

  /** 用户已在任一聊天面看到该会话：推进已读游标并清掉未读数。 */
  async function markSessionInboxSeen(sessionId: string) {
    const id = sessionId.trim();
    if (!id || !data.value) return;
    const item = data.value.inbox.find((entry) => entry.sessionId === id);
    if (!item || !inboxClearAllowed(item)) return;
    const lastId = messages.value[id]?.at(-1)?.id ?? null;
    await markInboxRead(item.id, lastId);
  }

  async function captureInboxNotice(payload: RunEvent) {
    if (!data.value) return;
    // 工作流节点会话是运行内部的，总览会话由引擎写入收件箱，这里不再各记一条聊天。
    if (isWorkflowNodeSession(payload.sessionId) || isWorkflowRunSession(payload.sessionId)) return;
    // 自动化在后端自己落任务和收件箱；前端把看板/收件箱重新拉一遍即可。
    if (payload.sessionId.startsWith("automation-run:")) {
      await refreshTaskInboxSurfaces();
      return;
    }
    const session = data.value.sessions.find((item) => item.id === payload.sessionId);
    if (!session) return;
    const task = data.value.tasks.find((item) => item.sessionId === session.id) ?? null;
    const transcript = messages.value[payload.sessionId] ?? [];
    const waitingQuestion = hasAwaitingQuestion(transcript, {
      genui: isGenUiEnabled(data.value.settings),
      dismissedIds: dismissedQuestions.value,
    });
    const waitingPermission = transcript.some((message) =>
      message.timeline.some((item) => item.eventType === "permission" && item.status !== "resolved"),
    );
    const awaitingPlan = latestAwaitingPlan(planStates(session.id));
    const status = waitingQuestion || awaitingPlan
      ? "needs_input"
      : waitingPermission
        ? "needs_permission"
        : payload.status;
    const path = currentAppPath();
    const viewingSession = isInboxSessionViewed(session.id);
    const shouldNotify = shouldNotifyInbox({
      status,
      previousStatus: "running",
      sessionId: session.id,
      projectId: session.projectId,
      taskId: task?.id ?? null,
      currentPath: path,
      viewingSession,
      activeInboxSessionId: activeInboxSessionId.value,
      chatOpen: chatOpen.value,
      activeSessionId: activeSessionId.value,
    });
    // 所有 AI 会话都进收件箱；当时就在对应界面里看的，写入后立刻标已读。
    const item = await backend.upsertInboxItem({
      sessionId: session.id,
      projectId: session.projectId,
      taskId: task?.id ?? null,
      title: task?.title || session.title,
      preview: awaitingPlan
        ? t("chat.plan.inboxPreview", { title: awaitingPlan.artifact.title })
        : inboxPreview(
          transcript.filter((message) => message.role === "assistant").map((message) => message.content),
          payload.error ?? "",
        ),
      status,
    });
    const index = data.value.inbox.findIndex((entry) => entry.sessionId === item.sessionId);
    if (index >= 0) data.value.inbox.splice(index, 1);
    data.value.inbox.unshift(item);
    if (!shouldNotify) {
      await markSessionInboxSeen(session.id);
      return;
    }
    notifyDesktop(item.title, item.preview);
  }

  async function markInboxRead(id: string, messageId?: string | null) {
    const item = data.value?.inbox.find((entry) => entry.id === id);
    if (!item || !inboxClearAllowed(item)) return;
    const cursor = messageId?.trim() || null;
    // 已读且无未读、游标无需推进时跳过；看过新消息后仍要推进游标 / 清计数。
    if (item.read && item.unreadCount === 0 && (!cursor || cursor === item.readMessageId)) return;
    const previousCount = item.unreadCount;
    const previousRead = item.read;
    const previousCursor = item.readMessageId;
    item.read = true;
    item.unreadCount = 0;
    if (cursor) item.readMessageId = cursor;
    try {
      await backend.markInboxRead(id, cursor);
    } catch {
      item.read = previousRead;
      item.unreadCount = previousCount;
      item.readMessageId = previousCursor;
    }
  }

  async function markInboxUnread(id: string) {
    const item = data.value?.inbox.find((entry) => entry.id === id);
    if (!item || !inboxClearAllowed(item)) return;
    item.read = false;
    item.unreadCount = Math.max(1, item.unreadCount);
    try {
      await backend.markInboxUnread(id);
    } catch {
      item.read = true;
    }
  }

  async function markInboxAllRead() {
    if (!data.value) return;
    if (Boolean(remoteHostId()) || isWebClient()) {
      const targets = data.value.inbox.filter((item) => inboxClearAllowed(item));
      await Promise.all(targets.map((item) => markInboxRead(item.id)));
      return;
    }
    const previous = data.value.inbox.map((item) => ({ id: item.id, read: item.read, unreadCount: item.unreadCount }));
    for (const item of data.value.inbox) {
      item.read = true;
      item.unreadCount = 0;
    }
    try {
      await backend.markInboxAllRead();
    } catch {
      for (const item of data.value.inbox) {
        const found = previous.find((entry) => entry.id === item.id);
        if (found) {
          item.read = found.read;
          item.unreadCount = found.unreadCount;
        }
      }
    }
  }

  async function archiveInboxItem(id: string) {
    if (!data.value) return;
    const index = data.value.inbox.findIndex((item) => item.id === id);
    if (index < 0) return;
    const [removed] = data.value.inbox.splice(index, 1);
    try {
      await backend.archiveInboxItem(id);
    } catch {
      if (removed) data.value.inbox.splice(index, 0, removed);
    }
  }

  async function deleteInboxItem(id: string) {
    if (!data.value) return;
    const index = data.value.inbox.findIndex((item) => item.id === id);
    if (index < 0) return;
    const [removed] = data.value.inbox.splice(index, 1);
    try {
      await backend.deleteInboxItem(id);
    } catch {
      if (removed) data.value.inbox.splice(index, 0, removed);
    }
  }

  async function forkSession(sessionId: string, untilMessageId?: string | null) {
    if (!data.value) return null;
    const session = await backend.forkChatSession(sessionId, untilMessageId);
    data.value.sessions.unshift(session);
    messages.value[session.id] = await backend.listChatMessages(session.id);
    addOpenSessionTab(session.projectId, session.id);
    await selectSession(session.id);
    return session;
  }

  async function compactSession(sessionId: string) {
    return backend.compactChatSession(sessionId);
  }

  function markPermissionChoice(requestId: string, optionId: string, runId?: string | null) {
    for (const list of Object.values(messages.value)) {
      for (const message of list) {
        if (runId && message.runId && message.runId !== runId) continue;
        for (const item of message.timeline) {
          if (item.eventType !== "permission" || item.callId !== requestId) continue;
          if (item.status && item.status !== "pending") continue;
          item.status = optionId;
        }
      }
    }
  }

  async function resolvePermission(requestId: string, optionId: string, runId?: string | null) {
    const applied = await backend.resolvePermission(requestId, optionId, runId);
    markPermissionChoice(requestId, applied ? optionId : "settled", runId);
  }

  async function loadMessages(sessionId: string) {
    if (!sessionId) return;
    const current = messages.value[sessionId];
    // 已有进行中的流式正文时不要用空库结果盖掉；否则进任务详情再返回会「回答消失」。
    const hasLive = (current ?? []).some((message) => {
      if (!message.runId) return false;
      const status = runStates.value[message.runId]?.status;
      return status === "queued" || status === "running";
    });
    if (hasLive) {
      delegations.value[sessionId] = await backend.listSessionDelegations(sessionId);
      return;
    }
    if (current?.length) {
      delegations.value[sessionId] = await backend.listSessionDelegations(sessionId);
      return;
    }
    messages.value[sessionId] = await backend.listChatMessages(sessionId);
    delegations.value[sessionId] = await backend.listSessionDelegations(sessionId);
  }

  async function refreshMessages(sessionId: string) {
    messages.value[sessionId] = await backend.listChatMessages(sessionId);
    delegations.value[sessionId] = await backend.listSessionDelegations(sessionId);
  }

  async function cancelDelegation(sessionId: string, delegationId: string) {
    await backend.cancelDelegation(delegationId);
    await refreshMessages(sessionId);
  }

  function persistOpenSessionTabs() {
    persistOpenTabsMap(openSessionTabs.value);
  }

  function persistActiveSessionTabs() {
    persistActiveTabsMap(activeSessionTabs.value);
  }

  function rememberActiveSessionTab(projectId: string | null | undefined, sessionId: string) {
    if (!sessionId) return;
    const scope = tabScope(projectId);
    if (activeSessionTabs.value[scope] === sessionId) return;
    activeSessionTabs.value = { ...activeSessionTabs.value, [scope]: sessionId };
    persistActiveSessionTabs();
  }

  function lastActiveSessionId(projectId: string | null | undefined) {
    return activeSessionTabs.value[tabScope(projectId)] ?? "";
  }

  function hasOpenSessionTabs(projectId: string | null | undefined) {
    return Object.prototype.hasOwnProperty.call(openSessionTabs.value, tabScope(projectId));
  }

  function openedSessionIds(projectId: string | null | undefined) {
    return openSessionTabs.value[tabScope(projectId)] ?? [];
  }

  function projectSessionIds(projectId: string | null | undefined) {
    return (data.value?.sessions ?? [])
      .filter((session) => session.projectId === projectId && !isWorkflowNodeSession(session.id))
      .map((session) => session.id);
  }

  function seedOpenSessionTabs(projectId: string | null | undefined, sessionIds?: string[]) {
    if (hasOpenSessionTabs(projectId)) return;
    const ids = sessionIds ?? projectSessionIds(projectId);
    const dismissed = loadLegacyDismissed(projectId);
    openSessionTabs.value = {
      ...openSessionTabs.value,
      [tabScope(projectId)]: dismissed.size ? ids.filter((id) => !dismissed.has(id)) : [...ids],
    };
    persistOpenSessionTabs();
    if (dismissed.size) clearLegacyDismissed(projectId);
  }

  function addOpenSessionTab(projectId: string | null | undefined, sessionId: string) {
    seedOpenSessionTabs(projectId);
    const current = openedSessionIds(projectId);
    if (current.includes(sessionId)) return;
    openSessionTabs.value = { ...openSessionTabs.value, [tabScope(projectId)]: [...current, sessionId] };
    persistOpenSessionTabs();
  }

  // CLI 新建的对话只在后台加一个标签，不切换用户正在看的对话；关闭后不再自动打开。
  const cliSeenKey = "multara.chat.cliSessionsSeen";
  const cliSeen = new Set<string>();
  try {
    const saved: unknown = JSON.parse(appStorage.getItem(cliSeenKey) ?? "[]");
    if (Array.isArray(saved)) {
      for (const id of saved) if (typeof id === "string") cliSeen.add(id);
    }
  } catch {
    // 本地存储不可用时，仅在本次运行中记录。
  }
  watch(
    () => (data.value?.sessions ?? []).filter((session) => session.createdByCli).map((session) => session.id),
    (ids) => {
      const added = ids.filter((id) => !cliSeen.has(id));
      if (!added.length) return;
      for (const id of added) {
        cliSeen.add(id);
        const session = data.value?.sessions.find((item) => item.id === id);
        if (session && hasOpenSessionTabs(session.projectId)) {
          addOpenSessionTab(session.projectId, session.id);
        }
      }
      try {
        appStorage.setItem(cliSeenKey, JSON.stringify([...cliSeen]));
      } catch {
        // 同上。
      }
    },
    { immediate: true },
  );

  function closeOpenSessionTabs(projectId: string | null | undefined, sessionIds: string[]) {
    seedOpenSessionTabs(projectId);
    const closing = new Set(sessionIds);
    openSessionTabs.value = {
      ...openSessionTabs.value,
      [tabScope(projectId)]: openedSessionIds(projectId).filter((id) => !closing.has(id)),
    };
    persistOpenSessionTabs();
  }

  function reorderOpenSessionTabs(projectId: string | null | undefined, ids: string[]) {
    seedOpenSessionTabs(projectId);
    const current = openedSessionIds(projectId);
    const allowed = new Set(current);
    const next = ids.filter((id) => allowed.has(id));
    for (const id of current) {
      if (!next.includes(id)) next.push(id);
    }
    if (next.join("|") === current.join("|")) return;
    openSessionTabs.value = { ...openSessionTabs.value, [tabScope(projectId)]: next };
    persistOpenSessionTabs();
  }

  /**
   * 嵌入式查看一个不在会话列表里的会话（如运行视图里的 `wf-node:` 节点会话）：
   * 会话行不在 store 里时先刷新一次，再加载消息。不会把它设为 activeSessionId。
   */
  async function ensureSessionLoaded(sessionId: string) {
    if (!data.value?.sessions.some((item) => item.id === sessionId)) {
      await refreshTaskInboxSurfaces().catch(() => undefined);
    }
    await loadMessages(sessionId);
  }

  async function selectSession(sessionId: string) {
    activeSessionId.value = sessionId;
    const session = data.value?.sessions.find((item) => item.id === sessionId);
    if (session) rememberActiveSessionTab(session.projectId, sessionId);
    await loadMessages(sessionId);
  }

  async function createChatSession(
    projectId: string | null,
    targetValue?: string,
    options?: { activate?: boolean },
  ) {
    if (!data.value) return null;
    const miku = data.value.agents.find((item) => item.systemKey === "miku") ?? data.value.agents[0];
    const fallback = miku
      ? `agent:${miku.id}`
      : data.value.squads[0]
        ? `squad:${data.value.squads[0].id}`
        : "";
    const [targetType, targetId] = (targetValue || fallback).split(":", 2);
    if (!targetId || !["agent", "squad"].includes(targetType)) {
      throw new Error(t("app.needAgentOrSquad"));
    }
    const session = await backend.createChatSession({
      projectId,
      targetType: targetType as "agent" | "squad",
      targetId,
      title: t("chat.newChatLabel"),
    });
    data.value.sessions.unshift(session);
    messages.value[session.id] = [];
    addOpenSessionTab(projectId, session.id);
    // 调用方要先写入草稿再切换，避免新输入框挂载时读到空内容。
    if (options?.activate !== false) {
      activeSessionId.value = session.id;
      rememberActiveSessionTab(projectId, session.id);
    }
    return session;
  }

  async function ensureProjectSession(projectId: string) {
    const session = data.value?.sessions.find((item) => item.projectId === projectId);
    if (session) {
      await selectSession(session.id);
      return session;
    }
    return createChatSession(projectId);
  }

  function isUntitledSession(title: string) {
    const trimmed = title.trim();
    if (!trimmed) return true;
    // titleFromPrompt 曾硬编码「新对话」；各语言「新对话」文案都算未命名
    if (trimmed === "新对话") return true;
    if (trimmed === t("chat.newChatLabel")) return true;
    if (trimmed === translate("chat.newChatLabel", "zh-CN")) return true;
    if (trimmed === t("chat.newChat")) return true;
    if (/^与 .+ 对话$/.test(trimmed)) return true;
    // 旧逻辑会把协议头截进标题，仍允许自动改名覆盖
    if (/^\[(实体引用|指派要求|代码引用|文件|文件夹|终端)\]/.test(trimmed)) return true;
    // 文件夹 chip 曾把 UUID 目录名截成标题（如 1a39df9c-6690-48a9），仍允许自动改名
    if (/^[0-9a-f]{8}-[0-9a-f]{4}(-[0-9a-f]{4}){0,3}(-[0-9a-f]{1,12})?$/i.test(trimmed)) return true;
    return false;
  }

  /** 未命名，或仍是本次截断占位时，才允许自动改名（手改过不覆盖）。 */
  function canAutoNameTitle(title: string, fallback: string) {
    return isUntitledSession(title) || title === fallback;
  }

  async function updateSessionTitle(sessionId: string, title: string) {
    if (!data.value) return;
    const session = data.value.sessions.find((item) => item.id === sessionId);
    const previous = session?.title;
    const next = title.trim();
    if (!session || !next || session.title === next) return;
    session.title = next;
    try {
      session.title = await backend.updateChatSessionTitle(sessionId, next);
    } catch (error) {
      if (previous !== undefined) session.title = previous;
      throw error;
    }
  }

  const namingFromFirstPrompt = new Set<string>();

  /**
   * 气泡 / 工作台 / 任务共用：先截取发送文本占位，再 LLM 短标题替换。
   * 挂了任务时改任务标题（会话标题随 updateTask 同步）；否则只改会话 Tab。
   */
  async function nameFromFirstPrompt(sessionId: string, content: string) {
    if (!data.value || namingFromFirstPrompt.has(sessionId)) return;
    const session = data.value.sessions.find((item) => item.id === sessionId);
    if (!session) return;
    const task = data.value.tasks.find((item) => item.sessionId === sessionId) ?? null;
    const fallback = backend.titleFromPrompt(content);
    if (!fallback) return;
    const currentTitle = task?.title ?? session.title;
    if (!canAutoNameTitle(currentTitle, fallback)) return;

    namingFromFirstPrompt.add(sessionId);
    try {
      if (currentTitle !== fallback) {
        if (task) {
          try {
            await updateTask({ taskId: task.id, title: fallback });
          } catch {
            return;
          }
        } else {
          try {
            await updateSessionTitle(sessionId, fallback);
          } catch {
            return;
          }
        }
      }
      try {
        // 给模型看人文正文（无正文时才带 chip 标签），不要把协议头喂进去
        const plainForModel = titleSeedText(content).trim() || content;
        const generated = (await backend.generateChatSessionTitle(plainForModel)).trim();
        if (!generated || generated === fallback) return;
        if (task) {
          const latest = data.value?.tasks.find((item) => item.id === task.id);
          if (!latest || latest.title !== fallback) return;
          await updateTask({ taskId: task.id, title: generated });
          return;
        }
        const latest = data.value?.sessions.find((item) => item.id === sessionId);
        if (!latest || latest.title !== fallback) return;
        await updateSessionTitle(sessionId, generated);
      } catch {
        // 生成失败时保留截断标题
      }
    } finally {
      namingFromFirstPrompt.delete(sessionId);
    }
  }

  /** 创建任务时：标题已是截断占位，再按会话走统一 LLM 命名。 */
  async function nameTaskFromFirstPrompt(taskId: string, content: string, _expectedTitle: string) {
    const task = data.value?.tasks.find((item) => item.id === taskId);
    if (!task) return;
    await nameFromFirstPrompt(task.sessionId, content);
  }

  async function setSessionTarget(sessionId: string, targetValue: string) {
    if (!data.value) return;
    const [targetType, targetId] = targetValue.split(":", 2);
    if (!targetId || !["agent", "squad"].includes(targetType)) return;
    const session = data.value.sessions.find((item) => item.id === sessionId);
    const previous = session ? { targetType: session.targetType, targetId: session.targetId } : null;
    if (session) {
      session.targetType = targetType as "agent" | "squad";
      session.targetId = targetId;
    }
    try {
      await backend.updateChatSessionTarget(
        sessionId,
        targetType as "agent" | "squad",
        targetId,
      );
    } catch (error) {
      if (session && previous) Object.assign(session, previous);
      throw error;
    }
  }

  async function addWorkspace(
    projectId: string,
    sourcePath: string,
    mode: "isolated" | "direct",
    baseRef?: string | null,
    checkoutName?: string | null,
    createBranch?: boolean,
  ) {
    if (!data.value) return;
    const workspace = await backend.addWorkspace(
      projectId,
      sourcePath,
      mode,
      baseRef,
      checkoutName,
      createBranch,
    );
    data.value.workspaces.push(workspace);
    const project = data.value.projects.find((item) => item.id === projectId);
    if (project) project.workspaceCount += 1;
  }

  function isProjectPreparing(projectId: string) {
    return workspaceJobs.value.some(
      (job) => job.projectId === projectId && job.status === "preparing",
    );
  }

  function dismissWorkspaceJob(id: string) {
    workspaceJobs.value = workspaceJobs.value.filter((job) => job.id !== id);
  }

  function queueAddWorkspaces(projectId: string, items: WorkspaceAddRequest[]) {
    const jobs = items.map((item) => ({
      id: crypto.randomUUID(),
      projectId,
      name: item.name,
      path: item.path,
      status: "preparing" as const,
    }));
    workspaceJobs.value = [...workspaceJobs.value, ...jobs];
    void (async () => {
      for (const [index, item] of items.entries()) {
        const job = jobs[index];
        try {
          await addWorkspace(
            projectId,
            item.path,
            item.mode,
            item.baseRef,
            item.checkoutName,
            item.createBranch,
          );
          dismissWorkspaceJob(job.id);
        } catch (cause) {
          const current = workspaceJobs.value.find((entry) => entry.id === job.id);
          if (current) {
            current.status = "failed";
            current.error = cause instanceof Error ? cause.message : String(cause);
          }
        }
      }
    })();
  }

  function persistMessageQueue() {
    window.clearTimeout(queuePersistTimer);
    queuePersistTimer = window.setTimeout(() => {
      const snapshot = queuedMessages.value.map((item) => ({ ...item }));
      queuePersistInFlight = backend.saveMessageQueue(snapshot).catch((cause) => {
        console.error("[app] persist message queue failed", cause);
      });
    }, 80);
  }

  async function restoreMessageQueue() {
    try {
      const rows = await backend.listMessageQueue();
      const known = new Set((data.value?.sessions ?? []).map((session) => session.id));
      queuedMessages.value = rows
        .filter((row) => known.has(row.sessionId))
        .map((row) => ({
          id: row.id,
          sessionId: row.sessionId,
          content: row.content,
          attachments: row.attachments ?? [],
          createdAt: row.createdAt || new Date().toISOString(),
          ...(row.requestedMode ? { requestedMode: row.requestedMode } : {}),
          ...(row.priority ? { priority: true } : {}),
          ...(row.immediate ? { immediate: true } : {}),
          ...(row.source ? { source: row.source } : {}),
          ...(row.feishuRecipients?.length ? { feishuRecipients: row.feishuRecipients } : {}),
        }));
      if (queuedMessages.value.length) void drainMessageQueue();
    } catch (cause) {
      console.error("[app] restore message queue failed", cause);
    }
  }

  function send(
    content: string,
    sessionId = activeSessionId.value,
    attachments: MessageAttachmentInput[] = [],
    options: { priority?: boolean; mode?: RunMode; source?: MessageSourceInput; feishuRecipients?: FeishuRecipientInput[]; mentions?: { kind: string; id: string; intent: string }[] } = {},
  ) {
    const text = content.trim();
    if (!text && !attachments.length) return;
    if (!sessionId) return;
    const item: QueuedMessage = {
      id: crypto.randomUUID(),
      sessionId,
      content: text,
      attachments,
      requestedMode: options.mode ?? sessionMode(sessionId),
      priority: options.priority,
      createdAt: new Date().toISOString(),
      ...(options.source ? { source: options.source } : {}),
      ...(options.feishuRecipients?.length ? { feishuRecipients: options.feishuRecipients } : {}),
      ...(options.mentions?.length ? { mentions: options.mentions } : {}),
    };
    if (options.priority) queuedMessages.value.unshift(item);
    else queuedMessages.value.push(item);
    persistMessageQueue();
    void drainMessageQueue();
  }

  /**
   * 最后一条用户消息之后，助手还有没回答也没跳过的提问。
   * 这时排队消息先停住，不然会被当成回答发出去，提问卡片直接消失。
   */
  function awaitingAnswer(sessionId: string) {
    return hasAwaitingQuestion(messages.value[sessionId] ?? [], {
      genui: isGenUiEnabled(data.value?.settings),
      dismissedIds: dismissedQuestions.value,
    });
  }

  function dismissQuestion(messageId: string) {
    const next = [...dismissedQuestions.value, messageId].slice(-200);
    dismissedQuestions.value = new Set(next);
    try {
      appStorage.setItem(DISMISSED_QUESTIONS_KEY, JSON.stringify(next));
    } catch {
      // 存储不可用时只在本次会话内生效
    }
    // 跳过提问后，被它挡住的排队消息继续发
    void drainMessageQueue();
  }

  function mergeSessionFor(workspaceId: string) {
    return data.value?.mergeSessions?.find((item) => item.workspaceId === workspaceId) ?? null;
  }

  /** 合并会话的执行者：优先沿用当前同需求会话选的智能体，否则用默认智能体。 */
  function mergeChatTarget(projectId: string) {
    const active = data.value?.sessions.find((item) => item.id === activeSessionId.value);
    if (active?.projectId === projectId) {
      return { type: active.targetType, id: active.targetId };
    }
    const miku = data.value?.agents.find((item) => item.systemKey === "miku") ?? data.value?.agents[0];
    if (miku) return { type: "agent" as const, id: miku.id };
    const squad = data.value?.squads[0];
    if (squad) return { type: "squad" as const, id: squad.id };
    throw new Error(t("app.needAgentOrSquad"));
  }

  /** 冲突合并会话进收件箱，方便在收件箱中间栏看聊天、右侧只绑临时 Worktree。 */
  async function ensureMergeInboxItem(merge: MergeSession, title: string) {
    if (!data.value) return null;
    const target = merge.targetRemote
      ? `${merge.targetRemote}/${merge.targetBranch}`
      : merge.targetBranch;
    const item = await backend.upsertInboxItem({
      sessionId: merge.sessionId,
      projectId: merge.projectId,
      taskId: null,
      title: title.trim() || t("inbox.merge.title", { source: merge.sourceLabel, target }),
      preview: merge.conflicts.length
        ? t("inbox.merge.conflictPreview", { count: merge.conflicts.length })
        : t("inbox.merge.defaultPreview"),
      status: "needs_input",
    });
    const index = data.value.inbox.findIndex((entry) => entry.sessionId === item.sessionId);
    if (index >= 0) data.value.inbox.splice(index, 1);
    data.value.inbox.unshift(item);
    return item.id;
  }

  function inboxItemIdForSession(sessionId: string) {
    return data.value?.inbox.find((item) => item.sessionId === sessionId)?.id ?? null;
  }

  const mergeStarts = new Set<string>();

  function mergeTargetsBusy(workspaceId: string, target: string) {
    return (data.value?.mergeSessions ?? []).some((item) => {
      if (item.sourceWorkspaceId !== workspaceId) return false;
      const full = item.targetRemote ? `${item.targetRemote}/${item.targetBranch}` : item.targetBranch;
      return target === full || target === item.targetBranch;
    });
  }

  async function mergeIntoBranch(workspaceId: string, target: string, push: boolean, skipVerify = false) {
    if (!data.value) throw new Error(t("app.dataNotLoaded"));
    if (mergeStarts.has(`${workspaceId}\n${target}`) || mergeTargetsBusy(workspaceId, target)) {
      throw new Error(t("scm.merge.alreadyMerging"));
    }
    const workspace = data.value.workspaces.find((item) => item.id === workspaceId);
    if (!workspace) throw new Error(t("app.workspaceMissing"));
    const chat = mergeChatTarget(workspace.projectId);
    const mergeKey = `${workspaceId}\n${target}`;
    mergeStarts.add(mergeKey);
    try {
      const result = await backend.gitMergeIntoBranch({
        workspaceId,
        target,
        push,
        skipVerify,
        chatTargetType: chat.type,
        chatTargetId: chat.id,
      });
      if (result.status === "conflict" && result.session && result.workspace && result.mergeSession) {
        data.value.sessions.unshift(result.session);
        data.value.workspaces.push(result.workspace);
        data.value.mergeSessions = [...(data.value.mergeSessions ?? []), result.mergeSession];
        messages.value[result.session.id] = [];
        await ensureMergeInboxItem(result.mergeSession, result.session.title);
      }
      return result;
    } finally {
      mergeStarts.delete(mergeKey);
    }
  }

  async function openMergeSession(mergeId: string) {
    const merge = data.value?.mergeSessions?.find((item) => item.id === mergeId);
    if (!merge) return null;
    addOpenSessionTab(merge.projectId, merge.sessionId);
    await selectSession(merge.sessionId);
    return inboxItemIdForSession(merge.sessionId);
  }

  function mergeResolvePrompt(merge: MergeSession) {
    const target = merge.targetRemote ? `${merge.targetRemote}/${merge.targetBranch}` : merge.targetBranch;
    const workPath = data.value?.workspaces.find((item) => item.id === merge.workspaceId)?.workPath;
    return [
      `请帮我解决合并冲突：把 \`${merge.sourceLabel}\` 合并到 \`${target}\`（方向是来源 → 目标，不要反过来）。`,
      workPath
        ? `唯一可写目录是临时合并 Worktree：\`${workPath}\`。不要改其他 worktree / 原开发分支目录。`
        : "当前工作区是专门为这次合并创建的临时 Worktree。",
      `该目录已 checkout 在目标侧 \`${target}\` 上，并且 \`git merge\` 已开始（存在 MERGE_HEAD）。HEAD 是目标，MERGE_HEAD 是 \`${merge.sourceLabel}\`。不要再执行 git merge / pull / checkout / switch。`,
      "下面这些文件有冲突：",
      ...merge.conflicts.map((file) => `- ${file}`),
      "",
      "要求：",
      "1. 逐个打开冲突文件，先理解两边改动的意图再合并，去掉所有 <<<<<<< / ======= / >>>>>>> 冲突标记；",
      "2. 尽量同时保留两边的改动，无法兼容时说明你的取舍；",
      "3. 不要执行 git commit、git merge --abort、git checkout / switch、git reset 等改变合并状态的命令，完成合并由我在界面上确认；",
      "4. 改完后逐个文件简要说明是怎么解决的。",
    ].join("\n");
  }

  /** @returns 收件箱条目 id，便于收件箱切到合并会话聊天 */
  async function resolveMergeWithAi(mergeId: string) {
    const merge = data.value?.mergeSessions?.find((item) => item.id === mergeId);
    if (!merge) return null;
    const session = data.value?.sessions.find((item) => item.id === merge.sessionId);
    const target = merge.targetRemote
      ? `${merge.targetRemote}/${merge.targetBranch}`
      : merge.targetBranch;
    const inboxItemId = await ensureMergeInboxItem(
      merge,
      session?.title || t("inbox.merge.title", { source: merge.sourceLabel, target }),
    );
    await openMergeSession(mergeId);
    send(mergeResolvePrompt(merge), merge.sessionId);
    return inboxItemId;
  }

  function dropMergeSession(mergeId: string) {
    if (!data.value) return;
    const merge = data.value.mergeSessions?.find((item) => item.id === mergeId);
    data.value.mergeSessions = (data.value.mergeSessions ?? []).filter((item) => item.id !== mergeId);
    if (merge) {
      data.value.workspaces = data.value.workspaces.filter((item) => item.id !== merge.workspaceId);
      const inboxId = inboxItemIdForSession(merge.sessionId);
      if (inboxId) void archiveInboxItem(inboxId);
    }
  }

  async function finishMergeSession(mergeId: string, skipVerify = false) {
    const result = await backend.gitFinishMergeSession(mergeId, skipVerify);
    dropMergeSession(mergeId);
    return result;
  }

  async function abortMergeSession(mergeId: string) {
    await backend.gitAbortMergeSession(mergeId);
    dropMergeSession(mergeId);
  }

  async function leaveMergeSession(mergeId: string) {
    await backend.gitLeaveMergeSession(mergeId);
    dropMergeSession(mergeId);
  }

  function sessionWorkspaces(sessionId: string) {
    const session = data.value?.sessions.find((item) => item.id === sessionId);
    const projectWorkspaces =
      data.value?.workspaces.filter((item) => item.projectId === session?.projectId) ?? [];
    const dedicated = projectWorkspaces.filter((item) => item.sessionId === sessionId);
    return dedicated.length
      ? dedicated
      : projectWorkspaces.filter((item) => !item.sessionId);
  }

  async function reaskFrom(
    messageId: string,
    content: string,
    attachments: MessageAttachmentInput[] = [],
    rollback = false,
    confirmRollbackFailure?: (message: string) => Promise<boolean>,
  ) {
    const text = content.trim();
    if (!text && !attachments.length) return;
    const sessionId = Object.entries(messages.value)
      .find(([, items]) => items.some((item) => item.id === messageId))
      ?.[0]
      ?? activeSessionId.value;
    if (!sessionId) return;
    // 重放沿用该条消息当时的模式，不跟随会话当前默认模式
    const replayMode = messages.value[sessionId]?.find((item) => item.id === messageId)?.requestedMode ?? undefined;
    queuedMessages.value = queuedMessages.value.filter((item) => item.sessionId !== sessionId);
    persistMessageQueue();
    await stopSessionRuns(sessionId);
    const diffStore = useDiffStore();
    const result = await executeReask({
      rollback,
      dirtyPaths: [],
      confirmDirty: async () => true,
      confirmRollbackFailure,
      rollbackToTurn: async () => {
        const failures: string[] = [];
        for (const workspace of sessionWorkspaces(sessionId)) {
          try {
            await diffStore.rollbackToTurn(messageId, workspace.id, sessionId);
          } catch (error) {
            const reason = error instanceof Error ? error.message : String(error);
            failures.push(`${workspace.name}：${reason}`);
          }
        }
        if (failures.length) throw new Error(failures.join("\n"));
      },
      truncateSession: async () => {
        await backend.truncateSessionFromMessage(sessionId, messageId, rollback);
        if (!rollback) diffStore.clearChunkStatesFrom(messageId, sessionId);
        messages.value[sessionId] = await backend.listChatMessages(sessionId);
      },
      reloadDiff: () => diffStore.loadActive(),
      send: () => send(text, sessionId, attachments, { mode: replayMode }),
    });
    if (result === "aborted") return;
  }

  async function addWorkspaceFileContext(
    workspaceId: string,
    path: string,
    options?: { isDirectory?: boolean },
  ) {
    if (!workspaceId) return;
    if (!path && !options?.isDirectory) return;
    let isDirectory = Boolean(options?.isDirectory);
    // 未标明时用列目录探测（文件会失败），不再读全文。
    if (options?.isDirectory === undefined) {
      try {
        await backend.listWorkspaceDirectory(workspaceId, path);
        isDirectory = true;
      } catch {
        isDirectory = false;
      }
    }
    const workspace = data.value?.workspaces.find((item) => item.id === workspaceId);
    const root = (workspace?.workPath || workspace?.sourcePath || "").replace(/[\\/]+$/, "");
    addComposerContext({
      workspaceId,
      path,
      startLine: 0,
      endLine: 0,
      text: path ? "" : (workspace?.name || root.split(/[\\/]/).pop() || ""),
      isDirectory,
    });
  }

  function addComposerContext(input: Omit<EditorSelectionContext, "id">) {
    const existing = composerContexts.value.find((item) =>
      item.path === input.path
      && item.startLine === input.startLine
      && item.endLine === input.endLine
      && item.workspaceId === input.workspaceId,
    );
    if (existing) {
      existing.text = input.text;
      composerContexts.value = [
        ...composerContexts.value.filter((item) => item.id !== existing.id),
        existing,
      ];
      composerFocusNonce.value += 1;
      return existing;
    }
    const created: EditorSelectionContext = { ...input, id: crypto.randomUUID() };
    composerContexts.value = [...composerContexts.value, created].slice(-8);
    composerFocusNonce.value += 1;
    return created;
  }

  function removeComposerContext(id: string) {
    composerContexts.value = composerContexts.value.filter((item) => item.id !== id);
  }

  function clearComposerContexts() {
    composerContexts.value = [];
  }

  function composerNoticeKey(sessionId?: string | null) {
    return (sessionId || activeSessionId.value || "").trim();
  }

  function composerNoticeFor(sessionId?: string | null) {
    const key = composerNoticeKey(sessionId);
    return key ? composerNotices.value[key] ?? null : null;
  }

  function reportComposerNotice(message: string, searchQuery = "", sessionId?: string | null) {
    const key = composerNoticeKey(sessionId);
    if (!key || !message.trim()) return;
    composerNotices.value = {
      ...composerNotices.value,
      [key]: { message: message.trim(), searchQuery: searchQuery.trim() },
    };
  }

  function clearComposerNotice(sessionId?: string | null) {
    const key = composerNoticeKey(sessionId);
    if (!key || !composerNotices.value[key]) return;
    const next = { ...composerNotices.value };
    delete next[key];
    composerNotices.value = next;
  }

  function requestQuickOpen(query: string) {
    quickOpenRequest.value = { query, nonce: Date.now() };
  }

  function dismissSendFailure() {
    sendFailure.value = null;
  }

  function revealWorkspaceFile(
    path: string,
    startLine?: number,
    endLine?: number,
    workspaceId?: string,
  ) {
    const trimmed = path.trim();
    if (!trimmed) return;
    fileReveal.value = { path: trimmed, startLine, endLine, workspaceId, nonce: Date.now() };
  }

  function revealBrowser(url: string, sessionId?: string) {
    const trimmed = url.trim();
    if (!trimmed) return;
    browserReveal.value = { url: trimmed, nonce: Date.now(), sessionId };
  }

  function revealTerminal(workspaceId?: string, terminalId?: string) {
    terminalReveal.value = { workspaceId, terminalId, nonce: Date.now() };
  }

  function dispatchAgentPreview(payload: RunEvent) {
    const preview = previewFromTimelineItem(payload.timelineItem);
    if (!preview) return;
    if (preview.type === "file") {
      revealWorkspaceFile(
        preview.path,
        preview.startLine,
        preview.endLine,
        payload.workspaceId ?? undefined,
      );
      return;
    }
    // shell 工具仍只在聊天卡片里跑；长跑服务请用 `multara terminal run` 进集成终端。
  }

  function removeQueuedMessage(index: number) {
    if (index < 0 || index >= queuedMessages.value.length) return;
    queuedMessages.value.splice(index, 1);
    persistMessageQueue();
  }

  /** 取出一条排队消息（编辑时放回输入框） */
  function takeQueuedMessage(index: number) {
    if (index < 0 || index >= queuedMessages.value.length) return null;
    const item = queuedMessages.value.splice(index, 1)[0] ?? null;
    if (item) persistMessageQueue();
    return item;
  }

  function promoteQueuedMessage(index: number) {
    const item = takeQueuedMessage(index);
    if (!item) return;
    queuedMessages.value.unshift({ ...item, priority: true, immediate: true });
    persistMessageQueue();
    drainMessageQueue();
  }

  function drainMessageQueue() {
    const ready = queuedMessages.value.filter((item) =>
      !sendingSessions.value.has(item.sessionId)
      // 「立即发送」不等首个 run 事件：sendMessage 已经返回，消息已落库。
      && (item.immediate || !pendingRunSessions.value.has(item.sessionId))
      && (item.immediate || !sessionProcessing(item.sessionId))
      && (item.priority || !awaitingAnswer(item.sessionId)),
    );
    let changed = false;
    for (const item of ready) {
      if (sendingSessions.value.has(item.sessionId)) continue;
      const index = queuedMessages.value.indexOf(item);
      if (index < 0) continue;
      queuedMessages.value.splice(index, 1);
      changed = true;
      sendingSessions.value.add(item.sessionId);
      void sendQueuedMessage(item);
    }
    if (changed) persistMessageQueue();
  }

  function sendQueued(next: QueuedMessage) {
    return backend.sendMessage(
      next.sessionId,
      next.content,
      next.attachments,
      next.requestedMode,
      next.source,
      next.feishuRecipients,
      next.mentions,
    );
  }

  async function sendQueuedMessage(next: QueuedMessage) {
    let failed = false;
    const optimisticId = crypto.randomUUID();
    optimisticMessages.set(optimisticId, next.sessionId);
    try {
      const isFirstPrompt = !(messages.value[next.sessionId] ?? []).some((item) => item.role === "user");
      const session = data.value?.sessions.find((item) => item.id === next.sessionId);
      messages.value[next.sessionId] = [
        ...(messages.value[next.sessionId] ?? []),
        {
          id: optimisticId,
          sessionId: next.sessionId,
          role: "user",
          content: next.content,
          runId: null,
          agentId: null,
          audienceType: null,
          audienceId: null,
          targetType: session?.targetType ?? null,
          targetId: session?.targetId ?? null,
          failureReason: null,
          elapsedMs: null,
          messageKind: "message",
          quickActions: [],
          timeline: [],
          attachments: next.attachments.map((attachment, index) => ({
            ...attachment,
            id: `pending:${optimisticId}:${index}`,
          })),
          createdAt: new Date().toISOString(),
          requestedMode: next.requestedMode,
          ...(next.source ? { sourceType: next.source.sourceType, sourceMeta: next.source.meta } : {}),
        },
      ];
      await new Promise<void>((resolve) => {
        requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
      });
      try {
        pendingRunSessions.value.add(next.sessionId);
        // 普通消息不带来源参数，调用形状和以前一致；只有界面块提交才传 source
        const result = await sendQueued(next);
        if (withdrawnOptimistic.has(optimisticId)) {
          withdrawnOptimistic.delete(optimisticId);
          const returnedUser = result.find((message) => message.role === "user");
          if (returnedUser) {
            const ticket = beginMessageLoad(next.sessionId);
            await backend.truncateSessionFromMessage(next.sessionId, returnedUser.id, false).catch(() => undefined);
            const listed = await backend.listChatMessages(next.sessionId);
            if (messageLoadIsCurrent(next.sessionId, ticket)) {
              messages.value[next.sessionId] = listed;
            }
          } else {
            messages.value[next.sessionId] = (messages.value[next.sessionId] ?? []).filter(
              (item) => item.id !== optimisticId,
            );
          }
          pendingRunSessions.value.delete(next.sessionId);
          return;
        }
        const returnedUser = result.find((message) => message.role === "user");
        if (returnedUser) {
          const current = messages.value[next.sessionId] ?? [];
          const index = current.findIndex((message) => message.id === optimisticId);
          if (index >= 0) current[index] = returnedUser;
        }
        const assistant = result.filter((message) => message.role === "assistant");
        messages.value[next.sessionId] = [...(messages.value[next.sessionId] ?? []), ...assistant];
        if (isFirstPrompt) void nameFromFirstPrompt(next.sessionId, next.content);
        if (assistant.length || Object.values(runStates.value).some((event) =>
          event.sessionId === next.sessionId && (event.status === "queued" || event.status === "running"),
        )) pendingRunSessions.value.delete(next.sessionId);
      } catch (cause) {
        failed = true;
        pendingRunSessions.value.delete(next.sessionId);
        const message = cause instanceof Error ? cause.message : String(cause);
        messages.value[next.sessionId] = (messages.value[next.sessionId] ?? []).filter(
          (item) => item.id !== optimisticId,
        );
        sendFailure.value = {
          nonce: Date.now(),
          sessionId: next.sessionId,
          content: next.content,
          attachments: next.attachments,
          requestedMode: next.requestedMode,
          ...(next.source ? { source: next.source } : {}),
          message: t("app.sendFailed", { message }),
        };
      }
    } finally {
      optimisticMessages.delete(optimisticId);
      sendingSessions.value.delete(next.sessionId);
      if (!failed) drainMessageQueue();
    }
  }

  async function stopSessionRuns(sessionId: string) {
    const ids = [
      ...liveRunIds(sessionId),
      ...runningOriginChildSessionIds(sessionId).flatMap((childId) => liveRunIds(childId)),
    ];
    if (!ids.length) return;
    await Promise.all(ids.map((runId) => backend.stopRun(runId).catch(() => undefined)));
    for (const runId of ids) {
      const event = runStates.value[runId];
      if (!event || (event.status !== "queued" && event.status !== "running")) continue;
      runStates.value[runId] = { ...event, status: "stopped", chunk: null };
    }
  }

  async function stopActiveRun() {
    await stopSessionRuns(activeSessionId.value);
  }

  /**
   * 最后一轮还没产出任何回答时撤回提问：停 run、删掉该条及之后消息，返回可回填输入框的草稿。
   */
  async function withdrawUnansweredPrompt(sessionId = activeSessionId.value) {
    if (!sessionId) return null;
    const user = lastUnansweredUser(messages.value[sessionId] ?? []);
    if (!user) return null;
    const previewUrls = await Promise.all(user.attachments.map(async (item) => {
      if (!isPastedImage(item)) return "";
      try {
        return (await backend.loadAttachmentPreview(item.id)) ?? "";
      } catch {
        return "";
      }
    }));
    const draft = {
      content: user.content,
      attachments: attachmentsAsInput(user),
      previewUrls,
      requestedMode: user.requestedMode ?? undefined,
    };
    await stopSessionRuns(sessionId);
    if (optimisticMessages.has(user.id)) {
      withdrawnOptimistic.add(user.id);
      const list = messages.value[sessionId] ?? [];
      const index = list.findIndex((item) => item.id === user.id);
      if (index >= 0) messages.value[sessionId] = list.slice(0, index);
      return draft;
    }
    try {
      const ticket = beginMessageLoad(sessionId);
      await backend.truncateSessionFromMessage(sessionId, user.id, false);
      useDiffStore().clearChunkStatesFrom(user.id, sessionId);
      const listed = await backend.listChatMessages(sessionId);
      if (messageLoadIsCurrent(sessionId, ticket)) messages.value[sessionId] = listed;
    } catch {
      const list = messages.value[sessionId] ?? [];
      const index = list.findIndex((item) => item.id === user.id);
      if (index >= 0) messages.value[sessionId] = list.slice(0, index);
    }
    return draft;
  }

  return {
    data,
    messages,
    loading,
    runtimesReady,
    error,
    chatOpen,
    taskCreateOpen,
    taskCreateStatus,
    taskCreateLockStatus,
    taskCreateTaskId,
    taskCreateOmitSource,
    openTaskCreate,
    closeTaskCreate,
    activeSessionId,
    queuedMessages,
    composerContexts,
    composerFocusNonce,
    composerNoticeFor,
    quickOpenRequest,
    sendFailure,
    fileReveal,
    browserReveal,
    terminalReveal,
    runStates,
    processingMessage,
    sessionProcessing,
    activeRunIds,
    runningCount,
    queuedCount,
    activeSession,
    initialize,
    refreshRuntimes,
    configureRuntime,
    saveCustomRuntime,
    deleteCustomRuntime,
    refreshResources,
    refreshAgentsAndSquads,
    syncFromHost,
    transferResource,
    createSkill,
    generateSkill,
    importSkillFromFolder,
    importSkillFromUrl,
    deleteSkill,
    setSkillEnabled,
    convertPromptToSkill,
    saveMcp,
    installMcp,
    deleteMcp,
    setMcpEnabled,
    authorizeMcp,
    signOutMcp,
    saveAgent,
    deleteAgent,
    saveSquad,
    deleteSquad,
    createTask,
    updateTask,
    nameTaskFromFirstPrompt,
    updateTaskMeta,
    acknowledgeTaskReview,
    updateTaskStatus,
    setTaskArchived,
    startTask,
    deleteTask,
    confirmDeleteTask,
    projectHasActiveRuns,
    saveAutomation,
    setAutomationEnabled,
    deleteAutomation,
    runAutomation,
    saveSettings,
    createProject,
    updateProject,
    deleteProject,
    setProjectArchived,
    detachWorkspace,
    addWorkspace,
    workspaceJobs,
    isProjectPreparing,
    dismissWorkspaceJob,
    queueAddWorkspaces,
    loadMessages,
    markInboxRead,
    markSessionInboxSeen,
    retainInboxSessionView,
    isInboxSessionViewed,
    markInboxUnread,
    markInboxAllRead,
    setActiveInboxSession,
    archiveInboxItem,
    deleteInboxItem,
    forkSession,
    compactSession,
    resolvePermission,
    selectSession,
    ensureSessionLoaded,
    reloadPersistedMessages,
    openSessionTabs,
    hasOpenSessionTabs,
    openedSessionIds,
    lastActiveSessionId,
    rememberActiveSessionTab,
    seedOpenSessionTabs,
    addOpenSessionTab,
    closeOpenSessionTabs,
    reorderOpenSessionTabs,
    createChatSession,
    ensureProjectSession,
    updateSessionTitle,
    setSessionTarget,
    sessionMode,
    setSessionMode,
    planStates,
    messageRunStatus,
    planAction,
    send,
    reaskFrom,
    addComposerContext,
    addWorkspaceFileContext,
    removeComposerContext,
    clearComposerContexts,
    reportComposerNotice,
    requestQuickOpen,
    clearComposerNotice,
    dismissSendFailure,
    revealWorkspaceFile,
    revealBrowser,
    revealTerminal,
    removeQueuedMessage,
    takeQueuedMessage,
    promoteQueuedMessage,
    dismissedQuestions,
    dismissQuestion,
    awaitingAnswer,
    sessionWorkspaces,
    mergeSessionFor,
    mergeIntoBranch,
    openMergeSession,
    resolveMergeWithAi,
    inboxItemIdForSession,
    finishMergeSession,
    abortMergeSession,
    leaveMergeSession,
    stopActiveRun,
    delegations,
    cancelDelegation,
    stopSessionRuns,
    withdrawUnansweredPrompt,
  };
});
