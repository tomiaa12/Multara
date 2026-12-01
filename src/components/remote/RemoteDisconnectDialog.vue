<script setup lang="ts">
import { t } from "../../i18n";
import { useRemoteStore } from "../../stores/remote";

const remote = useRemoteStore();
</script>

<template>
  <UiModal v-if="remote.disconnectPrompt" :close-on-esc="false" :close-on-backdrop="false">
    <div class="modal ui-confirm-dialog" role="alertdialog" aria-modal="true">
      <div class="ui-confirm-body">
        <Codicon name="warning" class="ui-confirm-icon is-warning" />
        <div>
          <h2>{{ t("remote.disconnect.title") }}</h2>
          <p class="ui-confirm-detail">{{ t("remote.disconnect.detail") }}</p>
        </div>
      </div>
      <div class="modal-actions">
        <UiButton v-if="remote.hostId" @click="remote.stayOnLocal()">{{ t("remote.disconnect.local") }}</UiButton>
        <UiButton variant="primary" @click="remote.reloadPage()">{{ t("remote.disconnect.reload") }}</UiButton>
      </div>
    </div>
  </UiModal>
</template>

<style scoped>
.ui-confirm-dialog { max-width: 460px; }
.ui-confirm-body { display: flex; gap: 12px; align-items: flex-start; }
.ui-confirm-body h2 { margin: 0 0 6px; font-size: 14px; line-height: 1.45; }
.ui-confirm-icon { flex: none; margin-top: 2px; font-size: 20px; color: var(--color-warning); }
.ui-confirm-detail { margin: 0; color: var(--color-text-secondary); font-size: 12px; line-height: 1.5; }
</style>
