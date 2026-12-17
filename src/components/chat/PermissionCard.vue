<script setup lang="ts">
import { computed, ref } from "vue";
import type { TimelineItem } from "../../domain/types";
import { useI18n } from "../../i18n";
import { useAppStore } from "../../stores/app";
import { inferToolName, permissionOptions, permissionOutcome } from "./timeline-display";

const props = defineProps<{ item: TimelineItem; runId?: string | null }>();
const store = useAppStore();
const { t } = useI18n();
const sending = ref(false);
const chosenId = ref<string | null>(null);
const errorText = ref("");
const options = computed(() => permissionOptions(props.item));
const name = computed(() => inferToolName(props.item) || props.item.tool || t("chat.permission.tool"));
const runStatus = computed(() => (props.runId ? store.runStates[props.runId]?.status : undefined));
const outcome = computed(() => permissionOutcome({
  status: props.item.status,
  chosenId: chosenId.value,
  options: options.value,
  runStatus: runStatus.value,
  sending: sending.value,
}));
const resultText = computed(() => {
  switch (outcome.value) {
    case "sending": return t("chat.permission.sending");
    case "running": return t("chat.permission.running");
    case "allowed": return t("chat.permission.allowed");
    case "rejected": return t("chat.permission.rejected");
    case "done": return t("chat.permission.done");
    default: return "";
  }
});

async function pick(optionId: string) {
  if (sending.value || outcome.value !== "pending") return;
  const id = props.item.callId;
  if (!id) {
    errorText.value = t("chat.permission.missing");
    return;
  }
  sending.value = true;
  errorText.value = "";
  try {
    await store.resolvePermission(id, optionId, props.runId);
    chosenId.value = optionId;
  } catch (cause) {
    errorText.value = cause instanceof Error ? cause.message : String(cause);
  } finally {
    sending.value = false;
  }
}
</script>

<template>
  <section class="permission-card" :data-state="outcome" :aria-busy="sending || undefined">
    <header>{{ t("chat.permission.confirm", { name }) }}</header>
    <p v-if="resultText" class="permission-result" role="status" aria-live="polite">{{ resultText }}</p>
    <div v-else class="permission-actions">
      <UiButton
        v-for="option in options"
        :key="option.id"
        type="button"
        size="small"
        :disabled="sending"
        :variant="option.kind?.toLowerCase().includes('reject') ? 'ghost' : undefined"
        @click="pick(option.id)"
      >{{ option.label }}</UiButton>
    </div>
    <p v-if="errorText" class="permission-error" role="alert">{{ errorText }}</p>
  </section>
</template>
