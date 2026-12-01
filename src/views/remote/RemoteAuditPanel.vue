<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from "vue";
import { ScrollText } from "@lucide/vue";
import type { RemoteAuditEntry, RemoteDevice, RemoteGroup } from "../../domain/remote";
import { auditActionLabel, auditOutcomeLabel } from "../../components/remote/remote-labels";
import UiButton from "../../components/ui/UiButton.vue";
import UiRelativeTime from "../../components/ui/UiRelativeTime.vue";
import UiSelect from "../../components/ui/UiSelect.vue";
import { t } from "../../i18n";
import * as remoteApi from "../../services/remote-backend";

const PAGE_SIZE = 20;
const OUTCOMES = ["ok", "denied", "pending", "error"];

const entries = ref<RemoteAuditEntry[]>([]);
const devices = ref<RemoteDevice[]>([]);
const groups = ref<RemoteGroup[]>([]);
const filters = reactive({ deviceId: "", groupId: "", outcome: "" });
const page = ref(1);
const total = ref(0);
const loading = ref(false);
const error = ref("");

const deviceOptions = computed(() => devices.value.map((device) => ({ value: device.id, label: device.name })));
const groupOptions = computed(() => groups.value.map((group) => ({ value: group.id, label: group.name })));
const outcomeOptions = OUTCOMES.map((outcome) => ({ value: outcome, label: auditOutcomeLabel(outcome) }));

const pageCount = computed(() => Math.max(1, Math.ceil(total.value / PAGE_SIZE)));

async function load() {
  loading.value = true;
  error.value = "";
  try {
    const result = await remoteApi.queryAudit({
      deviceId: filters.deviceId || null,
      groupId: filters.groupId || null,
      outcome: filters.outcome || null,
      limit: PAGE_SIZE,
      offset: (page.value - 1) * PAGE_SIZE,
    });
    entries.value = result.entries;
    total.value = result.total;
    if (page.value > pageCount.value) page.value = pageCount.value;
  } catch (cause) {
    error.value = String(cause).replace(/^Error:\s*/, "");
  } finally {
    loading.value = false;
  }
}

function go(next: number) {
  page.value = Math.min(pageCount.value, Math.max(1, next));
  void load();
}

function resource(entry: RemoteAuditEntry) {
  return [entry.resourceKind, entry.resourceId].filter(Boolean).join(":");
}

watch(filters, () => {
  page.value = 1;
  void load();
});
onMounted(async () => {
  [devices.value, groups.value] = await Promise.all([remoteApi.listDevices(), remoteApi.listGroups()]).catch(() => [[], []]);
  await load();
});
</script>

<template>
  <div class="remote-audit-filters">
    <UiSelect v-model="filters.deviceId" size="sm" clearable :options="deviceOptions" :placeholder="t('remote.audit.allDevices')" />
    <UiSelect v-model="filters.groupId" size="sm" clearable :options="groupOptions" :placeholder="t('remote.audit.allGroups')" />
    <UiSelect v-model="filters.outcome" size="sm" clearable :options="outcomeOptions" :placeholder="t('remote.audit.allOutcomes')" />
  </div>
  <p v-if="error" class="form-error">{{ error }}</p>
  <section v-if="!entries.length && !loading" class="panel placeholder">
    <span class="ds-empty-icon"><ScrollText :size="18" /></span>
    <h2>{{ t("remote.audit.empty") }}</h2>
  </section>
  <div v-else class="panel remote-table">
    <table class="ds-table">
      <thead>
        <tr>
          <th>{{ t("remote.audit.time") }}</th>
          <th>{{ t("remote.audit.device") }}</th>
          <th>{{ t("remote.audit.action") }}</th>
          <th>{{ t("remote.audit.resource") }}</th>
          <th>{{ t("remote.audit.outcome") }}</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="entry in entries" :key="entry.id">
          <td class="remote-nowrap"><UiRelativeTime :value="entry.at" /></td>
          <td>{{ entry.deviceName }}</td>
          <td>
            {{ auditActionLabel(entry.action) }}
            <code v-if="entry.cmd" class="remote-mono">{{ entry.cmd }}</code>
          </td>
          <td class="remote-mono">{{ resource(entry) }}</td>
          <td class="remote-nowrap" :class="`is-${entry.outcome}`">{{ auditOutcomeLabel(entry.outcome) }}</td>
        </tr>
      </tbody>
    </table>
    <div v-if="total > PAGE_SIZE" class="remote-pager">
      <UiButton size="small" :disabled="loading || page <= 1" @click="go(page - 1)">{{ t("remote.audit.prev") }}</UiButton>
      <span>{{ t("remote.audit.page", { page, pages: pageCount }) }}</span>
      <UiButton size="small" :disabled="loading || page >= pageCount" @click="go(page + 1)">{{ t("remote.audit.next") }}</UiButton>
    </div>
  </div>
</template>

<style scoped>
.remote-audit-filters { display: flex; flex-wrap: wrap; gap: 8px; }
.remote-audit-filters > * { width: 200px; }
.remote-table { overflow: auto; }
.remote-nowrap { white-space: nowrap; }
.remote-mono { font-family: var(--font-family-mono); font-size: var(--font-size-sm); overflow-wrap: anywhere; }
.is-denied, .is-error { color: var(--color-error); }
.is-pending { color: var(--color-warning); }
.remote-pager { display: flex; align-items: center; justify-content: flex-end; gap: 8px; margin-top: 8px; color: var(--color-text-secondary); font-size: var(--font-size-sm); }
.form-error { margin: 0; color: var(--color-error); font-size: var(--font-size-sm); }
</style>
