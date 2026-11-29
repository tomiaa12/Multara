<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { Check, Inbox, X } from "@lucide/vue";
import { pendingSource } from "../../components/remote/pending-source";
import { permLabel } from "../../components/remote/remote-labels";
import UiButton from "../../components/ui/UiButton.vue";
import UiRelativeTime from "../../components/ui/UiRelativeTime.vue";
import { onAppEvent } from "../../dev/dev-events";
import type { RemoteApproval, RemotePermissionRequest } from "../../domain/remote";
import { t } from "../../i18n";
import { useRemoteStore } from "../../stores/remote";

const REMOTE_ADMIN = "remoteAdmin";

/** 本机与 remoteAdmin 远程设备共用：数据源在本机命令与 remote.* 之间切换。 */
const remote = useRemoteStore();
const source = computed(() => pendingSource(remote.me?.device.id));
const approvals = ref<RemoteApproval[]>([]);
const requests = ref<RemotePermissionRequest[]>([]);
/** 已「留给本机」的申请：状态仍是待处理，只在本页隐藏提示 */
const deferred = ref<string[]>([]);
const error = ref("");
const isEmpty = computed(() => !approvals.value.length && !requests.value.length);

async function reload() {
  if (!remote.can(REMOTE_ADMIN)) return;
  try {
    [approvals.value, requests.value] = await Promise.all([
      source.value.approvals(),
      source.value.requests?.() ?? [],
    ]);
  } catch (cause) {
    error.value = String(cause).replace(/^Error:\s*/, "");
  }
}

async function act(action: () => Promise<void> | undefined) {
  error.value = "";
  await action()?.catch((cause) => (error.value = String(cause).replace(/^Error:\s*/, "")));
  await reload();
}

async function defer(item: RemotePermissionRequest) {
  await act(async () => {
    await source.value.decideRequest?.(item.id, "defer");
    deferred.value.push(item.id);
  });
}

const stops: Array<() => void> = [];
watch(() => [remote.me?.device.id, remote.can(REMOTE_ADMIN)], () => void reload());
onMounted(async () => {
  await reload();
  stops.push(await onAppEvent("remote-approvals-changed", () => void reload()));
});
onBeforeUnmount(() => stops.forEach((stop) => stop()));
</script>

<template>
  <p v-if="error" class="form-error">{{ error }}</p>
  <section v-if="isEmpty" class="panel placeholder">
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
      <UiButton variant="danger" size="small" @click="act(() => source.decideApproval(item.id, false))"><X :size="14" /> {{ t("remote.pending.reject") }}</UiButton>
      <UiButton variant="primary" size="small" @click="act(() => source.decideApproval(item.id, true))"><Check :size="14" /> {{ t("remote.pending.approve") }}</UiButton>
    </article>
  </section>

  <!-- 批准申请会改角色权限，远程只提供拒绝与留给本机 -->
  <section v-if="requests.length" class="panel remote-section">
    <h2>{{ t("remote.pending.requests") }}</h2>
    <article v-for="item in requests" :key="item.id" class="remote-item">
      <div class="grow">
        <strong>{{ item.deviceName }} · {{ permLabel(item.permission) }}</strong>
        <span v-if="item.note">{{ item.note }}</span>
        <small><UiRelativeTime :value="item.createdAt" /></small>
      </div>
      <small v-if="deferred.includes(item.id)">{{ t("remote.pending.deferred") }}</small>
      <template v-else>
        <UiButton size="small" @click="defer(item)">{{ t("remote.pending.defer") }}</UiButton>
        <UiButton variant="danger" size="small" @click="act(() => source.decideRequest?.(item.id, 'reject'))"><X :size="14" /> {{ t("remote.pending.reject") }}</UiButton>
      </template>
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

/* 紧凑屏：操作按钮换到下一行 */
:root[data-size="compact"] .remote-item { flex-wrap: wrap; }
:root[data-size="compact"] .remote-item .grow { flex-basis: 100%; }
</style>
