<script setup lang="ts">
// 底栏右下角：没人跑时是「0 个运行中」；有人跑时交给 AgentLiveStatus（头像 + 具体命令）。
import { computed } from "vue";
import { t } from "../i18n";
import { useAppStore } from "../stores/app";
import AgentLiveStatus from "./AgentLiveStatus.vue";
import { collectAllLiveRuns } from "./agent-live-status";

const store = useAppStore();
const sessionIds = computed(() => [
  ...new Set(collectAllLiveRuns(store.runStates).map((run) => run.sessionId)),
]);
</script>

<template>
  <span class="running-status" :class="{ 'is-live': sessionIds.length }" aria-live="polite">
    <AgentLiveStatus
      v-if="sessionIds.length"
      :session-ids="sessionIds"
      :max="3"
      :size="14"
      :dialog-title="t('dashboard.col.workers')"
    />
    <template v-else>
      <i class="ds-dot" />
      {{ t("app.runningCount", { n: 0 }) }}
    </template>
  </span>
</template>

<style scoped>
.running-status {
  display: inline-flex;
  align-items: center;
  gap: var(--spacing-1-5);
  max-width: 220px;
  min-width: 0;
  padding-left: var(--spacing-2);
  color: var(--color-text-tertiary);
}
.running-status.is-live {
  color: var(--color-text-secondary);
}
.running-status :deep(.agent-live-status) {
  max-width: 100%;
}
.running-status :deep(.ds-avatar-stack) {
  flex: none;
}
.running-status :deep(.ds-avatar-stack > * + * .agent-avatar),
.running-status :deep(.ds-avatar-stack > * + * .ds-avatar),
.running-status :deep(.ds-avatar-stack > * + *.ds-avatar-stack-more) {
  box-shadow: 0 0 0 2px var(--color-bg-secondary);
}
.running-status.is-live :deep(.ds-text-shimmer) {
  --ds-shimmer-base: var(--color-text-secondary);
}
</style>
