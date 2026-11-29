<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import { AlertTriangle, Copy } from "@lucide/vue";
import type { RemoteHostStatus, RemoteWebStatus } from "../../domain/remote";
import { copyWithToast } from "../../components/remote/remote-copy";
import { formatFingerprint } from "../../components/remote/remote-labels";
import { confirmDialog } from "../../components/ui/confirm-dialog";
import UiButton from "../../components/ui/UiButton.vue";
import UiInput from "../../components/ui/UiInput.vue";
import UiSwitch from "../../components/ui/UiSwitch.vue";
import { t } from "../../i18n";
import * as remoteApi from "../../services/remote-backend";
import { displayUrl, networkKind } from "./web-access";

const props = defineProps<{
  /** 网段开关与「其他来源」取自主机模式的同一份设置 */
  host: RemoteHostStatus;
  /** 当前配对码；变化时地址里的 ?pair= 与二维码需要重新取 */
  pairingCode: string | null;
}>();

/** 网页访问在监听时也能生成配对码，主机模式页据此决定是否显示配对区块 */
const emit = defineEmits<{ update: [status: RemoteWebStatus] }>();

const status = ref<RemoteWebStatus | null>(null);
const port = ref("");
const busy = ref(false);
const error = ref("");
/** 取消切换 HTTPS 时换 key 重建开关，让它回到实际状态 */
const httpsKey = ref(0);

function apply(next: RemoteWebStatus) {
  status.value = next;
  port.value = String(next.port);
  emit("update", next);
}

async function run(action: () => Promise<RemoteWebStatus>) {
  busy.value = true;
  error.value = "";
  try {
    apply(await action());
  } catch (cause) {
    error.value = String(cause).replace(/^Error:\s*/, "");
  } finally {
    busy.value = false;
  }
}

function savePort() {
  const value = Number(port.value);
  if (!Number.isInteger(value) || value === status.value?.port) return;
  void run(() => remoteApi.setWebPort(value));
}

async function setHttps(https: boolean) {
  if (!(await confirmDialog(t("web.access.httpsConfirm"), { type: "warning" }))) {
    httpsKey.value += 1;
    return;
  }
  await run(() => remoteApi.setWebHttps(https));
}

const load = () => run(remoteApi.webStatus);

watch(
  () => [props.pairingCode, props.host.networks.map((network) => network.allowed).join(), props.host.allowOther],
  () => void load(),
);
onMounted(load);
</script>

<template>
  <section v-if="status" class="settings-card">
    <div class="settings-row">
      <div>
        <strong>{{ t("web.access.title") }}</strong>
        <p>{{ t("web.access.hint") }}</p>
      </div>
      <UiSwitch :model-value="status.enabled" :busy="busy" :label="t('web.access.title')" @update:model-value="(enabled) => run(() => remoteApi.setWebEnabled(enabled))" />
    </div>
    <p v-if="status.error || error" class="settings-hint form-error">{{ status.error || error }}</p>
    <template v-if="status.enabled">
      <div class="settings-row">
        <div><strong>{{ t("remote.hostMode.port") }}</strong></div>
        <UiInput v-model="port" class="remote-port" inputmode="numeric" :aria-label="t('remote.hostMode.port')" @change="savePort" @keydown.enter="savePort" />
      </div>
      <div class="settings-row">
        <div>
          <strong>{{ t("web.access.https") }}</strong>
          <p>{{ t("web.access.httpsHint") }}</p>
        </div>
        <UiSwitch :key="httpsKey" :model-value="status.https" :busy="busy" :label="t('web.access.https')" @update:model-value="setHttps" />
      </div>
      <p v-if="!status.https" class="settings-hint remote-risk"><AlertTriangle :size="14" /> {{ t("web.access.risk.http") }}</p>
      <p v-if="host.allowOther" class="settings-hint remote-risk"><AlertTriangle :size="14" /> {{ t("web.access.risk.other") }}</p>
      <div v-if="status.https" class="settings-row settings-row-start">
        <div>
          <strong>{{ t("web.access.fingerprint") }}</strong>
          <p>{{ t("web.access.fingerprintHint") }}</p>
        </div>
        <code class="remote-fp">{{ formatFingerprint(status.fingerprint ?? "") }}</code>
      </div>
      <template v-if="status.running">
        <div v-for="item in status.addresses" :key="item.cidr" class="settings-row remote-web-address">
          <div class="remote-web-info">
            <code>{{ displayUrl(item.url) }}</code>
            <small class="remote-muted">{{ item.interface }} · {{ item.cidr }}</small>
            <span v-if="!status.https" class="ds-badge" :data-tone="networkKind(item) === 'virtual' ? 'success' : 'warning'">
              {{ t(`web.access.network.${networkKind(item)}`) }}
            </span>
            <UiButton size="small" @click="copyWithToast(item.url)"><Copy :size="14" /> {{ t("web.access.copy") }}</UiButton>
          </div>
          <!-- 二维码 SVG 由本机后端生成 -->
          <div class="remote-qr" v-html="item.qrSvg" />
        </div>
        <p v-if="!status.addresses.length" class="settings-hint">{{ t("web.access.noAddress") }}</p>
      </template>
    </template>
  </section>
</template>

<style scoped>
.remote-port { width: 120px; }
.remote-fp { font-family: var(--font-family-mono); overflow-wrap: anywhere; text-align: right; }
.remote-muted { color: var(--color-text-tertiary); font-size: var(--font-size-sm); }
.remote-web-address code { font-family: var(--font-family-mono); overflow-wrap: anywhere; }
.remote-web-info { display: grid; gap: 6px; justify-items: start; min-width: 0; }
.remote-qr { flex: none; width: 128px; height: 128px; padding: 6px; border-radius: var(--radius-lg); background: #fff; }
.remote-qr :deep(svg) { width: 100%; height: 100%; }
.settings-hint.remote-risk { display: flex; gap: 6px; color: var(--color-warning); }
.settings-hint.remote-risk svg { flex: none; margin-top: 3px; }
.form-error { color: var(--color-error); }
</style>
