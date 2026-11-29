<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { Check, Inbox, X } from "@lucide/vue";
import type { RemoteApproval } from "../../domain/remote";
import UiButton from "../../components/ui/UiButton.vue";
import UiRelativeTime from "../../components/ui/UiRelativeTime.vue";
import { t } from "../../i18n";
import * as remoteApi from "../../services/remote-backend";

const approvals = ref<RemoteApproval[]>([]);
const error = ref("");

async function reload() {
  try {
    approvals.value = await remoteApi.listApprovals(true);
  } catch (cause) {
    error.value = String(cause).replace(/^Error:\s*/, "");
  }
}

async function act(action: () => Promise<void>) {
  error.value = "";
  await action().catch((cause) => (error.value = String(cause).replace(/^Error:\s*/, "")));
  await reload();
}

const stops: UnlistenFn[] = [];
onMounted(async () => {
  await reload();
  stops.push(await listen("remote-approvals-changed", () => void reload()));
});
onBeforeUnmount(() => stops.forEach((stop) => stop()));
</script>

<template>
  <p v-if="error" class="form-error">{{ error }}</p>
  <section v-if="!approvals.length" class="panel placeholder">
    <span class="ds-empty-icon"><Inbox :size="18" /></span>
    <h2>{{ t("remote.pending.empty") }}</h2>
  </section>

  <section v-if="approvals.length" class="panel remote-section">
    <h2>{{ t("remote.pending.approvals") }}</h2>
    <article v-for="item in approvals" :key="item.id" class="remote-item">
      <div class="grow">
        <strong>{{ item.deviceName }}</strong>
        <code>{{ item.summary }}</code>
        <small>{{ t("remote.pending.expires") }} <UiRelativeTime :value="item.expiresAt" /></small>
      </div>
      <UiButton variant="danger" size="small" @click="act(() => remoteApi.decideApproval(item.id, false))"><X :size="14" /> {{ t("remote.pending.reject") }}</UiButton>
      <UiButton variant="primary" size="small" @click="act(() => remoteApi.decideApproval(item.id, true))"><Check :size="14" /> {{ t("remote.pending.approve") }}</UiButton>
    </article>
  </section>
</template>

<style scoped>
.remote-section { display: grid; gap: 8px; }
.remote-section h2 { margin: 0; font-size: var(--font-size-lg); }
.remote-item { display: flex; align-items: center; gap: 8px; padding: 8px 0; border-top: 1px solid var(--color-border-light); }
.grow { display: grid; flex: 1; min-width: 0; gap: 2px; }
.grow small { color: var(--color-text-tertiary); }
.grow code { font-family: var(--font-family-mono); font-size: var(--font-size-sm); overflow-wrap: anywhere; }
.form-error { margin: 0; color: var(--color-error); font-size: var(--font-size-sm); }
</style>
