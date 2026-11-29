<script setup lang="ts">
import { LogOut } from "@lucide/vue";
import { connStateLabel, permLabel } from "../../components/remote/remote-labels";
import { confirmDialog } from "../../components/ui/confirm-dialog";
import UiButton from "../../components/ui/UiButton.vue";
import { showToast } from "../../components/ui/toast";
import { t } from "../../i18n";
import { useRemoteStore } from "../../stores/remote";
import { logout } from "../../web/web-session";

/** 网页设备上「多设备」页只看本设备：身份、角色、权限，以及退出配对。 */
const remote = useRemoteStore();

async function leave() {
  if (!(await confirmDialog(t("web.self.logoutConfirm"), { danger: true, primary: t("web.self.logout") }))) return;
  try {
    if (!(await logout()).ok) throw new Error("logout failed");
    window.location.replace("/");
  } catch {
    showToast(t("web.self.logoutFailed"), "error");
  }
}
</script>

<template>
  <section class="settings-card">
    <div class="settings-row">
      <div><strong>{{ t("web.self.device") }}</strong></div>
      <span>{{ remote.me?.device.name }}</span>
    </div>
    <div class="settings-row">
      <div><strong>{{ t("web.self.host") }}</strong></div>
      <span>{{ remote.me?.hostName }}</span>
    </div>
    <div class="settings-row">
      <div><strong>{{ t("remote.device.group") }}</strong></div>
      <span>{{ remote.me?.group.name }}</span>
    </div>
    <div class="settings-row">
      <div><strong>{{ t("remote.device.state") }}</strong></div>
      <span>{{ connStateLabel(remote.connState) }}</span>
    </div>
    <div class="settings-row settings-row-stack">
      <div><strong>{{ t("web.self.perms") }}</strong></div>
      <div class="remote-perms">
        <span v-for="perm in remote.me?.perms" :key="perm" class="ds-badge">{{ permLabel(perm) }}</span>
        <span v-if="!remote.me?.perms.length" class="remote-muted">{{ t("web.self.noPerms") }}</span>
      </div>
    </div>
    <div class="settings-row">
      <div><strong>{{ t("web.self.logout") }}</strong></div>
      <UiButton variant="danger" @click="leave"><LogOut :size="16" /> {{ t("web.self.logout") }}</UiButton>
    </div>
  </section>
</template>

<style scoped>
.remote-perms { display: flex; flex-wrap: wrap; gap: 6px; }
.remote-muted { color: var(--color-text-tertiary); font-size: var(--font-size-sm); }
</style>
