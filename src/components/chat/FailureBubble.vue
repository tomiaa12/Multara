<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { vDetailsMotion } from "../../ui/motion";
import { AlertTriangle, ChevronRight } from "@lucide/vue";
import type { ChatMessage } from "../../domain/types";
import { t } from "../../i18n";
import { getCursorHttp1ForAgent, setCursorHttp1ForAgent } from "../../services/backend";

const props = defineProps<{
  message: ChatMessage;
  duplicateCount?: number;
  allowContinue?: boolean;
  cursorRuntime?: boolean;
}>();
const emit = defineEmits<{ continue: [] }>();
const failureText = computed(() => {
  const summary = props.message.content || "这次运行没有成功完成。";
  const count = props.duplicateCount ?? 1;
  return count > 1 ? `${summary}（${count} 个执行者）` : summary;
});
const http1 = ref(false);
const httpBusy = ref(false);
const httpNotice = ref("");
const httpError = ref("");
const showContinue = computed(() => Boolean(props.allowContinue && props.message.failureReason));
const showHttpToggle = computed(() => Boolean(props.cursorRuntime && props.message.failureReason));

onMounted(() => {
  if (!showHttpToggle.value) return;
  void getCursorHttp1ForAgent()
    .then((enabled) => {
      http1.value = enabled;
    })
    .catch(() => {
      http1.value = false;
    });
});

async function toggleHttp() {
  if (httpBusy.value) return;
  httpBusy.value = true;
  httpError.value = "";
  try {
    const enabled = await setCursorHttp1ForAgent(!http1.value);
    http1.value = enabled;
    httpNotice.value = enabled ? t("chat.cursorHttpNow1") : t("chat.cursorHttpNow2");
  } catch (error) {
    httpError.value = error instanceof Error ? error.message : t("chat.cursorHttpFailed");
  } finally {
    httpBusy.value = false;
  }
}
</script>

<template>
  <div class="failure-bubble">
    <div class="failure-summary">
      <AlertTriangle :size="15" />
      <span>{{ failureText }}</span>
    </div>
    <details v-details-motion v-if="message.failureReason" class="failure-technical" open>
      <summary><ChevronRight :size="13" />技术详情</summary>
      <pre class="failure-details vs-scroll">{{ message.failureReason }}</pre>
    </details>
    <div v-if="showContinue || showHttpToggle" class="failure-actions">
      <UiButton
        v-if="showContinue"
        size="small"
        type="button"
        @click="emit('continue')"
      >继续上次任务</UiButton>
      <UiButton
        v-if="showHttpToggle"
        size="small"
        type="button"
        :disabled="httpBusy"
        :tip="t('chat.cursorHttpTip')"
        @click="toggleHttp"
      >{{ http1 ? t("chat.cursorHttp2") : t("chat.cursorHttp1") }}</UiButton>
    </div>
    <p v-if="httpNotice" class="failure-http-notice">{{ httpNotice }}</p>
    <p v-if="httpError" class="failure-http-error">{{ httpError }}</p>
  </div>
</template>
