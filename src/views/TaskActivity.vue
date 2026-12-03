<script setup lang="ts">
import { computed, nextTick, onActivated, onBeforeUnmount, onDeactivated, onMounted, provide, ref, watch } from "vue";
import { vMotion } from "../ui/motion";
import { chatMessagesKey } from "../components/chat/context-usage";
import { ArrowUp, ChevronDown, LoaderCircle, Pencil, Plus, Trash2, X } from "@lucide/vue";
import type { ChatMessage, EditorSelectionContext, MessageAttachmentInput } from "../domain/types";
import AgentAvatar from "../components/AgentAvatar.vue";
import AssistantMessage from "../components/chat/AssistantMessage.vue";
import ChatComposer from "../components/chat/ChatComposer.vue";
import ChatStopButton from "../components/chat/ChatStopButton.vue";
import ReshuffleModal from "../components/chat/ReshuffleModal.vue";
import ChatQuestionCarousel from "../components/chat/ChatQuestionCarousel.vue";
import ComposerPasteImages from "../components/chat/ComposerPasteImages.vue";
import UserPrompt from "../components/chat/UserPrompt.vue";
import { buildChatTargetOptions } from "../components/chat/chat-target-options";
import { extractQuestions } from "../components/chat/question-block";
import { resolveQuestionStates } from "../components/chat/question-state";
import { isGenUiEnabled } from "../components/chat/genui/block";
import { feishuRecipients, formatAgentPrompt, isPastedImage, parseUserPromptNodes, visiblePromptText, type ComposerNode } from "../components/chat/composer-content";
import { lastUnansweredUser } from "../components/chat/unanswered-turn";
import { externalPathChip, workspacePathChip } from "../components/chat/composer-path-chips";
import {
  listIsAtBottom,
  syncStickyUserTurnPush,
} from "../components/chat/chat-scroll";
import { scrollListToMessage } from "../components/chat/scroll-to-message";
import {
  assignmentReplies,
  cardRunningAgentIds,
  foldedAssignmentReplyIds,
  openAssignmentAssigneeIds,
  sessionCardOwnerId,
  shouldHideAssistantSpeaker,
  speakerForMessage,
  subtaskEmbedForMessage,
} from "../components/chat/message-speaker";
import AssignmentStack from "../components/chat/AssignmentStack.vue";
import {
  liveCapacity,
  liveRunMessage,
  pickSessionLiveRun,
  resolveSessionLiveWorkStatus,
  retryItemFromRun,
} from "../components/agent-live-status";
import { latestRetrySignal, liveWorkParts, type RetrySignal } from "../components/chat/timeline-display";
import {
  classifyClipboardEntry,
  type OsDroppedEntry,
  type WorkspaceFileDragPayload,
} from "../components/chat/workspace-file-drag";
import * as backend from "../services/backend";
import * as explorerBackend from "../services/explorer-backend";
import { fileToBase64, PASTED_IMAGE_MAX_BYTES } from "../utils/file-base64";
import { recordComposerRecent } from "../stores/composer-recent-paths";
import { useAppStore } from "../stores/app";
import { useDiffStore } from "../stores/diff";
import { countMessagesFrom, reaskTouchesFiles } from "../stores/reask";
import { confirmRollbackIfDirty, listDirtyEditorPaths } from "../components/workbench/unsaved-editor";
import { t } from "../i18n";
import Codicon from "../components/ui/Codicon.vue";
import { registerComposerFiller } from "../components/chat/ui-outbound";
import { useCanvasStore } from "../stores/canvas";
import { BROWSER_ATTACH_IMAGE, browserImageFile, elementIsShown, type BrowserAttachImageDetail } from "./inbox/browser-chat-attach";

const props = withDefaults(defineProps<{
  sessionId: string;
  agentId: string;
  thread?: boolean;
  /** 任务详情：自管消息滚动，输入框固定在底部（对齐收件箱 thread）。 */
  docked?: boolean;
  historyViewOnly?: boolean;
  hideComposer?: boolean;
  unreadMessageId?: string | null;
}>(), {
  thread: false,
  docked: false,
  historyViewOnly: false,
  hideComposer: false,
  unreadMessageId: null,
});

/** 自管滚动：收件箱 thread 或任务详情 docked。 */
const selfScroll = computed(() => props.thread || props.docked);

const store = useAppStore();
const diffStore = useDiffStore();
const canvas = useCanvasStore();
const activityEl = ref<HTMLElement | null>(null);
const uiContexts = computed(() => (props.historyViewOnly ? [] : canvas.contextsFor(props.sessionId)));
const reaskTarget = ref<{ messageId: string; content: string; attachments: MessageAttachmentInput[] } | null>(null);
const reshuffleOpen = ref(false);
const dirtyRollbackOpen = ref(false);
const dirtyRollbackMessage = ref("");
const restoreNonce = ref(0);
const restoreMessageId = ref("");
let dirtyRollbackResolve: ((allowed: boolean) => void) | null = null;
const logEl = ref<HTMLElement | null>(null);
/** 收件箱 thread：主动上滚后断开跟流，避免回答过程中被拽回底部。 */
const followBottom = ref(true);
let suppressScrollFollow = false;
const composer = ref<{
  clear: () => void;
  focus: () => void;
  insertChip: (item: EditorSelectionContext) => void;
  insertText: (value: string) => void;
  openAttachMenu: (defaultCategory?: string) => void;
  restore: (nodes: ComposerNode[]) => void;
  serialize: () => { text: string; nodes: ComposerNode[]; empty: boolean };
} | null>(null);
const draftEmpty = ref(true);
const pasteError = ref("");
const pastes = ref<Array<MessageAttachmentInput & { previewUrl: string }>>([]);
const contexts = ref<EditorSelectionContext[]>([]);
const emptyNodes: ComposerNode[] = [{ type: "text", value: "" }];
const liveClock = ref(Date.now());
const liveAnchorFallback = ref<number | null>(null);
let liveTimer = 0;
const pageActive = ref(true);

const messages = computed(() => store.messages[props.sessionId] ?? []);
provide(chatMessagesKey, messages);

/** 与 ChatPanel 一致：每轮用户提问 + 后续助手回复包成 message-exchange，便于末轮撑满贴顶。 */
const messageGroups = computed(() => {
  const groups: Array<{ id: string; messages: typeof messages.value }> = [];
  for (const message of messages.value) {
    const current = groups.at(-1);
    if (message.role === "user" || !current) {
      groups.push({ id: message.id, messages: [message] });
    } else {
      current.messages.push(message);
    }
  }
  return groups;
});
const lastGroupId = computed(() => messageGroups.value.at(-1)?.id ?? "");
const session = computed(() => store.data?.sessions.find((item) => item.id === props.sessionId) ?? null);
const agent = computed(() => store.data?.agents.find((item) => item.id === props.agentId));
const projectId = computed(() =>
  session.value?.projectIds?.[0] ?? session.value?.projectId ?? null,
);
const workspaces = computed(() => {
  const all = store.data?.workspaces ?? [];
  const id = projectId.value;
  return id ? all.filter((item) => item.projectId === id) : all;
});
const targetOptions = computed(() =>
  buildChatTargetOptions(
    store.data?.agents ?? [],
    store.data?.squads ?? [],
    (name) => t("chat.squadLabel", { name }),
    store.data?.runtimes ?? [],
  ),
);
const targetValue = computed(() =>
  session.value ? `${session.value.targetType}:${session.value.targetId}` : (props.agentId ? `agent:${props.agentId}` : ""),
);
const targetLabel = computed(() =>
  targetOptions.value.find((option) => option.value === targetValue.value)?.label
    ?? agent.value?.name
    ?? t("common.unassigned"),
);
const targetAvatar = computed(() =>
  targetOptions.value.find((option) => option.value === targetValue.value)?.avatar
    ?? agent.value?.avatar
    ?? "M",
);
const sessionRunning = computed(() =>
  Object.values(store.runStates).some((event) =>
    event.sessionId === props.sessionId
    && (event.status === "queued" || event.status === "running")
    && !event.runId.startsWith("pending:"),
  ),
);
const sessionProcessing = computed(() => store.sessionProcessing(props.sessionId));
const sessionQueue = computed(() =>
  store.queuedMessages
    .map((item, index) => ({ ...item, index }))
    .filter((item) => item.sessionId === props.sessionId),
);
const queueCollapsed = ref(false);
const queueHeld = computed(() => !sessionProcessing.value && store.awaitingAnswer(props.sessionId));

function queuePreview(content: string, names: string[]) {
  return [visiblePromptText(content), names.join("、")].filter(Boolean).join(" · ");
}

function queuePreviewShort(content: string, names: string[]) {
  const full = queuePreview(content, names);
  return full.length > 180 ? `${full.slice(0, 180)}…` : full;
}

function editQueued(index: number) {
  if (!draftEmpty.value || pastes.value.length) {
    pasteError.value = t("chat.composerBlockedEdit");
    return;
  }
  const item = store.takeQueuedMessage(index);
  if (!item) return;
  const nodes = parseUserPromptNodes(item.content);
  composer.value?.restore(nodes.length ? nodes : [{ type: "text", value: item.content }]);
  draftEmpty.value = false;
}
const lastUserMessageId = computed(() => {
  for (let index = messages.value.length - 1; index >= 0; index -= 1) {
    if (messages.value[index]?.role === "user") return messages.value[index]!.id;
  }
  return "";
});
const workingAgents = computed(() => {
  const seen = new Set<string>();
  const agents: Array<{ id: string; name: string; avatar: string }> = [];
  for (const event of Object.values(store.runStates)) {
    if (event.sessionId !== props.sessionId) continue;
    if (event.status !== "queued" && event.status !== "running") continue;
    if (!event.agentId || seen.has(event.agentId)) continue;
    seen.add(event.agentId);
    const found = store.data?.agents.find((item) => item.id === event.agentId);
    agents.push({
      id: event.agentId,
      name: found?.name ?? agent.value?.name ?? t("inbox.agentFallback"),
      avatar: found?.avatar ?? agent.value?.avatar ?? "M",
    });
  }
  if (!agents.length && agent.value) {
    agents.push({ id: agent.value.id, name: agent.value.name, avatar: agent.value.avatar });
  }
  return agents;
});
const currentTurnAssistant = computed(() => {
  const list = messages.value;
  let lastUser = -1;
  for (let index = list.length - 1; index >= 0; index -= 1) {
    if (list[index]?.role === "user") {
      lastUser = index;
      break;
    }
  }
  const afterUser = lastUser >= 0 ? list.slice(lastUser + 1) : list;
  for (let index = afterUser.length - 1; index >= 0; index -= 1) {
    if (afterUser[index]?.role === "assistant") return afterUser[index];
  }
  return null;
});
const liveRunStatus = computed(() => resolveSessionLiveWorkStatus({
  runStates: store.runStates,
  sessionId: props.sessionId,
  processing: sessionProcessing.value,
  capacity: liveCapacity(store.data),
}));
const liveRun = computed(() => pickSessionLiveRun(store.runStates, props.sessionId));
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
const cardOwnerId = computed(() => {
  const session = store.data?.sessions.find((item) => item.id === props.sessionId);
  return sessionCardOwnerId(session, store.data?.squads ?? []) ?? props.agentId;
});
const assignmentReplyMap = computed(() => assignmentReplies(messages.value, cardOwnerId.value));
const foldedReplyIds = computed(() => foldedAssignmentReplyIds(messages.value, cardOwnerId.value));
const cardAssigneeIds = computed(() => openAssignmentAssigneeIds(messages.value, cardOwnerId.value));
const footerWorkingAgents = computed(() =>
  workingAgents.value.filter((item) => !cardAssigneeIds.value.has(item.id)),
);
const showWorking = computed(() =>
  !props.historyViewOnly && sessionProcessing.value && footerWorkingAgents.value.length > 0,
);

function repliesOf(message: ChatMessage) {
  return assignmentReplyMap.value.get(message.id) ?? [];
}

function cardWorking(message: ChatMessage) {
  const replies = repliesOf(message);
  const participants = cardRunningAgentIds(message, replies);
  if (!participants.length) return null;
  const running = Object.values(store.runStates).find((event) =>
    event.sessionId === props.sessionId
    && event.agentId
    && participants.includes(event.agentId)
    && (event.status === "queued" || event.status === "running"),
  );
  if (!running) return null;
  const memberReply = [...replies].reverse().find((item) => item.agentId === running.agentId);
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
watch([sessionProcessing, pageActive], ([active, visible]) => {
  window.clearInterval(liveTimer);
  if (!active) {
    liveAnchorFallback.value = null;
    return;
  }
  if (liveAnchorFallback.value == null) liveAnchorFallback.value = Date.now();
  liveClock.value = Date.now();
  // keep-alive 缓存在后台时不走秒表，回到前台再续上
  if (!visible) return;
  liveTimer = window.setInterval(() => {
    liveClock.value = Date.now();
  }, 1000);
}, { immediate: true });
onActivated(() => {
  pageActive.value = true;
});
onDeactivated(() => {
  pageActive.value = false;
});
onBeforeUnmount(() => {
  detachDetailScroll?.();
  unregisterFiller?.();
  window.removeEventListener(BROWSER_ATTACH_IMAGE, onBrowserAttachImage);
  window.clearInterval(liveTimer);
  for (const image of pastes.value) URL.revokeObjectURL(image.previewUrl);
});
const canSend = computed(() => !draftEmpty.value || pastes.value.length > 0);
const pendingQuestion = computed(() => {
  if (sessionProcessing.value || props.historyViewOnly || !store.awaitingAnswer(props.sessionId)) return null;
  const states = resolveQuestionStates(messages.value, {
    genui: isGenUiEnabled(store.data?.settings),
    dismissedIds: store.dismissedQuestions,
  });
  for (const [id, state] of states) {
    if (state !== "pending") continue;
    const message = messages.value.find((item) => item.id === id);
    if (!message) continue;
    const questions = extractQuestions(message.content, { genui: isGenUiEnabled(store.data?.settings) }).questions;
    return { messageId: id, questions, agentName: agent.value?.name ?? t("inbox.agentFallback") };
  }
  return null;
});

function answerQuestion(text: string) {
  if (!pendingQuestion.value || !text.trim()) return;
  store.send(text, props.sessionId, [], { priority: true });
}

function skipQuestion() {
  if (!pendingQuestion.value) return;
  store.dismissQuestion(pendingQuestion.value.messageId);
}

function speaker(message: ChatMessage) {
  return speakerForMessage(
    message,
    store.data?.agents ?? [],
    store.data?.squads ?? [],
    props.agentId,
    {
      messages: messages.value,
      session: session.value,
    },
  );
}

function subtaskEmbed(message: ChatMessage) {
  const index = messages.value.findIndex((item) => item.id === message.id);
  if (index < 0) return null;
  return subtaskEmbedForMessage(messages.value, index);
}

function hideSpeaker(message: ChatMessage) {
  const index = messages.value.findIndex((item) => item.id === message.id);
  return shouldHideAssistantSpeaker(index > 0 ? messages.value[index - 1] : undefined, message);
}

function messageRunning(message: ChatMessage) {
  if (!message.runId || store.runStates[message.runId]?.status !== "running") return false;
  if (message.content.trim() && message.id !== `run:${message.runId}`) return false;
  return true;
}

function onChange(nodes: ComposerNode[]) {
  draftEmpty.value = !formatAgentPrompt(nodes).trim();
}

async function onTargetChange(value: string) {
  if (props.historyViewOnly) return;
  await store.setSessionTarget(props.sessionId, value);
}

function rememberChip(context: EditorSelectionContext) {
  contexts.value = [...contexts.value, context];
  composer.value?.insertChip(context);
  composer.value?.focus();
  recordComposerRecent("task", {
    path: context.path,
    workspaceId: context.workspaceId,
    isDirectory: context.isDirectory,
  });
}

defineExpose({
  focus: () => composer.value?.focus(),
  insertChip: (context: EditorSelectionContext) => {
    if (props.historyViewOnly || props.hideComposer || !pageActive.value) return;
    rememberChip(context);
  },
});

async function attachFileFromSuggest(file: { workspaceId: string; path: string; isDirectory?: boolean }) {
  if (file.workspaceId) {
    rememberChip(await workspacePathChip(file));
    return;
  }
  const name = file.path.split(/[\\/]/).pop() || file.path;
  const chip = await externalPathChip({ path: file.path, name, isDirectory: Boolean(file.isDirectory) }, workspaces.value);
  if (chip) rememberChip(chip);
}

async function onDropWorkspace(file: WorkspaceFileDragPayload) {
  rememberChip(await workspacePathChip(file));
}

async function onDropOs(entries: OsDroppedEntry[]) {
  for (const entry of entries) {
    if (entry.file?.type.startsWith("image/") && !entry.path) {
      await pasteImages([entry.file]);
      continue;
    }
    const chip = await externalPathChip(entry, workspaces.value);
    if (!chip) {
      pasteError.value = t("chat.noRefFiles");
      continue;
    }
    rememberChip(chip);
  }
}

/** 剪贴板粘贴：与 ChatPanel 一致，图片走附件，路径走 chip。 */
async function pasteOsFiles(entries: OsDroppedEntry[]) {
  if (props.historyViewOnly) return;
  let list = entries;
  if (!list.length) {
    const copied = await explorerBackend.readClipboardFiles().catch(() => []);
    list = copied.map((file) => ({
      path: file.path,
      name: file.name || file.path.split(/[\\/]/).pop() || file.path,
      isDirectory: file.isDirectory,
    }));
  }
  for (const entry of list) {
    const action = classifyClipboardEntry(entry, workspaces.value);
    if (!action) {
      if (!entry.path && !entry.file) pasteError.value = t("chat.noRefFiles");
      continue;
    }
    if (action.kind === "image") {
      await pasteImages([action.file]);
      continue;
    }
    if (action.kind === "chip") {
      rememberChip(await workspacePathChip(action));
      continue;
    }
    const chip = await externalPathChip(
      { path: action.path, name: action.name, isDirectory: action.kind === "folder" },
      workspaces.value,
    );
    if (!chip) {
      pasteError.value = t("chat.noRefFiles");
      continue;
    }
    rememberChip(chip);
  }
}

async function pickFilesOrFolders() {
  const picked = await backend.selectFilesOrFolders();
  for (const item of picked) {
    const name = item.path.split(/[\\/]/).pop() || item.path;
    const chip = await externalPathChip(
      { path: item.path, name, isDirectory: item.isDirectory },
      workspaces.value,
    );
    if (chip) rememberChip(chip);
  }
}

async function pasteImages(files: File[]) {
  pasteError.value = "";
  const room = Math.max(0, 8 - pastes.value.length);
  for (const file of files.slice(0, room)) {
    try {
      if (file.size > PASTED_IMAGE_MAX_BYTES) {
        pasteError.value = t("chat.pasteTooLarge");
        continue;
      }
      const saved = await backend.savePastedAttachment(await fileToBase64(file), file.type || "image/png", file.name || undefined);
      pastes.value.push({ ...saved, previewUrl: URL.createObjectURL(file) });
    } catch (cause) {
      pasteError.value = cause instanceof Error ? cause.message : t("chat.pasteFailed");
    }
  }
}

function removePaste(path: string) {
  const target = pastes.value.find((item) => item.path === path);
  if (target) URL.revokeObjectURL(target.previewUrl);
  pastes.value = pastes.value.filter((item) => item.path !== path);
}

const reaskAfterCount = computed(() =>
  reaskTarget.value ? countMessagesFrom(messages.value, reaskTarget.value.messageId) : 0,
);

function startReask(messageId: string, content: string, attachments: MessageAttachmentInput[]) {
  if (props.historyViewOnly) return;
  reaskTarget.value = { messageId, content, attachments };
  const filesByMessage = diffStore.snapshots.get(props.sessionId) ?? new Map();
  if (!reaskTouchesFiles(messages.value, messageId, filesByMessage)) {
    void confirmReask(false);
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

async function confirmReask(rollback: boolean) {
  const target = reaskTarget.value;
  if (!target) return;
  if (rollback) {
    const allowed = await confirmRollbackIfDirty(listDirtyEditorPaths(), askDirtyRollback);
    if (!allowed) return;
  }
  reshuffleOpen.value = false;
  reaskTarget.value = null;
  await store.reaskFrom(target.messageId, target.content, target.attachments, rollback);
}

function submit() {
  const nodes = composer.value?.serialize().nodes ?? [];
  const text = formatAgentPrompt(
    nodes,
    { directMentions: true, workspaces: workspaces.value },
  ).trim();
  if (!text && !pastes.value.length) return;
  const attachments = pastes.value.map(({ name, path, mimeType, size }) => ({ name, path, mimeType, size }));
  // 有未回答提问时用 priority，否则会被 awaitingAnswer 挡住、不进 run、也不出工作态。
  const recipients = feishuRecipients(nodes).map((item) => ({
    installationId: item.installationId,
    openId: item.openId,
  }));
  store.send(text, props.sessionId, attachments, {
    priority: store.awaitingAnswer(props.sessionId),
    ...(recipients.length ? { feishuRecipients: recipients } : {}),
  });
  for (const image of pastes.value) URL.revokeObjectURL(image.previewUrl);
  pastes.value = [];
  composer.value?.clear();
  draftEmpty.value = true;
}

async function stop() {
  const unanswered = lastUnansweredUser(messages.value);
  if (unanswered) {
    const draft = await store.withdrawUnansweredPrompt(props.sessionId);
    if (draft) {
      const nodes = parseUserPromptNodes(draft.content);
      composer.value?.restore(nodes.length ? nodes : [{ type: "text", value: draft.content }]);
      pastes.value = draft.attachments.flatMap((item, index) => (
        isPastedImage(item)
          ? [{ ...item, previewUrl: draft.previewUrls?.[index] ?? "" }]
          : []
      ));
      draftEmpty.value = !nodes.some((node) => node.type === "chip" || (node.type === "text" && node.value.trim())) && pastes.value.length === 0;
      return;
    }
  }
  void store.stopSessionRuns(props.sessionId);
}

function scrollParentOf(el: HTMLElement): HTMLElement | null {
  let node: HTMLElement | null = el.parentElement;
  while (node && node !== document.documentElement) {
    const { overflowY } = getComputedStyle(node);
    if (overflowY === "auto" || overflowY === "scroll" || overflowY === "overlay") return node;
    node = node.parentElement;
  }
  return null;
}

/** 收件箱 thread 滚自己的列表；任务详情滚整栏（标题、说明、动态在同一个滚动容器里）。 */
function scroller(): HTMLElement | null {
  if (props.thread) return logEl.value;
  if (!props.docked) return null;
  const from = logEl.value ?? activityEl.value;
  if (!from) return null;
  return scrollParentOf(from);
}

function syncUserTurnPush(root: HTMLElement | null = logEl.value) {
  if (!root) return;
  syncStickyUserTurnPush(root, props.thread);
}

function onDockedScroll() {
  if (!selfScroll.value) return;
  const list = scroller();
  if (!list) return;
  if (!suppressScrollFollow) followBottom.value = listIsAtBottom(list);
  syncUserTurnPush(logEl.value ?? list);
}

/** 收件箱：末轮撑满一屏后贴底。任务详情只把整栏滚到底，不把末轮撑成一屏。 */
function pinDockedLastExchange(force = false) {
  const list = scroller();
  if (!list || !selfScroll.value) return;
  if (!force && !followBottom.value) return;
  suppressScrollFollow = true;
  list.scrollTop = list.scrollHeight;
  syncUserTurnPush(logEl.value ?? list);
  requestAnimationFrame(() => {
    requestAnimationFrame(() => {
      suppressScrollFollow = false;
    });
  });
}

function revealDockedScroll(options: {
  force?: boolean;
  fromUserSend?: boolean;
  /** 仅初次展开历史时滚到未读分割线；后续消息增长不得再拽回前面。 */
  preferUnread?: boolean;
} = {}) {
  const list = scroller();
  if (!list || !selfScroll.value) return;
  // 用户刚发送：必须贴最新一轮，不能被未读分割线拽到前几个回答。
  if (options.fromUserSend) {
    followBottom.value = true;
    pinDockedLastExchange(true);
    requestAnimationFrame(() => {
      pinDockedLastExchange();
      requestAnimationFrame(() => pinDockedLastExchange());
    });
    return;
  }
  if (
    options.preferUnread
    && props.unreadMessageId
    && scrollListToMessage(list, props.unreadMessageId)
  ) {
    followBottom.value = false;
    syncUserTurnPush(logEl.value ?? list);
    return;
  }
  if (options.force) followBottom.value = true;
  if (!followBottom.value) {
    syncUserTurnPush(logEl.value ?? list);
    return;
  }
  pinDockedLastExchange(true);
  // 布局算完 min-height 后再贴一次，避免发送瞬间仍停在底部
  requestAnimationFrame(() => {
    pinDockedLastExchange();
    requestAnimationFrame(() => pinDockedLastExchange());
  });
}

function onBrowserAttachImage(event: Event) {
  const detail = (event as CustomEvent<BrowserAttachImageDetail>).detail;
  if (!detail || props.historyViewOnly || detail.sessionId !== props.sessionId) return;
  if (!pageActive.value || !elementIsShown(activityEl.value)) return;
  void pasteImages([browserImageFile(detail)]).then(() => composer.value?.focus());
}

let detachDetailScroll: (() => void) | null = null;

function bindDetailScroll() {
  detachDetailScroll?.();
  detachDetailScroll = null;
  if (!props.docked) return;
  const el = scroller();
  if (!el) return;
  el.addEventListener("scroll", onDockedScroll, { passive: true });
  detachDetailScroll = () => el.removeEventListener("scroll", onDockedScroll);
}

onMounted(() => {
  void store.loadMessages(props.sessionId);
  window.addEventListener(BROWSER_ATTACH_IMAGE, onBrowserAttachImage);
  bindDetailScroll();
});

watch(() => props.sessionId, (sessionId) => {
  followBottom.value = true;
  void store.loadMessages(sessionId);
});

let unregisterFiller: (() => void) | null = null;
watch(
  () => (pageActive.value && !props.historyViewOnly ? props.sessionId : null),
  (sessionId) => {
    unregisterFiller?.();
    unregisterFiller = null;
    if (!sessionId) return;
    unregisterFiller = registerComposerFiller(
      sessionId,
      (text) => {
        if (!draftEmpty.value) return { ok: false, reason: "composer_not_empty" };
        composer.value?.insertText(text);
        composer.value?.focus();
        return { ok: true };
      },
      () => elementIsShown(activityEl.value),
    );
  },
  { immediate: true },
);

/** 任务详情 / 收件箱 thread：正在看时清掉该会话收件箱未读。 */
watch(
  () => (pageActive.value && !props.historyViewOnly ? props.sessionId : null),
  (sessionId, _previous, onCleanup) => {
    if (!sessionId) return;
    const release = store.retainInboxSessionView(sessionId);
    void store.markSessionInboxSeen(sessionId);
    onCleanup(release);
  },
);

watch(
  () => {
    if (!pageActive.value || props.historyViewOnly) return "";
    const item = store.data?.inbox.find((entry) => entry.sessionId === props.sessionId);
    if (!item) return "";
    return `${item.id}:${item.read ? 1 : 0}:${item.unreadCount}:${item.readMessageId ?? ""}`;
  },
  (signature) => {
    if (!signature) return;
    void store.markSessionInboxSeen(props.sessionId);
  },
);

watch(
  () => [props.unreadMessageId, messages.value.length, selfScroll.value] as const,
  async (current, previous) => {
    if (!selfScroll.value) return;
    const lengthBefore = Number(previous?.[1] ?? 0);
    const lengthAfter = Number(current[1] ?? 0);
    const fromUserSend = lengthAfter > lengthBefore
      && messages.value.slice(lengthBefore).some((message) => message.role === "user");
    const historyFilled = lengthBefore === 0 && lengthAfter > 0;
    const initialReveal = !previous || historyFilled;
    await nextTick();
    requestAnimationFrame(() => {
      revealDockedScroll({
        force: initialReveal && !props.unreadMessageId,
        fromUserSend,
        preferUnread: initialReveal && !fromUserSend,
      });
    });
  },
  { immediate: true },
);
</script>

<template>
  <div ref="activityEl" class="task-activity" :class="{ 'is-thread': thread, 'is-docked': docked }">
    <!-- thread 自管滚动；任务详情由外层 .task-issue-main 整栏滚动 -->
    <div
      v-if="messages.length"
      ref="logEl"
      class="task-activity-log"
      :class="{ 'vs-scroll': thread }"
      @scroll.passive="thread ? onDockedScroll : undefined"
    >
      <section
        v-for="group in messageGroups"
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
            <span>{{ t('chat.newMessages') }}</span>
          </div>
          <UserPrompt
            v-if="message.role === 'user'"
            :data-message-id="message.id"
            :message="message"
            :target-label="agent?.name ?? t('inbox.agentFallback')"
            :target-avatar="agent?.avatar ?? 'M'"
            :target-value="agent ? `agent:${agent.id}` : ''"
            :allow-target-change="false"
            :enable-replay="!historyViewOnly"
            :view-only="historyViewOnly"
            :restore-nonce="restoreNonce"
            :restore-message-id="restoreMessageId"
            :running="!historyViewOnly && sessionProcessing && message.id === lastUserMessageId"
            @start-reask="startReask"
            @stop="stop"
          />
          <AssignmentStack v-else-if="assignmentReplyMap.has(message.id)" :working="cardWorking(message)">
            <AssistantMessage
              :data-message-id="message.id"
              :message="message"
              :speaker="speaker(message)"
              :running="messageRunning(message)"
              :allow-continue="false"
              :default-collapse-subagents="thread || historyViewOnly"
              :hide-speaker="hideSpeaker(message)"
              :embed-subtask="subtaskEmbed(message)"
            />
            <AssistantMessage
              v-for="reply in repliesOf(message)"
              :key="reply.id"
              :data-message-id="reply.id"
              :message="reply"
              :speaker="speaker(reply)"
              :running="messageRunning(reply)"
              :allow-continue="false"
              :default-collapse-subagents="thread || historyViewOnly"
              :hide-speaker="false"
            />
          </AssignmentStack>
          <AssistantMessage
            v-else-if="!foldedReplyIds.has(message.id)"
            :data-message-id="message.id"
            :message="message"
            :speaker="speaker(message)"
            :running="messageRunning(message)"
            :allow-continue="false"
            :default-collapse-subagents="thread || historyViewOnly"
            :hide-speaker="hideSpeaker(message)"
            :embed-subtask="subtaskEmbed(message)"
          />
        </template>
        <div
          v-motion="{ enter: 'fade' }"
          v-if="showWorking && group.id === lastGroupId"
          class="assistant-working"
          aria-live="polite"
        >
          <LoaderCircle :size="12" />
          <AgentAvatar
            v-for="item in footerWorkingAgents"
            :key="item.id"
            :value="item.avatar"
            :name="item.name"
            :size="14"
          />
          <span class="assistant-working-lines">
            <span v-for="(line, index) in workingLines" :key="index" class="assistant-working-line">
              <UiShimmerText :text="line.label" rotate />
              <span>· {{ line.elapsed }}</span>
            </span>
          </span>
        </div>
      </section>
    </div>
    <p v-else-if="showWorking" class="task-activity-empty">
      <span class="assistant-working" aria-live="polite">
        <LoaderCircle :size="12" />
        <AgentAvatar
          v-for="item in workingAgents"
          :key="item.id"
          :value="item.avatar"
          :name="item.name"
          :size="14"
        />
        <span class="assistant-working-lines">
          <span v-for="(line, index) in workingLines" :key="index" class="assistant-working-line">
            <UiShimmerText :text="line.label" rotate />
            <span>· {{ line.elapsed }}</span>
          </span>
        </span>
      </span>
    </p>
    <p v-else class="task-activity-empty">{{ t('tasks.activityEmpty') }}</p>
    <div class="task-activity-dock">
    <p v-if="pasteError" class="task-create-error">{{ pasteError }}</p>
    <ChatQuestionCarousel
      v-if="pendingQuestion"
      :key="pendingQuestion.messageId"
      :questions="pendingQuestion.questions"
      :agent-name="pendingQuestion.agentName"
      @submit="answerQuestion"
      @skip="skipQuestion"
    />
    <section
      v-if="!hideComposer && sessionQueue.length"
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
    <ChatComposer
      v-if="!hideComposer"
      ref="composer"
      dictation
      allow-file-picker
      :allow-feishu="!thread && !historyViewOnly"
      recent-place="task"
      :project-id="projectId"
      :placeholder="t('tasks.activityReply')"
      :initial-nodes="emptyNodes"
      :contexts="contexts"
      :target-options="targetOptions"
      :target-value="targetValue"
      :target-label="targetLabel"
      :target-avatar="targetAvatar"
      :allow-target-change="!historyViewOnly"
      :disabled="historyViewOnly || reshuffleOpen || dirtyRollbackOpen"
      :can-send="canSend"
      :mode-session-id="historyViewOnly ? '' : sessionId"
      @change="onChange"
      @submit="submit"
      @paste-image="pasteImages"
      @paste-os-files="pasteOsFiles"
      @target-change="onTargetChange"
      @drop-workspace-file="onDropWorkspace"
      @drop-os-files="onDropOs"
      @pick-files-or-folders="pickFilesOrFolders"
      @attach-file-context="attachFileFromSuggest"
    >
      <ComposerPasteImages
        :images="pastes.map((image) => ({ key: image.path, src: image.previewUrl, name: image.name }))"
        removable
        @remove="removePaste"
      />
      <div v-if="uiContexts.length" class="composer-attachments">
        <div v-for="item in uiContexts" :key="item.id" class="composer-attachment ui-context-chip">
          <Codicon name="inspect" :size="12" />
          <span>{{ t("inbox.browser.contextChip", { title: item.label }) }}</span>
          <UiButton type="button" variant="ghost" size="icon" :tip="t('chat.removeAttachment')" @click="canvas.removeContext(item.sessionId, item.id)">
            <X :size="10" />
          </UiButton>
        </div>
      </div>
      <template #actions>
        <UiButton
          type="button"
          class="icon-button"
          variant="ghost"
          data-composer-attach
          :tip="t('chat.addContext')"
          :disabled="historyViewOnly || reshuffleOpen || dirtyRollbackOpen"
          @click="composer?.openAttachMenu('file')"
        >
          <Plus :size="16" />
        </UiButton>
        <ChatStopButton v-if="sessionRunning && !canSend" @click="stop" />
        <UiButton v-else class="ds-send-button send-button" type="submit" :tip="sessionRunning ? t('chat.enqueue') : t('chat.send')" :disabled="!canSend">
          <ArrowUp :size="16" />
        </UiButton>
      </template>
    </ChatComposer>
    </div>
    <ReshuffleModal
      v-if="reshuffleOpen"
      :after-count="reaskAfterCount"
      @confirm="confirmReask"
      @cancel="cancelReask"
    />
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
  </div>
</template>
