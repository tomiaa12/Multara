<script setup lang="ts">
import AgentLiveStatus from "../AgentLiveStatus.vue";

defineProps<{
  sessionId?: string;
  /** 这张卡片里正在跑的人；空则不画底部状态。 */
  agentId?: string;
}>();
</script>

<template>
  <div class="assignment-stack">
    <slot />
    <div v-if="agentId && sessionId" class="assignment-card-working">
      <AgentLiveStatus
        :session-ids="[sessionId]"
        :only-agent-id="agentId"
        :size="16"
      />
    </div>
  </div>
</template>
