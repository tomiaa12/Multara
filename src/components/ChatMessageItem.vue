<script setup lang="ts">
import { computed } from "vue";
import type { ChatMessage, MessageAttachmentInput } from "../domain/types";
import AssistantMessage from "./chat/AssistantMessage.vue";
import {
  channelSourceLabel,
  sentTargetForMessage,
  speakerForMessage,
  type AssignmentSubtaskRef,
} from "./chat/message-speaker";
import UserPrompt from "./chat/UserPrompt.vue";
import { useAppStore } from "../stores/app";
import { t } from "../i18n";
import type { SelectOption } from "./ui/select-types";

const props = withDefaults(defineProps<{
  message: ChatMessage;
  duplicateCount?: number;
  running?: boolean;
  targetLabel?: string;
  targetAvatar?: string;
  targetValue?: string;
  targetOptions?: SelectOption<string>[];
  allowTargetChange?: boolean;
  enableReplay?: boolean;
  viewOnly?: boolean;
  allowContinue?: boolean;
  /** 仅右下角气泡 / 工作台展示消息 fork */
  allowFork?: boolean;
  restoreNonce?: number;
  restoreMessageId?: string;
  turnRunning?: boolean;
  questionState?: "pending" | "answered" | "skipped" | null;
  questionAnswer?: string;
  canAnswerQuestion?: boolean;
  defaultCollapseSubagents?: boolean;
  /** 窄布局（右下角气泡）：计划卡片只显示摘要 */
  compact?: boolean;
  /** 连续同说话人时隐藏头像行 */
  hideSpeaker?: boolean;
  /** 派活后第一条回复下方嵌子任务回复 */
  embedSubtask?: AssignmentSubtaskRef | null;
  /** 消息里的界面块能否提交（预览、只读回看时为 false） */
  uiInteractive?: boolean;
  /** 对话卡片内的紧凑回答行 */
  inCard?: boolean;
}>(), {
  uiInteractive: true,
  questionState: null,
  defaultCollapseSubagents: false,
  compact: false,
  hideSpeaker: false,
  embedSubtask: null,
  inCard: false,
  duplicateCount: 1,
  targetLabel: "智能体",
  targetAvatar: "M",
  targetValue: "",
  targetOptions: () => [],
  allowTargetChange: true,
  enableReplay: true,
  viewOnly: false,
  allowContinue: true,
  allowFork: false,
  restoreNonce: 0,
  restoreMessageId: "",
  turnRunning: false,
});
const emit = defineEmits<{
  "start-reask": [messageId: string, content: string, attachments: MessageAttachmentInput[]];
  "target-change": [value: string];
  "pick-action": [prompt: string];
  "focus-question": [];
  stop: [];
}>();

const store = useAppStore();
const sessionMessages = computed(() => store.messages[props.message.sessionId] ?? []);
const messageSession = computed(() =>
  store.data?.sessions.find((item) => item.id === props.message.sessionId) ?? store.activeSession,
);
const speaker = computed(() =>
  speakerForMessage(
    props.message,
    store.data?.agents ?? [],
    store.data?.squads ?? [],
    undefined,
    { messages: sessionMessages.value, session: messageSession.value },
  ),
);
const sentTarget = computed(() =>
  sentTargetForMessage(
    props.message,
    store.data?.agents ?? [],
    store.data?.squads ?? [],
    messageSession.value,
  ),
);

const channelSource = computed(() => {
  if (
    !props.message.sourceType
    || ["plan_action", "cli", "cli-result"].includes(props.message.sourceType)
  ) return "";
  const meta = (props.message.sourceMeta ?? {}) as Record<string, unknown>;
  const device = String(meta.deviceName ?? "").trim();
  if (device) return t("remote.fromDevice", { device });
  if (props.message.sourceType === "genui") return t("genui.fromUi");
  const channel = channelSourceLabel(props.message.sourceType);
  const sender = String(meta.senderName ?? meta.senderId ?? "").trim();
  return sender ? t("chat.fromChannel", { channel, sender }) : channel;
});

function startReask(
  messageId: string,
  content: string,
  attachments: MessageAttachmentInput[],
) {
  emit("start-reask", messageId, content, attachments);
}
</script>

<template>
  <!-- display:contents：避免包一层矮 div，否则 .user-turn sticky 的父级和自身一样高，永远粘不住 -->
  <div v-if="message.role === 'user'" class="message-user-slot">
    <UserPrompt
      :message="message"
      :target-label="sentTarget?.label ?? targetLabel"
      :target-avatar="sentTarget?.avatar ?? targetAvatar"
      :target-value="sentTarget?.value ?? targetValue"
      :target-options="targetOptions"
      :allow-target-change="false"
      :enable-replay="enableReplay && !viewOnly"
      :view-only="viewOnly"
      :restore-nonce="restoreNonce"
      :restore-message-id="restoreMessageId"
      :running="turnRunning"
      @start-reask="startReask"
      @stop="emit('stop')"
      @target-change="emit('target-change', $event)"
    >
      <template v-if="channelSource" #source>
        <div class="channel-message-source">{{ channelSource }}</div>
      </template>
    </UserPrompt>
  </div>
  <AssistantMessage
    v-else
    :message="message"
    :speaker="speaker"
    :duplicate-count="duplicateCount"
    :running="running"
    :allow-continue="allowContinue"
    :allow-fork="allowFork"
    :question-state="questionState"
    :question-answer="questionAnswer"
    :can-answer-question="canAnswerQuestion"
    :default-collapse-subagents="defaultCollapseSubagents"
    :compact="compact"
    :hide-speaker="hideSpeaker"
    :embed-subtask="embedSubtask"
    :ui-interactive="uiInteractive"
    :in-card="inCard"
    @pick-action="emit('pick-action', $event)"
    @focus-question="emit('focus-question')"
  />
</template>

<style scoped>
.message-user-slot {
  display: contents;
}
.channel-message-source {
  margin: 0 0 4px;
  font-size: 12px;
  line-height: 1.4;
  color: var(--color-text-tertiary);
  overflow-wrap: anywhere;
}
</style>
