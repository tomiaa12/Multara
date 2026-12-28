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
      <div class="delegation-card-actions">
        <span>{{ t(`chat.delegation.status.${item.status}`) }}</span>
        <UiButton
          v-if="open"
          type="button"
          variant="ghost"
          size="small"
          class="delegation-cancel"
          @click="emit('cancel', item.id)"
        >{{ t("chat.delegation.cancel") }}</UiButton>
      </div>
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
  </article>
</template>
