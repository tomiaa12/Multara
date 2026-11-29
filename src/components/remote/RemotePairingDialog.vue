<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import { AlertTriangle } from "@lucide/vue";
import { onAppEvent } from "../../dev/dev-events";
import type { RemotePairingGroup, RemotePendingPairing } from "../../domain/remote";
import { t } from "../../i18n";
import { useRemoteStore } from "../../stores/remote";
import UiButton from "../ui/UiButton.vue";
import UiInput from "../ui/UiInput.vue";
import UiModal from "../ui/UiModal.vue";
import UiSelect from "../ui/UiSelect.vue";
import { defaultGroupId, isGroupSelectable, pendingSource } from "./pending-source";
import { deviceOriginLabel } from "./remote-labels";

const REMOTE_ADMIN = "remoteAdmin";
const HTTP = "http";

/** 主机本机与 remoteAdmin 远程设备共用：数据源在本机命令与 remote.* 之间切换。 */
const source = pendingSource();
const remote = useRemoteStore();
const allowed = computed(() => remote.can(REMOTE_ADMIN));
const pending = ref<RemotePendingPairing[]>([]);
const groups = ref<RemotePairingGroup[]>([]);
const busy = ref(false);
const error = ref("");
const form = reactive({ name: "", ownerNote: "", groupId: "" });
const current = computed(() => pending.value[0] ?? null);
const groupOptions = computed(() =>
  groups.value.map((group) => ({ value: group.id, label: group.name, disabled: !isGroupSelectable(group, source.remote) })),
);

async function reload() {
  const [items, list] = allowed.value
    ? await Promise.all([source.pairings().catch(() => []), source.groups().catch(() => groups.value)])
    : [[], groups.value];
  const previous = current.value?.id;
  pending.value = items;
  groups.value = list;
  if (current.value && current.value.id !== previous) {
    form.name = current.value.deviceName;
    form.ownerNote = "";
    form.groupId = defaultGroupId(list, source.remote);
    error.value = "";
  }
}

async function decide(accept: boolean) {
  const item = current.value;
  if (!item) return;
  busy.value = true;
  error.value = "";
  try {
    await source.confirmPairing({ id: item.id, accept, name: form.name.trim() || item.deviceName, ownerNote: form.ownerNote.trim(), groupId: form.groupId });
    await reload();
  } catch (cause) {
    error.value = String(cause).replace(/^Error:\s*/, "");
    await reload();
  } finally {
    busy.value = false;
  }
}

const stops: Array<() => void> = [];
watch(allowed, () => void reload());
onMounted(async () => {
  await reload();
  // 其他处理端先确认或超时时，remote-pairing-changed 让这里重新拉取并关闭
  stops.push(await onAppEvent("remote-pairing-request", () => void reload()));
  stops.push(await onAppEvent("remote-pairing-changed", () => void reload()));
});
onBeforeUnmount(() => stops.forEach((stop) => stop()));
</script>

<template>
  <UiModal v-if="current" :close-on-esc="false">
    <form class="modal domain-modal" @submit.prevent="decide(true)">
      <header class="modal-heading">
        <h2>{{ t("remote.pairing.confirmTitle") }}</h2>
      </header>
      <div class="modal-body">
        <p class="remote-meta">
          <strong>{{ deviceOriginLabel(current.kind, current.userAgent) }}</strong>
          <span
            v-if="current.transport === HTTP"
            class="ds-badge"
            data-tone="warning"
            :title="t('remote.device.httpWarn')"
          >{{ current.transport.toUpperCase() }}</span>
          <br />
          {{ t("remote.pairing.from", { address: current.address }) }}
          <small v-if="current.network" class="remote-muted">{{ current.network }}</small>
          <br />
          {{ t("remote.pairing.fingerprint") }} <code>{{ current.fingerprintShort }}</code>
        </p>
        <label>{{ t("remote.device.name") }}<UiInput v-model="form.name" maxlength="64" /></label>
        <label>{{ t("remote.device.ownerNote") }}<UiInput v-model="form.ownerNote" :placeholder="t('remote.device.ownerNotePlaceholder')" maxlength="200" /></label>
        <label>
          {{ t("remote.device.group") }}
          <UiSelect v-model="form.groupId" :options="groupOptions" />
          <small v-if="source.remote" class="remote-muted">{{ t("remote.pairing.groupRestricted") }}</small>
        </label>
        <p class="remote-risk"><AlertTriangle :size="14" /> {{ t("remote.pairing.risk") }}</p>
        <p v-if="error" class="form-error">{{ error }}</p>
      </div>
      <div class="modal-actions">
        <UiButton type="button" variant="danger" :disabled="busy" @click="decide(false)">{{ t("remote.pairing.reject") }}</UiButton>
        <UiButton type="submit" variant="primary" :disabled="busy || !form.groupId">{{ t("remote.pairing.accept") }}</UiButton>
      </div>
    </form>
  </UiModal>
</template>

<style scoped>
.remote-meta { margin: 0; color: var(--color-text-secondary); font-size: var(--font-size-sm); line-height: 1.6; }
.remote-meta strong { color: var(--color-text-strong); }
.remote-meta code { font-family: var(--font-family-mono); color: var(--color-text-strong); }
.remote-muted { color: var(--color-text-tertiary); font-size: var(--font-size-sm); }
.remote-risk { display: flex; gap: 6px; margin: 0; color: var(--color-warning); font-size: var(--font-size-sm); line-height: 1.6; }
.remote-risk svg { flex: none; margin-top: 3px; }
.form-error { margin: 0; color: var(--color-error); font-size: var(--font-size-sm); }
</style>
