<script setup lang="ts">
import { computed, onActivated, ref, watch } from "vue";
import { vDetailsMotion } from "../../ui/motion";
import { AlertTriangle, ChevronRight } from "@lucide/vue";
import type { ChatMessage } from "../../domain/types";
import { t } from "../../i18n";
import {
  CURSOR_HTTP_OPTIONS,
  cursorHttp,
  cursorHttpBusy,
  loadCursorHttp,
  saveCursorHttp,
  type CursorHttpVersion,
} from "./cursor-http";

const props = defineProps<{
  message: ChatMessage;
  duplicateCount?: number;
  allowContinue?: boolean;
  cursorRuntime?: boolean;
}>();
const emit = defineEmits<{ continue: [] }>();
const failureText = computed(() => {
  const summary = props.message.content || t("chat.runFailedSummary");
  const count = props.duplicateCount ?? 1;
  return count > 1 ? `${summary}（${count} 个执行者）` : summary;
});
const httpNotice = ref("");
const httpError = ref("");
const showContinue = computed(() => Boolean(props.allowContinue && props.message.failureReason));
const showHttpSelect = computed(() => Boolean(props.cursorRuntime && props.message.failureReason));

watch(showHttpSelect, (shown) => {
  if (shown) void loadCursorHttp();
}, { immediate: true });
onActivated(() => {
  if (showHttpSelect.value) void loadCursorHttp();
});

async function changeHttp(version: CursorHttpVersion) {
  if (cursorHttpBusy.value || version === cursorHttp.value) return;
  httpNotice.value = "";
  httpError.value = "";
  try {
    httpNotice.value = t("chat.cursorHttpNow", { version: await saveCursorHttp(version) });
  } catch (error) {
    httpError.value = error instanceof Error ? error.message : t("chat.cursorHttpFailed");
  }
}
</script>

<template>
  <div class="failure-bubble">
    <div class="failure-summary">
      <AlertTriangle :size="15" />
      <span>{{ failureText }}</span>
    </div>
    <div v-if="showContinue || showHttpSelect" class="failure-actions">
      <UiButton
        v-if="showContinue"
        size="small"
        type="button"
        @click="emit('continue')"
      >继续上次任务</UiButton>
      <div v-if="showHttpSelect" class="failure-http-setting">
        <span class="failure-http-label">{{ t("chat.cursorHttpLabel") }}</span>
        <UiTooltip :content="t('chat.cursorHttpTip')">
          <UiSelect
            class="failure-http-select"
            size="sm"
            :model-value="cursorHttp"
            :options="CURSOR_HTTP_OPTIONS"
            :searchable="false"
            :disabled="cursorHttpBusy || !cursorHttp"
            :placeholder="t('select.loading')"
            :aria-label="t('chat.cursorHttpLabel')"
            @change="changeHttp"
          />
        </UiTooltip>
      </div>
    </div>
    <details v-details-motion v-if="message.failureReason" class="failure-technical">
      <summary><ChevronRight :size="13" />技术详情</summary>
      <pre class="failure-details vs-scroll">{{ message.failureReason }}</pre>
    </details>
    <p v-if="httpNotice" class="failure-http-notice">{{ httpNotice }}</p>
    <p v-if="httpError" class="failure-http-error">{{ httpError }}</p>
  </div>
</template>
