<script setup lang="ts">
import { computed, inject } from "vue";
import { routerKey } from "vue-router";
import type { ChatMessage } from "../../domain/types";
import { useAppStore } from "../../stores/app";
import { t } from "../../i18n";

const props = defineProps<{ message: ChatMessage }>();
const store = useAppStore();
const router = inject(routerKey, null);

const meta = computed(() => props.message.sourceMeta ?? {});
const linkedId = computed(() => {
  const value = props.message.sourceType === "cli" ? meta.value.sourceSessionId : meta.value.sessionId;
  return typeof value === "string" ? value : "";
});
const linked = computed(() => store.data?.sessions.find((item) => item.id === linkedId.value));
const linkedTask = computed(() => store.data?.tasks.find((item) => item.sessionId === linkedId.value));

const label = computed(() => {
  if (props.message.sourceType === "cli-result") return t("chat.cli.result");
  if (props.message.sourceType === "cli-created") return "";
  const sender = typeof meta.value.senderName === "string" ? meta.value.senderName.trim() : "";
  return sender ? t("chat.cli.fromAgent", { name: sender }) : t("chat.cli.fromTerminal");
});

async function openLinked() {
  const target = linked.value;
  if (!target) return;
  if (linkedTask.value) {
    if (router) await router.push(`/tasks/${linkedTask.value.id}`);
    return;
  }
  const projectId = target.projectId;
  if (router && projectId) {
    const path = `/projects/${projectId}`;
    if (router.currentRoute.value.path !== path) {
      const failure = await router.push(path);
      if (failure) return;
    }
  }
  store.addOpenSessionTab(projectId, target.id);
  await store.selectSession(target.id);
}
</script>

<template>
  <div class="cli-message-source">
    <span v-if="label">{{ label }}</span>
    <button
      v-if="linked"
      type="button"
      class="cli-message-link"
      :title="linked.title"
      @click.stop="openLinked"
    >
      {{ t("chat.cli.open", { title: linked.title }) }}
    </button>
  </div>
</template>

<style scoped>
.cli-message-source {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 4px 8px;
  margin: 0 0 4px;
  font-size: 12px;
  line-height: 1.4;
  color: var(--color-text-tertiary);
  overflow-wrap: anywhere;
}
.cli-message-link {
  max-width: 100%;
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--color-text-secondary, var(--color-text-tertiary));
  font: inherit;
  text-align: left;
  text-decoration: underline;
  text-underline-offset: 2px;
  overflow-wrap: anywhere;
  cursor: pointer;
}
.cli-message-link:hover {
  color: var(--color-text-primary, inherit);
}
</style>
