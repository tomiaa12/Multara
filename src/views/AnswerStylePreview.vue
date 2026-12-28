<script setup lang="ts">
import { computed, onUnmounted, watch } from "vue";
import AssistantMessage from "../components/chat/AssistantMessage.vue";
import AssignmentStack from "../components/chat/AssignmentStack.vue";
import UserPrompt from "../components/chat/UserPrompt.vue";
import {
  assignmentReplies,
  coveredBridgeIds,
  foldedAssignmentReplyIds,
  sessionCardOwnerId,
  shouldHideAssistantSpeaker,
  speakerForMessage,
  subtaskEmbedForMessage,
} from "../components/chat/message-speaker";
import type { ChatMessage } from "../domain/types";
import { t } from "../i18n";
import { useAppStore } from "../stores/app";
import {
  ANSWER_STYLE_SESSION_ID,
  answerStyleAgents,
  answerStyleSection,
  answerStyleSections,
  answerStyleSession,
  answerStyleSquad,
  seedAnswerStylePreview,
  type AnswerStyleSection,
} from "./preview-answer-styles";

const props = defineProps<{
  sectionId: string;
}>();

const store = useAppStore();
let restore: (() => void) | null = null;

function ensureSeed() {
  restore = seedAnswerStylePreview(store);
}

watch(() => store.data, ensureSeed, { immediate: true });
onUnmounted(() => {
  restore?.();
  restore = null;
});

const sections = computed(() => {
  if (props.sectionId === "all") return answerStyleSections;
  const section = answerStyleSection(props.sectionId);
  return section ? [section] : answerStyleSections;
});

const ownerId = computed(() => sessionCardOwnerId(answerStyleSession, [answerStyleSquad]));

const leadId = answerStyleAgents[0]!.id;

function speaker(message: ChatMessage, messages: ChatMessage[]) {
  return speakerForMessage(
    message,
    store.data?.agents ?? answerStyleAgents,
    store.data?.squads ?? [answerStyleSquad],
    leadId,
    { messages, session: answerStyleSession },
  );
}

function repliesOf(section: AnswerStyleSection, message: ChatMessage) {
  const grouped = assignmentReplies(section.messages, ownerId.value);
  const hidden = coveredBridgeIds(section.messages);
  return (grouped.get(message.id) ?? []).filter((reply) => !hidden.has(reply.id));
}

function foldedIds(section: AnswerStyleSection) {
  const ids = foldedAssignmentReplyIds(section.messages, ownerId.value);
  for (const id of coveredBridgeIds(section.messages)) ids.add(id);
  return ids;
}

function assignmentMap(section: AnswerStyleSection) {
  return assignmentReplies(section.messages, ownerId.value);
}

function embedSubtask(section: AnswerStyleSection, message: ChatMessage) {
  const index = section.messages.findIndex((item) => item.id === message.id);
  if (index < 0) return null;
  const base = subtaskEmbedForMessage(section.messages, index);
  if (!base) return null;
  const preview = section.embedPreviewById?.[base.id];
  return preview ? { ...base, preview } : base;
}

function hideSpeaker(section: AnswerStyleSection, message: ChatMessage, index: number) {
  return shouldHideAssistantSpeaker(section.messages[index - 1], message);
}

function messageRunning(section: AnswerStyleSection, message: ChatMessage) {
  return Boolean(section.runningIds?.includes(message.id));
}

function targetLabel(message: ChatMessage) {
  if (message.targetType === "squad") return answerStyleSquad.name;
  const agent = answerStyleAgents.find((item) => item.id === message.targetId);
  return agent?.name ?? t("inbox.agentFallback");
}

function targetAvatar(message: ChatMessage) {
  if (message.targetType === "squad") {
    return answerStyleAgents.find((item) => item.id === answerStyleSquad.leaderAgentId)?.avatar ?? "◉";
  }
  return answerStyleAgents.find((item) => item.id === message.targetId)?.avatar ?? "M";
}
</script>

<template>
  <div class="answer-style-preview vs-scroll">
    <section
      v-for="section in sections"
      :id="`answer-style-${section.id}`"
      :key="section.id"
      class="answer-style-section"
    >
      <header class="answer-style-section-head">
        <h2>{{ section.title }}</h2>
        <p>{{ section.when }}</p>
      </header>
      <div class="answer-style-thread shared-chat-panel">
        <template v-for="(message, messageIndex) in section.messages" :key="message.id">
          <UserPrompt
            v-if="message.role === 'user'"
            :message="message"
            :target-label="targetLabel(message)"
            :target-avatar="targetAvatar(message)"
            :allow-target-change="false"
            :enable-replay="false"
            view-only
          />
          <AssignmentStack
            v-else-if="assignmentMap(section).has(message.id)"
            :session-id="ANSWER_STYLE_SESSION_ID"
          >
            <AssistantMessage
              :message="message"
              :speaker="speaker(message, section.messages)"
              :running="messageRunning(section, message)"
              :allow-continue="false"
              :hide-speaker="hideSpeaker(section, message, messageIndex)"
              :embed-subtask="embedSubtask(section, message)"
              :question-state="section.questionState ?? null"
              :ui-interactive="false"
            />
            <AssistantMessage
              v-for="reply in repliesOf(section, message)"
              :key="reply.id"
              :message="reply"
              :speaker="speaker(reply, section.messages)"
              :running="messageRunning(section, reply)"
              :allow-continue="false"
              :ui-interactive="false"
            />
          </AssignmentStack>
          <AssistantMessage
            v-else-if="!foldedIds(section).has(message.id)"
            :message="message"
            :speaker="speaker(message, section.messages)"
            :running="messageRunning(section, message)"
            :allow-continue="false"
            :hide-speaker="hideSpeaker(section, message, messageIndex)"
            :embed-subtask="embedSubtask(section, message)"
            :question-state="section.questionState ?? null"
            :ui-interactive="false"
          />
        </template>
      </div>
    </section>
  </div>
</template>
