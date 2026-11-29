<script setup lang="ts">
import { computed, ref } from "vue";
import { useRoute } from "vue-router";
import SegmentedTabs from "../../components/ui/SegmentedTabs.vue";
import { t } from "../../i18n";
import { isWebClient } from "../../services/runtime-env";
import { useRemoteStore } from "../../stores/remote";
import RemoteAuditPanel from "./RemoteAuditPanel.vue";
import RemoteDevicesPanel from "./RemoteDevicesPanel.vue";
import RemoteGroupsPanel from "./RemoteGroupsPanel.vue";
import RemoteHostPanel from "./RemoteHostPanel.vue";
import RemoteHostsPanel from "./RemoteHostsPanel.vue";
import RemotePendingPanel from "./RemotePendingPanel.vue";
import RemoteSelfPanel from "./RemoteSelfPanel.vue";

const HOSTS_TAB = "hosts";
const SELF_TAB = "self";
const PENDING_TAB = "pending";
const REMOTE_ADMIN = "remoteAdmin";
const HOST_TABS = ["host", "devices", "groups", PENDING_TAB, "audit", HOSTS_TAB];

const remote = useRemoteStore();
const route = useRoute();
const webClient = isWebClient();

/**
 * 主机本机：全部管理标签。远程模式下主机管理都回到本机做，只留各自的入口：
 * 网页设备看本设备信息，Multara 控制端管理「我连接的主机」；带 remoteAdmin 的再多一个待处理。
 */
const tabs = computed(() => {
  if (!remote.isRemote) return HOST_TABS;
  return [webClient ? SELF_TAB : HOSTS_TAB, ...(remote.can(REMOTE_ADMIN) ? [PENDING_TAB] : [])];
});
const items = computed(() =>
  tabs.value.map((id) => ({
    id,
    label: t(`remote.tab.${id}`),
    count: id === PENDING_TAB ? remote.pendingCount : undefined,
    pinCount: id === PENDING_TAB && remote.pendingCount > 0,
  })),
);
const picked = ref(String(route.query.tab ?? ""));
/** 权限加载完成前后标签集合会变，选中项不在集合里时回到第一项 */
const tab = computed({
  get: () => (tabs.value.includes(picked.value) ? picked.value : tabs.value[0]),
  set: (id: string) => (picked.value = id),
});
const subtitle = computed(() => {
  if (!remote.isRemote) return t("remote.subtitle");
  return webClient ? t("web.self.subtitle") : t("remote.subtitleRemote");
});
</script>

<template>
  <div class="page remote-page">
    <div class="page-header">
      <div>
        <h1>{{ t("remote.title") }}</h1>
        <p>{{ subtitle }}</p>
      </div>
    </div>
    <SegmentedTabs v-if="items.length > 1" v-model="tab" :items="items" :label="t('remote.title')" />
    <RemoteHostPanel v-if="tab === 'host'" />
    <RemoteDevicesPanel v-else-if="tab === 'devices'" />
    <RemoteGroupsPanel v-else-if="tab === 'groups'" />
    <RemotePendingPanel v-else-if="tab === PENDING_TAB" />
    <RemoteAuditPanel v-else-if="tab === 'audit'" />
    <RemoteSelfPanel v-else-if="tab === SELF_TAB" />
    <RemoteHostsPanel v-else />
  </div>
</template>

<style scoped>
.remote-page { display: flex; flex-direction: column; gap: 16px; }
</style>
