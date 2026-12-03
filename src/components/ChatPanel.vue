<script setup lang="ts">
import { isWorkflowNodeSession, isWorkflowRunSession } from "../domain/workflow";
import { copyText } from "../utils/clipboard";
import { computed, nextTick, onBeforeUnmount, onMounted, provide, ref, watch } from "vue";
import { vMotion } from "../ui/motion";
import { t } from "../i18n";
import { ArrowDown, ArrowUp, ChevronDown, FileText, History, LoaderCircle, MessageSquare, Pencil, Plus, Trash2, X } from "@lucide/vue";
import AgentAvatar from "./AgentAvatar.vue";
import ChatComposer from "./chat/ChatComposer.vue";
import ChatStopButton from "./chat/ChatStopButton.vue";
import { chatMessagesKey } from "./chat/context-usage";
import ChatEditingBar from "./chat/ChatEditingBar.vue";
import ChatQuestionCarousel from "./chat/ChatQuestionCarousel.vue";
import { extractQuestions } from "./chat/question-block";
import { resolveQuestionStates } from "./chat/question-state";
import { isCanvasEnabled, isGenUiEnabled } from "./chat/genui/block";
import CanvasBar from "./chat/CanvasBar.vue";
import UiFrame from "./UiFrame.vue";
import { formatUiContexts, registerComposerFiller } from "./chat/ui-outbound";
import { useCanvasStore } from "../stores/canvas";
import ComposerPasteImages from "./chat/ComposerPasteImages.vue";
import { buildChatTargetOptions, defaultChatTargetValue } from "./chat/chat-target-options";
import type { ComposerNode } from "./chat/composer-content";
import { feishuRecipients, formatAgentPrompt, isPastedImage, parseUserPromptNodes, visiblePromptText } from "./chat/composer-content";
import ReshuffleModal from "./chat/ReshuffleModal.vue";
import { countMessagesFrom, reaskTouchesFiles } from "../stores/reask";
import { useDiffStore } from "../stores/diff";
import {
  confirmRollbackIfDirty,
  listDirtyEditorPaths,
} from "./workbench/unsaved-editor";
import ChatMessageItem from "./ChatMessageItem.vue";
import AssignmentStack from "./chat/AssignmentStack.vue";
import {
  assignmentReplies,
  cardRunningAgentIds,
  foldedAssignmentReplyIds,
  openAssignmentAssigneeIds,
  sessionCardOwnerId,
} from "./chat/message-speaker";
import ChatSessionList, { type SessionListRow } from "./chat/ChatSessionList.vue";
import { bodyIsResizing } from "../editor/layout-pause";
import { createDragFrame } from "../ui/drag-frame";
import { clampSessionListWidth, latestActivity, sessionListLayout, type SessionListLayout } from "./chat/session-list";
import { findOpenEmptyChatSession, sessionHasSentMessage } from "../stores/chat-open-tabs";
import { loadSessionListPrefs, saveSessionListPrefs } from "../stores/chat-session-list";
import { exportChatDiagnostics } from "./chat/export-session-diagnostics";
import { openSessionRawData } from "./session-raw/raw-data-state";
import { liveCapacity, liveRunMessage, pickSessionLiveRun, resolveSessionLiveWorkStatus, retryItemFromRun } from "./agent-live-status";
import { latestRetrySignal, liveWorkParts, type RetrySignal } from "./chat/timeline-display";
import ContextMenu, { type ContextMenuItem } from "./ui/ContextMenu.vue";
import { useAppStore } from "../stores/app";
import { recordComposerRecent } from "../stores/composer-recent-paths";
import { registerCloseSurface } from "./close-surface";
import type { CanvasDefinition, ChatMessage, EditorSelectionContext, MessageAttachmentInput, RunMode } from "../domain/types";
import { CONTINUE_ASSIGNMENT } from "../domain/continue-task";
import * as backend from "../services/backend";
import { fileToBase64, PASTED_IMAGE_MAX_BYTES } from "../utils/file-base64";
import { BROWSER_ATTACH_IMAGE, browserImageFile, elementIsShown } from "../views/inbox/browser-chat-attach";
import { classifyClipboardEntry, resolvePathInWorkspaces, type OsDroppedEntry } from "./chat/workspace-file-drag";
import * as explorerBackend from "../services/explorer-backend";
import {
  afterProgrammaticStick,
  listIsAtBottom,
  stickListToBottom,
  syncStickyUserTurnPush,
} from "./chat/chat-scroll";
import { scrollListToMessage } from "./chat/scroll-to-message";
import { lastUnansweredUser } from "./chat/unanswered-turn";
import { followingUserAnswer } from "./chat/question-state";
import { shouldHideAssistantSpeaker, subtaskEmbedForMessage } from "./chat/message-speaker";
const emit = defineEmits<{
  "review-file": [file: { workspaceId: string; filePath: string }];
}>();

const props = withDefaults(defineProps<{
  projectId?: string | null;
  sessionId?: string | null;
  compact?: boolean;
  embedded?: boolean;
  historyViewOnly?: boolean;
  /** 只看会话，不渲染底部发送框 */
  hideComposer?: boolean;
  /** 已发出的用户消息不能再改、不能重发。工作流节点会话用。 */
  lockSentPrompts?: boolean;
  reviewInPlace?: boolean;
  unreadMessageId?: string | null;
  allowTargetChange?: boolean;
  preview?: boolean;
  previewInteractive?: boolean;
  previewMessages?: ChatMessage[];
  previewComposerText?: string;
  previewSessionTitle?: string | null;
  previewBusy?: boolean;
  /** 是否展示 /compact、/fork（需求工作台 / 右下角气泡）。 */
  sessionCommands?: boolean;
  /** 输入框上方的待审改文件条；右下角气泡关掉。 */
  showEditingBar?: boolean;
  /**
   * 发送后粘性提问：末轮撑满一屏、用户气泡 sticky 顶住，回答在下方展开。
   * 父组件可关；默认开。
   */
  stickyUserTurn?: boolean;
  /**
   * 输入框占位文案场景。不传则按 embedded / compact / showEditingBar 推断：
   * 收件箱 → inbox，右下角气泡 → float，需求工作台 → workbench，聊天页 → chat。
   */
  placeholderPlace?: "workbench" | "float" | "chat" | "inbox";
  /** 完整占位文案；传入时优先生效（不再拼 name）。 */
  placeholder?: string;
  /**
   * 用户是否正在看这个面板（气泡收起 / 工作台隐藏挂载的气泡应为 false）。
   * 为 true 时登记「正在看」并清掉该会话收件箱未读。
   */
  attentive?: boolean;
}>(), {
  projectId: null,
  sessionId: null,
  compact: false,
  embedded: false,
  historyViewOnly: false,
  hideComposer: false,
  lockSentPrompts: false,
  reviewInPlace: false,
  unreadMessageId: null,
  allowTargetChange: true,
  preview: false,
  previewInteractive: false,
  previewMessages: () => [],
  previewComposerText: "",
  previewSessionTitle: null,
  previewBusy: false,
  sessionCommands: false,
  showEditingBar: true,
  stickyUserTurn: true,
  placeholderPlace: undefined,
  placeholder: undefined,
  attentive: true,
});
const reaskTarget = ref<{
  messageId: string;
  content: string;
  attachments: MessageAttachmentInput[];
} | null>(null);
const reshuffleOpen = ref(false);
const dirtyRollbackOpen = ref(false);
const dirtyRollbackMessage = ref("");
let dirtyRollbackResolve: ((allowed: boolean) => void) | null = null;
const rollbackFailureOpen = ref(false);
const rollbackFailureMessage = ref("");
let rollbackFailureResolve: ((allowed: boolean) => void) | null = null;
const restoreNonce = ref(0);
const restoreMessageId = ref("");
const MAX_ATTACHMENTS = 10;

const store = useAppStore();
const diffStore = useDiffStore();
const canvas = useCanvasStore();
/** Canvas 是生成式界面下面的子开关 */
const canvasOn = computed(() => isCanvasEnabled(store.data?.settings));
const uiContexts = computed(() => (props.preview ? [] : canvas.contextsFor(session.value?.id)));

function uiContextChipLabel(item: { source: string; label: string }) {
  if (item.source === "mcp-app") return t("mcpApp.contextChip", { title: item.label });
  if (item.source === "browser") return t("inbox.browser.contextChip", { title: item.label });
  return t("canvas.contextChip", { title: item.label });
}

/** 没有工作台可以显示 Canvas 时（浮动聊天），在聊天面板上弹窗显示 */
const canvasModal = ref<{ sessionId: string; instanceId: string } | null>(null);
const canvasModalViewId = `chat-modal-${crypto.randomUUID()}`;
const canvasModalTitle = computed(() => {
  const target = canvasModal.value;
  if (!target) return "";
  return canvas.listFor(target.sessionId).find((item) => item.instanceId === target.instanceId)?.title ?? target.instanceId;
});
const drafts = ref<Record<string, ComposerNode[]>>({});
const pendingAttachments = ref<Record<string, MessageAttachmentInput[]>>({});
const pendingPastes = ref<Record<string, Array<MessageAttachmentInput & { previewUrl: string }>>>({});
const messageList = ref<HTMLElement | null>(null);
const followBottom = ref(true);
const sessionScroll = new Map<string, { scrollTop: number; atBottom: boolean }>();
const composerError = ref("");
const composerEmpty = ref(true);
const seenChipIds = ref(new Set<string>());
const localContexts = ref<EditorSelectionContext[]>([]);
const composerContexts = computed(() =>
  props.preview ? localContexts.value : [...store.composerContexts, ...localContexts.value],
);

const taskSessionIds = computed(() =>
  new Set(store.data?.tasks.map((task) => task.sessionId) ?? []),
);
const sessions = computed(() =>
  store.data?.sessions.filter((session) =>
    props.sessionId
      ? session.id === props.sessionId
      : session.projectId === props.projectId
        && !taskSessionIds.value.has(session.id)
        && !isWorkflowNodeSession(session.id),
  ) ?? [],
);
const previewTabs = ref<Array<{ id: string; title: string }>>([{ id: "preview", title: t("chat.previewTab") }]);
const previewActiveId = ref("preview");
const chatRoot = ref<HTMLElement | null>(null);
const sessionTabs = ref<HTMLElement | null>(null);
const tabMenu = ref<{ x: number; y: number; sessionId: string } | null>(null);
const unreadBySession = computed(() => {
  const counts = new Map<string, number>();
  for (const item of store.data?.inbox ?? []) {
    if (item.archivedAt || item.unreadCount <= 0) continue;
    counts.set(item.sessionId, (counts.get(item.sessionId) ?? 0) + item.unreadCount);
  }
  return counts;
});
const displaySessions = computed(() => {
  if (props.preview) return previewTabs.value;
  const list = [...sessions.value].reverse();
  if (props.sessionId) return list;
  const opened = store.openSessionTabs[props.projectId ?? "global"];
  if (!opened) return list;
  const byId = new Map(sessions.value.map((item) => [item.id, item]));
  return opened
    .map((id) => byId.get(id))
    .filter((item): item is NonNullable<typeof item> => Boolean(item));
});
const session = computed(() => {
  const visible = displaySessions.value;
  if (props.preview) {
    const tab = visible.find((item) => item.id === previewActiveId.value) ?? visible[0];
    return tab
      ? {
          id: tab.id,
          projectId: null,
          title: tab.title,
          targetType: "agent" as const,
          targetId: "preview",
          createdAt: "",
          updatedAt: "",
        }
      : undefined;
  }
  if (props.sessionId) return sessions.value.find((item) => item.id === props.sessionId);
  const active = sessions.value.find((item) => item.id === store.activeSessionId);
  if (active && visible.some((item) => item.id === active.id)) return active;
  return undefined;
});
const reviewSession = computed(() => {
  if (props.sessionId) return store.data?.sessions.find((item) => item.id === props.sessionId);
  return session.value;
});
const reviewSessionId = computed(() => reviewSession.value?.id ?? "");
const reviewWorkspaceIds = computed(() => {
  const workspaces = store.data?.workspaces ?? [];
  const explicit = props.projectId ?? reviewSession.value?.projectId ?? "";
  const projectIds = explicit
    ? [explicit]
    : (reviewSession.value?.projectIds ?? []).filter((id) => id);
  if (!projectIds.length) return [];
  const allowed = new Set(projectIds);
  return workspaces.filter((item) => allowed.has(item.projectId)).map((item) => item.id);
});
const sessionMessages = computed(() =>
  props.preview
    ? props.previewMessages
    : session.value ? store.messages[session.value.id] ?? [] : [],
);
const afterCount = computed(() =>
  reaskTarget.value ? countMessagesFrom(sessionMessages.value, reaskTarget.value.messageId) : 0,
);
const duplicateCounts = computed(() => {
  const counts = new Map<string, number>();
  let previous: ChatMessage | undefined;
  for (const message of sessionMessages.value) {
    if (
      previous &&
      message.failureReason &&
      previous.failureReason &&
      previous.content === message.content
      && (previous.agentId ?? "") === (message.agentId ?? "")
    ) {
      counts.set(previous.id, (counts.get(previous.id) ?? 1) + 1);
    } else {
      previous = message;
    }
  }
  return counts;
});
// 直接返回 store 里的响应式消息对象：流式更新只会让正在变化的那一条重新渲染，
// 不要再 `{ ...message }` 复制，否则每个片段都会让整段历史重绘。
const displayMessages = computed(() => {
  const result: ChatMessage[] = [];
  let previous: ChatMessage | undefined;
  for (const message of sessionMessages.value) {
    if (
      previous &&
      message.failureReason &&
      previous.failureReason &&
      previous.content === message.content
      && (previous.agentId ?? "") === (message.agentId ?? "")
    ) {
      continue;
    }
    result.push(message);
    previous = message;
  }
  return result;
});
provide(chatMessagesKey, displayMessages);

function subtaskEmbedForIndex(message: ChatMessage) {
  const index = displayMessages.value.findIndex((item) => item.id === message.id);
  if (index < 0) return null;
  return subtaskEmbedForMessage(displayMessages.value, index);
}

const messageGroups = computed(() => {
  const groups: Array<{ id: string; messages: typeof displayMessages.value }> = [];
  for (const message of displayMessages.value) {
    const current = groups.at(-1);
    if (message.role === "user" || !current) {
      groups.push({ id: message.id, messages: [message] });
    } else {
      current.messages.push(message);
    }
  }
  return groups;
});
// 长对话只渲染最近若干轮，向上滚到顶再分批展开，避免上千个节点常驻 DOM。
const GROUP_WINDOW = 30;
const visibleGroupCount = ref(GROUP_WINDOW);
const visibleGroups = computed(() =>
  messageGroups.value.length > visibleGroupCount.value
    ? messageGroups.value.slice(-visibleGroupCount.value)
    : messageGroups.value,
);
const hiddenGroupCount = computed(() => messageGroups.value.length - visibleGroups.value.length);
const lastGroupId = computed(() => messageGroups.value.at(-1)?.id ?? "");
let expandingEarlier = false;
async function showEarlierGroups() {
  const element = messageList.value;
  if (!element || expandingEarlier || hiddenGroupCount.value <= 0) return;
  expandingEarlier = true;
  const before = element.scrollHeight;
  const top = element.scrollTop;
  visibleGroupCount.value += GROUP_WINDOW;
  await nextTick();
  // 保持用户正在看的那一行不动，新内容只出现在上方。
  element.scrollTop = top + (element.scrollHeight - before);
  expandingEarlier = false;
}
const attachments = computed(() => pendingAttachments.value[composerStateKey()] ?? []);
const pastedImages = computed(() => pendingPastes.value[composerStateKey()] ?? []);
const sessionQueue = computed(() =>
  !session.value
    ? []
    : store.queuedMessages
      .map((item, index) => ({ ...item, index }))
      .filter((item) => item.sessionId === session.value?.id),
);
const targetOptions = computed(() =>
  buildChatTargetOptions(
    store.data?.agents ?? [],
    store.data?.squads ?? [],
    (name) => t("chat.squadLabel", { name }),
    store.data?.runtimes ?? [],
  ),
);
/** 无打开 tab 时的草稿执行者；默认 Miku，发第一条消息才建会话。 */
const pendingTargetValue = ref("");
function preferredTargetValue() {
  return defaultChatTargetValue(store.data?.agents ?? [], store.data?.squads ?? [])
    || targetOptions.value[0]?.value
    || "";
}
watch(
  () => [preferredTargetValue(), pendingTargetValue.value, targetOptions.value.map((item) => item.value).join("\n")] as const,
  () => {
    const preferred = preferredTargetValue();
    if (!preferred) {
      pendingTargetValue.value = "";
      return;
    }
    if (pendingTargetValue.value && targetOptions.value.some((item) => item.value === pendingTargetValue.value)) {
      return;
    }
    pendingTargetValue.value = preferred;
  },
  { immediate: true },
);
const targetValue = computed({
  get: () => session.value
    ? `${session.value.targetType}:${session.value.targetId}`
    : pendingTargetValue.value,
  set: (value: string) => {
    if (props.preview) return;
    // 无 tab 时只记草稿执行者，等发出第一条消息再建会话，避免空 tab 顶栏
    if (!session.value) {
      pendingTargetValue.value = value;
      return;
    }
    void store.setSessionTarget(session.value.id, value);
  },
});
const targetLabel = computed(() =>
  props.preview
    ? t("chat.sampleAgent")
    : targetOptions.value.find((option) => option.value === targetValue.value)?.label ?? t("chat.pickTarget"),
);
const resolvedPlaceholderPlace = computed(() => {
  if (props.placeholderPlace) return props.placeholderPlace;
  if (props.embedded) return "inbox";
  if (props.compact && !props.showEditingBar) return "float";
  if (props.compact) return "workbench";
  return "chat";
});
const composerPlaceholder = computed(() => {
  if (props.placeholder) return props.placeholder;
  if (!session.value && !targetValue.value) return t("chat.pickTargetFirst");
  const key = `chat.placeholder.${resolvedPlaceholderPlace.value}` as const;
  return t(key, { name: targetLabel.value });
});
const targetAvatar = computed(() =>
  props.preview
    ? "M"
    : targetOptions.value.find((option) => option.value === targetValue.value)?.avatar ?? "M",
);
/** 无会话时草稿挂在这个 key 上，首条发送再建会话并迁过去。 */
function composerStateKey() {
  return session.value?.id ?? `pending:${props.projectId ?? "global"}`;
}
const workingAgents = computed(() => {
  if (props.preview) {
    return props.previewBusy
      ? [{ id: "preview", name: targetLabel.value, avatar: targetAvatar.value }]
      : [];
  }
  if (!session.value) return [];
  const seen = new Set<string>();
  const agents: Array<{ id: string; name: string; avatar: string }> = [];
  for (const event of Object.values(store.runStates)) {
    if (event.sessionId !== session.value.id) continue;
    if (event.status !== "queued" && event.status !== "running") continue;
    if (!event.agentId || seen.has(event.agentId)) continue;
    seen.add(event.agentId);
    const agent = store.data?.agents.find((item) => item.id === event.agentId);
    agents.push({
      id: event.agentId,
      name: agent?.name ?? targetLabel.value,
      avatar: agent?.avatar ?? targetAvatar.value,
    });
  }
  return agents;
});
const sessionProcessing = computed(() =>
  props.preview ? props.previewBusy : Boolean(session.value && store.sessionProcessing(session.value.id)),
);
const liveClock = ref(Date.now());
const liveAnchorFallback = ref<number | null>(null);
let liveTimer = 0;
const currentTurnAssistant = computed(() => {
  const messages = displayMessages.value;
  let lastUser = -1;
  for (let index = messages.length - 1; index >= 0; index -= 1) {
    if (messages[index].role === "user") {
      lastUser = index;
      break;
    }
  }
  const afterUser = lastUser >= 0 ? messages.slice(lastUser + 1) : messages;
  for (let index = afterUser.length - 1; index >= 0; index -= 1) {
    if (afterUser[index].role === "assistant") return afterUser[index];
  }
  return null;
});
const liveRunStatus = computed(() => {
  if (props.preview) return props.previewBusy ? "running" as const : null;
  return resolveSessionLiveWorkStatus({
    runStates: store.runStates,
    sessionId: session.value?.id,
    processing: sessionProcessing.value,
    capacity: liveCapacity(store.data),
  });
});
const liveRun = computed(() => (
  props.preview ? null : pickSessionLiveRun(store.runStates, session.value?.id)
));
const liveIdleSeconds = computed(() => {
  const at = liveRun.value?.lastEventAtMs;
  if (!at) return undefined;
  return Math.max(0, (liveClock.value - at) / 1000);
});
function retryFor(runId: string | null | undefined): RetrySignal | null {
  const item = retryItemFromRun(store.runStates, runId);
  return item ? latestRetrySignal([item]) : null;
}
const liveRetry = computed<RetrySignal | null>(() => (
  retryFor(liveRun.value?.runId)
  ?? latestRetrySignal(currentTurnAssistant.value?.timeline ?? [])
));
const liveAnchor = computed(() => {
  const created = Date.parse(currentTurnAssistant.value?.createdAt ?? "");
  if (Number.isFinite(created) && created > 0 && created <= liveClock.value + 1000) return created;
  return liveAnchorFallback.value ?? liveClock.value;
});
const cardOwnerId = computed(() => sessionCardOwnerId(session.value, store.data?.squads ?? []));
const assignmentReplyMap = computed(() => assignmentReplies(displayMessages.value, cardOwnerId.value));
const foldedReplyIds = computed(() => foldedAssignmentReplyIds(displayMessages.value, cardOwnerId.value));
const cardAssigneeIds = computed(() => openAssignmentAssigneeIds(displayMessages.value, cardOwnerId.value));
const footerWorkingAgents = computed(() =>
  workingAgents.value.filter((item) => !cardAssigneeIds.value.has(item.id)),
);
const showWorking = computed(() => sessionProcessing.value && footerWorkingAgents.value.length > 0);

function questionAnswerFor(message: ChatMessage) {
  if (questionStates.value.get(message.id) !== "answered") return "";
  return visiblePromptText(followingUserAnswer(sessionMessages.value, message.id));
}

function repliesOf(message: ChatMessage) {
  return assignmentReplyMap.value.get(message.id) ?? [];
}

function cardWorking(message: ChatMessage) {
  const replies = repliesOf(message);
  const participants = cardRunningAgentIds(message, replies);
  if (!participants.length) return null;
  const running = Object.values(store.runStates).find((event) =>
    event.sessionId === message.sessionId
    && event.agentId
    && participants.includes(event.agentId)
    && (event.status === "queued" || event.status === "running"),
  );
  if (!running) return null;
  const memberReply = [...replies].reverse().find((item) => item.agentId === running.agentId);
  // 中途回报之后队员还在同一轮里跑：工作行留在这张卡片底部。负责人插话不把卡片标成结束。
  if (memberReply?.runId && memberReply.runId !== running.runId) return null;
  const found = store.data?.agents.find((item) => item.id === running.agentId);
  const elapsed = Math.max(0, Math.floor((liveClock.value - liveAnchor.value) / 1000));
  const idleSeconds = Math.max(0, (liveClock.value - (running.lastEventAtMs ?? liveAnchor.value)) / 1000);
  // 卡片里要显示队员正在做什么（跑命令 / 读文件），不能只拿空时间线一直停在「启动中」。
  const live = liveRunMessage(store.messages, running);
  const timeline = live?.timeline.length
    ? live.timeline
    : running.timelineItem ? [running.timelineItem] : [];
  const line = liveWorkParts(timeline, elapsed, {
    language: store.data?.settings.language,
    status: running.status === "queued" ? "queued" : "running",
    idleSeconds,
    retrying: retryFor(running.runId),
  })[0];
  if (!line) return null;
  return {
    name: found?.name ?? t("inbox.agentFallback"),
    avatar: found?.avatar ?? "M",
    label: line.label,
    elapsed: line.elapsed,
  };
}
const workingLines = computed(() => liveWorkParts(
  currentTurnAssistant.value?.timeline ?? [],
  Math.max(0, Math.floor((liveClock.value - liveAnchor.value) / 1000)),
  {
    language: store.data?.settings.language,
    status: liveRunStatus.value,
    idleSeconds: liveIdleSeconds.value,
    retrying: liveRetry.value,
  },
));
watch(sessionProcessing, (active) => {
  window.clearInterval(liveTimer);
  if (!active) {
    liveAnchorFallback.value = null;
    return;
  }
  if (liveAnchorFallback.value == null) liveAnchorFallback.value = Date.now();
  liveClock.value = Date.now();
  liveTimer = window.setInterval(() => {
    // 窗口不可见时不推进，避免依赖它的计算属性每秒白算；回到前台下一秒自然追上
    if (!document.hidden) liveClock.value = Date.now();
  }, 1000);
}, { immediate: true });

const canCreateSession = computed(() => !props.sessionId);
const composerDraft = computed(() => drafts.value[composerStateKey()] ?? []);
const composerLocked = computed(() =>
  reshuffleOpen.value || dirtyRollbackOpen.value || rollbackFailureOpen.value,
);
/** 收件箱里不能回复时锁住底部输入框。任务线程不走这里，回复框保持可编辑。 */
const composerReadOnly = computed(() => props.historyViewOnly);
const canSend = computed(() =>
  composerHasContent()
  && (Boolean(session.value) || (!props.sessionId && Boolean(targetValue.value)))
  && !composerLocked.value
  && !composerReadOnly.value,
);
const canStop = computed(() => sessionProcessing.value);
// 运行中：有草稿只显示发送（入队），没草稿只显示停止。两者不同时出现。
const showComposerStop = computed(() => canStop.value && !composerHasContent());

function userTurnRunning(message: ChatMessage) {
  if (!sessionProcessing.value || message.role !== "user") return false;
  const lastUser = [...displayMessages.value].reverse().find((item) => item.role === "user");
  return lastUser?.id === message.id;
}
// 跳过记录放在 store：排队消息要据此判断是否还在等用户回答
const dismissedQuestions = computed(() => store.dismissedQuestions);
const dismissQuestion = (messageId: string) => store.dismissQuestion(messageId);

const genUiOn = computed(() => isGenUiEnabled(store.data?.settings));
const questionStates = computed(() =>
  resolveQuestionStates(displayMessages.value, {
    genui: genUiOn.value,
    dismissedIds: dismissedQuestions.value,
  }),
);
const pendingQuestion = computed(() => {
  if (sessionProcessing.value || composerLocked.value) return null;
  for (const [id, state] of questionStates.value) {
    if (state !== "pending") continue;
    const message = displayMessages.value.find((item) => item.id === id);
    if (!message || messageRunning(message)) continue;
    const questions = extractQuestions(message.content, { genui: genUiOn.value }).questions;
    const agent = store.data?.agents.find((item) => item.id === message.agentId);
    return { messageId: id, questions, agentName: agent?.name ?? targetLabel.value };
  }
  return null;
});

function answerQuestion(text: string) {
  if (!pendingQuestion.value || !session.value || !text.trim()) return;
  if (props.preview) {
    dismissQuestion(pendingQuestion.value.messageId);
    return;
  }
  followBottom.value = true;
  // 回答插到队列最前，排在它前面的消息等这轮回答完再发
  store.send(text, session.value.id, [], { priority: true });
}

/** 空闲且有待回答提问时，从输入框直接发的也算回答，不能被提问暂停挡住 */
function replyPriority() {
  return { priority: !sessionProcessing.value && !!session.value && store.awaitingAnswer(session.value.id) };
}

function skipQuestion() {
  if (!pendingQuestion.value) return;
  dismissQuestion(pendingQuestion.value.messageId);
  void nextTick(() => composerInput.value?.focus());
}

const pendingFailure = computed(() => {
  const failure = store.sendFailure;
  if (!failure || !session.value || failure.sessionId !== session.value.id) return null;
  return failure;
});

async function ensureSession() {
  if (props.preview) return;
  // 钉住某一条会话时自己显示，不要改全局当前会话。否则运行视图里节点抽屉和总览会互相把对方清空。
  if (props.sessionId && (isWorkflowNodeSession(props.sessionId) || isWorkflowRunSession(props.sessionId))) return;
  const visible = displaySessions.value;
  if (!visible.length) return;
  // 有打开的 tab 才选中；全部关掉时保持空欢迎态，等发出第一条再建会话
  if (visible.some((item) => item.id === store.activeSessionId)) {
    store.rememberActiveSessionTab(props.projectId, store.activeSessionId);
    return;
  }
  // 切需求时优先恢复该需求上次选中的聊天 tab（编码 / 执行共用）
  const remembered = store.lastActiveSessionId(props.projectId);
  const next = (remembered
    ? visible.find((item) => item.id === remembered)
    : undefined) ?? visible[visible.length - 1];
  if (!next) return;
  await store.selectSession(next.id);
}

function currentComposerNodes(): ComposerNode[] {
  const live = composerInput.value?.snapshot();
  if (live) return live.map((node) => ({ ...node }));
  return (drafts.value[composerStateKey()] ?? []).map((node) => ({ ...node }));
}

function keepComposerDraft(sessionId: string, nodes: ComposerNode[]) {
  drafts.value[sessionId] = nodes.map((node) => ({ ...node }));
}

async function createSession(options?: { copyDraft?: boolean }) {
  const copyDraft = options?.copyDraft === true;
  if (props.preview) {
    const sourceId = session.value?.id ?? "";
    const nodes = copyDraft ? currentComposerNodes() : [];
    if (copyDraft && sourceId) keepComposerDraft(sourceId, nodes);
    const id = crypto.randomUUID();
    if (copyDraft) keepComposerDraft(id, nodes);
    previewTabs.value = [...previewTabs.value, { id, title: t("chat.newChat") }];
    previewActiveId.value = id;
    await nextTick();
    scrollActiveTabIntoView();
    composerInput.value?.focusEnd();
    return;
  }
  if (!targetOptions.value.length) return;
  const preferred = targetValue.value || preferredTargetValue();
  if (!preferred) return;
  const sessionById = (id: string) => sessions.value.find((item) => item.id === id);
  const reusableId = findOpenEmptyChatSession(
    store.openedSessionIds(props.projectId),
    sessionById,
    (id) => store.messages[id],
  );
  if (reusableId) {
    if (copyDraft) {
      const sourceId = session.value?.id ?? "";
      const nodes = currentComposerNodes();
      if (sourceId) keepComposerDraft(sourceId, nodes);
      keepComposerDraft(reusableId, nodes);
    }
    await selectSession(reusableId);
    await nextTick();
    scrollActiveTabIntoView();
    composerInput.value?.focusEnd();
    return;
  }
  const created = await store.createChatSession(props.projectId, preferred, { activate: false });
  if (!created) return;
  if (copyDraft) {
    const sourceId = session.value?.id ?? "";
    const nodes = currentComposerNodes();
    if (sourceId) keepComposerDraft(sourceId, nodes);
    keepComposerDraft(created.id, nodes);
  }
  await store.selectSession(created.id);
  await nextTick();
  scrollActiveTabIntoView();
  composerInput.value?.focusEnd();
}

function hasCopySelection(event: KeyboardEvent) {
  const target = event.target;
  if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
    return (target.selectionStart ?? 0) !== (target.selectionEnd ?? 0);
  }
  const selection = window.getSelection();
  if (!selection || selection.isCollapsed || !selection.toString()) return false;
  const root = chatRoot.value;
  const anchor = selection.anchorNode;
  return Boolean(root && anchor && root.contains(anchor));
}

function onChatKeydown(event: KeyboardEvent) {
  // 工作台和气泡的侧边栏都走这里。有选中文字时仍交给复制。
  if (
    event.ctrlKey &&
    !event.metaKey &&
    !event.altKey &&
    !event.shiftKey &&
    event.key.toLowerCase() === "c" &&
    canStop.value &&
    chatRoot.value?.closest(".project-chat, .floating-chat") &&
    !hasCopySelection(event)
  ) {
    event.preventDefault();
    void stopAgent();
    return;
  }
  if (props.sessionId || !(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey) return;
  if (event.code !== "KeyT" && event.key.toLowerCase() !== "t") return;
  event.preventDefault();
  void createSession({ copyDraft: true });
}

function onTabsWheel(event: WheelEvent) {
  const el = sessionTabs.value;
  if (!el || Math.abs(event.deltaY) <= Math.abs(event.deltaX)) return;
  if (el.scrollWidth <= el.clientWidth) return;
  event.preventDefault();
  el.scrollLeft += event.deltaY;
}

function scrollActiveTabIntoView() {
  const active = sessionTabs.value?.querySelector<HTMLElement>(".chat-session-tab.active");
  active?.scrollIntoView({ block: "nearest", inline: "nearest" });
}

async function selectSession(sessionId: string) {
  if (props.preview) {
    previewActiveId.value = sessionId;
    await nextTick();
    scrollActiveTabIntoView();
    return;
  }
  store.addOpenSessionTab(props.projectId, sessionId);
  await store.selectSession(sessionId);
  await nextTick();
  scrollActiveTabIntoView();
}

async function closeSessionTab(sessionId: string, event?: Event) {
  event?.preventDefault();
  event?.stopPropagation();
  tabMenu.value = null;
  await closeSessionTabs([sessionId]);
}

async function closeSessionTabs(sessionIds: string[]) {
  if (!sessionIds.length) return;
  const closing = new Set(sessionIds);
  const remaining = displaySessions.value.filter((item) => !closing.has(item.id));
  if (props.preview) {
    previewTabs.value = previewTabs.value.filter((item) => !closing.has(item.id));
    if (closing.has(previewActiveId.value)) {
      previewActiveId.value = remaining.at(-1)?.id ?? "";
    }
    return;
  }
  store.closeOpenSessionTabs(props.projectId, sessionIds);
  if (store.activeSessionId && closing.has(store.activeSessionId)) {
    const next = remaining.at(-1);
    if (next) await store.selectSession(next.id);
  }
}

function closeOtherSessionTabs(sessionId: string) {
  return closeSessionTabs(displaySessions.value.filter((item) => item.id !== sessionId).map((item) => item.id));
}

function closeSessionTabsToTheRight(sessionId: string) {
  const index = displaySessions.value.findIndex((item) => item.id === sessionId);
  if (index < 0) return;
  return closeSessionTabs(displaySessions.value.slice(index + 1).map((item) => item.id));
}

function closeAllSessionTabs() {
  return closeSessionTabs(displaySessions.value.map((item) => item.id));
}

async function exportDiagnostics(sessionId: string) {
  if (props.preview) return;
  const session = store.data?.sessions.find((item) => item.id === sessionId);
  composerError.value = "";
  try {
    await exportChatDiagnostics({
      sessionId,
      title: session?.title ?? "",
      sessionProcessing: store.sessionProcessing(sessionId),
      runStates: store.runStates,
    });
  } catch (error) {
    composerError.value = t("chat.exportDiagnosticsFailed", {
      error: error instanceof Error ? error.message : String(error),
    });
  }
}

function openTabMenu(sessionId: string, event: MouseEvent) {
  event.preventDefault();
  event.stopPropagation();
  tabMenu.value = { x: event.clientX, y: event.clientY, sessionId };
}

const tabMenuItems = computed<ContextMenuItem[]>(() => {
  const sessionId = tabMenu.value?.sessionId;
  if (!sessionId) return [];
  const index = displaySessions.value.findIndex((item) => item.id === sessionId);
  return [
    { id: "copy-id", label: t("chat.copySessionId") },
    { id: "fork", label: t("chat.forkSession") },
    { id: "compact", label: t("chat.compact") },
    { id: "export", label: t("chat.exportDiagnostics"), disabled: props.preview },
    { id: "raw", label: t("chat.viewRawData"), disabled: props.preview },
    { id: "close", label: t("chat.close") },
    { id: "close-others", label: t("chat.closeOthers"), disabled: displaySessions.value.length < 2 },
    { id: "close-right", label: t("chat.closeRight"), disabled: index < 0 || index >= displaySessions.value.length - 1 },
    { id: "close-all", label: t("chat.closeAll"), disabled: displaySessions.value.length === 0 },
  ];
});

function onTabMenuSelect(id: string) {
  const sessionId = tabMenu.value?.sessionId;
  tabMenu.value = null;
  if (!sessionId) return;
  if (id === "copy-id") void copyText(sessionId);
  if (id === "fork") void store.forkSession(sessionId);
  if (id === "compact") void store.compactSession(sessionId);
  if (id === "export") void exportDiagnostics(sessionId);
  if (id === "raw") {
    const title = displaySessions.value.find((item) => item.id === sessionId)?.title;
    openSessionRawData({ sessionId, title });
  }
  if (id === "close") void closeSessionTab(sessionId);
  if (id === "close-others") void closeOtherSessionTabs(sessionId);
  if (id === "close-right") void closeSessionTabsToTheRight(sessionId);
  if (id === "close-all") void closeAllSessionTabs();
}

// ---------- 会话列表：够宽时并排，窄时收进抽屉；关掉标签的会话也在这里 ----------
const sessionListEnabled = computed(() => !props.sessionId && !props.embedded);
const panelWidth = ref(0);
const sessionListMode = ref<SessionListLayout>("drawer");
watch(panelWidth, (width) => {
  const next = sessionListLayout(width, sessionListMode.value);
  if (next !== sessionListMode.value) sessionListMode.value = next;
}, { immediate: true });
const sessionListPrefs = ref(loadSessionListPrefs(resolvedPlaceholderPlace.value));
const sessionDrawerOpen = ref(false);
const sessionListVisible = computed(() =>
  sessionListEnabled.value
  && (sessionListMode.value === "side" ? sessionListPrefs.value.open : sessionDrawerOpen.value),
);
const sessionListWidth = computed(() =>
  clampSessionListWidth(sessionListPrefs.value.width, panelWidth.value, sessionListMode.value),
);
const sessionListRef = ref<{ focusSearch: () => void } | null>(null);
let panelResize: ResizeObserver | null = null;

const sessionListRows = computed<SessionListRow[]>(() => {
  if (props.preview) {
    return previewTabs.value.map((tab) => ({
      id: tab.id,
      title: tab.title,
      activityAt: "",
      open: true,
      active: tab.id === session.value?.id,
      running: false,
      awaitingPlan: false,
    }));
  }
  const opened = new Set(store.openedSessionIds(props.projectId));
  return sessions.value
    .filter((item) => sessionHasSentMessage(item, store.messages[item.id]))
    .map((item) => ({
      id: item.id,
      title: item.title,
      activityAt: latestActivity(item.updatedAt, item.createdAt, store.messages[item.id]?.at(-1)?.createdAt),
      open: opened.has(item.id),
      active: item.id === session.value?.id,
      running: store.sessionProcessing(item.id),
      awaitingPlan: Boolean(store.planStates(item.id).latestAwaitingKey),
    }));
});

function persistSessionListPrefs() {
  saveSessionListPrefs(resolvedPlaceholderPlace.value, sessionListPrefs.value);
}

async function toggleSessionList() {
  if (sessionListMode.value === "side") {
    sessionListPrefs.value = { ...sessionListPrefs.value, open: !sessionListPrefs.value.open };
    persistSessionListPrefs();
    return;
  }
  sessionDrawerOpen.value = !sessionDrawerOpen.value;
  if (!sessionDrawerOpen.value) return;
  await nextTick();
  sessionListRef.value?.focusSearch();
}

function closeSessionDrawer() {
  if (!sessionDrawerOpen.value) return;
  sessionDrawerOpen.value = false;
  void nextTick(() => composerInput.value?.focus());
}

async function selectFromSessionList(sessionId: string) {
  await selectSession(sessionId);
  closeSessionDrawer();
}

async function createFromSessionList() {
  sessionDrawerOpen.value = false;
  await createSession();
}

function renameFromSessionList(sessionId: string, title: string) {
  store.updateSessionTitle(sessionId, title).catch((cause) => {
    composerError.value = cause instanceof Error ? cause.message : String(cause);
  });
}

function onSessionListKeydown(event: KeyboardEvent) {
  if (event.key !== "Escape" || sessionListMode.value !== "drawer") return;
  // 拦在这里，别让右下角气泡的 Esc 把整个面板关掉
  event.preventDefault();
  event.stopPropagation();
  closeSessionDrawer();
}

function startSessionListResize(event: PointerEvent) {
  if (event.button !== 0) return;
  event.preventDefault();
  const handle = event.currentTarget as HTMLElement;
  handle.setPointerCapture(event.pointerId);
  const startX = event.clientX;
  const startWidth = sessionListWidth.value;
  const layout = sessionListMode.value;
  const drag = createDragFrame();
  const onMove = (move: PointerEvent) => {
    const width = clampSessionListWidth(startWidth + startX - move.clientX, panelWidth.value, layout);
    drag.schedule(() => {
      sessionListPrefs.value = { ...sessionListPrefs.value, width };
    });
  };
  const onUp = () => {
    handle.removeEventListener("pointermove", onMove);
    handle.removeEventListener("pointerup", onUp);
    handle.removeEventListener("pointercancel", onUp);
    drag.flush();
    persistSessionListPrefs();
  };
  handle.addEventListener("pointermove", onMove);
  handle.addEventListener("pointerup", onUp);
  handle.addEventListener("pointercancel", onUp);
}

watch(sessionListMode, (mode) => {
  if (mode === "side") sessionDrawerOpen.value = false;
});

const composerInput = ref<{
  focus: () => void;
  focusEnd: () => void;
  clear: () => void;
  insertChip: (item: EditorSelectionContext) => void;
  insertMissing: (items: EditorSelectionContext[]) => void;
  insertText: (value: string) => void;
  restore: (nodes: ComposerNode[]) => void;
  snapshot: () => ComposerNode[];
  serialize: () => { text: string; nodes: ComposerNode[]; empty: boolean };
  openAttachMenu: (defaultCategory?: string) => void;
} | null>(null);

function canEditComposer() {
  return !props.preview || props.previewInteractive;
}

function composerHasContent() {
  return !composerEmpty.value || Boolean(attachments.value.length || pastedImages.value.length);
}

function queuePreview(content: string, names: string[]) {
  const text = visiblePromptText(content);
  return [text, names.join("、")].filter(Boolean).join(" · ");
}

function queuePreviewShort(content: string, names: string[]) {
  const full = queuePreview(content, names);
  return full.length > 180 ? `${full.slice(0, 180)}…` : full;
}

function attachmentCount() {
  return attachments.value.length + pastedImages.value.length;
}

function noteAttachmentOverflow(dropped: number) {
  if (dropped <= 0) return;
  composerError.value = t("chat.attachLimit", { n: dropped });
}

function messageRunning(message: ChatMessage) {
  if (props.preview) {
    if (props.previewBusy) {
      const last = [...displayMessages.value].reverse().find((item) => item.role === "assistant");
      return Boolean(last && message.id === last.id);
    }
    return message.role === "assistant"
      && !message.content
      && message.timeline.some((item) => item.eventType === "tool_use")
      && !message.timeline.some((item) => item.eventType === "tool_result");
  }
  if (!message.runId || store.runStates[message.runId]?.status !== "running") return false;
  // 已落库的中途回报和正在流式的 run: 气泡共用同一个 run。转圈只留在卡片底部。
  if (message.content.trim() && message.id !== `run:${message.runId}`) return false;
  return true;
}

function namePreviewTab(content: string) {
  const tab = previewTabs.value.find((item) => item.id === previewActiveId.value);
  if (!tab || tab.title !== t("chat.newChat")) return;
  const next = backend.titleFromPrompt(content);
  if (next && next !== tab.title) tab.title = next;
}

function onChatPointerDown(event: PointerEvent) {
  const target = event.target as HTMLElement | null;
  if (target?.closest("input, textarea, select, [contenteditable='true']")) return;
  chatRoot.value?.focus({ preventScroll: true });
}

async function submit() {
  if (props.preview) {
    const serialized = composerInput.value?.serialize() ?? { text: "", nodes: [] as ComposerNode[] };
    namePreviewTab(formatAgentPrompt(serialized.nodes, { directMentions: true }) || serialized.text);
    if (!props.previewInteractive) return;
    return;
  }
  if (!canSend.value) return;
  if (reaskTarget.value) {
    return;
  }
  const serialized = composerInput.value?.serialize() ?? { text: "", nodes: [] as ComposerNode[], empty: true };
  const typed = formatAgentPrompt(serialized.nodes, {
    directMentions: true,
    workspaces: projectWorkspaces(),
  });
  const selectedAttachments = [
    ...attachments.value,
    ...pastedImages.value.map(({ previewUrl: _previewUrl, ...attachment }) => attachment),
  ];
  for (const image of pastedImages.value) URL.revokeObjectURL(image.previewUrl);
  const draftKey = composerStateKey();
  const targetForSend = targetValue.value || preferredTargetValue();
  composerInput.value?.clear();
  drafts.value[draftKey] = [];
  pendingAttachments.value[draftKey] = [];
  pendingPastes.value[draftKey] = [];
  seenChipIds.value = new Set();
  store.clearComposerContexts();
  composerEmpty.value = true;
  composerError.value = "";
  store.clearComposerNotice(session.value?.id);
  followBottom.value = true;

  let sessionId = session.value?.id;
  if (!sessionId) {
    if (props.sessionId || !targetForSend) return;
    const created = await store.createChatSession(props.projectId ?? null, targetForSend);
    if (!created) return;
    sessionId = created.id;
  }

  // 页面挂上来的上下文随这条消息带上，带来源头（是数据，不是用户指令）
  const contextBlock = formatUiContexts(canvas.takeContexts(sessionId));
  const content = contextBlock ? `${typed}\n\n${contextBlock}` : typed;
  const recipients = feishuRecipients(serialized.nodes).map((item) => ({
    installationId: item.installationId,
    openId: item.openId,
  }));
  const command = content.trim();
  if (props.sessionCommands && command === "/compact") {
    void store.compactSession(sessionId);
    return;
  }
  if (props.sessionCommands && command === "/fork") {
    void store.forkSession(sessionId);
    return;
  }
  store.send(content, sessionId, selectedAttachments, {
    ...replyPriority(),
    ...(recipients.length ? { feishuRecipients: recipients } : {}),
  });
}

const continuedFailureIds = ref(new Set<string>());

const sessionComposerNotice = computed(() => store.composerNoticeFor(session.value?.id));

function dismissComposerMessage() {
  composerError.value = "";
  store.clearComposerNotice(session.value?.id);
}

function searchMissingFile() {
  const query = sessionComposerNotice.value?.searchQuery ?? "";
  store.clearComposerNotice(session.value?.id);
  if (query) store.requestQuickOpen(query);
}

function allowContinueFor(message: ChatMessage) {
  if (props.preview || continuedFailureIds.value.has(message.id)) return false;
  const messages = displayMessages.value;
  const index = messages.findIndex((item) => item.id === message.id);
  if (index < 0) return false;
  return !messages.slice(index + 1).some((item) => item.role === "user");
}

function sendStarter(prompt: string) {
  if (!session.value) return;
  if (prompt === CONTINUE_ASSIGNMENT) {
    const pending = [...displayMessages.value].reverse().find((item) => item.failureReason && allowContinueFor(item));
    if (pending) continuedFailureIds.value = new Set([...continuedFailureIds.value, pending.id]);
  }
  store.send(prompt, session.value.id, [], replyPriority());
}

function projectWorkspaces() {
  return (store.data?.workspaces ?? []).filter((item) =>
    props.projectId ? item.projectId === props.projectId : true,
  );
}

function insertLocalWorkspaceChip(file: { workspaceId: string; path: string; isDirectory?: boolean }) {
  const workspace = store.data?.workspaces.find((item) => item.id === file.workspaceId);
  const root = (workspace?.workPath || workspace?.sourcePath || "").replace(/[\\/]+$/, "");
  const context: EditorSelectionContext = {
    id: crypto.randomUUID(),
    workspaceId: file.workspaceId,
    path: file.path,
    startLine: 0,
    endLine: 0,
    text: file.path ? "" : (workspace?.name || root.split(/[\\/]/).pop() || ""),
    isDirectory: Boolean(file.isDirectory) || !file.path,
  };
  localContexts.value = [...localContexts.value, context].slice(-8);
  composerInput.value?.insertChip(context);
  composerInput.value?.focus();
}

function rememberComposerFile(file: { workspaceId?: string; path: string; isDirectory?: boolean }) {
  if (!file.path) return;
  recordComposerRecent(
    resolvedPlaceholderPlace.value,
    {
      path: file.path,
      workspaceId: file.workspaceId ?? "",
      isDirectory: file.isDirectory,
    },
    props.projectId,
  );
}

const ATTACHMENT_MIME: Record<string, string> = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  gif: "image/gif",
  webp: "image/webp",
  pdf: "application/pdf",
  txt: "text/plain",
  md: "text/markdown",
  json: "application/json",
  csv: "text/csv",
  zip: "application/zip",
};

function addExternalAttachment(path: string, name: string) {
  if (!path) return;
  if (!session.value && props.sessionId) return;
  const key = composerStateKey();
  const extension = name.split(".").pop()?.toLowerCase() ?? "";
  const current = pendingAttachments.value[key] ?? [];
  if (current.some((item) => item.path === path)) return;
  pendingAttachments.value[key] = [
    ...current,
    { name: name || "附件", path, mimeType: ATTACHMENT_MIME[extension] ?? "application/octet-stream", size: 0 },
  ].slice(0, 10);
}

async function pasteOsFiles(entries: OsDroppedEntry[]) {
  if (!canEditComposer()) return;
  let list = entries;
  if (!list.length) {
    const copied = await explorerBackend.readClipboardFiles().catch(() => []);
    list = copied.map((file) => ({
      path: file.path,
      name: file.name || file.path.split(/[\\/]/).pop() || file.path,
      isDirectory: file.isDirectory,
    }));
  }
  const workspaces = projectWorkspaces();
  for (const entry of list) {
    const action = classifyClipboardEntry(entry, workspaces);
    if (!action) continue;
    if (action.kind === "chip") {
      await attachWorkspaceFile(action);
      continue;
    }
    if (action.kind === "image") {
      await pasteImages([action.file]);
      continue;
    }
    if (action.kind === "folder") {
      await attachExternalEntry({ path: action.path, name: action.name, isDirectory: true });
      continue;
    }
    addExternalAttachment(action.path, action.name);
  }
}

async function attachWorkspaceFile(file: { workspaceId: string; path: string; isDirectory?: boolean }) {
  if (!canEditComposer()) return;
  if (props.preview) {
    insertLocalWorkspaceChip(file);
    rememberComposerFile(file);
    return;
  }
  await store.addWorkspaceFileContext(file.workspaceId, file.path, { isDirectory: file.isDirectory });
  rememberComposerFile(file);
}

async function attachFileFromSuggest(file: { workspaceId: string; path: string; isDirectory?: boolean }) {
  if (!canEditComposer()) return;
  if (file.workspaceId) {
    await attachWorkspaceFile(file);
    return;
  }
  const name = file.path.split(/[\\/]/).pop() || file.path;
  await attachOsFiles([{ path: file.path, name, isDirectory: Boolean(file.isDirectory) }]);
}

async function resolveExternalDroppedKind(entry: OsDroppedEntry) {
  const path = entry.path || entry.name || t("chat.externalFile");
  if (entry.isDirectory) return { path, isDirectory: true };
  if (entry.isDirectory === false || entry.file) return { path, isDirectory: false };
  if (!entry.path) return { path, isDirectory: false };
  try {
    await backend.listExternalDirectory(entry.path);
    return { path, isDirectory: true };
  } catch {
    return { path, isDirectory: false };
  }
}

async function attachExternalEntry(entry: OsDroppedEntry) {
  const path = entry.path;
  if (!path) {
    composerError.value = t("chat.noRefFiles");
    return;
  }
  if (props.preview) {
    insertLocalWorkspaceChip({ workspaceId: "", path, isDirectory: entry.isDirectory });
    rememberComposerFile({ path, isDirectory: entry.isDirectory });
    return;
  }
  const loaded = await resolveExternalDroppedKind(entry);
  store.addComposerContext({
    workspaceId: "",
    path: loaded.path,
    startLine: 0,
    endLine: 0,
    text: "",
    isDirectory: loaded.isDirectory,
  });
  rememberComposerFile({ path: loaded.path, isDirectory: loaded.isDirectory });
}

async function attachOsFiles(entries: OsDroppedEntry[]) {
  if (!canEditComposer()) return;
  if (!entries.length) {
    composerError.value = t("chat.noRefFiles");
    return;
  }
  composerError.value = "";
  const images = entries.flatMap((entry) =>
    entry.file?.type.startsWith("image/") ? [entry.file] : [],
  );
  if (images.length) await pasteImages(images);
  for (const entry of entries) {
    if (entry.file?.type.startsWith("image/")) continue;
    const resolved = entry.path ? resolvePathInWorkspaces(entry.path, projectWorkspaces()) : null;
    if (resolved) {
      await attachWorkspaceFile({
        workspaceId: resolved.workspaceId,
        path: resolved.path,
        isDirectory: entry.isDirectory,
      });
      continue;
    }
    await attachExternalEntry(entry);
  }
}

function onComposerChange(nodes: ComposerNode[]) {
  if (session.value || !props.sessionId) drafts.value[composerStateKey()] = nodes;
  composerEmpty.value = !nodes.some((node) =>
    node.type === "chip" || (node.type === "text" && node.value.replace(/\u00a0/g, " ").trim()),
  );
  const ids = new Set(nodes.filter((node) => node.type === "chip").map((node) => node.id));
  localContexts.value = localContexts.value.filter((item) => ids.has(item.id));
  if (!props.preview) {
    for (const id of seenChipIds.value) {
      if (!ids.has(id)) store.removeComposerContext(id);
    }
  }
  seenChipIds.value = ids;
}

async function pasteImages(files: File[]) {
  if (!canEditComposer()) return;
  if (!session.value && props.sessionId) return;
  composerError.value = "";
  const key = composerStateKey();
  const current = pendingPastes.value[key] ?? [];
  const next = [...current];
  const room = Math.max(0, MAX_ATTACHMENTS - attachmentCount());
  const accepted = files.slice(0, room);
  noteAttachmentOverflow(files.length - accepted.length);
  for (const file of accepted) {
    try {
      if (file.size > PASTED_IMAGE_MAX_BYTES) {
        composerError.value = t("chat.pasteTooLarge");
        continue;
      }
      if (props.preview) {
        next.push({
          name: file.name || "paste.png",
          path: `preview-paste-${crypto.randomUUID()}`,
          mimeType: file.type || "image/png",
          size: file.size,
          previewUrl: URL.createObjectURL(file),
        });
        continue;
      }
      const attachment = await backend.savePastedAttachment(
        await fileToBase64(file),
        file.type || "image/png",
        file.name || undefined,
      );
      next.push({ ...attachment, previewUrl: URL.createObjectURL(file) });
    } catch (error) {
      composerError.value = error instanceof Error ? error.message : t("chat.pasteFailed");
    }
  }
  pendingPastes.value[key] = next.slice(0, 10);
}

function removePastedImage(path: string) {
  if (!session.value && props.sessionId) return;
  const key = composerStateKey();
  const current = pendingPastes.value[key] ?? [];
  const target = current.find((item) => item.path === path);
  if (target) URL.revokeObjectURL(target.previewUrl);
  pendingPastes.value[key] = current.filter((item) => item.path !== path);
}

async function chooseAttachments() {
  if (!canEditComposer()) return;
  if (!session.value && props.sessionId) return;
  if (props.preview) {
    addPreviewAttachment("notes.md", "text/markdown");
    return;
  }
  // 「文件/文件夹 → 从系统中选择」走上下文芯片，与拖入一致
  const picked = await backend.selectFilesOrFolders();
  if (!picked.length) return;
  for (const item of picked) {
    const name = item.path.split(/[\\/]/).pop() || item.path;
    await attachOsFiles([{ path: item.path, name, isDirectory: item.isDirectory }]);
  }
}

function removeAttachment(path: string) {
  if (!session.value && props.sessionId) return;
  pendingAttachments.value[composerStateKey()] = attachments.value.filter((item) => item.path !== path);
}

/** 程序化滚底时忽略 scroll 事件，避免误关 followBottom。 */
let suppressScrollFollow = false;
/** 取消上一次 smooth 滚底的 scrollend / 超时监听。 */
let cancelStickFollowRelease: (() => void) | null = null;
function syncUserTurnPush() {
  const element = messageList.value;
  if (!element) return;
  syncStickyUserTurnPush(element, props.stickyUserTurn);
}

function handleScroll() {
  const element = messageList.value;
  if (!element) return;
  if (!suppressScrollFollow) followBottom.value = listIsAtBottom(element);
  syncUserTurnPush();
  if (element.scrollTop < 160 && hiddenGroupCount.value > 0) void showEarlierGroups();
}

function rememberSessionScroll(sessionId: string | undefined) {
  const element = messageList.value;
  if (!element || !sessionId) return;
  sessionScroll.set(sessionId, {
    scrollTop: element.scrollTop,
    atBottom: listIsAtBottom(element),
  });
}

function scheduleStickToBottom(behavior: ScrollBehavior = "auto") {
  const run = () => {
    const element = messageList.value;
    if (!element || !followBottom.value) return;
    cancelStickFollowRelease?.();
    suppressScrollFollow = true;
    stickListToBottom(element, behavior);
    cancelStickFollowRelease = afterProgrammaticStick(element, behavior, () => {
      cancelStickFollowRelease = null;
      // smooth 结束后再 snap 一次，吃掉动画期间异步撑高的内容
      if (followBottom.value) stickListToBottom(element, "auto");
      syncUserTurnPush();
      suppressScrollFollow = false;
    });
  };
  void nextTick(() => {
    run();
    // smooth 不要连跑两次：第二次 scrollTo 会打断第一次动画，更容易半路停住
    if (behavior === "auto") requestAnimationFrame(run);
  });
}

function applySessionScroll(sessionId: string | undefined) {
  const element = messageList.value;
  if (!element || !sessionId) return;
  const saved = sessionScroll.get(sessionId);
  const atBottom = !saved || saved.atBottom;
  followBottom.value = atBottom;
  if (!saved || saved.atBottom) {
    scheduleStickToBottom("auto");
    return;
  }
  suppressScrollFollow = true;
  element.scrollTop = Math.min(saved.scrollTop, element.scrollHeight);
  requestAnimationFrame(() => {
    requestAnimationFrame(() => {
      suppressScrollFollow = false;
    });
  });
}

function revealTranscript(sessionId: string | undefined) {
  if (props.unreadMessageId && hiddenGroupCount.value > 0) {
    // 目标消息可能在被折叠的早期轮次里，先全部展开再定位。
    visibleGroupCount.value = messageGroups.value.length;
    void nextTick(() => scrollListToMessage(messageList.value, props.unreadMessageId ?? null));
  }
  if (props.unreadMessageId && scrollListToMessage(messageList.value, props.unreadMessageId)) {
    followBottom.value = false;
    return;
  }
  // 收件箱：无未读时贴底，不恢复上次滚到一半的位置。
  if (props.embedded) {
    followBottom.value = true;
    scheduleStickToBottom("auto");
    return;
  }
  applySessionScroll(sessionId);
}

function scrollToBottom(behavior: ScrollBehavior = "smooth") {
  followBottom.value = true;
  scheduleStickToBottom(behavior);
}

async function startReaskFromMessage(
  messageId: string,
  content: string,
  attachments: MessageAttachmentInput[],
) {
  if (props.preview || !session.value) return;
  reaskTarget.value = { messageId, content, attachments };
  const filesByMessage = diffStore.snapshots.get(session.value.id) ?? new Map();
  if (!reaskTouchesFiles(sessionMessages.value, messageId, filesByMessage)) {
    try {
      await confirmReshuffle(false);
    } catch (cause) {
      composerError.value = cause instanceof Error ? cause.message : String(cause);
      reaskTarget.value = null;
    }
    return;
  }
  reshuffleOpen.value = true;
}

function cancelReask() {
  const messageId = reaskTarget.value?.messageId ?? "";
  reaskTarget.value = null;
  reshuffleOpen.value = false;
  if (!messageId) return;
  restoreMessageId.value = messageId;
  restoreNonce.value += 1;
}

async function applyFailedDraft(failure: { content: string; attachments: MessageAttachmentInput[]; previewUrls?: string[]; requestedMode?: RunMode | null }) {
  if (!session.value) return;
  if (failure.requestedMode) {
    store.setSessionMode(session.value.id, failure.requestedMode).catch((cause: unknown) => {
      composerError.value = t("chat.mode.switchFailed", { message: cause instanceof Error ? cause.message : String(cause) });
    });
  }
  const nodes = parseUserPromptNodes(failure.content);
  drafts.value[session.value.id] = nodes;
  const pastes: Array<MessageAttachmentInput & { previewUrl: string }> = [];
  const files: MessageAttachmentInput[] = [];
  failure.attachments.forEach((item, index) => {
    if (isPastedImage(item)) pastes.push({ ...item, previewUrl: failure.previewUrls?.[index] ?? "" });
    else files.push(item);
  });
  pendingAttachments.value[session.value.id] = files;
  pendingPastes.value[session.value.id] = pastes;
  composerEmpty.value = !nodes.some((node) =>
    node.type === "chip" || (node.type === "text" && node.value.replace(/\u00a0/g, " ").trim()),
  ) && failure.attachments.length === 0;
  await nextTick();
  composerInput.value?.restore(nodes);
  // 停止/撤回后把光标放到文末，方便接着改再发
  composerInput.value?.focusEnd();
}

async function stopAgent() {
  if (props.preview || !session.value) return;
  const unanswered = lastUnansweredUser(sessionMessages.value);
  if (unanswered) {
    const draft = await store.withdrawUnansweredPrompt(session.value.id);
    if (draft) {
      await applyFailedDraft(draft);
      return;
    }
  }
  await store.stopActiveRun();
}

const queueCollapsed = ref(false);
/** 队列因待回答的提问暂停中（运行中则只是正常排队） */
const queueHeld = computed(() =>
  !sessionProcessing.value && !!session.value && store.awaitingAnswer(session.value.id),
);

function editQueued(index: number) {
  if (composerHasContent()) {
    composerError.value = t("chat.composerBlockedEdit");
    return;
  }
  const item = store.takeQueuedMessage(index);
  if (item) void applyFailedDraft(item);
}

function restoreFailedDraft() {
  const failure = pendingFailure.value;
  if (!failure) return;
  if (composerHasContent()) {
    composerError.value = t("chat.composerBlockedRestore");
    return;
  }
  void applyFailedDraft(failure).then(() => store.dismissSendFailure());
}

function askDirtyRollback(message: string) {
  dirtyRollbackMessage.value = message;
  dirtyRollbackOpen.value = true;
  return new Promise<boolean>((resolve) => {
    dirtyRollbackResolve = resolve;
  });
}

function finishDirtyRollback(allowed: boolean) {
  dirtyRollbackOpen.value = false;
  dirtyRollbackResolve?.(allowed);
  dirtyRollbackResolve = null;
}

function askRollbackFailure(message: string) {
  rollbackFailureMessage.value = message;
  rollbackFailureOpen.value = true;
  return new Promise<boolean>((resolve) => {
    rollbackFailureResolve = resolve;
  });
}

function finishRollbackFailure(allowed: boolean) {
  rollbackFailureOpen.value = false;
  rollbackFailureResolve?.(allowed);
  rollbackFailureResolve = null;
}

async function confirmReshuffle(rollback: boolean) {
  const target = reaskTarget.value;
  const sessionId = session.value?.id;
  if (!target || !sessionId) return;
  if (rollback) {
    const allowed = await confirmRollbackIfDirty(listDirtyEditorPaths(), askDirtyRollback);
    if (!allowed) return;
  }
  const content = target.content;
  const selectedAttachments = target.attachments;
  reshuffleOpen.value = false;
  reaskTarget.value = null;
  await store.reaskFrom(target.messageId, content, selectedAttachments, rollback, askRollbackFailure);
}

function updateTarget(value: string) {
  targetValue.value = value;
}

watch(
  () => [props.preview, props.projectId, Boolean(store.data)] as const,
  ([preview, projectId, ready]) => {
    if (preview || !ready) return;
    store.seedOpenSessionTabs(projectId, sessions.value.map((item) => item.id));
  },
  { immediate: true },
);
watch(
  () => [props.projectId, props.sessionId],
  () => void ensureSession(),
);
watch(
  () => [
    session.value?.id,
    sessionMessages.value.at(-1)?.content,
    sessionMessages.value.at(-1)?.timeline.length,
    sessionMessages.value.length,
  ],
  async (current, previous) => {
    if (!previous || current[0] !== previous[0]) return;
    const lengthBefore = Number(previous[3] ?? 0);
    const lengthAfter = Number(current[3] ?? 0);
    await nextTick();
    if (!messageList.value) return;
    // 新对话是空的，切到已有对话时历史会一次出现。高度增量经常不到一屏，
    // 不能走平滑滚动，否则会从顶部滑到底部。按未读 / 收件箱贴底 / 上次位置揭示。
    if (lengthBefore === 0 && lengthAfter > 0) {
      revealTranscript(typeof current[0] === "string" ? current[0] : undefined);
      return;
    }
    // 刚发出的用户消息（含批准计划：末条可能已是助手占位，不能只看 at(-1)）：
    // 粘性提问开启时顶到视口顶部，否则普通贴底。从卡片弹窗批准时用户常不在底部。
    if (
      lengthAfter > lengthBefore
      && sessionMessages.value.slice(lengthBefore).some((message) => message.role === "user")
    ) {
      followBottom.value = true;
      void nextTick(() => {
        scrollToBottom("auto");
      });
      return;
    }
    if (!followBottom.value) return;
    // 跟随时内容猛增也继续贴底；不要 applySessionScroll 恢复到旧的半程位置
    //（收件箱发送后曾因此跳回前几个回答）。
    // 流式输出时每个片段都会走到这里，smooth 动画会被反复重启并连带强制布局。
    // 新提问靠末轮 flex 撑满一屏 + sticky，贴底后提问停在视口顶，回答在下方展开。
    scrollToBottom(sessionProcessing.value ? "auto" : "smooth");
  },
);
watch(
  () => session.value?.id,
  (sessionId, previousId) => {
    if (previousId && previousId !== sessionId) rememberSessionScroll(previousId);
    visibleGroupCount.value = GROUP_WINDOW;
    reaskTarget.value = null;
    reshuffleOpen.value = false;
    seenChipIds.value = new Set(
      (sessionId ? drafts.value[sessionId] ?? [] : [])
        .filter((node) => node.type === "chip")
        .map((node) => node.id),
    );
    composerEmpty.value = !composerDraft.value.some((node) =>
      node.type === "chip" || (node.type === "text" && node.value.replace(/\u00a0/g, " ").trim()),
    );
    void nextTick(() => {
      revealTranscript(sessionId);
      requestAnimationFrame(() => {
        if (session.value?.id === sessionId) revealTranscript(sessionId);
      });
      scrollActiveTabIntoView();
    });
  },
);
watch(
  () => store.sendFailure?.nonce,
  () => {
    const failure = pendingFailure.value;
    if (!failure) return;
    composerError.value = failure.message;
    // 界面块提交失败：块自己恢复可点，正文是给模型读的格式，不还原到输入框
    if (failure.source) {
      store.dismissSendFailure();
      return;
    }
    if (composerHasContent()) return;
    void applyFailedDraft(failure).then(() => store.dismissSendFailure());
  },
);

watch(
  () => props.unreadMessageId,
  (messageId) => {
    if (!messageId) return;
    void nextTick(() => {
      requestAnimationFrame(() => revealTranscript(session.value?.id));
    });
  },
  { immediate: true },
);

/** 用户正在看的会话：登记引用，并在打开 / 出现未读时清掉收件箱角标。 */
watch(
  () => {
    if (props.preview || props.historyViewOnly || !props.attentive) return null;
    return session.value?.id ?? null;
  },
  (sessionId, _previous, onCleanup) => {
    if (!sessionId) return;
    const release = store.retainInboxSessionView(sessionId);
    void store.markSessionInboxSeen(sessionId);
    onCleanup(release);
  },
);

watch(
  () => {
    if (props.preview || props.historyViewOnly || !props.attentive) return "";
    const sessionId = session.value?.id;
    if (!sessionId) return "";
    const item = store.data?.inbox.find((entry) => entry.sessionId === sessionId);
    if (!item) return "";
    return `${item.id}:${item.read ? 1 : 0}:${item.unreadCount}:${item.readMessageId ?? ""}`;
  },
  (signature) => {
    if (!signature) return;
    const sessionId = session.value?.id;
    if (sessionId) void store.markSessionInboxSeen(sessionId);
  },
);

let unregisterCloseSurface: (() => void) | null = null;

async function closeActiveChatTab() {
  const id = session.value?.id;
  if (!id) return;
  await closeSessionTab(id);
}

onMounted(() => {
  unregisterCloseSurface = registerCloseSurface({
    element: () => chatRoot.value,
    close: closeActiveChatTab,
  });
  void ensureSession();
  canvas.startListening();
  window.addEventListener(BROWSER_ATTACH_IMAGE, onBrowserAttachImage);
  if (chatRoot.value) {
    // 隐藏着的气泡实例宽度是 0，会停在抽屉模式且抽屉关着，不会和工作台的列表抢
    panelResize = new ResizeObserver(([entry]) => {
      if (bodyIsResizing()) return;
      const width = Math.round(entry.contentRect.width);
      if (width === panelWidth.value) return;
      panelWidth.value = width;
    });
    panelResize.observe(chatRoot.value);
  }
  void nextTick(() => {
    sessionTabs.value?.addEventListener("wheel", onTabsWheel, { passive: false });
    if (session.value?.id) revealTranscript(session.value.id);
  });
});

async function onBrowserAttachImage(event: Event) {
  const detail = (event as CustomEvent<{ sessionId: string; name: string; mimeType: string; base64: string }>).detail;
  if (!detail || props.preview || props.historyViewOnly) return;
  if (!session.value || session.value.id !== detail.sessionId) return;
  // 收件箱、执行模式、编码工作台和隐藏的气泡可能同时挂着。只让当前看得到的输入框接收。
  if (!elementIsShown(chatRoot.value)) return;
  try {
    await pasteImages([browserImageFile(detail)]);
    composerInput.value?.focus();
  } catch (error) {
    composerError.value = error instanceof Error ? error.message : t("chat.pasteFailed");
  }
}

// Canvas 页面要填输入框（__multara/message）：输入框为空时填进去并聚焦，用户自己按发送
let unregisterFiller: (() => void) | null = null;
watch(
  () => (props.preview || props.historyViewOnly ? null : session.value?.id ?? null),
  (sessionId) => {
    unregisterFiller?.();
    unregisterFiller = null;
    if (!sessionId) return;
    unregisterFiller = registerComposerFiller(
      sessionId,
      (text) => {
        if (composerHasContent() || composerLocked.value) return { ok: false, reason: "composer_not_empty" };
        composerInput.value?.insertText(text);
        composerInput.value?.focus();
        return { ok: true };
      },
      () => elementIsShown(chatRoot.value),
    );
  },
  { immediate: true },
);

// pill / 菜单要显示某个实例：有工作台时由工作台开标签，否则在这里弹窗
watch(
  () => canvas.showRequest?.nonce,
  () => {
    const request = canvas.showRequest;
    if (!request || props.preview || canvas.hosts > 0) return;
    if (!canvas.shownIn(session.value?.id, request.sessionId, request.instanceId)) return;
    canvasModal.value = { sessionId: request.sessionId, instanceId: request.instanceId };
  },
);

function hideCanvasModal() {
  // 只关窗口：实例、可见性都不动，Canvas 栏里还在，再点就能打开
  canvasModal.value = null;
}

// ---------- 新建聊天菜单的 Canvas 子菜单（五期） ----------
const projectCanvases = ref<CanvasDefinition[]>([]);
const newCanvasMenu = ref<{ x: number; y: number } | null>(null);
const newCanvasMenuItems = computed<ContextMenuItem[]>(() =>
  projectCanvases.value.map((item) => ({
    id: item.canvasId,
    label: t("canvas.newChatWithItem", { title: item.title }),
    icon: "layout",
  })),
);

watch(
  () => [canvasOn.value, props.projectId, props.preview] as const,
  async ([on, projectId, preview]) => {
    projectCanvases.value = on && projectId && !preview
      ? await backend.listProjectCanvases(projectId).catch(() => [])
      : [];
  },
  { immediate: true },
);

function openNewCanvasMenu(event: MouseEvent) {
  const button = event.currentTarget;
  if (!(button instanceof HTMLElement)) return;
  const rect = button.getBoundingClientRect();
  newCanvasMenu.value = { x: rect.left, y: rect.bottom };
}

/** 新开一个聊天，在里面打开选中的工作区 Canvas */
async function createSessionWithCanvas(canvasId: string) {
  newCanvasMenu.value = null;
  await createSession();
  const sessionId = store.activeSessionId;
  if (!sessionId) return;
  await canvas.openRegistered(sessionId, canvasId).catch((cause) => {
    composerError.value = cause instanceof Error ? cause.message : String(cause);
  });
}

function closeCanvasModalInstance() {
  const target = canvasModal.value;
  canvasModal.value = null;
  if (target) void canvas.close(target.sessionId, target.instanceId);
}
watch(
  () => props.stickyUserTurn,
  (enabled) => {
    const list = messageList.value;
    if (!list) return;
    if (enabled && followBottom.value) scheduleStickToBottom("auto");
    else syncStickyUserTurnPush(list, enabled);
  },
);
watch(
  () => [visibleGroups.value.length, lastGroupId.value] as const,
  () => {
    void nextTick(() => syncUserTurnPush());
  },
);
onBeforeUnmount(() => {
  unregisterCloseSurface?.();
  unregisterCloseSurface = null;
  unregisterFiller?.();
  unregisterFiller = null;
  window.removeEventListener(BROWSER_ATTACH_IMAGE, onBrowserAttachImage);
  cancelStickFollowRelease?.();
  cancelStickFollowRelease = null;
  panelResize?.disconnect();
  panelResize = null;
  window.clearInterval(liveTimer);
  sessionTabs.value?.removeEventListener("wheel", onTabsWheel);
});
watch(
  () => store.composerFocusNonce,
  async () => {
    if (props.preview || !canEditComposer() || !elementIsShown(chatRoot.value)) return;
    await nextTick();
    if (!elementIsShown(chatRoot.value)) return;
    composerInput.value?.insertMissing(store.composerContexts);
    composerInput.value?.focus();
  },
);
watch(
  () => props.previewSessionTitle,
  (title) => {
    if (!props.preview || !title) return;
    const tab = previewTabs.value.find((item) => item.id === previewActiveId.value);
    if (tab && tab.title !== title) tab.title = title;
  },
  { immediate: true },
);
watch(
  () => props.previewComposerText,
  async (value) => {
    if (!props.preview || props.previewInteractive) return;
    const nodes: ComposerNode[] = value ? [{ type: "text", value }] : [];
    drafts.value.preview = nodes;
    composerEmpty.value = !value.trim();
    await nextTick();
    composerInput.value?.restore(nodes);
  },
  { immediate: true, flush: "post" },
);

function addPreviewAttachment(name: string, mimeType: string) {
  if (!session.value) return;
  const current = pendingAttachments.value[session.value.id] ?? [];
  pendingAttachments.value[session.value.id] = [
    ...current,
    {
      name,
      path: `preview-att-${crypto.randomUUID()}`,
      mimeType,
      size: 1024,
    },
  ].slice(0, 10);
}

function addPreviewPastedImage() {
  if (!session.value) return;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="240" height="160"><rect width="240" height="160" rx="12" fill="#2b4c73"/><text x="120" y="86" text-anchor="middle" fill="#d6e8ff" font-size="18" font-family="sans-serif">${t("chat.pasteScreenshot")}</text></svg>`;
  const previewUrl = `data:image/svg+xml,${encodeURIComponent(svg)}`;
  const current = pendingPastes.value[session.value.id] ?? [];
  pendingPastes.value[session.value.id] = [
    ...current,
    {
      name: "paste.png",
      path: `preview-paste-${crypto.randomUUID()}`,
      mimeType: "image/png",
      size: 512,
      previewUrl,
    },
  ].slice(0, 10);
}

function clearComposerPreview() {
  composerInput.value?.clear();
  if (!session.value) return;
  for (const image of pendingPastes.value[session.value.id] ?? []) {
    if (image.previewUrl.startsWith("blob:")) URL.revokeObjectURL(image.previewUrl);
  }
  pendingAttachments.value[session.value.id] = [];
  pendingPastes.value[session.value.id] = [];
  localContexts.value = [];
  drafts.value[session.value.id] = [];
  composerEmpty.value = true;
}

defineExpose({
  insertChip: (item: EditorSelectionContext) => {
    if (!props.preview && !canEditComposer()) return;
    if (props.preview || !store.composerContexts.some((context) => context.id === item.id)) {
      localContexts.value = [...localContexts.value.filter((context) => context.id !== item.id), item].slice(-8);
    }
    composerInput.value?.insertChip(item);
    composerInput.value?.focus();
  },
  insertText: (value: string) => composerInput.value?.insertText(value),
  restore: (nodes: ComposerNode[]) => composerInput.value?.restore(nodes),
  addPastedImage: addPreviewPastedImage,
  addAttachment: addPreviewAttachment,
  attachWorkspaceFile,
  clearComposer: clearComposerPreview,
  focus: () => composerInput.value?.focus(),
});
</script>

<template>
  <div
    ref="chatRoot"
    class="shared-chat-panel"
    :class="{
      compact,
      'has-session-side': sessionListVisible && sessionListMode === 'side',
      'is-sticky-user-turn': stickyUserTurn,
    }"
    :style="sessionListVisible ? { '--chat-session-list-width': `${sessionListWidth}px` } : undefined"
    tabindex="-1"
    @pointerdown="onChatPointerDown"
    @keydown="onChatKeydown"
  >
    <div
      v-if="sessionListVisible && sessionListMode === 'drawer'"
      class="chat-session-drawer-backdrop"
      aria-hidden="true"
      @click="closeSessionDrawer"
    />
    <section class="chat-surface">
      <header v-if="!embedded && (preview || displaySessions.length > 0)" class="chat-surface-header is-tabs">
        <div class="chat-session-bar">
          <div ref="sessionTabs" class="chat-session-tabs vs-scroll">
            <template v-for="item in displaySessions" :key="item.id">
              <UiTooltip :content="item.title">
                <button
                  type="button"
                  class="chat-session-tab"
                  :class="{ active: item.id === session?.id }"
                  :data-session-id="item.id"
                  @click="selectSession(item.id)"
                  @click.middle.prevent="closeSessionTab(item.id, $event)"
                  @auxclick.middle.prevent="closeSessionTab(item.id, $event)"
                  @mousedown.middle.prevent
                  @contextmenu="openTabMenu(item.id, $event)"
                >
                  <LoaderCircle
                    v-if="!preview && store.sessionProcessing(item.id)"
                    class="chat-session-tab-icon process-spinner"
                    :size="15"
                  />
                  <MessageSquare v-else class="chat-session-tab-icon" :size="15" />
                  <span class="chat-session-tab-title">{{ item.title }}</span>
                  <UiCountBadge
                    v-if="!preview && unreadBySession.get(item.id)"
                    class="chat-session-tab-unread"
                    tone="primary"
                    :count="unreadBySession.get(item.id)"
                  />
                  <UiTooltip :content="t('chat.closeTab')">
                    <span class="tab-close" @click="closeSessionTab(item.id, $event)">
                      <X :size="12" />
                    </span>
                  </UiTooltip>
                </button>
              </UiTooltip>
            </template>
          </div>
          <UiButton
            v-if="canCreateSession"
            class="chat-session-new"
            variant="ghost"
            :tip="t('chat.newChatLabel')"
            :disabled="!preview && !targetOptions.length"
            @click="createSession"
          >
            <Plus :size="15" />
            <span>{{ t("chat.newChatLabel") }}</span>
          </UiButton>
          <!-- 新建聊天菜单的 Canvas 子菜单（五期）：仓库里 .multara/canvases/ 下的定义，新开一个聊天并打开它 -->
          <UiButton
            v-if="canCreateSession && canvasOn && !preview && projectCanvases.length"
            class="chat-session-new-canvas"
            variant="ghost"
            size="icon"
            :tip="t('canvas.newChatWith')"
            :aria-label="t('canvas.newChatWith')"
            :disabled="!targetOptions.length"
            @click="openNewCanvasMenu"
          >
            <ChevronDown :size="13" />
          </UiButton>
          <UiButton
            v-if="sessionListEnabled"
            class="chat-session-list-toggle"
            variant="ghost"
            size="icon"
            :class="{ active: sessionListVisible }"
            :aria-pressed="sessionListVisible"
            :tip="t('chat.sessionList.toggle')"
            :aria-label="t('chat.sessionList.toggle')"
            @click="toggleSessionList"
          >
            <History :size="15" />
          </UiButton>
          <div v-if="$slots['header-actions']" class="chat-header-actions">
            <slot name="header-actions" />
          </div>
        </div>
      </header>

      <div ref="messageList" class="message-list vs-scroll" @scroll.passive="handleScroll">
        <div v-if="!sessionMessages.length" class="chat-welcome">
          <AgentAvatar :value="targetAvatar" :name="targetLabel" :size="34" />
          <h2>{{ t("chat.welcomeTitle") }}</h2>
          <p>{{ t("chat.welcomeHint") }}</p>
        </div>
        <button
          v-if="hiddenGroupCount > 0"
          type="button"
          class="chat-show-earlier"
          @click="showEarlierGroups"
        >{{ t("chat.showEarlier", { count: hiddenGroupCount }) }}</button>
        <section
          v-for="group in visibleGroups"
          :key="group.id"
          class="message-exchange"
        >
          <template v-for="(message, messageIndex) in group.messages" :key="message.id">
            <div
              v-if="message.id === unreadMessageId"
              class="chat-new-divider"
              role="separator"
              :data-message-id="message.id"
            >
              <span>{{ t("chat.newMessagesDivider") }}</span>
            </div>
            <AssignmentStack v-if="assignmentReplyMap.has(message.id)" :working="cardWorking(message)">
              <ChatMessageItem
                :data-message-id="message.id"
                :message="message"
                :duplicate-count="duplicateCounts.get(message.id) ?? 1"
                :running="messageRunning(message)"
                :target-label="targetLabel"
                :target-avatar="targetAvatar"
                :target-value="targetValue"
                :target-options="targetOptions"
                :allow-target-change="allowTargetChange"
                :enable-replay="!preview && !lockSentPrompts"
                :view-only="lockSentPrompts"
                :ui-interactive="!preview && !historyViewOnly"
                :default-collapse-subagents="embedded || historyViewOnly"
                :compact="compact"
                :hide-speaker="shouldHideAssistantSpeaker(group.messages[messageIndex - 1], message)"
                :embed-subtask="subtaskEmbedForIndex(message)"
                :allow-continue="!historyViewOnly && !lockSentPrompts && allowContinueFor(message)"
                :allow-fork="sessionCommands && !preview"
                :restore-nonce="restoreNonce"
                :restore-message-id="restoreMessageId"
                :turn-running="userTurnRunning(message)"
                :question-state="questionStates.get(message.id) ?? null"
                :question-answer="questionAnswerFor(message)"
                @start-reask="startReaskFromMessage"
                @stop="stopAgent"
                @target-change="updateTarget"
                @pick-action="sendStarter"
              />
              <ChatMessageItem
                v-for="reply in repliesOf(message)"
                :key="reply.id"
                :data-message-id="reply.id"
                :message="reply"
                :duplicate-count="duplicateCounts.get(reply.id) ?? 1"
                :running="messageRunning(reply)"
                :target-label="targetLabel"
                :target-avatar="targetAvatar"
                :target-value="targetValue"
                :target-options="targetOptions"
                :allow-target-change="allowTargetChange"
                :enable-replay="!preview && !lockSentPrompts"
                :view-only="lockSentPrompts"
                :ui-interactive="!preview && !historyViewOnly"
                :default-collapse-subagents="embedded || historyViewOnly"
                :compact="compact"
                :hide-speaker="false"
                :allow-continue="!historyViewOnly && !lockSentPrompts && allowContinueFor(reply)"
                :allow-fork="sessionCommands && !preview"
                :restore-nonce="restoreNonce"
                :restore-message-id="restoreMessageId"
                :question-state="questionStates.get(reply.id) ?? null"
                :question-answer="questionAnswerFor(reply)"
                @start-reask="startReaskFromMessage"
                @stop="stopAgent"
                @target-change="updateTarget"
                @pick-action="sendStarter"
              />
            </AssignmentStack>
            <ChatMessageItem
              v-else-if="!foldedReplyIds.has(message.id)"
              :data-message-id="message.id"
              :message="message"
              :duplicate-count="duplicateCounts.get(message.id) ?? 1"
              :running="messageRunning(message)"
              :target-label="targetLabel"
              :target-avatar="targetAvatar"
              :target-value="targetValue"
              :target-options="targetOptions"
              :allow-target-change="allowTargetChange"
              :enable-replay="!preview && !lockSentPrompts"
              :view-only="lockSentPrompts"
              :ui-interactive="!preview && !historyViewOnly"
              :default-collapse-subagents="embedded || historyViewOnly"
              :compact="compact"
              :hide-speaker="shouldHideAssistantSpeaker(group.messages[messageIndex - 1], message)"
              :embed-subtask="subtaskEmbedForIndex(message)"
              :allow-continue="!historyViewOnly && !lockSentPrompts && allowContinueFor(message)"
              :allow-fork="sessionCommands && !preview"
              :restore-nonce="restoreNonce"
              :restore-message-id="restoreMessageId"
              :turn-running="userTurnRunning(message)"
              :question-state="questionStates.get(message.id) ?? null"
                :question-answer="questionAnswerFor(message)"
              @start-reask="startReaskFromMessage"
              @stop="stopAgent"
              @target-change="updateTarget"
              @pick-action="sendStarter"
            />
          </template>
          <div v-motion="{ enter: 'fade' }"
            v-if="showWorking && group.id === lastGroupId"
            class="assistant-working"
            aria-live="polite"
          >
            <LoaderCircle :size="12" />
            <AgentAvatar
              v-for="agent in footerWorkingAgents"
              :key="agent.id"
              :value="agent.avatar"
              :name="agent.name"
              :size="14"
            />
            <span class="assistant-working-lines">
              <span v-for="(line, index) in workingLines" :key="index" class="assistant-working-line">
                <UiShimmerText :text="line.label" rotate />
              </span>
            </span>
          </div>
        </section>
      </div>
      <div v-if="pendingFailure" class="chat-send-failure vs-scroll">
        <div class="chat-queue-heading">
          <span>{{ t("chat.sendNotDelivered") }}</span>
        </div>
        <div class="chat-queue-item">
          <UiTooltip :content="queuePreview(pendingFailure.content, pendingFailure.attachments.map((item) => item.name))">
            <span>{{ queuePreviewShort(pendingFailure.content, pendingFailure.attachments.map((item) => item.name)) || pendingFailure.message }}</span>
          </UiTooltip>
          <UiButton variant="ghost" size="small" @click="restoreFailedDraft">{{ t("chat.restoreToComposer") }}</UiButton>
          <UiButton class="icon-button" variant="ghost" size="icon" :tip="t('common.close')" @click="store.dismissSendFailure()">
            <X :size="12" />
          </UiButton>
        </div>
      </div>

      <div class="chat-editing-dock">
      <!-- 跟 dock / 输入框同宽同对齐，再在该宽度内居中（执行模式靠左 720、气泡全宽等） -->
      <div v-if="!followBottom" class="scroll-to-bottom-row">
        <UiButton
          class="scroll-to-bottom"
          variant="outline"
          size="small"
          @click="scrollToBottom()"
        ><ArrowDown :size="14" />{{ t("chat.scrollToBottom") }}</UiButton>
      </div>
      <ChatQuestionCarousel
        v-if="pendingQuestion"
        :key="pendingQuestion.messageId"
        :questions="pendingQuestion.questions"
        :agent-name="pendingQuestion.agentName"
        @submit="answerQuestion"
        @skip="skipQuestion"
      />
      <section
        v-if="sessionQueue.length"
        class="chat-queue"
        :class="{ collapsed: queueCollapsed, 'is-held': queueHeld, 'under-question': !!pendingQuestion }"
      >
        <button type="button" class="chat-queue-heading" :aria-expanded="!queueCollapsed" @click="queueCollapsed = !queueCollapsed">
          <ChevronDown class="chat-queue-chevron" :size="13" />
          <span>{{ t("chat.queueCount", { n: sessionQueue.length }) }}</span>
          <small v-if="queueHeld">{{ t("chat.queueHeldHint") }}</small>
          <small v-else-if="sessionProcessing">{{ t("chat.queueAfterTurnHint") }}</small>
        </button>
        <ol v-show="!queueCollapsed" class="chat-queue-list vs-scroll">
          <li v-for="queued in sessionQueue" :key="queued.index" class="chat-queue-item">
            <span class="chat-queue-dot" aria-hidden="true" />
            <UiTooltip :content="queuePreview(queued.content, queued.attachments.map((item) => item.name))">
              <span class="chat-queue-text">{{ queuePreviewShort(queued.content, queued.attachments.map((item) => item.name)) }}</span>
            </UiTooltip>
            <span class="chat-queue-actions">
              <UiButton
                variant="ghost"
                size="small"
                :tip="queueHeld ? t('chat.queueSkipQuestion') : t('chat.queueSendImmediate')"
                @click="store.promoteQueuedMessage(queued.index)"
              >{{ t("chat.queueSendNow") }}</UiButton>
              <UiButton class="icon-button" variant="ghost" size="icon" :tip="t('chat.queueEdit')" @click="editQueued(queued.index)">
                <Pencil :size="12" />
              </UiButton>
              <UiButton class="icon-button" variant="ghost" size="icon" :tip="t('chat.queueRemove')" @click="store.removeQueuedMessage(queued.index)">
                <Trash2 :size="12" />
              </UiButton>
            </span>
          </li>
        </ol>
      </section>
      <CanvasBar v-if="canvasOn && session && !preview" :session-id="session.id" />
      <ChatEditingBar
        v-if="!preview && showEditingBar"
        :workspace-ids="reviewWorkspaceIds"
        :session-id="reviewSessionId"
        :review-in-place="reviewInPlace"
        @open="emit('review-file', $event)"
      />
      <slot name="above-composer" />
      <ChatComposer
        v-if="!hideComposer"
        :key="composerStateKey()"
        ref="composerInput"
        dictation
        allow-file-picker
        :allow-feishu="!embedded && !preview"
        :recent-place="resolvedPlaceholderPlace"
        :project-id="projectId"
        :placeholder="composerPlaceholder"
        :initial-nodes="composerDraft"
        :contexts="composerContexts"
        :target-label="targetLabel"
        :target-avatar="targetAvatar"
        :target-value="targetValue"
        :target-options="targetOptions"
        :allow-target-change="allowTargetChange && !historyViewOnly"
        :can-send="canSend"
        :disabled="composerLocked"
        :readonly="composerReadOnly"
        :mode-session-id="preview || historyViewOnly ? '' : session?.id"
        @change="onComposerChange"
        @submit="submit"
        @paste-image="pasteImages"
        @paste-os-files="pasteOsFiles"
        @target-change="updateTarget"
        @drop-workspace-file="attachWorkspaceFile"
        @drop-os-files="attachOsFiles"
        @pick-files-or-folders="chooseAttachments"
        @attach-file-context="attachFileFromSuggest"
      >
        <ComposerPasteImages
          removable
          :images="pastedImages.map((image) => ({ key: image.path, src: image.previewUrl, name: image.name }))"
          @remove="removePastedImage"
        />
        <TransitionGroup tag="div" name="ds-list-x" v-if="attachments.length" class="composer-attachments ds-list-host vs-scroll">
          <div v-for="attachment in attachments" :key="attachment.path" class="composer-attachment">
            <FileText :size="15" />
            <span>{{ attachment.name }}</span>
            <UiButton type="button" variant="ghost" size="icon" :tip="t('chat.removeAttachment')" @click="removeAttachment(attachment.path)">
              <X :size="12" />
            </UiButton>
          </div>
        </TransitionGroup>
        <!-- 页面经 __multara/context 挂上来的数据：下一条消息带上，来源单独标出 -->
        <TransitionGroup tag="div" name="ds-list-x" v-if="uiContexts.length" class="composer-attachments ds-list-host vs-scroll">
          <div v-for="item in uiContexts" :key="item.id" class="composer-attachment ui-context-chip">
            <Codicon name="dashboard" :size="12" />
            <span>{{ uiContextChipLabel(item) }}</span>
            <UiButton type="button" variant="ghost" size="icon" :tip="t('chat.removeAttachment')" @click="canvas.removeContext(item.sessionId, item.id)">
              <X :size="10" />
            </UiButton>
          </div>
        </TransitionGroup>
        <p v-if="composerError || sessionComposerNotice" class="composer-error">
          <span>{{ composerError || sessionComposerNotice?.message }}</span>
          <span class="composer-error-actions">
            <UiButton
              v-if="sessionComposerNotice?.searchQuery"
              type="button"
              size="small"
              variant="ghost"
              @click="searchMissingFile"
            >{{ t("chat.globalSearch") }}</UiButton>
            <UiButton type="button" size="icon" variant="ghost" :tip="t('common.close')" @click="dismissComposerMessage">
              <X :size="12" />
            </UiButton>
          </span>
        </p>
        <template #actions>
            <UiButton
              type="button"
              class="icon-button"
              variant="ghost"
              data-composer-attach
              :tip="t('chat.addContext')"
              :disabled="composerLocked || composerReadOnly"
              @click="composerInput?.openAttachMenu('file')"
            >
              <Plus :size="16" />
            </UiButton>
            <ChatStopButton v-if="showComposerStop" @click="stopAgent" />
            <UiButton
              v-else
              class="ds-send-button send-button"
              type="submit"
              :disabled="!canSend"
              :tip="canStop ? t('chat.enqueue') : t('chat.send')"
            >
              <ArrowUp :size="16" />
            </UiButton>
        </template>
      </ChatComposer>
      </div>
    </section>
    <aside v-motion="'slide-right'"
      v-if="sessionListVisible"
      class="chat-session-pane"
      :class="sessionListMode === 'side' ? 'is-side' : 'is-drawer'"
      @keydown="onSessionListKeydown"
    >
      <div
        class="chat-session-sash"
        role="separator"
        aria-orientation="vertical"
        @pointerdown="startSessionListResize"
      />
      <ChatSessionList
        ref="sessionListRef"
        :rows="sessionListRows"
        :create-disabled="!preview && !targetOptions.length"
        :editable="!preview"
        :session-commands="sessionCommands"
        :allow-export="!preview"
        @select="selectFromSessionList"
        @create="createFromSessionList"
        @rename="renameFromSessionList"
        @close-tab="closeSessionTab"
        @fork="store.forkSession"
        @compact="store.compactSession"
        @export="exportDiagnostics"
      />
    </aside>
    <Teleport to="body">
      <ReshuffleModal
        v-if="reshuffleOpen"
        :after-count="afterCount"
        @confirm="confirmReshuffle"
        @cancel="cancelReask()"
      />
      <UiModal v-if="canvasModal" @close="hideCanvasModal" @click.self="hideCanvasModal">
        <div class="modal canvas-modal" role="dialog" aria-modal="true" :aria-label="canvasModalTitle">
          <UiFrame
            :session-id="canvasModal.sessionId"
            :instance-id="canvasModal.instanceId"
            :title="canvasModalTitle"
            :view-id="canvasModalViewId"
            dismissible
            @dismiss="hideCanvasModal"
            @close="closeCanvasModalInstance"
          />
        </div>
      </UiModal>
      <UiModal v-if="rollbackFailureOpen" @click.self="finishRollbackFailure(false)">
        <div class="modal" role="dialog" aria-modal="true">
          <h2>{{ t("chat.rollbackFailTitle") }}</h2>
          <p>{{ t("chat.rollbackFailBody") }}</p>
          <p>{{ rollbackFailureMessage }}</p>
          <div class="modal-actions">
            <UiButton @click="finishRollbackFailure(false)">{{ t("common.cancel") }}</UiButton>
            <UiButton variant="danger" @click="finishRollbackFailure(true)">{{ t("chat.rollbackFailConfirm") }}</UiButton>
          </div>
        </div>
      </UiModal>
      <UiModal v-if="dirtyRollbackOpen" @click.self="finishDirtyRollback(false)">
        <div class="modal" role="dialog" aria-modal="true">
          <h2>{{ t("dialog.unsavedTitle") }}</h2>
          <p>{{ dirtyRollbackMessage }}</p>
          <div class="modal-actions">
            <UiButton @click="finishDirtyRollback(false)">{{ t("common.cancel") }}</UiButton>
            <UiButton variant="danger" @click="finishDirtyRollback(true)">{{ t("chat.dirtyRollbackContinue") }}</UiButton>
          </div>
        </div>
      </UiModal>
      <ContextMenu
        v-if="tabMenu"
        :x="tabMenu.x"
        :y="tabMenu.y"
        :items="tabMenuItems"
        @select="onTabMenuSelect"
        @close="tabMenu = null"
      />
      <ContextMenu
        v-if="newCanvasMenu"
        fit
        :x="newCanvasMenu.x"
        :y="newCanvasMenu.y"
        :items="newCanvasMenuItems"
        @select="createSessionWithCanvas"
        @close="newCanvasMenu = null"
      />
    </Teleport>
  </div>
</template>
