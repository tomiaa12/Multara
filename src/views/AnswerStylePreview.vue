<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from "vue";
import AssistantMessage from "../components/chat/AssistantMessage.vue";
import AssignmentStack from "../components/chat/AssignmentStack.vue";
import ChatQuestionCarousel from "../components/chat/ChatQuestionCarousel.vue";
import { extractQuestions } from "../components/chat/question-block";
import UserPrompt from "../components/chat/UserPrompt.vue";
import {
  assignmentReplies,
  coveredBridgeIds,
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

const sectionAssignments = computed(() => new Map(sections.value.map((section) => {
  const grouped = assignmentReplies(section.messages, ownerId.value);
  const folded = coveredBridgeIds(section.messages);
  for (const replies of grouped.values()) {
    for (const reply of replies) folded.add(reply.id);
  }
  return [section.id, { grouped, folded }];
})));

const previewAnswers = ref<Record<string, string>>({});
const questionCarousels = ref<Record<string, { focus: () => void }>>({});

function previewQuestions(section: AnswerStyleSection) {
  if (section.questionState !== "pending" || section.id in previewAnswers.value) return null;
  for (const message of section.messages) {
    if (message.role !== "assistant") continue;
    const { questions } = extractQuestions(message.content, { genui: true });
    if (questions.length) return { messageId: message.id, questions };
  }
  return null;
}

function questionState(section: AnswerStyleSection) {
  if (section.id in previewAnswers.value) return previewAnswers.value[section.id] ? "answered" : "skipped";
  return section.questionState ?? null;
}

function registerQuestionCarousel(id: string, instance: unknown) {
  if (instance) questionCarousels.value[id] = instance as { focus: () => void };
  else delete questionCarousels.value[id];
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
            v-else-if="sectionAssignments.get(section.id)?.grouped.has(message.id)"
            :session-id="ANSWER_STYLE_SESSION_ID"
          >
            <AssistantMessage
              :message="message"
              :speaker="speaker(message, section.messages)"
              :running="messageRunning(section, message)"
              :allow-continue="false"
              :hide-speaker="hideSpeaker(section, message, messageIndex)"
              :embed-subtask="embedSubtask(section, message)"
              :question-state="questionState(section)"
              :question-answer="previewAnswers[section.id]"
              :can-answer-question="previewQuestions(section)?.messageId === message.id"
              @focus-question="questionCarousels[section.id]?.focus()"
              :ui-interactive="false"
              in-card
            />
            <AssistantMessage
              v-for="reply in sectionAssignments.get(section.id)?.grouped.get(message.id) ?? []"
              :key="reply.id"
              :message="reply"
              :speaker="speaker(reply, section.messages)"
              :running="messageRunning(section, reply)"
              :allow-continue="false"
              :ui-interactive="false"
              in-card
            />
          </AssignmentStack>
          <AssistantMessage
            v-else-if="!sectionAssignments.get(section.id)?.folded.has(message.id)"
            :message="message"
            :speaker="speaker(message, section.messages)"
            :running="messageRunning(section, message)"
            :allow-continue="false"
            :hide-speaker="hideSpeaker(section, message, messageIndex)"
            :embed-subtask="embedSubtask(section, message)"
            :question-state="questionState(section)"
              :question-answer="previewAnswers[section.id]"
              :can-answer-question="previewQuestions(section)?.messageId === message.id"
              @focus-question="questionCarousels[section.id]?.focus()"
            :ui-interactive="false"
          />
        </template>
        <ChatQuestionCarousel
          v-if="previewQuestions(section)"
          :ref="(instance) => registerQuestionCarousel(section.id, instance)"
          :questions="previewQuestions(section)?.questions ?? []"
          :auto-focus="false"
          @submit="previewAnswers[section.id] = $event"
          @skip="previewAnswers[section.id] = ''"
        />
      </div>
    </section>
  </div>
</template>
