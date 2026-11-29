<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from "vue";
import UiButton from "../components/ui/UiButton.vue";
import UiInput from "../components/ui/UiInput.vue";
import { t } from "../i18n";
import { guessDeviceName, isInAppBrowser } from "./device-name";
import {
  normalizePairCode,
  PAIR_CODE_LENGTH,
  PAIR_CONFIRM_TIMEOUT_MS,
  DEVICE_NAME_MAX,
  requestPairing,
  type PairFailure,
  type WebSession,
} from "./web-session";

const MS_PER_SECOND = 1000;
const SECONDS_PER_MINUTE = 60;

const props = defineProps<{ session: WebSession }>();

const params = new URLSearchParams(location.search);
const reasonKey: Record<string, string> = {
  unpaired: "web.pair.reason.unpaired",
  revoked: "web.pair.reason.revoked",
};
const reason = reasonKey[params.get("reason") ?? ""] ?? "";
const host = location.host;
const ua = navigator.userAgent;
const inAppBrowser = isInAppBrowser(ua);

const code = ref(normalizePairCode(params.get("pair") ?? ""));
const deviceName = ref(
  guessDeviceName(ua, (navigator as Navigator & { userAgentData?: Parameters<typeof guessDeviceName>[1] }).userAgentData),
);
const phase = ref<"idle" | "waiting" | "success">("idle");
const error = ref("");
const remainingMs = ref(PAIR_CONFIRM_TIMEOUT_MS);

let controller: AbortController | null = null;
let timer: ReturnType<typeof setInterval> | undefined;

const canSubmit = computed(() => code.value.length === PAIR_CODE_LENGTH && deviceName.value.trim() !== "");
const countdown = computed(() => {
  const seconds = Math.ceil(remainingMs.value / MS_PER_SECOND);
  return `${Math.floor(seconds / SECONDS_PER_MINUTE)}:${String(seconds % SECONDS_PER_MINUTE).padStart(2, "0")}`;
});

function onCodeInput(value: unknown) {
  code.value = normalizePairCode(String(value ?? ""));
}

function stopCountdown() {
  clearInterval(timer);
  timer = undefined;
}

function failureText(failure: PairFailure, message?: string) {
  return failure === "failed" ? t("web.pair.error.failed", { message: message ?? "" }) : t(`web.pair.error.${failure}`);
}

async function submit() {
  if (!canSubmit.value || phase.value !== "idle") return;
  error.value = "";
  phase.value = "waiting";
  remainingMs.value = PAIR_CONFIRM_TIMEOUT_MS;
  const startedAt = Date.now();
  timer = setInterval(() => {
    remainingMs.value = Math.max(0, PAIR_CONFIRM_TIMEOUT_MS - (Date.now() - startedAt));
  }, MS_PER_SECOND);
  controller = new AbortController();
  try {
    const result = await requestPairing(code.value, deviceName.value, controller.signal);
    if (result.ok) {
      phase.value = "success";
      location.replace("/");
      return;
    }
    error.value = failureText(result.reason, result.message);
    phase.value = "idle";
  } catch {
    phase.value = "idle";
  } finally {
    stopCountdown();
    controller = null;
  }
}

function cancel() {
  controller?.abort();
}

onBeforeUnmount(() => {
  cancel();
  stopCountdown();
});
</script>

<template>
  <main class="pairing">
    <form class="pairing__card" @submit.prevent="submit">
      <h1 class="pairing__title">{{ t("web.pair.title") }}</h1>
      <dl class="pairing__meta">
        <div v-if="props.session.hostName">{{ t("web.pair.host", { name: props.session.hostName }) }}</div>
        <div>{{ t("web.pair.address", { address: host }) }}</div>
        <div v-if="props.session.fingerprint" class="pairing__mono">
          {{ t("web.pair.fingerprint", { fingerprint: props.session.fingerprint }) }}
        </div>
      </dl>
      <p v-if="reason" class="pairing__tip" data-tone="error">{{ t(reason) }}</p>
      <p v-if="!props.session.https" class="pairing__tip" data-tone="warning">{{ t("web.pair.insecure") }}</p>
      <p v-if="inAppBrowser" class="pairing__tip" data-tone="warning">{{ t("web.pair.inAppBrowser") }}</p>

      <label class="pairing__field">
        <span>{{ t("web.pair.code") }}</span>
        <UiInput
          :model-value="code"
          class="pairing__code"
          autocomplete="one-time-code"
          autocapitalize="characters"
          spellcheck="false"
          :maxlength="PAIR_CODE_LENGTH"
          :placeholder="t('web.pair.codePlaceholder')"
          :disabled="phase !== 'idle'"
          @update:model-value="onCodeInput"
        />
      </label>
      <label class="pairing__field">
        <span>{{ t("web.pair.deviceName") }}</span>
        <UiInput v-model="deviceName" :maxlength="DEVICE_NAME_MAX" :disabled="phase !== 'idle'" />
      </label>

      <p v-if="error" class="pairing__tip" data-tone="error" role="alert">{{ error }}</p>
      <p v-if="phase === 'waiting'" class="pairing__status" role="status">
        {{ t("web.pair.waiting", { time: countdown }) }}
      </p>
      <p v-if="phase === 'success'" class="pairing__status" role="status">{{ t("web.pair.success") }}</p>

      <div class="pairing__actions">
        <UiButton v-if="phase === 'waiting'" @click="cancel">{{ t("web.pair.cancel") }}</UiButton>
        <UiButton v-else type="submit" variant="primary" :disabled="!canSubmit || phase !== 'idle'">
          {{ error ? t("web.pair.retry") : t("web.pair.submit") }}
        </UiButton>
      </div>
    </form>
  </main>
</template>

<style scoped>
.pairing {
  display: flex;
  min-height: 100dvh;
  align-items: center;
  justify-content: center;
  padding: var(--spacing-4);
  background: var(--color-bg);
  color: var(--color-text);
  font-family: var(--font-family-sans);
}

.pairing__card {
  display: flex;
  width: 100%;
  max-width: 420px;
  flex-direction: column;
  gap: var(--spacing-3);
  padding: var(--spacing-6);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background: var(--color-surface);
  box-shadow: var(--shadow-sm);
}

.pairing__title {
  margin: 0;
  font-size: var(--font-size-xl);
  font-weight: var(--font-weight-semibold);
  color: var(--color-text-strong);
}

.pairing__meta {
  display: flex;
  flex-direction: column;
  gap: var(--spacing-1);
  margin: 0;
  font-size: var(--font-size-sm);
  color: var(--color-text-secondary);
  overflow-wrap: anywhere;
}

.pairing__mono {
  font-family: var(--font-family-mono);
}

.pairing__tip {
  margin: 0;
  padding: var(--spacing-2) var(--spacing-3);
  border-radius: var(--radius-md);
  font-size: var(--font-size-sm);
}

.pairing__tip[data-tone="warning"] {
  border: 1px solid var(--color-warning-border);
  background: var(--color-warning-subtle);
}

.pairing__tip[data-tone="error"] {
  border: 1px solid var(--color-error-border);
  background: var(--color-error-subtle);
}

.pairing__field {
  display: flex;
  flex-direction: column;
  gap: var(--spacing-1-5);
  font-size: var(--font-size-sm);
  color: var(--color-text-secondary);
}

.pairing__field :deep(.ui-input) {
  width: 100%;
  min-height: var(--control-height-lg);
  /* iOS 低于 16px 会在聚焦时自动放大页面 */
  font-size: 16px;
}

.pairing__code {
  font-family: var(--font-family-mono);
  letter-spacing: var(--letter-spacing-caps);
  text-transform: uppercase;
}

.pairing__status {
  margin: 0;
  font-size: var(--font-size-sm);
  color: var(--color-text-secondary);
}

.pairing__actions {
  display: flex;
  justify-content: flex-end;
}

.pairing__actions :deep(.ui-button) {
  min-height: var(--control-height-lg);
}

:where(:root[data-size="compact"]) .pairing {
  align-items: flex-start;
  padding: var(--spacing-3);
}

:where(:root[data-size="compact"]) .pairing__card {
  padding: var(--spacing-4);
}

:where(:root[data-size="compact"]) .pairing__actions :deep(.ui-button) {
  flex: 1;
}
</style>
