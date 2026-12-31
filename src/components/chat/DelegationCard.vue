<script setup lang="ts">
import { computed } from "vue";
import { ArrowRight, ChevronRight, MessagesSquare } from "@lucide/vue";
import AgentAvatar from "../AgentAvatar.vue";
import { t } from "../../i18n";
import type { SessionDelegation } from "../../services/backend";
import { useAppStore } from "../../stores/app";
import { rowUiFlag } from "./row-ui-state";

const props = defineProps<{ item: SessionDelegation }>();

const store = useAppStore();
const expanded = rowUiFlag(() => `delegation:${props.item.sessionId}:${props.item.id}`);
const discussion = computed(() => props.item.kind === "discussion");
const from = computed(() => findAgent(props.item.fromAgentId));
const to = computed(() => findAgent(props.item.toAgentId));
const fromName = computed(() => from.value?.name ?? props.item.fromAgentId);
const toName = computed(() => to.value?.name ?? props.item.toAgentId ?? t("chat.delegation.discussion"));
const routeLabel = computed(() => t("chat.delegation.route", { from: fromName.value, to: toName.value }));
const statusLabel = computed(() => t(`chat.delegation.status.${props.item.status}`));
const nextName = computed(() => findAgent(props.item.nextAgentId)?.name ?? props.item.nextAgentId ?? "");
const speeches = computed(() => (props.item.transcript ?? "")
  .split("\n")
  .map((line) => line.trim())
  .filter(Boolean));

function findAgent(id?: string | null) {
  return store.data?.agents.find((agent) => agent.id === id);
}
</script>

<template>
  <article class="delegation-card">
    <button
      type="button"
      class="delegation-summary"
      :aria-label="`${routeLabel} · ${statusLabel}`"
      :aria-expanded="expanded"
      @click="expanded = !expanded"
    >
      <ChevronRight class="delegation-chevron" :size="14" aria-hidden="true" />
      <strong class="delegation-route" :title="routeLabel">
        <AgentAvatar :value="from?.avatar" :name="fromName" :size="18" :tip="false" aria-hidden="true" />
        <span>{{ fromName }}</span>
        <ArrowRight :size="13" aria-hidden="true" />
        <AgentAvatar v-if="item.toAgentId" :value="to?.avatar" :name="toName" :size="18" :tip="false" aria-hidden="true" />
        <MessagesSquare v-else :size="16" aria-hidden="true" />
        <span>{{ toName }}</span>
      </strong>
      <span class="delegation-status">{{ statusLabel }}</span>
      <span v-if="!expanded && item.brief" class="delegation-preview">{{ item.brief }}</span>
    </button>
    <div v-if="expanded" class="delegation-details">
      <p v-if="item.brief" class="delegation-brief">{{ item.brief }}</p>
      <ol v-if="discussion && speeches.length" class="delegation-speeches">
        <li v-for="(line, index) in speeches" :key="index">{{ line }}</li>
      </ol>
      <p v-if="discussion && nextName" class="delegation-next">
        {{ t("chat.delegation.next", { name: nextName }) }}
      </p>
      <p v-if="item.result && !discussion" class="delegation-result">{{ item.result }}</p>
    </div>
  </article>
</template>
