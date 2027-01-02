<script setup lang="ts">
import { computed } from "vue";
import ChatPanel from "../../components/ChatPanel.vue";
import type { ChatMessage } from "../../domain/types";
import { tt } from "./words";
import type { Run } from "./runner";

const props = defineProps<{
  runId: string;
  agentId: string;
  agentName: string;
  avatar?: string;
  createdAt: string;
  goal: string;
  run: Run;
}>();

const busy = computed(() => !props.run.end && !props.run.error);
const phase = computed(() => {
  const r = props.run;
  if (r.status !== "运行中") return tt(r.status);
  if (r.turns?.length) return tt("智能体测试中");
  if (r.steps.length) return tt("正在执行步骤");
  return r.device === "web" ? tt("正在打开网页") : tt("正在打开应用");
});
const messages = computed(() =>
  (["user", "assistant"] as const).map(
    (role, index): ChatMessage => ({
      id: `${props.runId}:${index}`,
      sessionId: "preview",
      role,
      content: role === "user"
        ? [props.run.plan.target, props.goal].join("\n")
        : props.run.turns?.find(t => t.role === "assistant")?.content || props.run.report ||
          (props.run.timeline?.length ? "" : phase.value),
      runId: null,
      agentId: role === "assistant" ? props.agentId : null,
      targetType: "agent",
      targetId: props.agentId,
      failureReason: role === "assistant" ? props.run.error || null : null,
      elapsedMs: role === "assistant" && props.run.end
        ? Math.max(0, props.run.end - (props.run.started || props.run.time))
        : null,
      messageKind: "message",
      quickActions: [],
      timeline: role === "assistant" ? [...(props.run.timeline || [])] : [],
      attachments: [],
      createdAt: props.createdAt,
    }),
  ),
);
</script>

<template>
  <aside class="testing-chat">
    <header><strong :title="agentName">{{ agentName }}</strong><span role="status">{{ phase }}</span></header>
    <ChatPanel
      :key="runId"
      class="testing-thread"
      embedded
      compact
      preview
      :preview-busy="busy"
      history-view-only
      hide-composer
      :show-editing-bar="false"
      :allow-target-change="false"
      :attentive="false"
      :preview-messages="messages"
      :preview-session-title="agentName"
      :preview-avatar="avatar"
    />
  </aside>
</template>

<style scoped>
.testing-chat {
  width: clamp(360px, 30%, 560px);
  min-width: 0;
  overflow-x: hidden;
  flex: none;
  min-height: 0;
  display: flex;
  flex-direction: column;
  border-left: 1px solid var(--color-border);
  background: var(--color-bg);
}
.testing-chat > header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 10px 14px;
  border-bottom: 1px solid var(--color-border);
  font-size: var(--font-size-sm);
  color: var(--color-text-secondary);
}
.testing-chat > header strong {
  max-width: min(65%, 240px);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.testing-thread {
  flex: 1 1 0;
  min-height: 0;
  height: auto;
}
.testing-chat :deep(.shared-chat-panel) {
  grid-template-rows: minmax(0, 1fr);
}
.testing-chat :deep(.shared-chat-panel > .chat-surface) {
  min-height: 0;
  height: 100%;
}
</style>
