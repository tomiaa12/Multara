<script setup lang="ts">
import { computed, ref } from "vue";
import { ChevronDown, ChevronUp, Download, LogIn, Plus, Upload } from "@lucide/vue";
import type { Runtime } from "../domain/types";
import { confirmDialog } from "../components/ui/confirm-dialog";
import { t } from "../i18n";
import {
  exportRuntimeAccounts,
  importRuntimeAccounts,
  pickRuntimeAccountExportPath,
  pickRuntimeAccountImportPath,
  probeRuntimeAccountUsage,
  probeRuntimeUsage,
  removeRuntimeAccount,
  renameRuntimeAccount,
  switchRuntimeAccount,
  type RuntimeAccount,
  type RuntimeAccountStatus,
  type RuntimeUsage,
} from "../services/backend";
import RuntimeAccountMasked from "./RuntimeAccountMasked.vue";
import RuntimeUsageBars from "./RuntimeUsageBars.vue";
import { supportsRuntimeUsage } from "./runtime-usages";
import {
  accountIdentifierForMask,
  accountPlainCustomName,
  accountRemoveConfirmName,
} from "./runtime-account-mask";

/** 默认显示几个账号；每点一次「展开更多」再多显示这么多 */
const ACCOUNT_PAGE_SIZE = 3;

const props = defineProps<{ runtime: Runtime; status: RuntimeAccountStatus }>();
const emit = defineEmits<{ update: [status: RuntimeAccountStatus]; login: [] }>();

/** 进行中的操作，如 `switch:<id>` */
const busy = ref("");
const error = ref("");
const notice = ref("");
const editingId = ref("");
const draftName = ref("");
const visibleCount = ref(ACCOUNT_PAGE_SIZE);
const usageEnabled = computed(() => supportsRuntimeUsage(props.runtime));
const usageByAccount = ref<Record<string, RuntimeUsage>>({});
const usageBusy = ref<Record<string, boolean>>({});
const liveUsage = ref<RuntimeUsage | null>(null);
const liveBusy = ref(false);

const accounts = computed(() =>
  props.status.switchable
    ? [...props.status.accounts].sort((left, right) => Number(right.current) - Number(left.current))
    : [],
);
const visibleAccounts = computed(() => accounts.value.slice(0, visibleCount.value));
const hiddenCount = computed(() => accounts.value.length - visibleAccounts.value.length);
const signedIn = computed(() => props.status.live.signedIn === true || accounts.value.length > 0);
const liveLabelHint = computed(() => {
  if (props.status.tier === "d") return false;
  if (props.status.reason) return false;
  if (accounts.value.length) return false;
  if (props.status.live.signedIn == null) return false;
  if (!props.status.live.signedIn) return false;
  return Boolean(props.status.live.label);
});
const hint = computed(() => {
  if (props.status.tier === "d") return t("runtimeAccount.unregistered");
  if (props.status.reason) return props.status.reason;
  if (accounts.value.length) return "";
  if (props.status.live.signedIn == null) return t("runtimeAccount.unknown");
  if (!props.status.live.signedIn) return t("runtimeAccount.signedOut");
  if (liveLabelHint.value) return "";
  return t("runtimeAccount.currentOnly", { name: t("runtimeAccount.signedIn") });
});

async function act(key: string, task: () => Promise<RuntimeAccountStatus>) {
  busy.value = key;
  error.value = "";
  notice.value = "";
  try {
    emit("update", await task());
    return true;
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
    return false;
  } finally {
    busy.value = "";
  }
}

function switchTo(account: RuntimeAccount) {
  return act(`switch:${account.id}`, async () => {
    const next = await switchRuntimeAccount(props.runtime.id, account.id);
    notice.value = next.runningElsewhere ? t("runtimeAccount.restartHint") : t("runtimeAccount.switched");
    return next;
  });
}

async function remove(account: RuntimeAccount) {
  const confirmName = accountRemoveConfirmName(account, t("runtimeAccount.unnamed"));
  if (!(await confirmDialog(t("runtimeAccount.removeConfirm", { name: confirmName }), { danger: true }))) {
    return;
  }
  return act(`remove:${account.id}`, () => removeRuntimeAccount(props.runtime.id, account.id));
}

function startRename(account: RuntimeAccount) {
  editingId.value = account.id;
  draftName.value = account.name ?? account.label ?? "";
}

async function saveRename() {
  const id = editingId.value;
  if (await act(`rename:${id}`, () => renameRuntimeAccount(props.runtime.id, id, draftName.value))) {
    editingId.value = "";
  }
}

function accountPlainTitle(account: RuntimeAccount) {
  return accountPlainCustomName(account);
}

function accountMaskedIdentifier(account: RuntimeAccount) {
  return accountIdentifierForMask(account);
}

async function exportAccounts() {
  if (!accounts.value.length || busy.value) return;
  const confirmed = await confirmDialog(t("runtimeAccount.exportConfirm"), {
    detail: t("runtimeAccount.exportDetail"),
    primary: t("runtimeAccount.export"),
    type: "warning",
  });
  if (!confirmed) return;
  const path = await pickRuntimeAccountExportPath(props.runtime.id);
  if (!path) return;
  await act("export", async () => {
    const next = await exportRuntimeAccounts(props.runtime.id, path);
    notice.value = t("runtimeAccount.exported", { n: next.accounts.length });
    return next;
  });
}

function failedUsage(accountId: string | undefined, cause: unknown): RuntimeUsage {
  return {
    runtimeId: props.runtime.id,
    accountId,
    supported: true,
    checkedAt: new Date().toISOString(),
    windows: [],
    unavailable: {
      reason: "probeFailed",
      message: cause instanceof Error ? cause.message : String(cause),
    },
  };
}

/** 正在使用的账号读当前登录；其他账号用保存的登录查，不切换 CLI。 */
async function loadUsage(account: RuntimeAccount) {
  if (usageBusy.value[account.id] || busy.value) return;
  usageBusy.value = { ...usageBusy.value, [account.id]: true };
  try {
    const usage = account.current
      ? await probeRuntimeUsage(props.runtime.id)
      : await probeRuntimeAccountUsage(props.runtime.id, account.id);
    usageByAccount.value = {
      ...usageByAccount.value,
      [account.id]: { ...usage, accountId: account.id },
    };
  } catch (cause) {
    usageByAccount.value = {
      ...usageByAccount.value,
      [account.id]: failedUsage(account.id, cause),
    };
  } finally {
    usageBusy.value = { ...usageBusy.value, [account.id]: false };
  }
}

async function loadLiveUsage() {
  if (liveBusy.value || busy.value) return;
  liveBusy.value = true;
  try {
    liveUsage.value = await probeRuntimeUsage(props.runtime.id);
  } catch (cause) {
    liveUsage.value = failedUsage(undefined, cause);
  } finally {
    liveBusy.value = false;
  }
}

async function importAccounts() {
  if (busy.value) return;
  const path = await pickRuntimeAccountImportPath();
  if (!path) return;
  await act("import", async () => {
    const result = await importRuntimeAccounts(props.runtime.id, path);
    notice.value =
      result.added === 0 && result.updated === 0
        ? t("runtimeAccount.importUnchanged")
        : t("runtimeAccount.imported", { added: result.added, updated: result.updated });
    return result.status;
  });
}
</script>

<template>
  <div class="runtime-accounts" @click.stop>
    <p v-if="status.overrideEnv" class="ds-alert" data-tone="warning">
      {{ t("runtimeAccount.overrideEnv", { env: status.overrideEnv }) }}
    </p>
    <ul v-if="visibleAccounts.length" class="runtime-accounts-list">
      <li v-for="account in visibleAccounts" :key="account.id" :data-current="account.current">
        <div class="runtime-accounts-main">
          <template v-if="editingId === account.id">
            <UiInput
              v-model="draftName"
              :placeholder="account.label ?? t('runtimeAccount.unnamed')"
              :aria-label="t('runtimeAccount.rename')"
              @keydown.enter.prevent="saveRename"
              @keydown.esc.stop="editingId = ''"
            />
            <UiButton size="small" :disabled="Boolean(busy)" @click="saveRename">{{ t("common.save") }}</UiButton>
            <UiButton size="small" variant="ghost" @click="editingId = ''">{{ t("common.cancel") }}</UiButton>
          </template>
          <template v-else>
            <span class="runtime-accounts-name">
              <strong>
                <template v-if="accountPlainTitle(account)">{{ accountPlainTitle(account) }}</template>
                <RuntimeAccountMasked v-else-if="accountMaskedIdentifier(account)" :value="accountMaskedIdentifier(account)!" />
                <template v-else>{{ t("runtimeAccount.unnamed") }}</template>
              </strong>
              <small>
                <template v-if="accountPlainTitle(account) && account.label">
                  <RuntimeAccountMasked :value="account.label" />
                  ·
                </template>
                {{ t("runtimeAccount.capturedAt") }} <UiRelativeTime :value="account.capturedAt" />
              </small>
            </span>
            <span v-if="account.current" class="ds-badge" data-tone="success">{{ t("runtimeAccount.inUse") }}</span>
            <UiButton
              v-else
              size="small"
              :class="{ 'is-loading': busy === `switch:${account.id}` }"
              :disabled="Boolean(busy)"
              @click="switchTo(account)"
            >
              {{ t("runtimeAccount.switch") }}
            </UiButton>
            <UiButton size="small" variant="ghost" :disabled="Boolean(busy)" @click="startRename(account)">
              {{ t("runtimeAccount.rename") }}
            </UiButton>
            <UiButton
              v-if="!account.current"
              size="small"
              variant="danger"
              :disabled="Boolean(busy)"
              @click="remove(account)"
            >
              {{ t("runtimeAccount.remove") }}
            </UiButton>
          </template>
        </div>
        <div
          v-if="usageEnabled && editingId !== account.id"
          class="runtime-accounts-usage"
          :data-open="usageByAccount[account.id] ? true : undefined"
        >
          <UiButton
            v-if="!usageByAccount[account.id]"
            size="small"
            variant="ghost"
            :class="{ 'is-loading': usageBusy[account.id] }"
            :disabled="Boolean(busy) || usageBusy[account.id]"
            @click="loadUsage(account)"
          >
            {{ t("runtimeUsage.view") }}
          </UiButton>
          <RuntimeUsageBars
            v-else
            :usage="usageByAccount[account.id]"
            :loading="usageBusy[account.id]"
            show-refresh
            @refresh="loadUsage(account)"
          />
        </div>
      </li>
    </ul>
    <div
      v-if="usageEnabled && !accounts.length && status.live.signedIn !== false"
      class="runtime-accounts-usage"
      :data-open="liveUsage ? true : undefined"
    >
      <UiButton
        v-if="!liveUsage"
        size="small"
        variant="ghost"
        :class="{ 'is-loading': liveBusy }"
        :disabled="Boolean(busy) || liveBusy"
        @click="loadLiveUsage"
      >
        {{ t("runtimeUsage.view") }}
      </UiButton>
      <RuntimeUsageBars
        v-else
        :usage="liveUsage"
        :loading="liveBusy"
        show-refresh
        @refresh="loadLiveUsage"
      />
    </div>
    <div class="runtime-accounts-foot">
      <span v-if="liveLabelHint" class="runtime-accounts-hint runtime-accounts-hint-live">
        {{ t("runtimeAccount.currentOnlyPrefix") }}
        <RuntimeAccountMasked v-if="status.live.label" :value="status.live.label" />
      </span>
      <span v-else-if="hint" class="runtime-accounts-hint">{{ hint }}</span>
      <UiButton v-if="hiddenCount > 0" size="small" variant="ghost" @click="visibleCount += ACCOUNT_PAGE_SIZE">
        <ChevronDown :size="14" /> {{ t("runtimeAccount.showMore", { n: hiddenCount }) }}
      </UiButton>
      <UiButton v-if="visibleCount > ACCOUNT_PAGE_SIZE" size="small" variant="ghost" @click="visibleCount = ACCOUNT_PAGE_SIZE">
        <ChevronUp :size="14" /> {{ t("runtimeAccount.collapse") }}
      </UiButton>
      <span v-if="status.switchable" class="runtime-accounts-transfer">
        <UiButton
          size="small"
          variant="ghost"
          :class="{ 'is-loading': busy === 'export' }"
          :disabled="Boolean(busy) || accounts.length === 0"
          @click="exportAccounts"
        >
          <Download :size="14" /> {{ t("runtimeAccount.export") }}
        </UiButton>
        <UiButton
          size="small"
          variant="ghost"
          :class="{ 'is-loading': busy === 'import' }"
          :disabled="Boolean(busy)"
          @click="importAccounts"
        >
          <Upload :size="14" /> {{ t("runtimeAccount.import") }}
        </UiButton>
      </span>
      <UiButton class="runtime-accounts-login" size="small" :disabled="!runtime.path" @click="emit('login')">
        <template v-if="signedIn"><Plus :size="14" /> {{ t("runtimeAccount.add") }}</template>
        <template v-else><LogIn :size="14" /> {{ t("runtimeAccount.loginWith", { name: runtime.name }) }}</template>
      </UiButton>
    </div>
    <p v-if="notice" class="ds-alert" data-tone="success">{{ notice }}</p>
    <p v-if="error" class="form-error">{{ error }}</p>
  </div>
</template>

<style scoped>
.runtime-accounts {
  display: grid;
  gap: var(--spacing-2);
  min-width: 0;
  cursor: default;
}
.runtime-accounts-list {
  display: grid;
  gap: var(--spacing-1);
  margin: 0;
  padding: 0;
  list-style: none;
}
.runtime-accounts-list li {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 0;
  min-height: var(--control-height-md);
  padding: var(--spacing-1) var(--spacing-2-5);
  border: 1px solid var(--color-border-light);
  border-radius: var(--radius-md);
  background: var(--color-surface);
}
.runtime-accounts-main {
  display: flex;
  align-items: center;
  gap: var(--spacing-2);
  min-width: 0;
}
.runtime-accounts-usage {
  min-width: 0;
  margin-top: var(--spacing-1);
}
.runtime-accounts-usage[data-open] {
  margin-top: var(--spacing-2);
  padding-top: var(--spacing-2);
  border-top: 1px solid var(--color-border-light);
}
.runtime-accounts-list li[data-current="true"] {
  border-color: var(--color-success-border);
}
.runtime-accounts-main > .ui-input {
  flex: 1;
}
.runtime-accounts-name {
  display: grid;
  flex: 1;
  min-width: 0;
}
.runtime-accounts-name strong,
.runtime-accounts-name small {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.runtime-accounts-name strong {
  font-size: var(--font-size-sm);
  font-weight: var(--font-weight-medium);
}
.runtime-accounts-name small,
.runtime-accounts-hint {
  color: var(--color-text-secondary);
  font-size: var(--font-size-xs);
}
.runtime-accounts-hint-live {
  display: inline-flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--spacing-1);
}
.runtime-accounts-foot {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--spacing-2);
}
.runtime-accounts-transfer {
  display: inline-flex;
  gap: var(--spacing-1);
  margin-left: auto;
}
.runtime-accounts-login {
  margin-left: auto;
}
.runtime-accounts-transfer + .runtime-accounts-login {
  margin-left: 0;
}
</style>
