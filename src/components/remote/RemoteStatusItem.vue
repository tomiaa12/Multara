<script setup lang="ts">
import { computed } from "vue";
import { Server } from "@lucide/vue";
import { t } from "../../i18n";
import { useRemoteStore } from "../../stores/remote";
import { connStateLabel } from "./remote-labels";

const remote = useRemoteStore();

const summary = computed(() => {
  const group = remote.me?.group;
  const host = remote.currentHost?.name ?? remote.me?.hostName ?? "";
  if (!group) return `${host} · ${connStateLabel(remote.connState)}`;
  return t("remote.status.summary", { host, group: group.name, state: connStateLabel(remote.connState) });
});
</script>

<template>
  <span v-if="remote.isRemote" class="statusbar-item remote-status" :class="`is-${remote.connState}`">
    <Server :size="12" /> {{ summary }}
  </span>
</template>

<style scoped>
.remote-status { display: inline-flex; align-items: center; gap: 4px; }
.remote-status.is-offline, .remote-status.is-error { color: var(--color-error); }
.remote-status.is-connecting { color: var(--color-text-tertiary); }
</style>
