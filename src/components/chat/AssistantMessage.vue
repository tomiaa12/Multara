<script setup lang="ts">
import { skillReport } from "./skill-report";
import { computed, ref } from "vue";
import { vDetailsMotion } from "../../ui/motion";
import { RouterLink } from "vue-router";
import type { ChatMessage, TimelineItem } from "../../domain/types";
import AgentAvatar from "../AgentAvatar.vue";
import AgentLiveStatus from "../AgentLiveStatus.vue";
import { liveAssistantText, stripPingTimeoutNotice } from "../../domain/assistant-text";
import { splitWorkAndReply, timelineElapsedMs } from "./timeline-display";
import {
  assignmentVisibleText,
  isLeaderAssignment,
  isSelfAssignment,
  parseAssignmentSubtask,
  taskIdFromBridgeMessage,
  type AssignmentSubtaskRef,
} from "./message-speaker";
import type { SpeakerInfo } from "./message-speaker";
import CliMessageSource from "./CliMessageSource.vue";
import FailureBubble from "./FailureBubble.vue";
import FeishuSendCards from "./FeishuSendCards.vue";
import MessageFooter from "./MessageFooter.vue";
import ProcessFold from "./ProcessFold.vue";
import RichContent from "./RichContent.vue";
import PlanArtifactCard from "./PlanArtifactCard.vue";
import DelegationCard from "./DelegationCard.vue";
import { delegationForMessage } from "./delegation-message";
import SubtaskReplyEmbed from "./SubtaskReplyEmbed.vue";
import { plansInMessage } from "./plan-state";
import { useAppStore } from "../../stores/app";
import { CONTINUE_ASSIGNMENT } from "../../domain/continue-task";
import { extractQuestions } from "./question-block";
import { GENUI_MAX_BLOCKS, isGenUiEnabled, isMcpAppsEnabled, renderGenUi } from "./genui/block";
import GenUiBlock from "./genui/GenUiBlock.vue";
import { genUiSendingIds, genUiSubmissions, sendGenUiAction } from "./ui-outbound";
import { toolResultUis } from "./genui/tool-ui";
import McpAppFrame from "./McpAppFrame.vue";
import { t } from "../../i18n";
import { messageRunOpen } from "./message-run-state";
import { rowUiFlag } from "./row-ui-state";
import { decideWorkflowGate } from "../../services/backend";
import { runQuickAction, type QuickActionLike } from "./workflow-gate-action";

const props = withDefaults(defineProps<{
  message: ChatMessage;
  speaker?: SpeakerInfo | null;
  duplicateCount?: number;
  running?: boolean;
  allowContinue?: boolean;
  allowFork?: boolean;
  questionState?: "pending" | "answered" | "skipped" | null;
  /** 已回答时，下一条用户消息的正文 */
  questionAnswer?: string;
  canAnswerQuestion?: boolean;
  /** 回看场景（如收件箱）：子代理默认全折叠，只显示摘要 */
  defaultCollapseSubagents?: boolean;
  /** 窄布局：计划卡片只显示标题、摘要和步骤数 */
  compact?: boolean;
  /** 同一 exchange 连续同说话人时隐藏头像行，减少重复 */
  hideSpeaker?: boolean;
  /** 派活后第一条回复下方嵌子任务回复 */
  embedSubtask?: AssignmentSubtaskRef | null;
  /** 界面块能否提交（预览、只读回看时为 false） */
  uiInteractive?: boolean;
  /** 对话卡片内：头像和名字跟回答同一行，不显示页脚 */
  inCard?: boolean;
}>(), {
  allowFork: false,
  compact: false,
  hideSpeaker: false,
  embedSubtask: null,
  uiInteractive: true,
  inCard: false,
});
const emit = defineEmits<{
  "pick-action": [prompt: string];
  "focus-question": [];
}>();
const store = useAppStore();
const runOpen = computed(() =>
  messageRunOpen(props.message.runId ? store.runStates[props.message.runId]?.status : undefined),
);
const cursorRuntime = computed(() => {
  const agent = store.data?.agents.find((item) => item.id === props.message.agentId);
  const runtime = store.data?.runtimes.find((item) => item.id === agent?.runtimeId);
  return runtime?.provider === "cursor" || agent?.runtimeId === "cursor";
});

// 工作流审批：带 action 的快捷操作直接决定 gate，不发聊天消息
const decidedGate = ref(false);
const gateBusy = ref(false);
const gateError = ref("");
const commentPrompt = ref<{ action: QuickActionLike; resolve: (value: string | null) => void } | null>(null);
const commentText = ref("");

function promptComment(action: QuickActionLike) {
  commentText.value = "";
  return new Promise<string | null>((resolve) => {
    commentPrompt.value = { action, resolve };
  });
}

function closeCommentPrompt(value: string | null) {
  const current = commentPrompt.value;
  commentPrompt.value = null;
  current?.resolve(value);
}

async function pickQuickAction(action: QuickActionLike) {
  if (gateBusy.value || decidedGate.value) return;
  gateBusy.value = true;
  gateError.value = "";
  try {
    const result = await runQuickAction(action, {
      promptComment,
      decide: decideWorkflowGate,
      onError: (cause) => {
        gateError.value = cause instanceof Error ? cause.message : String(cause);
      },
    });
    if (result === "not-handled") emit("pick-action", action.prompt);
    else if (result === "done") decidedGate.value = true;
  } finally {
    gateBusy.value = false;
  }
}
// 生成式界面开关：提问别名和界面块渲染都跟它走
const genUiEnabled = computed(() => isGenUiEnabled(store.data?.settings));
const liveText = computed(() => liveAssistantText(props.message.timeline.filter((item) => !item.parentCallId?.trim())));
const turn = computed(() => splitWorkAndReply(props.message.timeline));
const foldElapsedMs = computed(() => props.message.elapsedMs ?? timelineElapsedMs(props.message.timeline));
const rawContent = computed(() => {
  if (props.message.messageKind === "no_response") return "";
  const paragraphs = turn.value.paragraphs;
  const stored = stripPingTimeoutNotice(props.message.content).trim();
  if (!paragraphs.length) return props.message.failureReason ? "" : stored;
  // 旧记录或部分运行时只把最终答复写入 content，时间线上仅有之前的正文。
  if (!props.running && !props.message.failureReason && stored
    && stored !== liveText.value.trim() && !paragraphs.includes(stored)
    && stored !== paragraphs.join("\n\n") && stored !== paragraphs.join("")) {
    return [...paragraphs, stored].join("\n\n");
  }
  return paragraphs.join("\n\n");
});
const hidesAssignment = computed(() => isLeaderAssignment(props.message));
const selfAssignment = computed(() => isSelfAssignment(props.message));
const bridgeTaskId = computed(() => taskIdFromBridgeMessage(props.message));
const extracted = computed(() => extractQuestions(rawContent.value, { genui: genUiEnabled.value }));
const bodyText = computed(() => {
  if (!hidesAssignment.value) return skillReport(extracted.value.body);
  // 有子任务链接时不再复述「请处理子任务…」全文
  if (parseAssignmentSubtask(extracted.value.body || rawContent.value)) return "";
  return assignmentVisibleText(extracted.value.body);
});
const questions = computed(() => extracted.value.questions);
const questionAnswerLines = computed(() =>
  props.questionState === "answered"
    ? (props.questionAnswer ?? "").split("\n").map((line) => line.trim()).filter(Boolean)
    : [],
);
const questionStateLabel = computed(() => {
  if (props.questionState === "answered") return t("chat.questionState.answered");
  if (props.questionState === "skipped") return t("chat.questionState.skipped");
  if (props.questionState === "pending") return t("chat.questionState.pending");
  return "";
});
const plans = computed(() => plansInMessage(store.planStates(props.message.sessionId), props.message.id));
const assignmentSubtask = computed(() =>
  hidesAssignment.value ? parseAssignmentSubtask(rawContent.value) : null,
);
const bridgeSubtask = computed<AssignmentSubtaskRef | null>(() => {
  const id = bridgeTaskId.value;
  if (!id) return null;
  const task = store.data?.tasks.find((item) => item.id === id);
  return { id, title: task?.title || t("chat.assignmentSubtask") };
});
const taskCard = computed(() => assignmentSubtask.value ?? bridgeSubtask.value);
const showsTaskCard = computed(() => Boolean(taskCard.value));
const showsAssignmentMention = computed(() => hidesAssignment.value && !selfAssignment.value && !bridgeTaskId.value);
const assignedTask = computed(() => {
  const id = taskCard.value?.id;
  if (!id) return null;
  return store.data?.tasks.find((item) => item.id === id) ?? null;
});
const assignedAgent = computed(() => {
  const id = assignedTask.value?.agentId || props.message.audienceId || props.speaker?.agentId;
  if (!id) return null;
  return store.data?.agents.find((item) => item.id === id) ?? null;
});
const assignedFallback = computed(() => {
  const agent = assignedAgent.value;
  if (!agent) {
    if (!props.speaker?.audienceName) return [];
    return [{
      key: props.message.audienceId || "assignee",
      name: props.speaker.audienceName,
      image: "",
    }];
  }
  return [{ key: agent.id, name: agent.name, image: agent.avatar }];
});
const assignedSessionIds = computed(() =>
  assignedTask.value?.sessionId ? [assignedTask.value.sessionId] : [],
);
const audienceLabel = computed(() =>
  props.speaker?.audienceName
    ?? assignedAgent.value?.name
    ?? null,
);
const isInternalReply = computed(() =>
  !showsTaskCard.value
  && props.message.messageKind !== "card_note"
  && props.message.audienceType === "agent"
  && Boolean(props.message.audienceId)
  && Boolean(props.message.agentId)
  && !props.message.failureReason,
);
const assignedName = computed(() => assignedFallback.value[0]?.name ?? audienceLabel.value ?? "");
const assignmentIsBlock = computed(() => assignmentText.value.includes("\n"));
/** 派给对方的话：优先用子任务描述，没有再退回标题。 */
const assignmentText = computed(() => {
  const description = assignedTask.value?.description?.trim();
  if (description) return description;
  if (assignmentSubtask.value) return assignmentSubtask.value.title;
  // @ 派活没有子任务：指令正文并排在 @名字 后面
  return bodyText.value.trim();
});
const showSpeaker = computed(() =>
  Boolean(props.speaker)
  && (props.inCard || !props.hideSpeaker)
  && !(props.message.role === "system"
    && (props.message.sourceType === "cli-created" || props.message.sourceType === "cli-result")),
);
const showFooter = computed(() => !props.inCard && !props.running && !runOpen.value);
const cardBodyOpen = rowUiFlag(() => `card-body:${props.message.id}`);
const processOpen = rowUiFlag(() => `process:${props.message.id}`);
const cardBodyLong = computed(() => {
  const text = (props.inCard ? (assignmentText.value || bodyText.value) : "").trim();
  return text.length > 160 || text.split("\n").length > 3;
});
const cardCanExpand = computed(() =>
  Boolean(props.inCard) && (cardBodyLong.value || turn.value.work.length > 0),
);
function onCardReplyClick(event: MouseEvent) {
  if (!cardCanExpand.value) return;
  const target = event.target as HTMLElement | null;
  if (target?.closest("a, button, .assignment-subtask, .process-fold, .card-reply-toggle, .permission-card")) return;
  const next = !(processOpen.value || cardBodyOpen.value);
  if (turn.value.work.length) processOpen.value = next;
  if (cardBodyLong.value) cardBodyOpen.value = next;
}
const delegationCard = computed(() =>
  delegationForMessage(props.message, store.delegations[props.message.sessionId] ?? []),
);

// 生成式界面（实验功能）：正文按 ```multara-ui 切片，界面块原地换成组件。关闭时整段仍按 Markdown 渲染。
// 给负责人的回执也要换：否则表格会留在 mention-line 里变成代码块。
const genUiSegments = computed(() => {
  if (!genUiEnabled.value) return null;
  const { segments } = renderGenUi(bodyText.value, Boolean(props.running));
  return segments.some((segment) => segment.kind !== "md") ? segments : null;
});
// 受众在开跑时就写上，只为把气泡收进派活卡片。@ 要等有回复再画，思考阶段正文还是空的。
const internalReplyReady = computed(() =>
  Boolean(bodyText.value.trim())
  || Boolean(genUiSegments.value)
  || questions.value.length > 0
  || extracted.value.streaming,
);
const genUiSubmitted = computed(() =>
  genUiSegments.value
    ? genUiSubmissions(store.messages[props.message.sessionId] ?? [], props.message.id)
    : new Map(),
);
/** 生成式界面开关打开时，`multara ... --ui` 的工具结果在正文下方显示成界面块 */
const toolUis = computed(() => (genUiEnabled.value ? toolResultUis(props.message.timeline) : []));
/** MCP Apps：MCP 工具调用（mcp__<server>__<tool>）；有没有界面由 McpAppFrame 自己去问 */
const mcpAppsOn = computed(() => isMcpAppsEnabled(store.data?.settings));
const mcpCalls = computed(() => {
  if (!mcpAppsOn.value) return [];
  const results = new Map<string, TimelineItem>();
  for (const item of props.message.timeline) {
    if (item.eventType === "tool_result" && item.callId) results.set(item.callId, item);
  }
  return props.message.timeline
    .filter((item) => item.eventType === "tool_use" && item.callId && item.tool?.startsWith("mcp__"))
    .map((use) => ({ use, result: results.get(use.callId as string) ?? null }));
});
/**
 * 点了、还在发送队列里的块：点击后立即置灰，防止连点发多条。
 * 从队列推出来而不是另存：发送成功后乐观消息接手（变成已提交），失败时出队，按钮自动恢复。
 */
const footerText = computed(() => [
  bodyText.value.trim(),
  ...questions.value.map((question) => [
    question.question,
    ...question.options.map((option) => `- ${option.label}`),
  ].join("\n")),
  ...plans.value.map((entry) => entry.artifact.markdown),
  ...toolUis.value.map((tool) => [
    tool.command,
    JSON.stringify(tool.spec, null, 2),
  ].join("\n")),
  props.message.failureReason ? (props.message.content || t("chat.runFailedSummary")) : "",
  props.message.failureReason,
  props.message.messageKind === "no_response" ? (props.message.content || t("chat.runNoText")) : "",
].filter(Boolean).join("\n\n"));
const genUiSending = computed(() => genUiSendingIds(store.queuedMessages, props.message.id));
const genUiBusy = computed(() => Boolean(props.running) || store.sessionProcessing(props.message.sessionId));
const genUiDisabled = computed(() => !props.uiInteractive || genUiBusy.value);
const genUiDisabledReason = computed(() =>
  !props.uiInteractive ? t("genui.readonly") : genUiBusy.value ? t("genui.busy") : "",
);

function onGenUiAction(payload: { blockId: string; type: string; title?: string; action: string; values?: unknown }) {
  if (genUiDisabled.value || genUiSending.value.has(payload.blockId) || genUiSubmitted.value.has(payload.blockId)) return;
  sendGenUiAction(
    // priority：上方若还有没回答的提问，排队会停住；界面块提交本身就是用户的回答
    (content, sessionId, attachments, options) => store.send(content, sessionId, attachments, { ...options, priority: true }),
    { sessionId: props.message.sessionId, messageId: props.message.id, agentId: props.message.agentId, ...payload },
  );
}
const isInternal = computed(() =>
  Boolean(props.speaker?.internal) || hidesAssignment.value,
);
const isChannelOutbound = computed(() => props.message.messageKind === "channel_outbound");
const outboundRecipient = computed(() => {
  const label = props.message.sourceMeta?.recipientLabel;
  return typeof label === "string" ? label.trim() : "";
});
</script>

<template>
  <!-- 派单卡片跟在当时那条时间线消息上，宽度跟普通回复同一列 -->
  <article
    v-if="delegationCard && !inCard"
    class="chat-turn assistant-turn"
  >
    <DelegationCard
      :item="delegationCard"
    />
    <MessageFooter
      v-if="!running && !runOpen"
      :content="message.content"
      :show-copy="Boolean(message.content.trim())"
      :created-at="message.createdAt"
      :session-id="message.sessionId"
      :message-id="message.id"
      :allow-fork="allowFork"
    />
  </article>

  <!-- 派活：A 头像 + @B + 子任务链接，与小队内部互 @ 同一套对话样式 -->
  <article
    v-else-if="showsTaskCard"
    class="chat-turn assistant-turn internal assignment-turn"
    :class="{ 'card-reply': inCard, 'is-expandable': cardCanExpand }"
    @click="onCardReplyClick"
  >
    <div v-if="showSpeaker" class="speaker-row">
      <AgentAvatar
        class="assistant-avatar"
        :class="speaker?.roleKind"
        :value="speaker?.avatar"
        :name="speaker?.name"
        :size="inCard ? 18 : 22"
      />
      <div class="speaker-meta">
        <b>{{ speaker?.name }}</b>
        <span v-if="!inCard" class="speaker-pill" :class="speaker?.roleKind">{{ speaker?.roleLabel }}</span>
      </div>
    </div>
    <template v-if="inCard">
      <div
        v-if="showsAssignmentMention"
        class="card-reply-body mention-line"
        :class="{ 'is-clamped': cardBodyLong && !cardBodyOpen }"
      ><span class="at-name">@{{ assignedName }}</span>{{ assignmentText }}</div>
    </template>
    <template v-else>
      <div v-if="showsAssignmentMention" class="mention-line">
        <span class="at-name">@{{ assignedName }}</span>
        <span v-if="assignmentText && !assignmentIsBlock" class="assignment-instruction">{{ assignmentText }}</span>
      </div>
      <RichContent v-if="showsAssignmentMention && assignmentText && assignmentIsBlock" class="assignment-body" :content="assignmentText" />
    </template>
    <button
      v-if="inCard && cardBodyLong"
      type="button"
      class="card-reply-toggle"
      :aria-expanded="cardBodyOpen"
      @click="cardBodyOpen = !cardBodyOpen"
    >{{ cardBodyOpen ? t("chat.card.collapseReply") : t("chat.card.expandReply") }}</button>
    <RouterLink
      v-if="taskCard"
      class="assignment-subtask"
      :to="`/tasks/${taskCard.id}`"
    >
      <span class="assignment-subtask-kicker">{{ t("chat.assignmentSubtask") }}</span>
      <span class="assignment-subtask-title">{{ taskCard.title }}</span>
      <AgentLiveStatus
        v-if="assignedFallback.length || assignedSessionIds.length"
        class="assignment-subtask-status"
        :session-ids="assignedSessionIds"
        :fallback="assignedFallback"
        show-name
        stage-only
        :size="16"
        :dialog-title="taskCard.title"
      />
    </RouterLink>
    <MessageFooter
      v-if="showFooter"
      :content="[assignmentText, taskCard?.title].filter(Boolean).join('\n')"
      :created-at="message.createdAt"
      :session-id="message.sessionId"
      :message-id="message.id"
      :allow-fork="allowFork"
    />
  </article>

  <article
    v-else
    class="chat-turn assistant-turn"
    :class="{ internal: isInternal && !inCard, 'card-reply': inCard, 'is-expandable': cardCanExpand, 'is-answer-to-user': !isInternal && !inCard && message.role === 'assistant' && !isChannelOutbound }"
    @click="onCardReplyClick"
  >
    <div v-if="showSpeaker && !inCard && isChannelOutbound" class="speaker-row">
      <AgentAvatar
        class="assistant-avatar"
        :class="speaker?.roleKind"
        :value="speaker?.avatar"
        :name="speaker?.name"
        :size="22"
      />
      <div class="speaker-meta outbound-speaker">
        <b>{{ speaker?.name }}</b>
        <span v-if="outboundRecipient" class="outbound-to">{{ t("chat.feishu.sentTo", { name: outboundRecipient }) }}</span>
      </div>
    </div>
    <div v-else-if="showSpeaker" class="speaker-row">
      <AgentAvatar
        class="assistant-avatar"
        :class="speaker?.roleKind"
        :value="speaker?.avatar"
        :name="speaker?.name"
        :size="inCard ? 18 : 22"
      />
      <div class="speaker-meta">
        <b>{{ speaker?.name }}</b>
        <span v-if="!inCard" class="speaker-pill" :class="speaker?.roleKind">{{ speaker?.roleLabel }}</span>
      </div>
    </div>
    <ProcessFold
      :items="turn.work"
      :running="running"
      :elapsed-ms="foldElapsedMs"
      :run-id="message.runId"
      :message-id="message.id"
      :default-collapse-subagents="inCard || defaultCollapseSubagents"
    />
    <div
      v-if="inCard && (internalReplyReady || bodyText.trim())"
      class="card-reply-body reply-text"
      :class="{ 'is-clamped': cardBodyLong && !cardBodyOpen }"
    >
      <span v-if="audienceLabel && isInternalReply" class="at-name">@{{ audienceLabel }}</span>
      <template v-if="genUiSegments">
        <template v-for="(segment, index) in genUiSegments" :key="segment.kind === 'md' ? `card-md-${index}` : `card-ui-${segment.index}`">
          <RichContent v-if="segment.kind === 'md'" v-show="segment.text.trim()" :content="segment.text" />
          <GenUiBlock
            v-else
            :segment="segment"
            :message-id="message.id"
            :state-id="message.runId || message.id"
            :over-limit="segment.index >= GENUI_MAX_BLOCKS"
            :submissions="genUiSubmitted"
            :sending="genUiSending"
            :disabled="genUiDisabled"
            :disabled-reason="genUiDisabledReason"
            :session-id="uiInteractive ? message.sessionId : undefined"
            @action="onGenUiAction"
          />
        </template>
      </template>
      <RichContent v-else-if="bodyText.trim()" :content="bodyText" />
    </div>
    <button
      v-if="inCard && cardBodyLong"
      type="button"
      class="card-reply-toggle"
      :aria-expanded="cardBodyOpen"
      @click="cardBodyOpen = !cardBodyOpen"
    >{{ cardBodyOpen ? t("chat.card.collapseReply") : t("chat.card.expandReply") }}</button>
    <div v-if="!inCard && isInternalReply && internalReplyReady" class="mention-line reply-text">
      <span v-if="audienceLabel" class="at-name">@{{ audienceLabel }}</span>
      <template v-if="genUiSegments">
        <template v-for="(segment, index) in genUiSegments" :key="segment.kind === 'md' ? `reply-md-${index}` : `reply-ui-${segment.index}`">
          <RichContent v-if="segment.kind === 'md'" v-show="segment.text.trim()" :content="segment.text" />
          <GenUiBlock
            v-else
            :segment="segment"
            :message-id="message.id"
            :state-id="message.runId || message.id"
            :over-limit="segment.index >= GENUI_MAX_BLOCKS"
            :submissions="genUiSubmitted"
            :sending="genUiSending"
            :disabled="genUiDisabled"
            :disabled-reason="genUiDisabledReason"
            :session-id="uiInteractive ? message.sessionId : undefined"
            @action="onGenUiAction"
          />
        </template>
      </template>
      <RichContent v-else-if="bodyText.trim()" :content="bodyText" />
    </div>
    <div class="assistant-main">
      <template v-if="genUiSegments && !isInternalReply && !inCard">
        <template v-for="(segment, index) in genUiSegments" :key="segment.kind === 'md' ? `md-${index}` : `ui-${segment.index}`">
          <RichContent v-if="segment.kind === 'md'" v-show="segment.text.trim()" :content="segment.text" />
          <GenUiBlock
            v-else
            :segment="segment"
            :message-id="message.id"
            :state-id="message.runId || message.id"
            :over-limit="segment.index >= GENUI_MAX_BLOCKS"
            :submissions="genUiSubmitted"
            :sending="genUiSending"
            :disabled="genUiDisabled"
            :disabled-reason="genUiDisabledReason"
            :session-id="uiInteractive ? message.sessionId : undefined"
            @action="onGenUiAction"
          />
        </template>
      </template>
      <RichContent v-else-if="bodyText.trim() && !isInternalReply && !inCard" :content="bodyText" />
      <FailureBubble
        v-if="message.failureReason"
        :message="message"
        :duplicate-count="duplicateCount"
        :allow-continue="allowContinue && !running"
        :cursor-runtime="cursorRuntime"
        @continue="emit('pick-action', CONTINUE_ASSIGNMENT)"
      />
      <div v-else-if="message.messageKind === 'no_response'" class="empty-answer">
        {{ message.content || t("chat.runNoText") }}
      </div>
      <details
        v-for="(tool, index) in toolUis"
        :key="tool.callId"
        v-details-motion
        class="tool-ui"
        open
      >
        <summary class="tool-ui-source" :title="tool.command">
          <span>{{ t("chat.toolResult") }}</span>
          <code>{{ tool.command }}</code>
        </summary>
        <GenUiBlock
          :segment="{ kind: 'ui', index: 100 + index, raw: tool.raw, source: tool.raw, specs: [tool.spec] }"
          :message-id="message.id"
          :state-id="`${message.runId || message.id}-tool`"
          :disabled="true"
          :disabled-reason="t('genui.readonly')"
        />
        <details v-details-motion class="tool-ui-raw">
          <summary>{{ t("genui.viewRawOutput") }}</summary>
          <pre><code>{{ tool.raw }}</code></pre>
        </details>
      </details>
      <McpAppFrame
        v-for="call in mcpCalls"
        :key="call.use.callId ?? call.use.seq"
        :session-id="message.sessionId"
        :tool-use="call.use"
        :tool-result="call.result"
      />
      <FeishuSendCards
        v-if="message.feishuSends?.length"
        :sends="message.feishuSends"
        :session-id="message.sessionId"
      />
      <SubtaskReplyEmbed v-if="embedSubtask" :subtask="embedSubtask" />
      <PlanArtifactCard
        v-for="entry in plans"
        :key="entry.key"
        :entry="entry"
        :compact="compact"
        :interactive="uiInteractive"
        :session-id="message.sessionId"
      />
      <p v-if="running && extracted.streaming" class="question-summary-pending">{{ t("chat.questionPreparing") }}</p>
      <div v-else-if="questions.length && !running" class="question-summary" :class="questionState ?? ''">
        <template v-if="questionAnswerLines.length">
          <span v-for="(line, index) in questionAnswerLines" :key="index" class="question-summary-q">{{ line }}</span>
        </template>
        <template v-else>
          <div v-for="question in questions" :key="question.id" class="question-summary-item">
            <span class="question-summary-q">{{ question.question }}</span>
            <span v-if="questionState !== 'answered' && question.options.length" class="question-summary-options">
              {{ question.options.map((option) => option.label).join(" / ") }}
            </span>
          </div>
          <UiButton v-if="canAnswerQuestion" size="small" variant="primary" @click="emit('focus-question')">
            {{ t("chat.question.open") }}
          </UiButton>
          <span v-else-if="questionStateLabel" class="question-summary-state">{{ questionStateLabel }}</span>
        </template>
      </div>
      <CliMessageSource
        v-if="message.sourceType === 'cli-created' || message.sourceType === 'cli-result'"
        :message="message"
      />
      <div v-if="message.quickActions.length && !running && !runOpen" class="quick-actions">
        <UiButton
          v-for="action in message.quickActions"
          :key="action.label"
          :class="{ primary: action.primary }"
          type="button"
          :disabled="Boolean(action.action) && (gateBusy || decidedGate)"
          @click="pickQuickAction(action)"
        >{{ action.label }}</UiButton>
        <span v-if="gateError" class="quick-action-error">{{ gateError }}</span>
      </div>
      <MessageFooter
        v-if="showFooter"
        :content="footerText"
        :show-copy="Boolean(footerText)"
        :created-at="message.createdAt"
        :elapsed-ms="turn.work.length ? null : message.elapsedMs"
        :session-id="message.sessionId"
        :message-id="message.id"
        :allow-fork="allowFork"
      />
      <UiModal v-if="commentPrompt" @click.self="closeCommentPrompt(null)" @close="closeCommentPrompt(null)">
        <form class="modal" @submit.prevent="closeCommentPrompt(commentText)">
          <h2>{{ commentPrompt.action.label }}</h2>
          <label>
            {{ t("workflow.prompt.commentLabel") }}
            <UiTextarea v-model="commentText" rows="4" required autofocus :placeholder="t('workflow.prompt.commentPlaceholder')" />
          </label>
          <div class="modal-actions">
            <UiButton @click="closeCommentPrompt(null)">{{ t("common.cancel") }}</UiButton>
            <UiButton type="submit" variant="primary" :disabled="!commentText.trim()">{{ t("workflow.prompt.submit") }}</UiButton>
          </div>
        </form>
      </UiModal>
    </div>
  </article>
</template>

<style scoped>
.quick-action-error {
  align-self: center;
  font-size: var(--font-size-sm);
  color: var(--color-error);
}
</style>
