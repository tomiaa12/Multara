<script setup lang="ts">
import { computed } from "vue";
import { t } from "../../i18n";
import type { SessionDelegation } from "../../services/backend";
import { useAppStore } from "../../stores/app";

const props = defineProps<{
  item: SessionDelegation;
}>();

const emit = defineEmits<{
  cancel: [id: string];
}>();

const store = useAppStore();
const discussion = computed(() => props.item.kind === "discussion");
const fromName = computed(() => agentName(props.item.fromAgentId));
const toName = computed(() => props.item.toAgentId ? agentName(props.item.toAgentId) : t("chat.delegation.discussion"));
const open = computed(() => !["done", "failed", "cancelled"].includes(props.item.status));
const nextName = computed(() => props.item.nextAgentId ? agentName(props.item.nextAgentId) : "");
const speeches = computed(() => (props.item.transcript ?? "")
  .split("\n")
  .map((line) => line.trim())
  .filter(Boolean));

function agentName(id: string) {
  return store.data?.agents.find((agent) => agent.id === id)?.name ?? id;
}
</script>

<template>
  <article class="delegation-card">
    <header>
      <strong>{{ t("chat.delegation.title") }}</strong>
      <span>{{ t(`chat.delegation.status.${item.status}`) }}</span>
    </header>
    <p>{{ t("chat.delegation.route", { from: fromName, to: toName }) }}</p>
    <p class="delegation-brief">{{ item.brief }}</p>
    <ol v-if="discussion && speeches.length" class="delegation-speeches">
      <li v-for="(line, index) in speeches" :key="index">{{ line }}</li>
    </ol>
    <p v-if="discussion && nextName" class="delegation-next">
      {{ t("chat.delegation.next", { name: nextName }) }}
    </p>
    <p v-if="item.result && !discussion" class="delegation-result">{{ item.result }}</p>
    <button v-if="open" type="button" class="delegation-cancel" @click="emit('cancel', item.id)">
      {{ t("chat.delegation.cancel") }}
    </button>
  </article>
</template>

<style scoped>
.delegation-card {
  margin: 8px 0;
  padding: 10px 12px;
  border: 1px solid var(--border, #ddd);
  border-radius: 10px;
}
.delegation-card header {
  display: flex;
  justify-content: space-between;
  gap: 8px;
}
.delegation-brief,
.delegation-result,
.delegation-next {
  white-space: pre-wrap;
}
.delegation-speeches {
  margin: 8px 0 0;
  padding-left: 18px;
  white-space: pre-wrap;
}
.delegation-cancel {
  margin-top: 6px;
}
</style>
